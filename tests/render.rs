//! Rendering into a `Buffer`, no terminal needed: content, sizes, live and
//! demo data, failure states, snapshots, frame bytes, and which cells each
//! look paints.

use std::{
    io::{self, Write},
    time::{Duration, Instant},
};

use flare_top::{
    app::{self, App, Msg, terminal::FrameWriter},
    cli::{Config, Size},
    demo,
    flare::{
        self,
        fetch::{Fetch, Response},
        source::FlareSource,
    },
    gpu::{self, GpuBackend, GpuError, GpuFrame, GpuInfo, Inventory, Want, source::GpuSource},
    model::{
        batch::{Batch, SourceEvent},
        runner::poll_once,
        source::{Source, SourceError},
        store::Store,
    },
    snapshot,
    ui::{
        glyphs::{Charset, Glyphs},
        theme::{Depth, FLARE, Look, Theme},
    },
};
use ratatui::{
    Terminal, TerminalOptions, Viewport,
    backend::CrosstermBackend,
    buffer::Buffer,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers},
    layout::Rect,
    style::{Color, Modifier},
};

const FIXTURE: &str = include_str!("fixtures/metrics.txt");
const MODELS: &str = r#"{"data":[{"id":"flash","root":"deepseek-ai/DeepSeek-V4.1-Flash","flare":{"max_concurrency":8}}]}"#;

fn config(args: &[&str]) -> Config {
    let argv = std::iter::once("flare-top").chain(args.iter().copied());
    Config::parse_from(argv, |_| None).expect("the arguments parse")
}

/// Flare's panels only, as with `--no-gpu`.
fn app_with(depth: Depth, look: Look) -> App {
    let config = config(&["--no-gpu"]);
    let store = Store::new(config.interval, flare::derived::derived(), Vec::new());
    App::new(
        &config,
        Theme::resolve(&FLARE, depth, look),
        || "14:05".to_owned(),
        store,
        flare::panels::panels(),
    )
}

fn app() -> App {
    app_with(Depth::TrueColor, Look::Terminal)
}

/// An app that has polled a Flare answering with the fixture and a model card.
fn live_app() -> App {
    let fetch: Fetch = Box::new(|path, _| {
        let body = if path == "/v1/models" {
            MODELS
        } else {
            FIXTURE
        };
        Ok(Response {
            status: 200,
            body: body.to_owned(),
        })
    });
    let mut source = FlareSource::with_fetch("http://127.0.0.1:8000", fetch, None);
    let mut app = app();
    app.update(Msg::Source(poll_once(&mut source)));
    app
}

/// The demo with two minutes of history, as `--demo --snapshot` draws it.
fn demo_app(depth: Depth, look: Look) -> App {
    demo_with(&["--demo"], depth, look)
}

/// The demo run with `args`, with two minutes of history.
fn demo_with(args: &[&str], depth: Depth, look: Look) -> App {
    let config = config(args);
    let mut parts = app::assemble(&config);
    let end = Instant::now() + Duration::from_secs(121);
    demo::backfill(&mut parts.sources, &mut parts.store, end, 121);
    parts.store.advance(end);
    App::new(
        &config,
        Theme::resolve(&FLARE, depth, look),
        || "14:05".to_owned(),
        parts.store,
        parts.panels,
    )
}

fn render(app: &App, width: u16, height: u16) -> Buffer {
    snapshot::render(app, Size { width, height })
}

fn row(buf: &Buffer, y: u16) -> String {
    (0..buf.area.width).map(|x| buf[(x, y)].symbol()).collect()
}

fn screen(buf: &Buffer) -> String {
    (0..buf.area.height).map(|y| row(buf, y) + "\n").collect()
}

fn cells(buf: &Buffer) -> impl Iterator<Item = &ratatui::buffer::Cell> {
    buf.content.iter()
}

fn is_braille(symbol: &str) -> bool {
    symbol
        .chars()
        .next()
        .is_some_and(|c| ('\u{2801}'..='\u{28FF}').contains(&c))
}

#[test]
fn demo_at_160x48() {
    insta::assert_snapshot!(snapshot::to_text(&render(
        &demo_app(Depth::Mono, Look::Terminal),
        160,
        48
    )));
}

#[test]
fn demo_at_80x24() {
    insta::assert_snapshot!(snapshot::to_text(&render(
        &demo_app(Depth::Mono, Look::Terminal),
        80,
        24
    )));
}

#[test]
fn demo_at_80x24_as_svg() {
    insta::assert_snapshot!(snapshot::to_svg(&render(
        &demo_app(Depth::TrueColor, Look::Terminal),
        80,
        24
    )));
}

#[test]
fn before_the_first_sample() {
    let buf = render(&app(), 80, 24);
    let header = row(&buf, 0);
    assert!(
        header.starts_with(" flare-top  ◌ CONNECTING    127.0.0.1:8000"),
        "{header:?}"
    );
    assert!(
        header.ends_with("flare ◌ · every 1.0 s   14:05 "),
        "{header:?}"
    );
    assert!(
        row(&buf, 1).starts_with(" ← →  Overview "),
        "{:?}",
        row(&buf, 1)
    );
    assert!(screen(&buf).contains("waiting for first sample…"));
    let hint = row(&buf, 23);
    assert!(
        hint.starts_with(" space pause   r reset   ? help   q quit"),
        "{hint:?}"
    );
    assert!(!hint.contains("page"), "one page: no page keys: {hint:?}");
}

