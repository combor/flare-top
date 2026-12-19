//! The plain-text report: `--once`, and what flare-top prints when it has no
//! terminal. Each visible panel's summary lines under its page's heading; no
//! colour or escapes, `—` for unknown, `≈` spelled `(estimate)`.

use ratatui::text::Line;

use crate::{
    flare::{self, Badge},
    gpu,
    model::{fmt, store::Health},
    ui::{glyphs, panel::Page},
};

use super::App;

/// Summary lines are built this wide, so no item is dropped for room.
const REPORT_WIDTH: u16 = 1000;

impl App {
    /// The report, with the diagnostics block when `verbose`.
    pub fn report(&self, verbose: bool) -> String {
        let status = super::draw::flare_status(self);
        let badge = match status.badge {
            Badge::Connecting => "CONNECTING".to_owned(),
            Badge::Unreachable(d) => format!("UNREACHABLE {}s", d.as_secs()),
            Badge::Sleeping => "SLEEPING".to_owned(),
            Badge::Running => "RUNNING".to_owned(),
            Badge::Ready => "READY".to_owned(),
        };
        let mut head = vec!["flare-top".to_owned(), badge];
        if let Some(up) = status.uptime {
            head.push(format!("up {}", fmt::uptime(up)));
        }
        head.extend(status.model.clone());
        head.push(self.authority.clone());
        let mut out = format!("{}\n", head.join("  "));

        let mut sources = vec![format!(
            "flare {}",
            source(self.store.health(flare::source::NAME))
        )];
        if self.gpus {
            sources.push(format!("gpu {}", source(self.store.health(gpu::NAME))));
        }
        out.push_str(&format!("sources: {}\n", sources.join(" · ")));

        for page in self.pages() {
            out.push_str(&format!("\n{}\n", page.title.to_uppercase()));
            let mut lines: Vec<String> = self
                .panels
                .iter()
                .filter(|p| p.place().page == page && p.visible(&self.store))
                .flat_map(|p| p.summary(&self.cx(Some(p.as_ref()), true, REPORT_WIDTH)))
                .map(|line| plain(&line))
                .filter(|line| !line.is_empty())
                .collect();
            if lines.is_empty() && page == Page::OVERVIEW {
                lines.push(match &status.error {
                    Some(error) => error.to_string(),
                    None => "no sample yet".to_owned(),
                });
            }
            for line in lines {
                out.push_str(&format!("  {line}\n"));
            }
        }
        if verbose {
            out.push_str("\nDIAGNOSTICS\n");
            for (label, value) in self.diagnostics(None) {
                out.push_str(&format!("  {label:<10}{value}\n"));
            }
        }
        glyphs::translate_text(&out, self.glyphs.charset)
    }

    /// Whether an essential source (Flare, or the GPUs when they are on)
    /// produced a sample: `--once` exits 1 otherwise.
    pub fn essential_ok(&self) -> bool {
        let ok = |name| matches!(self.store.health(name), Health::Ok { .. });
        ok(flare::source::NAME) || (self.gpus && ok(gpu::NAME))
    }
}

/// `ok 12.0 ms`, `waiting`, or `failing: <reason>`.
fn source(health: Health) -> String {
    match health {
        Health::Pending => "waiting".to_owned(),
        Health::Ok { latency, .. } => format!("ok {}", fmt::latency(latency.as_secs_f64())),
        Health::Failing { error, .. } => format!("failing: {error}"),
    }
}

/// A line's text without styles; `≈x` becomes `x (estimate)`.
fn plain(line: &Line<'_>) -> String {
    let text: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
    // Summary lines start with one space of margin; the rest keeps columns aligned.
    let text = text.trim_end();
    let text = text.strip_prefix(' ').unwrap_or(text);
    if text.contains('≈') {
        format!("{} (estimate)", text.replace('≈', ""))
    } else {
        text.to_owned()
    }
}
