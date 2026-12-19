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
    model::{
        batch::{Batch, SourceEvent},
        runner::poll_once,
        source::{Source, SourceError},
        store::Store,
    },
    snapshot,
    ui::theme::{Depth, FLARE, Look, Theme},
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

fn app_with(depth: Depth, look: Look) -> App {
    let config = config(&[]);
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
    let config = config(&["--demo"]);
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
    assert!(hint.starts_with(" q quit"), "{hint:?}");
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
    assert_eq!(painted, " Overview ".len());
}

#[test]
fn the_flare_look_paints_every_cell() {
    let navy = Color::Rgb(0x0D, 0x12, 0x1C);
    let cyan = Color::Rgb(0x54, 0xD6, 0xDF);
    let buf = render(&demo_app(Depth::TrueColor, Look::Flare), 160, 48);
    assert!(cells(&buf).all(|c| c.bg == navy || c.bg == cyan));
    assert_eq!(
        cells(&buf).filter(|c| c.bg == cyan).count(),
        " Overview ".len()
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