#[test]
fn live_figures_in_the_header_titles_and_ledger() {
    let buf = render(&live_app(), 160, 48);
    let header = row(&buf, 0);
    assert!(
        header.starts_with(" flare-top  ● RUNNING    up 02:27:00    deepseek-ai/DeepSeek-V4.1-Flash · 127.0.0.1:8000"),
        "{header:?}"
    );
    let text = screen(&buf);
    for expected in [
        "╭ PREFILL  — tok/s ─",
        "╭ GENERATION  — tok/s ─",
        "╭ VERIFY  — steps/s ─",
        "╭ ACCEPTANCE  — / DEPTH — ─",
        " ACTIVE 1   QUEUED 0   FREE SLOTS 7   COMPLETE 1325   FAILED 2   1ST RESP 420 ms",
        " PREFILL 2623466   GENERATED 322237   REUSED 1904128",
        " KV TOKENS 98304 cached / 262144 free / 524288 total",
        " HOST CACHE 311 hits   1204992 reused   42 in memory / 118 on disk   12.4 GiB out / 9.80 GiB in",
    ] {
        assert!(text.contains(expected), "missing {expected:?} in\n{text}");
    }
    assert!(
        !text.contains("WEIGHTS"),
        "the fixture declares 0 decode weight bytes"
    );
    assert!(
        row(&buf, 46).starts_with(" HOST CACHE"),
        "the ledger ends just above the hint bar"
    );
}

#[test]
fn ledger_items_that_do_not_fit_are_dropped_whole() {
    let text = screen(&render(&live_app(), 70, 30));
    assert!(
        text.contains(" ACTIVE 1   QUEUED 0   FREE SLOTS 7   COMPLETE 1325   FAILED 2 "),
        "{text}"
    );
    assert!(!text.contains("1ST"), "{text}");
}

#[test]
fn small_windows_are_a_compact_list() {
    for (width, height) in [(63, 21), (40, 12), (100, 14)] {
        let text = screen(&render(
            &demo_app(Depth::Mono, Look::Terminal),
            width,
            height,
        ));
        assert!(
            text.contains("enlarge the window to see the plots"),
            "{width}x{height}:\n{text}"
        );
        assert!(
            !text.contains('╭'),
            "no panel frames in compact mode: {width}x{height}"
        );
    }
    let text = screen(&render(&demo_app(Depth::Mono, Look::Terminal), 64, 15));
    assert!(
        text.contains("╭ GENERATION"),
        "64x15 has room for plots:\n{text}"
    );
}

#[test]
fn every_size_is_safe_and_never_prints_nan() {
    let demo = demo_app(Depth::TrueColor, Look::Flare);
    let live = live_app();
    for (width, height) in [
        (160, 48),
        (120, 35),
        (80, 24),
        (80, 20),
        (64, 22),
        (63, 21),
        (64, 12),
        (40, 12),
        (10, 3),
        (1, 1),
        (0, 0),
        (300, 2),
        (1, 24),
    ] {
        for app in [&demo, &live] {
            let text = screen(&render(app, width, height));
            assert!(
                !text.contains("NaN") && !text.contains("inf"),
                "{width}x{height}:\n{text}"
            );
        }
    }
    let buf = render(&demo, 80, 24);
    assert!(
        cells(&buf).any(|c| is_braille(c.symbol())),
        "80x24 shows plots"
    );
}

#[test]
fn a_long_model_name_is_shortened_and_the_address_kept() {
    let header = row(&render(&live_app(), 80, 24), 0);
    assert!(header.contains("… · 127.0.0.1:8000"), "{header:?}");
    assert!(header.contains("deepseek"), "{header:?}");
}

#[test]
fn unreachable_says_what_to_try() {
    let mut app = live_app();
    app.update(Msg::Source(SourceEvent {
        source: "flare",
        at: Instant::now(),
        latency: Duration::from_millis(1),
        result: Err(SourceError::Unreachable(
            "cannot reach http://127.0.0.1:8000/metrics: connection refused".to_owned(),
        )),
    }));
    let buf = render(&app, 200, 24);
    assert!(
        row(&buf, 0).contains("✕ UNREACHABLE 0s"),
        "{:?}",
        row(&buf, 0)
    );
    assert!(row(&buf, 0).contains("flare ✕"), "{:?}", row(&buf, 0));
    assert!(
        row(&buf, 23).contains(
            "cannot reach http://127.0.0.1:8000/metrics: connection refused. Is Flare running? Use --url or FLARE_TOP_URL."
        ),
        "{:?}",
        row(&buf, 23)
    );
    assert!(
        screen(&buf).contains(" ACTIVE 1"),
        "the last values stay during a short outage"
    );
}

