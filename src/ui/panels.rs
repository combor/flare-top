//! Generic panels any feature can use: a plot of one or two metrics, and
//! ledger lines of `LABEL value` items.

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
};

use crate::model::{
    fmt,
    metric::{Instance, Metric},
    series::HISTORY,
    store::Store,
};

use super::{
    frame::PanelFrame,
    panel::{Cx, Panel, Place, Rows},
    theme::{Depth, Hue, Role},
    widgets::plot,
};

/// One `LABEL value` item; an empty label prints the value alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// Uppercase label.
    pub label: &'static str,
    /// The value with its unit.
    pub value: String,
}

impl Item {
    /// An item.
    pub fn new(label: &'static str, value: String) -> Item {
        Item { label, value }
    }
}

/// Space between items on a line.
const ITEM_GAP: &str = "   ";

/// ` LABEL value   LABEL value`, dropping whole items from the end when they
/// do not fit in `width`.
pub fn items_line(items: &[Item], label: Style, value: Style, width: usize) -> Line<'static> {
    let mut spans = vec![Span::raw(" ")];
    let mut used = 1;
    for (i, item) in items.iter().enumerate() {
        let text = Line::raw(item.label).width()
            + usize::from(!item.label.is_empty())
            + Line::raw(&item.value).width();
        let gap = if i == 0 { 0 } else { ITEM_GAP.len() };
        if used + gap + text > width {
            break;
        }
        if i > 0 {
            spans.push(Span::raw(ITEM_GAP));
        }
        if !item.label.is_empty() {
            spans.push(Span::styled(format!("{} ", item.label), label));
        }
        spans.push(Span::styled(item.value.clone(), value));
        used += gap + text;
    }
    Line::from(spans)
}

/// One line of a plot: the metric, its colour, and the unit after its value.
#[derive(Clone, Copy, Debug)]
pub struct PlotSeries {
    /// The figure.
    pub metric: &'static Metric,
    /// Its colour.
    pub hue: Hue,
    /// The unit printed after the value (`tok/s`), or empty.
    pub unit: &'static str,
}

/// A braille plot of one or two metrics over the last 120 s, titled with
/// their live values. A single series shows its peak top right.
pub struct PlotPanel {
    id: &'static str,
    series: Vec<PlotSeries>,
    needs: Vec<&'static Metric>,
    place: Place,
    floor: f64,
    format: fn(f64) -> String,
    selected_gpu: bool,
}

impl PlotPanel {
    /// A plot of `series` at `place`.
    pub fn new(id: &'static str, series: Vec<PlotSeries>, place: Place) -> PlotPanel {
        let needs = series.iter().map(|s| s.metric).collect();
        PlotPanel {
            id,
            series,
            needs,
            place,
            floor: 1.0,
            format: fmt::sig3,
            selected_gpu: false,
        }
    }

    /// Formats the values and the peak with `format` instead of three
    /// significant digits; `format` includes any unit.
    pub fn format(mut self, format: fn(f64) -> String) -> PlotPanel {
        self.format = format;
        self
    }

    /// The y axis reaches at least `floor` (times 1.15), so a flat line near 0 stays low.
    pub fn floor(mut self, floor: f64) -> PlotPanel {
        self.floor = floor;
        self
    }

    /// Plots the instance of the GPU selected on the GPU page instead of the whole metric.
    pub fn for_selected_gpu(mut self) -> PlotPanel {
        self.selected_gpu = true;
        self
    }

    fn instance(&self, cx: &Cx<'_>) -> Instance {
        if self.selected_gpu {
            Instance::Index(u16::try_from(cx.ui.gpu_selected).unwrap_or(u16::MAX))
        } else {
            Instance::Whole
        }
    }

    fn value(&self, cx: &Cx<'_>, series: &PlotSeries) -> String {
        let latest = cx.store.latest_at(series.metric, &self.instance(cx));
        let value = fmt::known(latest, self.format);
        if series.unit.is_empty() {
            value
        } else {
            format!("{value} {}", series.unit)
        }
    }

    fn title(&self, cx: &Cx<'_>) -> Line<'static> {
        let bold = cx.theme.role(Role::Text).add_modifier(Modifier::BOLD);
        let mut spans = vec![Span::raw(" ")];
        for (i, series) in self.series.iter().enumerate() {
            let label = if self.series.len() > 1 {
                cx.theme.hue(series.hue).add_modifier(Modifier::BOLD)
            } else {
                bold
            };
            if i > 0 {
                spans.push(Span::styled(" / ", bold));
            }
            spans.push(Span::styled(series.metric.label, label));
            spans.push(Span::styled(if i == 0 { "  " } else { " " }, bold));
            spans.push(Span::styled(self.value(cx, series), bold));
        }
        spans.push(Span::raw(" "));
        Line::from(spans)
    }
}

impl Panel for PlotPanel {
    fn id(&self) -> &'static str {
        self.id
    }

