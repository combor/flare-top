//! Generic panels any feature can use: a plot of one or two metrics, and
//! ledger lines of `LABEL value` items.

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
};

use crate::model::{
    alarm::Severity,
    fmt,
    metric::{Instance, Metric},
    series::HISTORY,
    store::Store,
};

use super::{
    frame::PanelFrame,
    panel::{Cx, Panel, Place, Rows},
    theme::{Depth, Hue, Role, Theme},
    widgets::plot,
};

/// One `LABEL value` item, optionally followed by a muted note. An empty
/// label prints the value alone; an empty value prints the label alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// Uppercase label.
    pub label: &'static str,
    /// The value with its unit.
    pub value: String,
    /// Context in the label style after the value (`(2 since start)`).
    pub note: Option<String>,
    /// Colours the value gold (notice) or red (alert); quiet keeps its style.
    pub tone: Severity,
}

impl Item {
    /// An item.
    pub fn new(label: &'static str, value: String) -> Item {
        Item {
            label,
            value,
            note: None,
            tone: Severity::Quiet,
        }
    }

    /// An item with a muted note after its value.
    pub fn noted(label: &'static str, value: String, note: String) -> Item {
        Item {
            label,
            value,
            note: Some(note),
            tone: Severity::Quiet,
        }
    }

    /// The same item with its value coloured by `tone`.
    pub fn tone(mut self, tone: Severity) -> Item {
        self.tone = tone;
        self
    }

    fn width(&self) -> usize {
        let part = |s: &str| Line::raw(s).width();
        part(self.label)
            + usize::from(!self.label.is_empty() && !self.value.is_empty())
            + part(&self.value)
            + self.note.as_deref().map_or(0, |n| 1 + part(n))
    }
}

/// Space between items on a line.
const ITEM_GAP: &str = "   ";

/// How a line of items looks.
#[derive(Clone, Copy, Debug)]
pub struct ItemStyle {
    /// Labels and notes.
    pub label: Style,
    /// Quiet values.
    pub value: Style,
    /// Values with a notice tone.
    pub notice: Style,
    /// Values with an alert tone.
    pub alert: Style,
}

impl ItemStyle {
    /// Muted labels and bright values.
    pub fn of(theme: &Theme) -> ItemStyle {
        ItemStyle::with(theme, theme.role(Role::Muted), theme.role(Role::Text))
    }

    /// Labels and quiet values in `style` (a muted ledger line); tones still colour.
    pub fn plain(theme: &Theme, style: Style) -> ItemStyle {
        ItemStyle::with(theme, style, style)
    }

    fn with(theme: &Theme, label: Style, value: Style) -> ItemStyle {
        ItemStyle {
            label,
            value,
            notice: theme.role(Role::Notice),
            alert: theme.role(Role::Alert),
        }
    }
}

/// ` LABEL value   LABEL value`, dropping whole items from the end when they
/// do not fit in `width`.
pub fn items_line(items: &[Item], style: ItemStyle, width: usize) -> Line<'static> {
    let (label, value) = (style.label, style.value);
    let mut spans = vec![Span::raw(" ")];
    let mut used = 1;
    for (i, item) in items.iter().enumerate() {
        let text = item.width();
        let gap = if i == 0 { 0 } else { ITEM_GAP.len() };
        if used + gap + text > width {
            break;
        }
        if i > 0 {
            spans.push(Span::raw(ITEM_GAP));
        }
        match (item.label.is_empty(), item.value.is_empty()) {
            (true, _) => {}
            (false, true) => spans.push(Span::styled(item.label, label)),
            (false, false) => spans.push(Span::styled(format!("{} ", item.label), label)),
        }
        let tone = match item.tone {
            Severity::Quiet => value,
            Severity::Notice => style.notice,
            Severity::Alert => style.alert,
        };
        spans.push(Span::styled(item.value.clone(), tone));
        if let Some(note) = &item.note {
            spans.push(Span::styled(format!(" {note}"), label));
        }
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
/// their live values. A single series shows its peak top right. Optional
/// footer lines under the plot carry the panel's other figures.
pub struct PlotPanel {
    id: &'static str,
    series: Vec<PlotSeries>,
    needs: Vec<&'static Metric>,
    place: Place,
    floor: f64,
    format: fn(f64) -> String,
    selected_gpu: bool,
    prefix: Option<&'static str>,
    footer: Option<Footer>,
    alarms: &'static [&'static str],
}