#[test]
fn unreachable_turns_red_after_ten_seconds() {
    let mut app = app();
    let t0 = Instant::now();
    app.update(Msg::Source(SourceEvent {
        source: "flare",
        at: t0,
        latency: Duration::ZERO,
        result: Err(SourceError::Unreachable(
            "cannot reach x: connection refused".to_owned(),
        )),
    }));
    app.advance(t0 + Duration::from_secs(11));
    let buf = render(&app, 120, 24);
    let header = row(&buf, 0);
    let at = header
        .find("✕ UNREACHABLE 11s")
        .expect("the badge counts seconds");
    let x = u16::try_from(header[..at].chars().count()).expect("fits");
    assert_eq!(buf[(x, 0)].fg, Color::Rgb(0xF0, 0x50, 0x6E), "alert red");
}

#[test]
fn a_narrow_header_moves_the_interval_to_the_hint_bar() {
    let buf = render(&app(), 50, 12);
    let header = row(&buf, 0);
    assert!(
        !header.contains("14:05") && !header.contains("every"),
        "{header:?}"
    );
    assert!(
        row(&buf, 11).trim_end().ends_with("every 1.0 s"),
        "{:?}",
        row(&buf, 11)
    );
}

#[test]
fn the_terminal_look_paints_only_the_tab_chip() {
    let buf = render(&demo_app(Depth::TrueColor, Look::Terminal), 160, 48);
    let painted = cells(&buf).filter(|c| c.bg != Color::Reset).count();
    assert_eq!(
        painted,
        " Overview ▲ ".chars().count(),
        "the tab chip, marker included"
    );
}

#[test]
fn the_flare_look_paints_every_cell() {
    let navy = Color::Rgb(0x0D, 0x12, 0x1C);
    let cyan = Color::Rgb(0x54, 0xD6, 0xDF);
    let track = Color::Rgb(0x32, 0x40, 0x50);
    let buf = render(&demo_app(Depth::TrueColor, Look::Flare), 160, 48);
    assert!(cells(&buf).all(|c| c.bg == navy || c.bg == cyan || c.bg == track));
    assert!(
        cells(&buf).any(|c| c.bg == track),
        "bar tracks are a background, not a glyph"
    );
    assert!(!screen(&buf).contains('░'));
    assert_eq!(
        cells(&buf).filter(|c| c.bg == cyan).count(),
        " Overview ▲ ".chars().count()
    );
}

#[test]
fn plot_lines_keep_their_colours() {
    let buf = render(&demo_app(Depth::TrueColor, Look::Terminal), 160, 48);
    let colour_in = |x0: u16, x1: u16, y0: u16, y1: u16| {
        (y0..y1)
            .flat_map(|y| (x0..x1).map(move |x| (x, y)))
            .find(|&(x, y)| is_braille(buf[(x, y)].symbol()))
            .map(|(x, y)| buf[(x, y)].fg)
    };
    assert_eq!(
        colour_in(1, 79, 3, 22),
        Some(Color::Rgb(0x54, 0xD6, 0xDF)),
        "PREFILL is cyan"
    );
    assert_eq!(
        colour_in(81, 159, 3, 22),
        Some(Color::Rgb(0x91, 0xDE, 0x8B)),
        "GENERATION is green"
    );
    assert_eq!(
        colour_in(1, 79, 25, 43),
        Some(Color::Rgb(0xBF, 0x9D, 0xF5)),
        "VERIFY is purple"
    );
}

#[test]
fn mono_uses_no_colour() {
    let buf = render(&demo_app(Depth::Mono, Look::Flare), 80, 24);
    assert!(cells(&buf).all(|c| c.fg == Color::Reset && c.bg == Color::Reset));
    let chip = buf[(5, 1)].modifier;
    assert!(
        chip.contains(Modifier::REVERSED),
        "the tab chip is reverse video: {chip:?}"
    );
}

#[test]
fn a_worker_panic_shows_in_the_hint_bar() {
    let mut app = app();
    app.set_worker_panic(Some("crash-test panicked: boom".to_owned()));
    let hint = row(&render(&app, 80, 24), 23);
    assert!(hint.contains("✕ crash-test panicked: boom"), "{hint:?}");
}

#[test]
fn keys() {
    let key = |code, modifiers| Msg::Key(KeyEvent::new(code, modifiers));
    for msg in [
        key(KeyCode::Char('q'), KeyModifiers::NONE),
        key(KeyCode::Esc, KeyModifiers::NONE),
        key(KeyCode::Char('c'), KeyModifiers::CONTROL),
        Msg::Quit,
    ] {
        let mut app = app();
        app.update(msg);
        assert!(app.quit_requested());
    }
    let mut app = live_app();
    assert_eq!(app.pages().len(), 1);
    assert!(
        !app.update(key(KeyCode::Right, KeyModifiers::NONE)),
        "one page: nothing to change"
    );
    assert!(!app.update(key(KeyCode::Char('2'), KeyModifiers::NONE)));
    assert!(!app.update(key(KeyCode::Char('x'), KeyModifiers::NONE)));
    assert!(!app.quit_requested());
    assert!(app.update(Msg::Resize(100, 30)), "a resize redraws");
}

