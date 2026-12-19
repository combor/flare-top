//! The screen: header, tab bar, body and hint bar. Pure: it draws `App` into a
//! `Buffer`, so tests need no terminal. This is the one file that reads
//! `flare::status`: flare-top is a Flare monitor, so its header is Flare's.

use std::time::Duration;

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::Modifier,
    text::{Line, Span},
};

use crate::{
    flare::{self, Badge, prom::ScanStats},
    gpu,
    model::{fmt, source::SourceError, store::Health},
    ui::{
        layout::{Request, plan},
        panel::{Cx, Panel},
        theme::{Role, Theme},
    },
};

use super::App;

/// Space kept between the left and right parts of a bar.
const GAP: usize = 2;
/// UNREACHABLE turns from a notice into an alert after this long.
const ALERT_AFTER: Duration = Duration::from_secs(10);
/// Below this body width the page is a compact list.
const COMPACT_WIDTH: u16 = 64;
/// Below this body height the page is a compact list: one plot row (7), a
/// one-GPU card (4) and the first ledger line (1).
const COMPACT_HEIGHT: u16 = 12;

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
        let body_area = Rect {
            y: area.y + 2,
            height: area.height - 3,
            ..area
        };
        body(app, body_area, buf);
    }
}

fn row(area: Rect, n: u16) -> Rect {
    Rect {
        y: area.y + n,
        height: 1,
        ..area
    }
}

/// Title, badge, chips, uptime and `model · address` on the left; health,
/// interval and clock on the right when they fit. Returns whether the right
/// side was drawn.
fn header(app: &App, area: Rect, buf: &mut Buffer) -> bool {
    let theme = &app.theme;
    let muted = theme.role(Role::Muted);
    let status = flare::status(&app.store, app.interval);

    let mut left = vec![
        Span::raw(" "),
        Span::styled(
            "flare-top",
            theme.role(Role::Accent).add_modifier(Modifier::BOLD),
        ),
        Span::raw("  "),
        badge(status.badge, theme),
    ];
    if status.slow {
        let latency = status.latency.map_or(0.0, |l| l.as_secs_f64());
        left.push(Span::raw("  "));
        left.push(Span::styled(
            format!("slow {}", fmt::latency(latency)),
            theme.role(Role::Notice),
        ));
    }
    if status.restarted {
        left.push(Span::raw("  "));
        left.push(Span::styled("↻ restarted", theme.role(Role::Notice)));
    }
    if let Some(up) = status.uptime {
        left.push(Span::raw("    "));
        left.push(Span::styled(format!("up {}", fmt::uptime(up)), muted));
    }
    left.push(Span::raw("    "));
    let fixed = Line::from(left.clone()).width();

    let mut right = health_chip(app, "flare ", app.store.health(flare::source::NAME));
    if app.gpus {
        right.push(Span::styled(" · ", muted));
        right.extend(health_chip(app, "nvml ", app.store.health(gpu::NAME)));
    }
    right.extend([
        Span::styled(" · ", muted),
        Span::styled(app.interval_text.as_str(), muted),
        Span::raw("   "),
        Span::styled((app.clock)(), muted),
        Span::raw(" "),
    ]);
    let right = Line::from(right);

    let full_address = address(status.model.as_deref(), &app.authority, usize::MAX);
    let width = usize::from(area.width);
    let right_fits = fixed + text_width(&full_address) + GAP + right.width() <= width;
    let room = if right_fits {
        width - fixed - GAP - right.width()
    } else {
        width.saturating_sub(fixed)
    };
    left.push(Span::styled(
        address(status.model.as_deref(), &app.authority, room),
        muted,
    ));
    put(buf, area, 0, &Line::from(left));
    if right_fits {
        put(buf, area, area.width - line_width(&right), &right);
    }
    right_fits
}

/// `flare ● 12.0 ms`: a source's name, its state glyph and its last latency.
fn health_chip(app: &App, name: &'static str, health: Health) -> Vec<Span<'static>> {
    let theme = &app.theme;
    let muted = theme.role(Role::Muted);
    let (glyph, style, latency) = match health {
        Health::Pending => (app.glyphs.waiting, theme.role(Role::Accent), None),
        Health::Ok { latency, .. } => (app.glyphs.ok, theme.role(Role::Ok), Some(latency)),
        Health::Failing { .. } => (app.glyphs.fail, theme.role(Role::Alert), None),
    };
    let mut spans = vec![Span::styled(name, muted), Span::styled(glyph, style)];
    if let Some(latency) = latency {
        spans.push(Span::styled(
            format!(" {}", fmt::latency(latency.as_secs_f64())),
            muted,
        ));
    }
    spans
}

fn badge(badge: Badge, theme: &Theme) -> Span<'static> {
    match badge {
        Badge::Connecting => Span::styled("◌ CONNECTING", theme.role(Role::Accent)),
        Badge::Unreachable(for_how_long) => {
            let role = if for_how_long >= ALERT_AFTER {
                Role::Alert
            } else {
                Role::Notice
            };
            Span::styled(
                format!("✕ UNREACHABLE {}s", for_how_long.as_secs()),
                theme.role(role),
            )
        }
        Badge::Sleeping => Span::styled("◌ SLEEPING", theme.role(Role::Sleep)),
        Badge::Running => Span::styled("● RUNNING", theme.role(Role::Ok)),
        Badge::Ready => Span::styled("● READY", theme.role(Role::Ok)),
    }
}