/// Lines of items under a plot: what to show, and how many rows.
#[derive(Clone, Copy)]
struct Footer {
    lines: fn(&Store) -> Vec<Vec<Item>>,
    rows: u16,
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
            prefix: None,
            footer: None,
            alarms: &[],
        }
    }

    /// The panel's severity is the worst of these raised alarms.
    pub fn alarms(mut self, names: &'static [&'static str]) -> PlotPanel {
        self.alarms = names;
        self
    }

    /// Starts the title with `prefix` (`HOST CACHE`), before the series.
    pub fn title(mut self, prefix: &'static str) -> PlotPanel {
        self.prefix = Some(prefix);
        self
    }

    /// Adds `rows` lines of items from `lines` under the plot.
    pub fn footer(mut self, lines: fn(&Store) -> Vec<Vec<Item>>, rows: u16) -> PlotPanel {
        self.footer = Some(Footer { lines, rows });
        self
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

    fn title_line(&self, cx: &Cx<'_>) -> Line<'static> {
        let bold = cx.theme.role(Role::Text).add_modifier(Modifier::BOLD);
        let mut spans = vec![Span::raw(" ")];
        if let Some(prefix) = self.prefix {
            spans.push(Span::styled(format!("{prefix}  "), bold));
        }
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
            let gap = if i == 0 && self.prefix.is_none() {
                "  "
            } else {
                " "
            };
            spans.push(Span::styled(gap, bold));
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

    fn severity(&self, cx: &Cx<'_>) -> Severity {
        cx.store.worst(self.alarms)
    }

    fn rows(&self, _cx: &Cx<'_>) -> Rows {
        Rows::Fill(7 + self.footer.map_or(0, |f| f.rows))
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
        let mut frame = PanelFrame::new(self.title_line(cx)).time_axis();
        if let (Some(peak), true) = (peak, self.series.len() == 1) {
            frame = frame.top_right(Line::styled(
                format!(" peak {} ", (self.format)(peak)),
                cx.theme.role(Role::Muted),
            ));
        }
        let mut inner = frame.render(cx, area, buf);
        if let Some(footer) = self.footer {
            let rows = footer.rows.min(inner.height);
            inner.height -= rows;
            let lines = (footer.lines)(cx.store);
            for (y, items) in (inner.bottom()..inner.bottom() + rows).zip(lines) {
                let line = items_line(&items, ItemStyle::of(cx.theme), usize::from(inner.width));
                buf.set_line(inner.x, y, &line, inner.width);
            }
        }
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
        let (muted, text) = (cx.theme.role(Role::Muted), cx.theme.role(Role::Text));
        let mut lines: Vec<Line<'static>> = self
            .series
            .iter()
            .map(|s| {
                let label = match self.prefix {
                    Some(prefix) => format!(" {prefix} {} ", s.metric.label),
                    None => format!(" {} ", s.metric.label),
                };
                Line::from(vec![
                    Span::styled(label, muted),
                    Span::styled(self.value(cx, s), text),
                ])
            })
            .collect();
        if let Some(footer) = self.footer {
            lines.extend(
                (footer.lines)(cx.store)
                    .iter()
                    .filter(|items| !items.is_empty())
                    .map(|items| items_line(items, ItemStyle::of(cx.theme), usize::from(cx.width))),
            );
        }
        lines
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
    alarms: &'static [&'static str],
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
            alarms: &[],
        }
    }

    /// The panel's severity is the worst of these raised alarms.
    pub fn alarms(mut self, names: &'static [&'static str]) -> LedgerPanel {
        self.alarms = names;
        self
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

    fn severity(&self, cx: &Cx<'_>) -> Severity {
        cx.store.worst(self.alarms)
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
            let line = items_line(
                &items,
                ItemStyle::plain(cx.theme, style),
                usize::from(area.width),
            );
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
            .map(|items| {
                items_line(
                    &items,
                    ItemStyle::plain(cx.theme, style),
                    usize::from(cx.width),
                )
            })
            .collect()
    }
}
