//! Rendering into a `Buffer`, no terminal needed: content, sizes, and which
//! cells each look paints.

use flare_top::{
    app::{App, Msg, draw},
    cli::Config,
    ui::theme::{Depth, FLARE, Look, Theme},
};
use ratatui::{
    buffer::Buffer,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers},
    layout::Rect,
    style::{Color, Modifier},
};

fn app_with(depth: Depth, look: Look) -> App {
    let config = Config::parse_from(["flare-top"], |_| None).expect("the defaults parse");
    App::new(&config, Theme::resolve(&FLARE, depth, look), || {
        "14:05".to_owned()
    })
}

fn app() -> App {
    app_with(Depth::TrueColor, Look::Terminal)
}

fn render(app: &App, width: u16, height: u16) -> Buffer {
    let mut buf = Buffer::empty(Rect::new(0, 0, width, height));
    draw::render(app, buf.area, &mut buf);
    buf
}

fn row(buf: &Buffer, y: u16) -> String {
    (0..buf.area.width).map(|x| buf[(x, y)].symbol()).collect()
}

fn cells(buf: &Buffer) -> impl Iterator<Item = &ratatui::buffer::Cell> {
    buf.content.iter()
}

#[test]
fn header_tabs_body_and_hint_bar_at_80x24() {
    let buf = render(&app(), 80, 24);
    let header = row(&buf, 0);
    assert!(
        header.starts_with(" flare-top  ◌ CONNECTING    127.0.0.1:8000"),
        "{header:?}"
    );
    assert!(header.ends_with("every 1.0 s   14:05 "), "{header:?}");
    assert!(
        row(&buf, 1).starts_with(" ← →  Overview "),
        "{:?}",
        row(&buf, 1)
    );
    assert!((2..23).any(|y| row(&buf, y).contains("waiting for first sample…")));
    let hint = row(&buf, 23);
    assert!(hint.starts_with(" q quit"), "{hint:?}");
    assert!(
        !hint.contains("every"),
        "the header already shows the interval: {hint:?}"
    );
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
    ] {
        render(&app(), width, height);
        render(&app_with(Depth::TrueColor, Look::Flare), width, height);
    }
}

#[test]
fn the_terminal_look_paints_only_the_tab_chip() {
    let buf = render(&app(), 80, 24);
    let painted: Vec<(u16, u16)> = (0..24)
        .flat_map(|y| (0..80).map(move |x| (x, y)))
        .filter(|&(x, y)| buf[(x, y)].bg != Color::Reset)
        .collect();
    assert_eq!(painted.len(), " Overview ".len(), "{painted:?}");
    assert!(painted.iter().all(|&(_, y)| y == 1));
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