    fn needs(&self) -> &[&'static Metric] {
        &self.needs
    }

    fn place(&self) -> Place {
        self.place
    }

    fn rows(&self, _cx: &Cx<'_>) -> Rows {
        Rows::Fill(7)
    }

    fn render(&self, cx: &Cx<'_>, area: Rect, buf: &mut Buffer) {
        let now = cx.store.now();
        let instance = self.instance(cx);
        let columns = usize::from(area.width.saturating_sub(2)) * 2;
        let buckets: Vec<Vec<plot::Bucket>> = self
            .series
            .iter()
            .map(|s| {
                cx.store
                    .series_at(s.metric, &instance)
                    .map(|series| plot::plot_points(series, columns, now, HISTORY))
                    .unwrap_or_else(|| vec![plot::Bucket::default(); columns])
            })
            .collect();
        let peak = buckets
            .iter()
            .filter_map(|b| plot::peak(b))
            .reduce(f64::max);
        let mut frame = PanelFrame::new(self.title(cx)).time_axis();
        if let (Some(peak), true) = (peak, self.series.len() == 1) {
            frame = frame.top_right(Line::styled(
                format!(" peak {} ", (self.format)(peak)),
                cx.theme.role(Role::Muted),
            ));
        }
        let inner = frame.render(cx, area, buf);
        let lines: Vec<(&[plot::Bucket], Style)> = buckets
            .iter()
            .zip(&self.series)
            .map(|(b, s)| (b.as_slice(), cx.theme.hue(s.hue)))
            .collect();
        let sparse_second = matches!(cx.theme.depth(), Depth::Ansi16 | Depth::Mono);
        let y_max = peak.unwrap_or(0.0).max(self.floor) * 1.15;
        plot::draw(inner, buf, &lines, y_max, sparse_second);
    }

    fn summary(&self, cx: &Cx<'_>) -> Vec<Line<'static>> {
        self.series
            .iter()
            .map(|s| {
                let muted = cx.theme.role(Role::Muted);
                Line::from(vec![
                    Span::styled(format!(" {} ", s.metric.label), muted),
                    Span::styled(self.value(cx, s), cx.theme.role(Role::Text)),
                ])
            })
            .collect()
    }
}

/// Lines of `LABEL value` items under the plots, as Flare's ledger.
pub struct LedgerPanel {
    id: &'static str,
    lines: fn(&Store) -> Vec<Vec<Item>>,
    needs: &'static [&'static Metric],
    place: Place,
    rows: u16,
    bright: bool,
}

impl LedgerPanel {
    /// `rows` lines produced by `lines`, bright (like Flare's first ledger line) or muted.
    pub fn new(
        id: &'static str,
        lines: fn(&Store) -> Vec<Vec<Item>>,
        needs: &'static [&'static Metric],
        place: Place,
        rows: u16,
        bright: bool,
    ) -> LedgerPanel {
        LedgerPanel {
            id,
            lines,
            needs,
            place,
            rows,
            bright,
        }
    }
}

impl Panel for LedgerPanel {
    fn id(&self) -> &'static str {
        self.id
    }

    fn needs(&self) -> &[&'static Metric] {
        self.needs
    }

    fn place(&self) -> Place {
        self.place
    }

    fn rows(&self, _cx: &Cx<'_>) -> Rows {
        Rows::Fixed(self.rows)
    }

    fn render(&self, cx: &Cx<'_>, area: Rect, buf: &mut Buffer) {
        let style = cx
            .theme
            .role(if self.bright { Role::Text } else { Role::Muted });
        let lines = (self.lines)(cx.store)
            .into_iter()
            .filter(|items| !items.is_empty());
        for (y, items) in (area.y..area.bottom()).zip(lines) {
            let line = items_line(&items, style, style, usize::from(area.width));
            buf.set_line(area.x, y, &line, area.width);
        }
    }

    fn summary(&self, cx: &Cx<'_>) -> Vec<Line<'static>> {
        let style = cx
            .theme
            .role(if self.bright { Role::Text } else { Role::Muted });
        (self.lines)(cx.store)
            .into_iter()
            .filter(|items| !items.is_empty())
            .map(|items| items_line(&items, style, style, usize::from(cx.width)))
            .collect()
    }
}
