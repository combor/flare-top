//! The screen: header, tab bar, body and hint bar. Pure: it draws `App` into a
//! `Buffer`, so tests need no terminal. This is the one file that reads
//! `flare::status`: flare-top is a Flare monitor, so its header is Flare's.

use std::time::Duration;

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
};

use crate::{
    flare::{
        self, Badge,
        ledger::{self, Item},
        prom::ScanStats,
    },
    model::{fmt, source::SourceError},
    ui::theme::{Role, Theme},
};

use super::App;

/// Space kept between the left and right parts of a bar.
const GAP: usize = 2;
/// Space between ledger items.
const ITEM_GAP: &str = "   ";
/// UNREACHABLE turns from a notice into an alert after this long.
const ALERT_AFTER: Duration = Duration::from_secs(10);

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

    let (glyph, glyph_style) = match (&status.error, status.latency) {
        (Some(_), _) => ("✕", theme.role(Role::Alert)),
        (None, Some(_)) => ("●", theme.role(Role::Ok)),
        (None, None) => ("◌", theme.role(Role::Accent)),
    };
    let mut right = vec![
        Span::styled("flare ", muted),
        Span::styled(glyph, glyph_style),
    ];
    if let Some(latency) = status.latency {
        right.push(Span::styled(
            format!(" {}", fmt::latency(latency.as_secs_f64())),
            muted,
        ));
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

fn tabs(app: &App, area: Rect, buf: &mut Buffer) {
    let theme = &app.theme;
    let line = Line::from(vec![
        Span::styled(" ← →", theme.role(Role::Muted)),
        Span::raw(" "),
        Span::styled(" Overview ", theme.badge(Role::Accent)),
    ]);
    put(buf, area, 0, &line);
}

/// The rates line at the top, Flare's ledger lines at the bottom; a waiting
/// message until the first sample.
fn body(app: &App, area: Rect, buf: &mut Buffer) {
    let theme = &app.theme;
    let rates = ledger::rates(&app.store);
    let ledger: Vec<(usize, Vec<Item>)> = ledger::ledger(&app.store)
        .into_iter()
        .enumerate()
        .filter(|(_, items)| !items.is_empty())
        .collect();
    if rates.is_empty() && ledger.is_empty() {
        let line = Line::styled("waiting for first sample…", theme.role(Role::Muted));
        let x = area.width.saturating_sub(line_width(&line)) / 2;
        put(buf, row(area, area.height / 2), x, &line);
        return;
    }
    let width = usize::from(area.width);
    if area.height >= 2 && !rates.is_empty() {
        put(
            buf,
            row(area, 1),
            0,
            &items_line(
                &rates,
                theme.role(Role::Muted),
                theme.role(Role::Text),
                width,
            ),
        );
    }
    let first = area
        .height
        .saturating_sub(u16::try_from(ledger.len()).unwrap_or(u16::MAX));
    for (offset, (index, items)) in ledger.iter().enumerate() {
        let y = first + u16::try_from(offset).unwrap_or(u16::MAX);
        if y < 3.min(area.height) || y >= area.height {
            continue;
        }
        let style = if *index == 0 {
            theme.role(Role::Text)
        } else {
            theme.role(Role::Muted)
        };
        put(
            buf,
            row(area, y),
            0,
            &items_line(items, style, style, width),
        );
    }
}

/// ` LABEL value   LABEL value`, dropping whole items from the end when they do not fit.
fn items_line(items: &[Item], label: Style, value: Style, width: usize) -> Line<'static> {
    let mut spans = vec![Span::raw(" ")];
    let mut used = 1;
    for (i, item) in items.iter().enumerate() {
        let text_len =
            text_width(item.label) + usize::from(!item.label.is_empty()) + text_width(&item.value);
        let gap = if i == 0 { 0 } else { ITEM_GAP.len() };
        if used + gap + text_len > width {
            break;
        }
        if i > 0 {
            spans.push(Span::raw(ITEM_GAP));
        }
        if !item.label.is_empty() {
            spans.push(Span::styled(format!("{} ", item.label), label));
        }
        spans.push(Span::styled(item.value.clone(), value));
        used += gap + text_len;
    }
    Line::from(spans)
}

/// Keys on the left; on the right the most urgent of: a worker panic, Flare's
/// error with what to try, skipped lines, or the interval when the header had
/// no room for it.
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
