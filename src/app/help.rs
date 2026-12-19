//! The `?` overlay: keys, a legend, and the diagnostics block that
//! `--once --verbose` prints too.

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Clear, Widget},
};

use crate::{
    flare::{self, prom::ScanStats},
    gpu::{self, FieldReport, GpuInventory},
    model::{fmt, store::Health},
    ui::theme::Role,
};

use super::App;

/// The keys, as the help lists them.
const KEYS: &[(&str, &str)] = &[
    ("← → Tab 1-3", "change page"),
    ("space", "pause or resume; samples are dropped while paused"),
    ("r", "clear the plots' history"),
    ("[ ]", "select a GPU (GPU page)"),
    (
        "↑ ↓",
        "scroll the focused panel: the process table, or the GPU list of 9 or more",
    ),
    (
        "f",
        "move the focus to the next panel that scrolls (GPU page)",
    ),
    ("?", "this help; Esc closes it"),
    ("q  Esc  Ctrl-C", "quit"),
];

/// What the glyphs, colours and marks mean.
const LEGEND: &[&str] = &[
    "● running or ready   ◌ connecting or sleeping   ✕ failed or alert   ▲ notice",
    "— unknown or not yet measured   ≈ estimate   stale 7s: no sample for 7 s",
    "Gold is a notice and red an alert, debounced. Utilisation is never coloured.",
    "Totals are never coloured, only their change over the last 60 s.",
    "Latency percentiles are estimates from Flare's histogram buckets.",
    "GPU memory is what nvidia-smi calls used; a unified GPU's is the system's RAM.",
    "PCIe RX/TX is one 20 ms sample, taken every 2 s.",
];

impl App {
    /// `(label, value)` lines about the setup and each source; `size` is the
    /// terminal's, if there is one.
    pub fn diagnostics(&self, size: Option<(u16, u16)>) -> Vec<(&'static str, String)> {
        let mut lines = vec![
            (
                "colour",
                format!(
                    "{}; FLARE_TOP_COLOR=truecolor forces full colour",
                    self.setup.depth
                ),
            ),
            ("charset", self.setup.charset.clone()),
            (
                "terminal",
                size.map_or_else(|| "none".to_owned(), |(w, h)| format!("{w}x{h}")),
            ),
            (
                "flare url",
                format!("{}, {}", self.setup.url, self.interval_text),
            ),
            ("flare", source_line(self.store.health(flare::source::NAME))),
        ];
        if let Some(stats) = self.store.fact::<ScanStats>() {
            lines.push((
                "scan",
                format!(
                    "{} lines read, {} not read, {} skipped as malformed",
                    stats.matched, stats.unknown, stats.malformed
                ),
            ));
        }
        if self.gpus {
            lines.push(("gpu", source_line(self.store.health(gpu::NAME))));
            lines.push(("pcie", source_line(self.store.health(gpu::PCIE))));
            if let Some(fields) = self.store.fact::<FieldReport>() {
                lines.push(("nvml has", fields_line(fields)));
            }
            if let Some(inventory) = self.store.fact::<GpuInventory>() {
                let version = |v: &Option<String>| v.clone().unwrap_or_else(|| "—".to_owned());
                lines.push((
                    "nvml",
                    format!(
                        "driver {}, NVML {}",
                        version(&inventory.driver),
                        version(&inventory.nvml)
                    ),
                ));
            }
        } else {
            lines.push(("gpu", "off".to_owned()));
        }
        if let Some(panic) = &self.worker_panic {
            lines.push(("crash", panic.clone()));
        }
        lines
    }
}

/// Which figures NVML lacks or failed to give: `no fan on gpu0; power failed
/// on gpu1 (Unknown Error)`, or `every figure`.
fn fields_line(fields: &FieldReport) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut unsupported: Vec<String> = Vec::new();
    for (gpu, figure) in &fields.unsupported {
        unsupported.push(format!("{figure} on gpu{gpu}"));
    }
    if !unsupported.is_empty() {
        parts.push(format!("no {}", unsupported.join(", ")));
    }
    for (gpu, figure, why) in &fields.failing {
        parts.push(format!("{figure} failed on gpu{gpu} ({why})"));
    }
    if parts.is_empty() {
        "every figure".to_owned()
    } else {
        parts.join("; ")
    }
}

/// `ok, last poll 12.0 ms`, `waiting`, or `failing: <reason>`.
fn source_line(health: Health) -> String {
    match health {
        Health::Pending => "waiting for the first poll".to_owned(),
        Health::Ok { latency, .. } => {
            format!("ok, last poll {}", fmt::latency(latency.as_secs_f64()))
        }
        Health::Failing { error, .. } => format!("failing: {error}"),
    }
}

/// Draws the overlay in the middle of `area`.
pub(super) fn render(app: &App, area: Rect, buf: &mut Buffer) {
    let theme = &app.theme;
    let (muted, text) = (theme.role(Role::Muted), theme.role(Role::Text));
    let heading = text.add_modifier(Modifier::BOLD);
    let mut lines: Vec<Line<'static>> = vec![Line::styled(" KEYS", heading)];
    for (keys, what) in KEYS {
        lines.push(Line::from(vec![
            Span::styled(format!("   {keys:<16}"), text),
            Span::styled((*what).to_owned(), muted),
        ]));
    }
    lines.push(Line::raw(""));
    lines.push(Line::styled(" LEGEND", heading));
    lines.extend(
        LEGEND
            .iter()
            .map(|l| Line::styled(format!("   {l}"), muted)),
    );
    lines.push(Line::raw(""));
    lines.push(Line::styled(" DIAGNOSTICS", heading));
    for (label, value) in app.diagnostics(Some((area.width, area.height))) {
        lines.push(Line::from(vec![
            Span::styled(format!("   {label:<10}"), muted),
            Span::styled(value, text),
        ]));
    }
    let width = lines
        .iter()
        .map(Line::width)
        .max()
        .unwrap_or(0)
        .saturating_add(3);
    let width = u16::try_from(width)
        .unwrap_or(u16::MAX)
        .min(area.width.saturating_sub(2));
    let height = u16::try_from(lines.len() + 2)
        .unwrap_or(u16::MAX)
        .min(area.height.saturating_sub(2));
    if width < 10 || height < 3 {
        return;
    }
    let overlay = Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    );
    Clear.render(overlay, buf);
    buf.set_style(overlay, theme.role(Role::Raised));
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(muted)
        .title_top(Line::styled(" HELP ", heading).left_aligned())
        .title_top(Line::styled(" ? or Esc closes ", muted).right_aligned());
    let inner = block.inner(overlay);
    block.render(overlay, buf);
    for (y, line) in (inner.y..inner.bottom()).zip(&lines) {
        buf.set_line(inner.x, y, line, inner.width);
    }
    // The canvas style may lack the raised background on the text itself.
    if let Some(raised) = theme.role(Role::Raised).bg {
        buf.set_style(inner, Style::new().bg(raised));
    }
}
