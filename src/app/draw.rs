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
    model::{alarm::Severity, fmt, source::SourceError, store::Health},
    ui::{
        glyphs,
        layout::{Request, plan},
        panel::{Cx, Page, Panel},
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
    if app.help_open() {
        super::help::render(app, area, buf);
    }
    glyphs::translate(buf, app.glyphs.charset);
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
    if app.paused() {
        left.push(Span::raw("  "));
        left.push(Span::styled(" PAUSED ", theme.badge(Role::Notice)));
    }
    if status.restarted {
        left.push(Span::raw("  "));
        left.push(Span::styled("↻ restarted", theme.role(Role::Notice)));
    }
    let alerts = app.alerts();
    if alerts > 0 {
        let noun = if alerts == 1 { "alert" } else { "alerts" };
        left.push(Span::raw("  "));
        left.push(Span::styled(
            format!("{} {alerts} {noun}", app.glyphs.fail),
            theme.role(Role::Alert),
        ));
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
        let marker = match app.page_severity(page) {
            Severity::Quiet => "",
            Severity::Notice => " ▲",
            Severity::Alert => " ✕",
        };
        let label = format!(" {}{marker} ", page.title);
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
    let cx = app.cx(None, compact, area.width);
    if panels.is_empty() {
        let line = match flare::status(&app.store, app.interval).error {
            Some(error) => Line::styled(format!("{error}"), app.theme.role(Role::Notice)),
            None => Line::styled("waiting for first sample…", app.theme.role(Role::Muted)),
        };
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
        let panel = panels[index];
        let cx = app.cx(Some(panel), false, area.width);
        panel.render(&cx, rect, buf);
        if cx.stale.is_some() {
            buf.set_style(rect, app.theme.role(Role::Muted));
        }
    }
}

/// Keys on the left; on the right the most urgent of: a worker panic, Flare's
/// error with what to try, skipped lines, or the interval when the header had
/// no room for it.
fn hint_bar(app: &App, area: Rect, buf: &mut Buffer, show_interval: bool) {
    let theme = &app.theme;
    let muted = theme.role(Role::Muted);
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
    let room = usize::from(area.width).saturating_sub(right.as_ref().map_or(0, |r| r.width() + 2));
    let left = key_hints(app, room);
    put(buf, area, 0, &left);
    if let Some(right) = right {
        let x = area
            .width
            .saturating_sub(line_width(&right))
            .max(line_width(&left) + 2);
        put(buf, area, x, &right);
    }
}

/// ` ←→ page   [ ] gpu   space pause   r reset   ? help   q quit`, within
/// `room` columns: the least needed hints give way first; `? help` (which
/// lists every key) and `q quit` stay.
fn key_hints(app: &App, room: usize) -> Line<'static> {
    let (key, muted) = (app.theme.role(Role::Text), app.theme.role(Role::Muted));
    let pause = if app.paused() { "resume" } else { "pause" };
    // (keys, what, priority): higher priorities stay longer.
    let mut hints: Vec<(&'static str, &'static str, u8)> = Vec::new();
    if app.pages().len() > 1 {
        hints.push(("←→", "page", 4));
    }
    hints.extend(app.panel_keys().iter().map(|h| (h.keys, h.what, 1)));
    if app.focus_shown().is_some() {
        hints.push(("f", "focus", 2));
    }
    hints.extend([
        ("space", pause, 3),
        ("r", "reset", 2),
        ("?", "help", 9),
        ("q", "quit", 9),
    ]);
    let width = |hints: &[(&str, &str, u8)]| -> usize {
        1 + hints
            .iter()
            .map(|(k, w, _)| Line::raw(*k).width() + 1 + w.len())
            .sum::<usize>()
            + 3 * hints.len().saturating_sub(1)
    };
    while width(&hints) > room {
        let lowest = hints.iter().map(|h| h.2).min().unwrap_or(9);
        if lowest >= 9 {
            break;
        }
        if let Some(at) = hints.iter().rposition(|h| h.2 == lowest) {
            hints.remove(at);
        }
    }
    let mut spans = vec![Span::raw(" ")];
    for (i, (keys, what, _)) in hints.iter().enumerate() {
        if i > 0 {
            spans.push(Span::raw("   "));
        }
        spans.push(Span::styled(*keys, key));
        spans.push(Span::styled(format!(" {what}"), muted));
    }
    Line::from(spans)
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

/// After this long without a sample a panel is stale: dimmed and labelled.
fn stale_after(app: &App) -> Duration {
    (app.interval * 3).max(Duration::from_secs(3))
}

impl App {
    /// What `panel` draws with: its stale age, if its data stopped coming.
    pub(super) fn cx(&self, panel: Option<&dyn Panel>, compact: bool, width: u16) -> Cx<'_> {
        let stale = panel.and_then(|p| {
            let threshold = stale_after(self);
            p.needs()
                .iter()
                .filter_map(|m| self.store.age(m))
                .max()
                .filter(|age| *age > threshold)
        });
        Cx {
            store: &self.store,
            theme: &self.theme,
            glyphs: &self.glyphs,
            ui: &self.ui,
            compact,
            width,
            stale,
            focused: panel.is_some_and(|p| self.focus_shown() == Some(p.id())),
        }
    }

    /// A visible panel's severity: its own, and at least a notice when stale.
    fn panel_severity(&self, panel: &dyn Panel) -> Severity {
        let cx = self.cx(Some(panel), false, 0);
        let stale = if cx.stale.is_some() {
            Severity::Notice
        } else {
            Severity::Quiet
        };
        panel.severity(&cx).max(stale)
    }

    /// The worst severity among a page's visible panels, for its tab.
    pub fn page_severity(&self, page: Page) -> Severity {
        self.panels
            .iter()
            .filter(|p| p.place().page == page && p.visible(&self.store))
            .map(|p| self.panel_severity(p.as_ref()))
            .max()
            .unwrap_or(Severity::Quiet)
    }

    /// How many visible panels, on any page, are at alert.
    pub fn alerts(&self) -> usize {
        self.panels
            .iter()
            .filter(|p| p.visible(&self.store))
            .filter(|p| self.panel_severity(p.as_ref()) == Severity::Alert)
            .count()
    }
}

/// Flare's header state, for the plain-text report: this file is the one
/// place that reads it.
pub(super) fn flare_status(app: &App) -> flare::Status {
    flare::status(&app.store, app.interval)
}
