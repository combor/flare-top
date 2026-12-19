//! The screen: header, tab bar, body and hint bar. Pure: it draws `App` into a
//! `Buffer`, so tests need no terminal.

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::Modifier,
    text::{Line, Span},
};

use crate::ui::theme::Role;

use super::App;

/// Space kept between the left and right parts of a bar.
const GAP: usize = 2;

/// Draws the whole screen. Any size is safe, including 0x0.
pub fn render(app: &App, area: Rect, buf: &mut Buffer) {
    if let Some(canvas) = app.theme.canvas() {
        buf.set_style(area, canvas);
    }
    if area.width == 0 || area.height == 0 {
        return;
    }
    let header_has_interval = header(app, row(area, 0), buf);
    if area.height >= 2 {
        tabs(app, row(area, 1), buf);
    }
    if area.height >= 3 {
        hint_bar(app, row(area, area.height - 1), buf, !header_has_interval);
    }
    if area.height >= 4 {
        body(
            app,
            Rect {
                y: area.y + 2,
                height: area.height - 3,
                ..area
            },
            buf,
        );
    }
}

fn row(area: Rect, n: u16) -> Rect {
    Rect {
        y: area.y + n,
        height: 1,
        ..area
    }
}

/// Title, state badge and address on the left; interval and clock on the right
/// when they fit. Returns whether the right side was drawn.
fn header(app: &App, area: Rect, buf: &mut Buffer) -> bool {
    let theme = &app.theme;
    let muted = theme.role(Role::Muted);
    let left = Line::from(vec![
        Span::raw(" "),
        Span::styled(
            "flare-top",
            theme.role(Role::Accent).add_modifier(Modifier::BOLD),
        ),
        Span::raw("  "),
        Span::styled("◌ CONNECTING", theme.role(Role::Accent)),
        Span::raw("    "),
        Span::styled(app.authority.as_str(), muted),
    ]);
    let right = Line::from(vec![
        Span::styled(app.interval.as_str(), muted),
        Span::raw("   "),
        Span::styled((app.clock)(), muted),
        Span::raw(" "),
    ]);
    put(buf, area, 0, &left);
    put_right(buf, area, left.width(), &right)
}

fn tabs(app: &App, area: Rect, buf: &mut Buffer) {
    let theme = &app.theme;
    let line = Line::from(vec![
        Span::styled(" ← →", theme.role(Role::Muted)),
        Span::raw(" "),
        Span::styled(" Overview ", theme.badge(Role::Accent)),
    ]);
    put(buf, area, 0, &line);
}

fn body(app: &App, area: Rect, buf: &mut Buffer) {
    let line = Line::styled("waiting for first sample…", app.theme.role(Role::Muted));
    let x = area.width.saturating_sub(width(&line)) / 2;
    put(
        buf,
        Rect {
            y: area.y + area.height / 2,
            height: 1,
            ..area
        },
        x,
        &line,
    );
}

/// Keys on the left; on the right a worker panic, or the interval when the
/// header had no room for it.
fn hint_bar(app: &App, area: Rect, buf: &mut Buffer, show_interval: bool) {
    let theme = &app.theme;
    let muted = theme.role(Role::Muted);
    let left = Line::from(vec![
        Span::raw(" "),
        Span::styled("q", theme.role(Role::Text)),
        Span::raw(" "),
        Span::styled("quit", muted),
    ]);
    put(buf, area, 0, &left);
    if let Some(panic) = &app.worker_panic {
        let right = Line::styled(format!("✕ {panic} "), theme.role(Role::Alert));
        let x = area
            .width
            .saturating_sub(width(&right))
            .max(width(&left) + 2);
        put(buf, area, x, &right);
    } else if show_interval {
        let right = Line::from(vec![
            Span::styled(app.interval.as_str(), muted),
            Span::raw(" "),
        ]);
        put_right(buf, area, left.width(), &right);
    }
}

/// Draws `line` at `x` within `area`, clipped to the area.
fn put(buf: &mut Buffer, area: Rect, x: u16, line: &Line<'_>) {
    if x < area.width {
        buf.set_line(area.x + x, area.y, line, area.width - x);
    }
}

/// Right-aligns `line` if it fits after `used` columns plus a gap; returns whether it did.
fn put_right(buf: &mut Buffer, area: Rect, used: usize, line: &Line<'_>) -> bool {
    let fits = used + GAP + line.width() <= usize::from(area.width);
    if fits {
        put(buf, area, area.width - width(line), line);
    }
    fits
}

fn width(line: &Line<'_>) -> u16 {
    u16::try_from(line.width()).unwrap_or(u16::MAX)
}