/// `model · host:port` within `room` columns: the model is shortened with `…`
/// first, then dropped; the address is never shortened.
fn address(model: Option<&str>, authority: &str, room: usize) -> String {
    let Some(model) = model else {
        return authority.to_owned();
    };
    let full = format!("{model} · {authority}");
    if text_width(&full) <= room {
        return full;
    }
    let suffix = format!("… · {authority}");
    let keep = room.saturating_sub(text_width(&suffix));
    if keep < 4 {
        return authority.to_owned();
    }
    let shortened: String = model.chars().take(keep).collect();
    format!("{shortened}{suffix}")
}

/// ` ← →  Overview   GPU   Server`, the current page as a chip.
fn tabs(app: &App, area: Rect, buf: &mut Buffer) {
    let theme = &app.theme;
    let mut spans = vec![
        Span::styled(" ← →", theme.role(Role::Muted)),
        Span::raw(" "),
    ];
    for page in app.pages() {
        let label = format!(" {} ", page.title);
        if page == app.ui.page {
            spans.push(Span::styled(label, theme.badge(Role::Accent)));
        } else {
            spans.push(Span::styled(label, theme.role(Role::Muted)));
        }
        spans.push(Span::raw(" "));
    }
    put(buf, area, 0, &Line::from(spans));
}

/// The current page's visible panels, laid out by `plan`, or a compact list
/// when the window is too small for plots.
fn body(app: &App, area: Rect, buf: &mut Buffer) {
    let page = if app.pages().contains(&app.ui.page) {
        app.ui.page
    } else {
        crate::ui::panel::Page::OVERVIEW
    };
    let panels: Vec<&dyn Panel> = app
        .panels
        .iter()
        .map(AsRef::as_ref)
        .filter(|p| p.place().page == page && p.visible(&app.store))
        .collect();
    let compact = area.width < COMPACT_WIDTH || area.height < COMPACT_HEIGHT;
    let cx = Cx {
        store: &app.store,
        theme: &app.theme,
        glyphs: &app.glyphs,
        ui: &app.ui,
        compact,
        width: area.width,
        stale: None,
    };
    if panels.is_empty() {
        let line = Line::styled("waiting for first sample…", app.theme.role(Role::Muted));
        let x = area.width.saturating_sub(line_width(&line)) / 2;
        put(buf, row(area, area.height / 2), x, &line);
        return;
    }
    if compact {
        let mut ordered = panels;
        ordered.sort_by_key(|p| std::cmp::Reverse(p.place().keep));
        let mut lines: Vec<Line<'static>> = ordered.iter().flat_map(|p| p.summary(&cx)).collect();
        // The hint always gets the last row; the least important lines give way.
        lines.truncate(usize::from(area.height.saturating_sub(1)));
        lines.push(Line::styled(
            " enlarge the window to see the plots",
            app.theme.role(Role::Muted),
        ));
        for (y, line) in (0..area.height).zip(&lines) {
            put(buf, row(area, y), 0, line);
        }
        return;
    }
    let requests: Vec<Request> = panels
        .iter()
        .map(|p| Request {
            width: p.place().width,
            rows: p.rows(&cx),
            keep: p.place().keep,
        })
        .collect();
    for (index, rect) in plan(&requests, area, false) {
        panels[index].render(&cx, rect, buf);
    }
}

/// Keys on the left; on the right the most urgent of: a worker panic, Flare's
/// error with what to try, skipped lines, or the interval when the header had
/// no room for it.
fn hint_bar(app: &App, area: Rect, buf: &mut Buffer, show_interval: bool) {
    let theme = &app.theme;
    let muted = theme.role(Role::Muted);
    let key = theme.role(Role::Text);
    let mut left = vec![Span::raw(" ")];
    if app.pages().len() > 1 {
        left.extend([Span::styled("←→", key), Span::styled(" page   ", muted)]);
    }
    for hint in app.panel_keys() {
        left.extend([
            Span::styled(hint.keys, key),
            Span::styled(format!(" {}   ", hint.what), muted),
        ]);
    }
    left.extend([Span::styled("q", key), Span::styled(" quit", muted)]);
    let left = Line::from(left);
    put(buf, area, 0, &left);
    let status = flare::status(&app.store, app.interval);
    let skipped = app.store.fact::<ScanStats>().map_or(0, |s| s.malformed);
    let right = if let Some(panic) = &app.worker_panic {
        Some(Line::styled(format!("✕ {panic} "), theme.role(Role::Alert)))
    } else if let Some(error) = &status.error {
        let advice = match error {
            SourceError::Unreachable(_) => " Is Flare running? Use --url or FLARE_TOP_URL.",
            SourceError::Malformed(_) => " Check --url.",
            SourceError::Unavailable(_) => "",
        };
        Some(Line::styled(
            format!("{error}.{advice} "),
            theme.role(Role::Notice),
        ))
    } else if skipped > 0 {
        Some(Line::styled(format!("skipped {skipped} lines "), muted))
    } else if show_interval {
        Some(Line::from(vec![
            Span::styled(app.interval_text.as_str(), muted),
            Span::raw(" "),
        ]))
    } else {
        None
    };
    if let Some(right) = right {
        let x = area
            .width
            .saturating_sub(line_width(&right))
            .max(line_width(&left) + 2);
        put(buf, area, x, &right);
    }
}

/// Draws `line` at `x` within `area`, clipped to the area.
fn put(buf: &mut Buffer, area: Rect, x: u16, line: &Line<'_>) {
    if x < area.width {
        buf.set_line(area.x + x, area.y, line, area.width - x);
    }
}

fn line_width(line: &Line<'_>) -> u16 {
    u16::try_from(line.width()).unwrap_or(u16::MAX)
}

fn text_width(text: &str) -> usize {
    Line::raw(text).width()
}