/// Records the size of each `write` call where the test can read it.
#[derive(Clone, Default)]
struct Writes(std::rc::Rc<std::cell::RefCell<Vec<usize>>>);

impl Write for Writes {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.0.borrow_mut().push(data.len());
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_steady_frame_is_one_small_write() {
    let mut app = demo_app(Depth::TrueColor, Look::Terminal);
    let options = TerminalOptions {
        viewport: Viewport::Fixed(Rect::new(0, 0, 160, 48)),
    };
    let writes = Writes::default();
    let backend = CrosstermBackend::new(FrameWriter::new(writes.clone()));
    let mut terminal = Terminal::with_options(backend, options).expect("a terminal");
    terminal
        .draw(|frame| app.view(frame))
        .expect("the first frame");
    let first = writes.0.borrow().len();
    assert_eq!(first, 1, "the first frame is one write");

    let mut source = demo::source();
    let mut batch = Batch::default();
    source.poll(&mut batch).expect("a demo sample");
    let next = app.store().now() + Duration::from_secs(1);
    let event = SourceEvent {
        source: "flare",
        at: next,
        latency: Duration::from_millis(12),
        result: Ok(batch),
    };
    app.update(Msg::Source(event));
    app.advance(next);
    terminal
        .draw(|frame| app.view(frame))
        .expect("a steady frame");
    let steady = writes.0.borrow()[first..].to_vec();
    assert_eq!(steady.len(), 1, "a steady frame is one write");
    assert!(
        steady[0] < 8 * 1024,
        "a steady 160x48 frame is under 8 KB: {} bytes",
        steady[0]
    );
}

fn press(app: &mut App, code: KeyCode) -> bool {
    app.update(Msg::Key(KeyEvent::new(code, KeyModifiers::NONE)))
}

/// The demo on the GPU page.
fn gpu_page(args: &[&str]) -> App {
    let mut app = demo_with(args, Depth::Mono, Look::Terminal);
    assert!(
        press(&mut app, KeyCode::Char('2')),
        "the GPU page is listed"
    );
    app
}

#[test]
fn demo_gpu_page_at_160x48() {
    insta::assert_snapshot!(snapshot::to_text(&render(&gpu_page(&["--demo"]), 160, 48)));
}

#[test]
fn demo_gpu_page_at_80x24() {
    insta::assert_snapshot!(snapshot::to_text(&render(&gpu_page(&["--demo"]), 80, 24)));
}

#[test]
fn the_header_shows_nvml_health() {
    let header = row(&render(&demo_app(Depth::Mono, Look::Terminal), 160, 48), 0);
    assert!(
        header.contains("flare ● 12.0 ms · nvml ● 1.00 ms · every 1.0 s   14:05"),
        "{header:?}"
    );
}

#[test]
fn brackets_select_a_gpu_on_the_gpu_page() {
    let mut app = demo_app(Depth::Mono, Look::Terminal);
    assert!(!press(&mut app, KeyCode::Char(']')), "only on the GPU page");
    press(&mut app, KeyCode::Char('2'));
    let detail = |app: &App| {
        let text = screen(&render(app, 160, 48));
        ["╭ GPU 0 · ", "╭ GPU 1 · "]
            .iter()
            .position(|t| text.contains(t))
    };
    assert_eq!(detail(&app), Some(0));
    assert!(press(&mut app, KeyCode::Char(']')));
    assert_eq!(detail(&app), Some(1));
    let text = screen(&render(&app, 160, 48));
    assert!(text.contains("│ ▸ 1  UTIL"), "{text}");
    press(&mut app, KeyCode::Char(']'));
    assert_eq!(detail(&app), Some(0), "wraps around");
    press(&mut app, KeyCode::Char('['));
    assert_eq!(detail(&app), Some(1));
    let hint = row(&render(&app, 160, 48), 47);
    assert!(
        hint.starts_with(
            " ←→ page   [ ] gpu   ↑↓ scroll   space pause   r reset   ? help   q quit"
        ),
        "{hint:?}"
    );
}

#[test]
fn the_process_table_marks_flare_and_scrolls() {
    let mut app = gpu_page(&["--demo=8"]);
    let table = |app: &App| {
        screen(&render(app, 100, 40))
            .lines()
            .filter(|l| l.contains(" flare ") || l.contains(" Xorg "))
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let rows = table(&app);
    assert!(!rows.is_empty());
    assert!(
        rows.iter()
            .all(|r| r.contains(" ▸ ") == r.contains("flare")),
        "{rows:?}"
    );
    assert!(
        screen(&render(&app, 100, 40)).contains(" more "),
        "8 GPUs overflow"
    );
    assert!(press(&mut app, KeyCode::Down));
    assert_ne!(table(&app), rows, "scrolled");
    assert!(press(&mut app, KeyCode::Up));
    assert_eq!(table(&app), rows);
}

#[test]
fn no_gpu_means_no_band_no_tab_and_no_chip() {
    for args in [&["--demo", "--no-gpu"][..], &["--demo=0"]] {
        let buf = render(&demo_with(args, Depth::Mono, Look::Terminal), 160, 48);
        assert!(
            !row(&buf, 1).contains("GPU"),
            "{args:?}: {:?}",
            row(&buf, 1)
        );
        assert!(
            !row(&buf, 0).contains("nvml"),
            "{args:?}: {:?}",
            row(&buf, 0)
        );
        assert!(!screen(&buf).contains("╭ GPU"), "{args:?}");
    }
}

#[test]
fn an_unmatched_gpu_selector_says_what_is_available() {
    let buf = render(
        &demo_with(&["--demo", "--gpu", "7"], Depth::Mono, Look::Terminal),
        160,
        48,
    );
    assert!(
        screen(&buf).contains("\n no GPU matches --gpu 7 (available: 0, 1)"),
        "{}",
        screen(&buf)
    );
    assert!(
        !row(&buf, 1).contains("GPU"),
        "nothing to show on a GPU page"
    );
}

#[test]
fn one_selected_gpu_is_a_card() {
    let text = screen(&render(
        &demo_with(&["--demo=3", "--gpu", "2"], Depth::Mono, Look::Terminal),
        160,
        48,
    ));
    assert!(
        text.contains("╭ GPU · NVIDIA RTX PRO 2000 Blackwell ─"),
        "{text}"
    );
    assert!(text.contains("│ 2  UTIL "), "{text}");
    assert!(
        text.contains("│    SM 2400 MHz · P0 · PCIe Gen5 x8 · fan ")
            && text.contains("% · sw thermal "),
        "the last of three throttles:\n{text}"
    );
}

#[test]
fn many_gpus_fit_the_band() {
    let five = screen(&render(
        &demo_with(&["--demo=5"], Depth::Mono, Look::Terminal),
        160,
        48,
    ));
    assert!(five.contains("╭ GPUS · 5 ─"), "{five}");
    assert!(five.contains("│ 4  UTIL "), "{five}");
    let twelve = screen(&render(
        &demo_with(&["--demo=12"], Depth::Mono, Look::Terminal),
        160,
        48,
    ));
    assert!(
        twelve.contains("│ 12 GPUs   UTIL ") && twelve.contains("   1 need a look "),
        "{twelve}"
    );
}

/// A machine without the NVML library.
struct Missing;

impl GpuBackend for Missing {
    fn inventory(&mut self) -> Result<Inventory, GpuError> {
        Err(GpuError::NoLibrary)
    }

    fn read(&mut self, _gpus: &[GpuInfo], _want: Want) -> Result<GpuFrame, GpuError> {
        Err(GpuError::NoLibrary)
    }
}

#[test]
fn without_nvml_the_band_says_why() {
    let flare_only = config(&["--demo", "--no-gpu"]);
    let config = config(&["--demo"]);
    let mut parts = app::assemble(&flare_only);
    let end = Instant::now() + Duration::from_secs(121);
    demo::backfill(&mut parts.sources, &mut parts.store, end, 121);
    let mut gpus = GpuSource::new(Missing, Vec::new(), config.interval);
    parts.store.ingest(poll_once(&mut gpus));
    parts.panels.extend(gpu::panels::panels());
    parts
        .panels
        .sort_by_key(|p| (p.place().page.order, p.place().order));
    let app = App::new(
        &config,
        Theme::resolve(&FLARE, Depth::Mono, Look::Terminal),
        || "14:05".to_owned(),
        parts.store,
        parts.panels,
    );
    let buf = render(&app, 200, 48);
    let text = screen(&buf);
    assert!(
        text.contains(
            "\n GPU unavailable: libnvidia-ml.so.1 not found (no NVIDIA driver, or a container without NVIDIA_DRIVER_CAPABILITIES=utility)   (--no-gpu hides this)"
        ),
        "{text}"
    );
    assert!(row(&buf, 0).contains("nvml ✕"), "{:?}", row(&buf, 0));
    assert!(!row(&buf, 1).contains("GPU"), "{:?}", row(&buf, 1));
    assert!(text.contains("╭ GENERATION"), "Flare stays live");
}

#[test]
fn every_gpu_layout_is_safe_at_every_size() {
    let mut apps = Vec::new();
    for args in [
        &["--demo=1"][..],
        &["--demo"],
        &["--demo=6"],
        &["--demo=8"],
        &["--demo=12"],
        &["--demo=gb10"],
    ] {
        apps.push(demo_with(args, Depth::TrueColor, Look::Flare));
        apps.push(gpu_page(args));
    }
    for (width, height) in [
        (160, 48),
        (120, 35),
        (80, 24),
        (80, 20),
        (64, 22),
        (63, 21),
        (40, 12),
        (10, 3),
        (1, 1),
        (0, 0),
    ] {
        for app in &apps {
            let text = screen(&render(app, width, height));
            assert!(
                !text.contains("NaN") && !text.contains("inf"),
                "{width}x{height}:\n{text}"
            );
        }
    }
}

/// The demo on the Server page.
fn server_page(args: &[&str]) -> App {
    let mut app = demo_with(args, Depth::Mono, Look::Terminal);
    assert!(
        press(&mut app, KeyCode::Char('3')),
        "the Server page is listed"
    );
    app
}

#[test]
fn demo_server_page_at_160x48() {
    insta::assert_snapshot!(snapshot::to_text(&render(
        &server_page(&["--demo"]),
        160,
        48
    )));
}

#[test]
fn demo_server_page_at_80x24() {
    insta::assert_snapshot!(snapshot::to_text(&render(
        &server_page(&["--demo"]),
        80,
        24
    )));
}

/// Every Flare panel (Overview and Server) after one poll of `text`, with
/// a model card that gives the slot total; on the Server page.
fn flare_app(text: &'static str) -> App {
    let fetch: Fetch = Box::new(move |path, _| {
        let body = if path == "/v1/models" { MODELS } else { text };
        Ok(Response {
            status: 200,
            body: body.to_owned(),
        })
    });
    let config = config(&["--no-gpu"]);
    let feature = flare::feature_with(Box::new(FlareSource::with_fetch(
        "http://127.0.0.1:8000",
        fetch,
        None,
    )));
    let mut sources = feature.sources;
    let store = Store::new(config.interval, feature.derived, Vec::new());
    let mut app = App::new(
        &config,
        Theme::resolve(&FLARE, Depth::Mono, Look::Terminal),
        || "14:05".to_owned(),
        store,
        feature.panels,
    );
    for source in &mut sources {
        app.update(Msg::Source(poll_once(source.as_mut())));
    }
    assert!(
        press(&mut app, KeyCode::Char('2')),
        "the Server page is listed"
    );
    app
}

/// The series an older Flare (before v0.7.4) exposes: the Overview set only.
fn older_flare() -> &'static str {
    let end = FIXTURE
        .find("flare_host_cache_lookups_total")
        .expect("the fixture lists the newer series after the Overview set");
    &FIXTURE[..end]
}

#[test]
fn server_panels_follow_what_flare_exposes() {
    let older = screen(&render(&flare_app(older_flare()), 160, 48));
    assert!(older.contains("╭ REQUESTS "), "{older}");
    assert!(
        older.contains("╭ KV CACHE  ≈31% in use "),
        "no pages and no usage ratio: in use is total minus cached minus free\n{older}"
    );
    assert!(older.contains("╭ HOST CACHE  IN "), "{older}");
    for hidden in [
        "LATENCY",
        "ENGINE BUSY",
        "PREFIX HITS",
        "RAM→GPU",
        "ENGRAM",
        "FLARE CPU",
    ] {
        assert!(
            !older.contains(hidden),
            "{hidden} shows without its metrics\n{older}"
        );
    }

    let newer = screen(&render(&flare_app(FIXTURE), 160, 48));
    for shown in [
        "╭ LATENCY  p50 / p95 · 60 s ",
        "╭ ENGINE BUSY ",
        "╭ KV CACHE  31% in use ",
        "╭ PREFIX HITS ",
        "╭ RAM→GPU ",
        "╭ ENGRAM HITS ",
        "╭ FLARE CPU ",
        "│ SLOTS ",
        "1 / 8 active",
        "PARKED 2 (1 swapped)",
        "REJECTED IN 60 s   generation capacity — ",
        "SINCE START 3",
        "FINISHED stop 1200 · length 125",
        "BY API chat 1200",
        "CACHED 98.3k tok (128 pinned · 640 idle pages)",
        "GPU 548 / 2048 pages free   RAM 1500 / 2048 pages free   PAGE 128 tok",
        "LAST ERROR 5 unaligned (latched since start)",
        "RSS 12.4 GiB   OPEN FILES 312",
    ] {
        assert!(newer.contains(shown), "missing {shown:?}\n{newer}");
    }
    assert!(
        newer.contains("│ FIRST TOKEN         — / —"),
        "one scrape has no window yet\n{newer}"
    );
}

#[test]
fn every_server_layout_is_safe_at_every_size() {
    let apps = [
        flare_app(older_flare()),
        flare_app(FIXTURE),
        server_page(&["--demo"]),
    ];
    for (width, height) in [
        (160, 48),
        (120, 35),
        (80, 24),
        (64, 22),
        (63, 21),
        (40, 12),
        (1, 1),
        (0, 0),
    ] {
        for app in &apps {
            let text = screen(&render(app, width, height));
            assert!(
                !text.contains("NaN") && !text.contains("inf"),
                "{width}x{height}:\n{text}"
            );
        }
    }
}

#[test]
fn space_pauses_and_drops_samples_until_resumed() {
    let mut app = demo_app(Depth::Mono, Look::Terminal);
    assert!(press(&mut app, KeyCode::Char(' ')));
    assert!(app.paused());
    let buf = render(&app, 160, 48);
    assert!(row(&buf, 0).contains(" PAUSED "), "{:?}", row(&buf, 0));
    assert!(
        row(&buf, 47).contains("space resume"),
        "{:?}",
        row(&buf, 47)
    );
    let before = app.store().total(&flare::metrics::GENERATED_TOKENS);
    let mut source = demo::source();
    let later = app.store().now() + Duration::from_secs(1);
    let mut batch = Batch::default();
    source.poll(&mut batch).expect("a demo sample");
    let event = SourceEvent {
        source: "flare",
        at: later,
        latency: Duration::ZERO,
        result: Ok(batch),
    };
    assert!(!app.update(Msg::Source(event)), "dropped while paused");
    assert_eq!(app.store().total(&flare::metrics::GENERATED_TOKENS), before);
    assert!(press(&mut app, KeyCode::Char(' ')));
    assert!(!app.paused());
    assert!(!row(&render(&app, 160, 48), 0).contains("PAUSED"));
}

#[test]
fn r_clears_the_plots() {
    let mut app = demo_app(Depth::Mono, Look::Terminal);
    assert!(cells(&render(&app, 160, 48)).any(|c| is_braille(c.symbol())));
    assert!(press(&mut app, KeyCode::Char('r')));
    assert!(
        !cells(&render(&app, 160, 48)).any(|c| is_braille(c.symbol())),
        "no history left to plot"
    );
}

#[test]
fn help_shows_keys_legend_and_diagnostics_and_esc_closes_it() {
    let mut app = demo_app(Depth::Mono, Look::Terminal);
    assert!(press(&mut app, KeyCode::Char('?')));
    let text = screen(&render(&app, 160, 48));
    for expected in [
        "╭ HELP ",
        " KEYS",
        "space",
        " LEGEND",
        " DIAGNOSTICS",
        "terminal  160x48",
        "gpu       ok, last poll 1.00 ms",
    ] {
        assert!(text.contains(expected), "missing {expected:?}\n{text}");
    }
    assert!(press(&mut app, KeyCode::Esc));
    assert!(
        !app.help_open() && !app.quit_requested(),
        "Esc closes help first"
    );
    assert!(!screen(&render(&app, 160, 48)).contains("╭ HELP "));
    press(&mut app, KeyCode::Esc);
    assert!(app.quit_requested());
    // Small windows never panic with help open.
    let mut small = demo_app(Depth::Mono, Look::Terminal);
    press(&mut small, KeyCode::Char('?'));
    for (w, h) in [(40, 12), (10, 3), (1, 1), (0, 0)] {
        render(&small, w, h);
    }
}

#[test]
fn stale_panels_are_dimmed_and_say_since_when() {
    let mut app = live_app();
    let t = app.store().now();
    app.advance(t + Duration::from_secs(2));
    assert!(
        !screen(&render(&app, 160, 48)).contains("stale"),
        "3 s is the limit"
    );
    app.advance(t + Duration::from_secs(5));
    let buf = render(&app, 160, 48);
    let text = screen(&buf);
    assert!(text.contains("╭ GENERATION  — tok/s "), "{text}");
    assert!(text.contains(" stale 5s ╮"), "{text}");
    assert!(row(&buf, 1).contains("Overview ▲"), "stale is a notice");
    let muted = Color::Rgb(0x7E, 0x92, 0xA6);
    let at = row(&buf, 2).find("GENERATION").expect("the title");
    let x = u16::try_from(row(&buf, 2)[..at].chars().count()).expect("fits");
    assert_eq!(buf[(x, 2)].fg, muted, "the title is dimmed");
}

/// A Flare whose failure counter rises between two polls.
fn failing_flare() -> App {
    let mut polls = 0;
    let fetch: Fetch = Box::new(move |path, _| {
        if path == "/v1/models" {
            return Ok(Response {
                status: 200,
                body: MODELS.to_owned(),
            });
        }
        polls += 1;
        let failed = format!("flare_requests_failed_total {}", 1 + polls);
        Ok(Response {
            status: 200,
            body: FIXTURE.replace("flare_requests_failed_total 2", &failed),
        })
    });
    let config = config(&["--no-gpu"]);
    let feature = flare::feature_with(Box::new(FlareSource::with_fetch(
        "http://127.0.0.1:8000",
        fetch,
        None,
    )));
    let mut sources = feature.sources;
    let store = Store::new(config.interval, feature.derived, feature.alarms);
    let mut app = App::new(
        &config,
        Theme::resolve(&FLARE, Depth::TrueColor, Look::Terminal),
        || "14:05".to_owned(),
        store,
        feature.panels,
    );
    for _ in 0..2 {
        for source in &mut sources {
            app.update(Msg::Source(poll_once(source.as_mut())));
        }
    }
    app
}

#[test]
fn a_recent_failure_raises_an_alert_on_its_tabs_and_figure() {
    let mut app = failing_flare();
    let buf = render(&app, 200, 48);
    assert!(row(&buf, 0).contains("✕ 2 alerts"), "{:?}", row(&buf, 0));
    assert!(row(&buf, 1).contains("Overview ✕"), "{:?}", row(&buf, 1));
    assert!(row(&buf, 1).contains("Server ✕"), "{:?}", row(&buf, 1));
    press(&mut app, KeyCode::Char('2'));
    let buf = render(&app, 200, 48);
    let (y, line) = (0..48)
        .map(|y| (y, row(&buf, y)))
        .find(|(_, l)| l.contains("FAILED 1 (3 since start)"))
        .expect("the failure figure");
    let at = line.find("FAILED 1").expect("found") + "FAILED ".len();
    let x = u16::try_from(line[..at].chars().count()).expect("fits");
    assert_eq!(
        buf[(x, y)].fg,
        Color::Rgb(0xF0, 0x50, 0x6E),
        "the change is red"
    );
}

#[test]
fn demo_gb10_at_120x40() {
    insta::assert_snapshot!(snapshot::to_text(&render(
        &demo_with(&["--demo=gb10"], Depth::Mono, Look::Terminal),
        120,
        40
    )));
}

#[test]
fn a_unified_gpu_shows_system_memory_and_no_pcie() {
    let text = screen(&render(&gpu_page(&["--demo=gb10"]), 160, 48));
    assert!(
        text.contains("╭ GPU 0 · NVIDIA GB10 · unified "),
        "the detail is tagged\n{text}"
    );
    assert!(text.contains("MEM 61."), "{text}");
    assert!(text.contains("/120 GiB"), "system memory\n{text}");
    assert!(
        !text.contains("PCIe") && !text.contains(" RX "),
        "no link\n{text}"
    );
}

#[test]
fn five_to_eight_gpus_get_narrow_rows() {
    let text = screen(&render(
        &demo_with(&["--demo=6"], Depth::Mono, Look::Terminal),
        120,
        40,
    ));
    let rows: Vec<&str> = text.lines().filter(|l| l.contains("  UTIL ")).collect();
    assert_eq!(rows.len(), 6, "{text}");
    for row in rows {
        assert!(!row.contains("GiB") && !row.contains("/70 W"), "{row}");
        assert!(row.contains(" W  ") && row.contains("°C"), "{row}");
    }
}

#[test]
fn many_gpus_page_with_the_arrows_and_f_moves_the_focus() {
    let mut app = gpu_page(&["--demo=12"]);
    let hint = row(&render(&app, 160, 48), 47);
    assert!(hint.contains("f focus"), "{hint:?}");
    for _ in 0..9 {
        assert!(press(&mut app, KeyCode::Down));
    }
    let text = screen(&render(&app, 160, 48));
    assert!(
        text.contains("│ ▸  9  UTIL"),
        "the selection pages down\n{text}"
    );
    assert!(text.contains("╭ GPU 9 · "), "{text}");
    assert!(!text.contains("│    0  UTIL"), "GPU 0 scrolled out\n{text}");
    assert!(
        press(&mut app, KeyCode::Char('f')),
        "the process table takes the keys"
    );
    assert!(press(&mut app, KeyCode::Down));
    let text = screen(&render(&app, 160, 48));
    assert!(text.contains("╭ GPU 9 · "), "the selection stays\n{text}");
    // One or two GPUs: nothing to page, so no focus to move.
    let mut two = gpu_page(&["--demo"]);
    assert!(!row(&render(&two, 160, 48), 47).contains("f focus"));
    assert!(!press(&mut two, KeyCode::Char('f')));
}

#[test]
fn the_focused_panel_has_an_accent_border() {
    let mut coloured = demo_with(&["--demo=12"], Depth::TrueColor, Look::Terminal);
    press(&mut coloured, KeyCode::Char('2'));
    let buf = render(&coloured, 160, 48);
    let cyan = Color::Rgb(0x54, 0xD6, 0xDF);
    let top = row(&buf, 2);
    assert!(top.starts_with("╭ GPUS · 12"), "{top:?}");
    assert_eq!(buf[(0, 2)].fg, cyan, "the GPU list has the keyboard");
}

#[test]
fn demo_ascii_at_100x32() {
    insta::assert_snapshot!(snapshot::to_text(&render(
        &demo_with(&["--demo", "--ascii"], Depth::Mono, Look::Terminal),
        100,
        32
    )));
}

#[test]
fn ascii_draws_only_seven_bit_characters_on_every_page() {
    for args in [
        &["--demo", "--ascii"][..],
        &["--demo=gb10", "--ascii"],
        &["--demo=12", "--ascii"],
    ] {
        let mut app = demo_with(args, Depth::TrueColor, Look::Terminal);
        for key in ['1', '2', '3', '?'] {
            press(&mut app, KeyCode::Char(key));
            for (w, h) in [(160, 48), (80, 24), (40, 12)] {
                let text = screen(&render(&app, w, h));
                assert!(text.is_ascii(), "{args:?} {key} {w}x{h}:\n{text}");
            }
        }
    }
}

#[test]
fn the_linux_console_gets_block_plots_and_square_corners() {
    let mut app = demo_app(Depth::Ansi16, Look::Terminal);
    app.set_glyphs(Glyphs::new(Charset::Console));
    let buf = render(&app, 160, 48);
    assert!(!cells(&buf).any(|c| is_braille(c.symbol())), "no braille");
    let text = screen(&buf);
    assert!(
        text.contains('▀') || text.contains('▄'),
        "half-block plots\n{text}"
    );
    assert!(text.starts_with(" flare-top  • RUNNING"), "{text}");
    assert!(row(&buf, 2).starts_with("┌ PREFILL"), "{:?}", row(&buf, 2));
    assert!(!text.contains('╭') && !text.contains('●'), "{text}");
}
