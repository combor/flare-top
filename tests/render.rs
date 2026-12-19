//! Rendering into a `Buffer`, no terminal needed: content, sizes, live data,
//! failure states, and which cells each look paints.

use std::time::{Duration, Instant};

use flare_top::{
    app::{App, Msg, draw},
    cli::Config,
    flare::{
        self,
        fetch::{Fetch, Response},
        source::FlareSource,
    },
    model::{batch::SourceEvent, runner::poll_once, source::SourceError, store::Store},
    ui::theme::{Depth, FLARE, Look, Theme},
};
use ratatui::{
    buffer::Buffer,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers},
    layout::Rect,
    style::{Color, Modifier},
};

const FIXTURE: &str = include_str!("fixtures/metrics.txt");
const MODELS: &str = r#"{"data":[{"id":"flash","root":"deepseek-ai/DeepSeek-V4.1-Flash","flare":{"max_concurrency":8}}]}"#;

fn app_with(depth: Depth, look: Look) -> App {
    let config = Config::parse_from(["flare-top"], |_| None).expect("the defaults parse");
    let store = Store::new(config.interval, flare::derived::derived(), Vec::new());
    App::new(
        &config,
        Theme::resolve(&FLARE, depth, look),
        || "14:05".to_owned(),
        store,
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

fn render(app: &App, width: u16, height: u16) -> Buffer {
    let mut buf = Buffer::empty(Rect::new(0, 0, width, height));
    draw::render(app, buf.area, &mut buf);
    buf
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
    assert!(
        !hint.contains("every"),
        "the header already shows the interval: {hint:?}"
    );
}

#[test]
fn live_figures_in_the_header_and_ledger() {
    let buf = render(&live_app(), 160, 30);
    let header = row(&buf, 0);
    assert!(
        header.starts_with(" flare-top  ● RUNNING    up 02:27:00    deepseek-ai/DeepSeek-V4.1-Flash · 127.0.0.1:8000"),
        "{header:?}"
    );
    assert!(header.contains("flare ● "), "{header:?}");
    let text = screen(&buf);
    assert!(
        text.contains(
            " PREFILL — tok/s   GENERATION — tok/s   VERIFY — steps/s   ACCEPTANCE —   DEPTH —"
        ),
        "one sample gives no rates:\n{text}"
    );
    for line in [
        " ACTIVE 1   QUEUED 0   FREE SLOTS 7   COMPLETE 1325   FAILED 2   1ST RESP 420 ms",
        " PREFILL 2623466   GENERATED 322237   REUSED 1904128",
        " KV TOKENS 98304 cached / 262144 free / 524288 total",
        " HOST CACHE 311 hits   1204992 reused   42 in memory / 118 on disk   12.4 GiB out / 9.80 GiB in",
    ] {
        assert!(text.contains(line), "missing {line:?} in\n{text}");
    }
    assert!(
        !text.contains("WEIGHTS"),
        "the fixture declares 0 decode weight bytes"
    );
}

#[test]
fn the_ledger_sits_at_the_bottom_in_flares_order() {
    let buf = render(&live_app(), 160, 30);
    assert!(
        row(&buf, 25).starts_with(" ACTIVE 1"),
        "{:?}",
        row(&buf, 25)
    );
    assert!(
        row(&buf, 28).starts_with(" HOST CACHE"),
        "{:?}",
        row(&buf, 28)
    );
}

#[test]
fn ledger_items_that_do_not_fit_are_dropped_whole() {
    let buf = render(&live_app(), 60, 30);
    let ledger = row(&buf, 25);
    assert!(
        ledger.starts_with(" ACTIVE 1   QUEUED 0   FREE SLOTS 7   COMPLETE 1325"),
        "{ledger:?}"
    );
    assert!(!ledger.contains("FAIL"), "{ledger:?}");
}

#[test]
fn a_long_model_name_is_shortened_and_the_address_kept() {
    let buf = render(&live_app(), 80, 24);
    let header = row(&buf, 0);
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
fn any_size_is_safe() {
    let live = live_app();
    for (width, height) in [
        (0, 0),
        (1, 1),
        (0, 24),
        (80, 0),
        (10, 3),
        (1, 24),
        (300, 1),
        (300, 2),
        (40, 4),
        (20, 5),
    ] {
        render(&app(), width, height);
        render(&live, width, height);
        render(&app_with(Depth::TrueColor, Look::Flare), width, height);
    }
}

#[test]
fn the_terminal_look_paints_only_the_tab_chip() {
    let buf = render(&live_app(), 160, 30);
    let painted = cells(&buf).filter(|c| c.bg != Color::Reset).count();
    assert_eq!(painted, " Overview ".len());
}

#[test]
fn the_flare_look_paints_every_cell() {
    let navy = Color::Rgb(0x0D, 0x12, 0x1C);
    let cyan = Color::Rgb(0x54, 0xD6, 0xDF);
    let buf = render(&app_with(Depth::TrueColor, Look::Flare), 80, 24);
    assert!(cells(&buf).all(|c| c.bg == navy || c.bg == cyan));
    assert_eq!(
        cells(&buf).filter(|c| c.bg == cyan).count(),
        " Overview ".len()
    );
}

#[test]
fn mono_uses_no_colour() {
    let buf = render(&app_with(Depth::Mono, Look::Flare), 80, 24);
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
fn quit_keys() {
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
    let mut app = app();
    assert!(!app.update(key(KeyCode::Char('c'), KeyModifiers::NONE)));
    assert!(!app.update(key(KeyCode::Char('x'), KeyModifiers::NONE)));
    assert!(!app.quit_requested());
    assert!(app.update(Msg::Resize(100, 30)), "a resize redraws");
}
