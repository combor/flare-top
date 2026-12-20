//! The extension recipes, compiled and run against the real types: a new
//! source, a panel that draws itself, a derived figure and a page.

use std::time::Duration;

use flare_top::{
    feature::Feature,
    flare::prom::Scanner,
    model::{
        batch::Batch,
        derived::Derived,
        metric::{Metric, Unit},
        runner::poll_once,
        source::{Source, SourceError},
        store::Store,
    },
    ui::{
        frame::PanelFrame,
        glyphs::{Charset, Glyphs},
        panel::{Cx, Page, Panel, Place, Rows, UiState},
        panels::{PlotPanel, PlotSeries},
        theme::{Depth, FLARE, Hue, Look, Role, Theme},
        widgets::meter,
    },
};
use ratatui::{buffer::Buffer, layout::Rect, text::Line};

// Recipe A: a figure Flare already exposes is one const (plus an entry in the
// list the source scans). `.summed()` folds its label sets.
pub const EVICTIONS: Metric =
    Metric::counter("flare_snapshot_evictions_total", "EVICTIONS", Unit::PerSec).summed();

#[test]
fn recipe_a_a_new_metric_is_one_const() {
    let mut batch = Batch::default();
    let text = "flare_snapshot_evictions_total{kind=\"idle\"} 2\nflare_snapshot_evictions_total{kind=\"full\"} 3\n";
    Scanner::new(&[&EVICTIONS]).scan(text, &mut batch);
    assert_eq!(batch.value(&EVICTIONS), Some(5.0));
}

// Recipe B: a new source and a plot for it are one module plus one line in
// the feature list. Recipe D: a derived figure is one entry in the feature.
pub const MEM_TOTAL: Metric = Metric::gauge("host_mem_total", "HOST MEM", Unit::Bytes);
pub const MEM_AVAILABLE: Metric = Metric::gauge("host_mem_available", "MEM AVAILABLE", Unit::Bytes);
pub const MEM_USED: Metric = Metric::gauge("host_mem_used_ratio", "MEM USED", Unit::Ratio);

struct MemSource;

impl Source for MemSource {
    fn name(&self) -> &'static str {
        "mem"
    }

    fn metrics(&self) -> &'static [&'static Metric] {
        &[&MEM_TOTAL, &MEM_AVAILABLE]
    }

    fn poll(&mut self, out: &mut Batch) -> Result<(), SourceError> {
        let text = std::fs::read_to_string("/proc/meminfo")
            .map_err(|e| SourceError::Unavailable(format!("/proc/meminfo: {e}")))?;
        let kib = |key: &str| {
            text.lines().find_map(|line| {
                line.strip_prefix(key)?
                    .strip_prefix(':')?
                    .trim()
                    .strip_suffix("kB")?
                    .trim()
                    .parse::<f64>()
                    .ok()
            })
        };
        match (kib("MemTotal"), kib("MemAvailable")) {
            (Some(total), Some(available)) => {
                out.push(&MEM_TOTAL, total * 1024.0)
                    .push(&MEM_AVAILABLE, available * 1024.0);
                Ok(())
            }
            _ => Err(SourceError::Malformed(
                "no MemTotal or MemAvailable".to_owned(),
            )),
        }
    }
}

// Recipe E: a new page is a const; its tab appears when one of its panels is visible.
pub const HOST: Page = Page {
    id: "host",
    title: "Host",
    order: 3,
};

// Recipe C: a panel with its own drawing; `PanelFrame` gives the chrome.
struct MemBar;

impl Panel for MemBar {
    fn id(&self) -> &'static str {
        "host.mem"
    }

    fn needs(&self) -> &[&'static Metric] {
        &[&MEM_USED]
    }

    fn place(&self) -> Place {
        Place::full(HOST, 20, 6)
    }

    fn rows(&self, _cx: &Cx<'_>) -> Rows {
        Rows::Fixed(3)
    }

    fn render(&self, cx: &Cx<'_>, area: Rect, buf: &mut Buffer) {
        let inner = PanelFrame::new(Line::raw(" HOST MEMORY ")).render(cx, area, buf);
        let used = cx.store.latest(&MEM_USED).unwrap_or(0.0);
        let track = cx.theme.track_is_glyph().then_some(cx.glyphs.track);
        meter::draw(
            inner,
            buf,
            used,
            cx.theme.hue(Hue::Purple),
            cx.theme.role(Role::Track),
            track,
        );
    }
}

pub fn feature() -> Feature {
    Feature {
        sources: vec![Box::new(MemSource)],
        derived: vec![Derived {
            out: &MEM_USED,
            needs: &[&MEM_TOTAL, &MEM_AVAILABLE],
            calc: |w| {
                let total = w.gauge(&MEM_TOTAL).filter(|t| *t > 0.0)?;
                Some(1.0 - w.gauge(&MEM_AVAILABLE)? / total)
            },
        }],
        alarms: Vec::new(),
        panels: vec![
            Box::new(PlotPanel::new(
                "host.available",
                vec![PlotSeries {
                    metric: &MEM_AVAILABLE,
                    hue: Hue::Purple,
                    unit: "",
                }],
                Place::half(HOST, 10, 2),
            )),
            Box::new(MemBar),
        ],
    }
}

#[test]
fn recipes_b_c_d_e_reach_the_store_and_the_screen() {
    let Feature {
        mut sources,
        derived,
        alarms,
        panels,
    } = feature();
    let event = poll_once(sources[0].as_mut());
    let mut store = Store::new(Duration::from_secs(1), derived, alarms);
    store.ingest(event);
    assert!(store.latest(&MEM_TOTAL).is_some_and(|t| t > 0.0));
    assert!(
        store
            .latest(&MEM_USED)
            .is_some_and(|r| (0.0..=1.0).contains(&r))
    );

    let theme = Theme::resolve(&FLARE, Depth::TrueColor, Look::Terminal);
    let glyphs = Glyphs::new(Charset::Unicode);
    let ui = UiState {
        page: HOST,
        ..UiState::default()
    };
    let cx = Cx {
        store: &store,
        theme: &theme,
        glyphs: &glyphs,
        ui: &ui,
        compact: false,
        width: 40,
        stale: None,
        focused: false,
    };
    for panel in &panels {
        assert!(panel.visible(&store), "{} is visible", panel.id());
        assert_eq!(panel.place().page, HOST);
        let mut buf = Buffer::empty(Rect::new(0, 0, 40, 8));
        panel.render(&cx, buf.area, &mut buf);
        assert_eq!(buf[(0, 0)].symbol(), "╭", "{} draws its frame", panel.id());
    }
}
