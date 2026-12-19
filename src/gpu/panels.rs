//! The GPU panels: the band on the Overview; on the GPU page the GPU list,
//! four plots of the selected GPU, its detail and the process table.

use std::{any::TypeId, cell::Cell};

use ratatui::{
    buffer::Buffer,
    crossterm::event::{KeyCode, KeyEvent},
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
};

use crate::{
    model::{
        alarm::Severity,
        fmt::{self, UNKNOWN},
        metric::{Instance, Metric},
        store::{Health, Store},
    },
    ui::{
        frame::PanelFrame,
        panel::{Cx, KeyHint, Page, Panel, Place, Rows, UiState},
        panels::{Item, ItemStyle, PlotPanel, PlotSeries, items_line},
        theme::{Hue, Role},
        widgets::meter,
    },
};

use super::{
    GpuInfo, GpuInventory, NAME, alarms,
    metrics::{
        DECODER, ENCODER, FAN, LINK_GEN, LINK_WIDTH, LOST, MEM_BUSY, MEM_CLOCK, MEM_RESERVED,
        MEM_TOTAL, MEM_USED, PCIE_RX, PCIE_TX, POWER, POWER_LIMIT, PSTATE, SM_CLOCK, TEMP,
        THROTTLE, UTIL,
    },
    procs::{GpuProc, GpuProcs},
    throttle::{self, Vitals},
};

/// Bars never get narrower than this; below it they are left out.
const MIN_BAR: usize = 3;
/// Nor wider than this.
const MAX_BAR: usize = 24;
/// Rows of GPUs a box shows before it summarises.
const MAX_LISTED: usize = 8;
/// From this many GPUs a box row shows percentages instead of pairs.
const NARROW_FROM: usize = 5;
/// What every GPU panel reads.
const NEEDS: &[&Metric] = &[&UTIL, &MEM_USED, &POWER, &TEMP];

/// Every GPU panel.
pub fn panels() -> Vec<Box<dyn Panel>> {
    vec![
        Box::new(GpuBand),
        Box::new(GpuList),
        Box::new(plot("gpu.util", &UTIL, Hue::Green, 20, 8, percent).floor(100.0)),
        Box::new(plot("gpu.mem", &MEM_USED, Hue::Purple, 30, 7, fmt::bytes)),
        Box::new(plot("gpu.power", &POWER, Hue::Cyan, 40, 5, watts)),
        Box::new(plot("gpu.temp", &TEMP, Hue::Gold, 50, 5, celsius)),
        Box::new(GpuDetail),
        Box::new(ProcessTable::default()),
    ]
}

fn plot(
    id: &'static str,
    metric: &'static Metric,
    hue: Hue,
    order: u16,
    keep: u8,
    format: fn(f64) -> String,
) -> PlotPanel {
    let series = PlotSeries {
        metric,
        hue,
        unit: "",
    };
    PlotPanel::new(id, vec![series], Place::half(Page::GPU, order, keep))
        .format(format)
        .for_selected_gpu()
}

fn percent(value: f64) -> String {
    format!("{value:.0}%")
}

fn watts(value: f64) -> String {
    format!("{} W", fmt::sig3(value))
}

fn celsius(value: f64) -> String {
    format!("{value:.0}°C")
}

fn megahertz(value: f64) -> String {
    format!("{value:.0} MHz")
}

/// One GPU's latest figures, as the panels show them.
struct Gpu<'a> {
    info: &'a GpuInfo,
    lost: bool,
    util: Option<f64>,
    mem_busy: Option<f64>,
    mem_used: Option<f64>,
    mem_total: Option<f64>,
    mem_reserved: Option<f64>,
    power: Option<f64>,
    limit: Option<f64>,
    temp: Option<f64>,
    sm: Option<f64>,
    mem_clock: Option<f64>,
    pstate: Option<u8>,
    throttle: Option<u64>,
    link_gen: Option<u8>,
    link_width: Option<u8>,
    fan: Option<f64>,
    enc: Option<f64>,
    dec: Option<f64>,
    pcie_rx: Option<f64>,
    pcie_tx: Option<f64>,
}

impl<'a> Gpu<'a> {
    fn read(store: &Store, info: &'a GpuInfo) -> Gpu<'a> {
        let instance = Instance::Index(info.index);
        let get = |metric: &Metric| store.latest_at(metric, &instance);
        let small = |metric: &Metric| {
            get(metric)
                .filter(|v| (0.0..=255.0).contains(v))
                .map(|v| v as u8)
        };
        Gpu {
            info,
            lost: get(&LOST).is_some_and(|v| v >= 1.0),
            util: get(&UTIL),
            mem_busy: get(&MEM_BUSY),
            mem_used: get(&MEM_USED),
            mem_total: get(&MEM_TOTAL),
            mem_reserved: get(&MEM_RESERVED),
            power: get(&POWER),
            limit: get(&POWER_LIMIT),
            temp: get(&TEMP),
            sm: get(&SM_CLOCK),
            mem_clock: get(&MEM_CLOCK),
            pstate: small(&PSTATE),
            throttle: get(&THROTTLE).filter(|v| *v >= 0.0).map(|v| v as u64),
            link_gen: small(&LINK_GEN),
            link_width: small(&LINK_WIDTH),
            fan: get(&FAN),
            enc: get(&ENCODER),
            dec: get(&DECODER),
            pcie_rx: get(&PCIE_RX),
            pcie_tx: get(&PCIE_TX),
        }
    }

    fn status(&self) -> (Severity, String) {
        throttle::status(&Vitals {
            lost: self.lost,
            throttle: self.throttle,
            temp_c: self.temp,
            slowdown_c: self.info.slowdown_c,
            mem_used: self.mem_used,
            mem_total: self.mem_total,
            pstate: self.pstate,
        })
    }

    fn memory(&self) -> String {
        match (self.mem_used, self.mem_total) {
            (Some(used), Some(total)) => fmt::bytes_of(used, total),
            (Some(used), None) => fmt::bytes(used),
            _ => UNKNOWN.to_owned(),
        }
    }

    fn mem_fraction(&self) -> f64 {
        match (self.mem_used, self.mem_total) {
            (Some(used), Some(total)) if total > 0.0 => used / total,
            _ => f64::NAN,
        }
    }

    fn power_text(&self) -> String {
        match (self.power, self.limit) {
            (Some(power), Some(limit)) => format!("{power:.0}/{limit:.0} W"),
            (Some(power), None) => format!("{power:.0} W"),
            _ => UNKNOWN.to_owned(),
        }
    }

    fn power_fraction(&self) -> f64 {
        match (self.power, self.limit) {
            (Some(power), Some(limit)) if limit > 0.0 => power / limit,
            _ => f64::NAN,
        }
    }

    fn link(&self) -> Option<String> {
        Some(format!("PCIe Gen{} x{}", self.link_gen?, self.link_width?))
    }
}

/// The GPUs shown, or the one line to show instead.
enum Shown<'a> {
    Line(String),
    Gpus(&'a [GpuInfo]),
}

fn shown(store: &Store) -> Shown<'_> {
    match store.health(NAME) {
        Health::Failing { error, .. } => Shown::Line(format!(
            "GPU unavailable: {}   (--no-gpu hides this)",
            error.message()
        )),
        Health::Pending => Shown::Line("probing GPUs…".to_owned()),
        Health::Ok { .. } => match store.fact::<GpuInventory>() {
            Some(inventory) if !inventory.gpus.is_empty() => Shown::Gpus(&inventory.gpus),
            Some(inventory) => Shown::Line(
                inventory
                    .unmatched
                    .clone()
                    .unwrap_or_else(|| "no GPU".to_owned()),
            ),
            None => Shown::Line("probing GPUs…".to_owned()),
        },
    }
}

/// The GPU the GPU page is about: the selected one, or the first.
fn selected<'a>(store: &'a Store, ui: &UiState) -> Option<&'a GpuInfo> {
    let inventory = store.fact::<GpuInventory>()?;
    u16::try_from(ui.gpu_selected)
        .ok()
        .and_then(|i| inventory.get(i))
        .or_else(|| inventory.gpus.first())
}

fn bold(cx: &Cx<'_>) -> Style {
    cx.theme.role(Role::Text).add_modifier(Modifier::BOLD)
}

fn severity_style(cx: &Cx<'_>, severity: Severity) -> Style {
    match severity {
        Severity::Alert => cx.theme.role(Role::Alert),
        Severity::Notice => cx.theme.role(Role::Notice),
        Severity::Quiet => cx.theme.role(Role::Muted),
    }
}

/// `✕ hw`, `▲ therm`, or the word alone when all is well.
fn status_text(cx: &Cx<'_>, severity: Severity, word: &str) -> String {
    match severity {
        Severity::Alert => format!("{} {word}", cx.glyphs.fail),
        Severity::Notice => format!("{} {word}", cx.glyphs.notice),
        Severity::Quiet => word.to_owned(),
    }
}

/// A piece of a row: text, or a bar that shares the room the text leaves.
enum Seg {
    Text(String, Style),
    Bar(f64, Hue),
}

fn text(s: impl Into<String>, style: Style) -> Seg {
    Seg::Text(s.into(), style)
}

/// Draws `segs` on `area`'s first row. Bars share the width the text leaves,
/// between `MIN_BAR` and `MAX_BAR` cells each, and are left out when narrower.
fn draw_row(cx: &Cx<'_>, area: Rect, buf: &mut Buffer, segs: &[Seg]) {
    let fixed: usize = segs
        .iter()
        .map(|s| match s {
            Seg::Text(t, _) => Line::raw(t.as_str()).width(),
            Seg::Bar(..) => 0,
        })
        .sum();
    let bars = segs.iter().filter(|s| matches!(s, Seg::Bar(..))).count();
    let room = usize::from(area.width).saturating_sub(fixed);
    let bar = room.checked_div(bars).unwrap_or(0).min(MAX_BAR);
    let track = cx.theme.role(Role::Track);
    let glyph = cx.theme.track_is_glyph().then_some(cx.glyphs.track);
    let mut x = area.x;
    for seg in segs {
        if x >= area.right() {
            break;
        }
        let left = usize::from(area.right() - x);
        match seg {
            Seg::Text(t, style) => x = buf.set_stringn(x, area.y, t, left, *style).0,
            Seg::Bar(fraction, hue) if bar >= MIN_BAR => {
                let width = u16::try_from(bar.min(left)).unwrap_or(0);
                let cell = Rect::new(x, area.y, width, 1);
                meter::draw(cell, buf, *fraction, cx.theme.hue(*hue), track, glyph);
                x += width;
            }
            Seg::Bar(..) => {}
        }
    }
}

/// Column widths shared by the rows of a GPU box, so the figures line up.
struct Columns {
    index: usize,
    memory: usize,
    power: usize,
    /// Five or more GPUs: percentages instead of pairs.
    narrow: bool,
}

impl Columns {
    fn of(gpus: &[Gpu<'_>]) -> Columns {
        let widest = |f: &dyn Fn(&Gpu<'_>) -> String| {
            gpus.iter().map(|g| f(g).chars().count()).max().unwrap_or(0)
        };
        Columns {
            index: widest(&|g| g.info.index.to_string()),
            memory: widest(&|g| g.memory()),
            power: widest(&|g| g.power_text()),
            narrow: gpus.len() >= NARROW_FROM,
        }
    }
}

/// One row of a GPU box: index, UTIL and MEM bars, power, temperature and
/// the 7-cell status field. `marker` is `Some(selected)` in the GPU list.
fn box_row(cx: &Cx<'_>, gpu: &Gpu<'_>, cols: &Columns, marker: Option<bool>) -> Vec<Seg> {
    if cols.narrow {
        return narrow_row(cx, gpu, cols, marker);
    }
    let (muted, value) = (cx.theme.role(Role::Muted), cx.theme.role(Role::Text));
    let mut segs = vec![text(" ", value)];
    match marker {
        Some(true) => segs.push(text("▸ ", cx.theme.role(Role::Accent))),
        Some(false) => segs.push(text("  ", value)),
        None => {}
    }
    segs.push(text(
        format!("{:>w$}  ", gpu.info.index, w = cols.index),
        value,
    ));
    if gpu.lost {
        segs.push(text(
            format!("{} lost: the GPU does not answer", cx.glyphs.fail),
            cx.theme.role(Role::Alert),
        ));
        return segs;
    }
    let (severity, word) = gpu.status();
    segs.extend([
        text("UTIL ", muted),
        Seg::Bar(gpu.util.map_or(f64::NAN, |u| u / 100.0), Hue::Green),
        text(format!(" {:>4}", fmt::known(gpu.util, percent)), value),
        text("  MEM ", muted),
        Seg::Bar(gpu.mem_fraction(), Hue::Purple),
        text(format!(" {:<w$}", gpu.memory(), w = cols.memory), value),
        text(format!("  {:>w$}", gpu.power_text(), w = cols.power), value),
        text("  TEMP ", muted),
        text(format!("{:>4}", fmt::known(gpu.temp, celsius)), value),
        text("  ", value),
        text(
            format!("{:<7}", status_text(cx, severity, &word)),
            severity_style(cx, severity),
        ),
    ]);
    segs
}

/// One row of a box of five or more GPUs: percentages, watts and degrees
/// instead of the memory and power pairs.
fn narrow_row(cx: &Cx<'_>, gpu: &Gpu<'_>, cols: &Columns, marker: Option<bool>) -> Vec<Seg> {
    let (muted, value) = (cx.theme.role(Role::Muted), cx.theme.role(Role::Text));
    let mut segs = vec![text(" ", value)];
    match marker {
        Some(true) => segs.push(text("▸ ", cx.theme.role(Role::Accent))),
        Some(false) => segs.push(text("  ", value)),
        None => {}
    }
    segs.push(text(
        format!("{:>w$}  ", gpu.info.index, w = cols.index),
        value,
    ));
    if gpu.lost {
        segs.push(text(
            format!("{} lost", cx.glyphs.fail),
            cx.theme.role(Role::Alert),
        ));
        return segs;
    }
    let (severity, word) = gpu.status();
    let memory = gpu.mem_fraction();
    let memory = memory.is_finite().then_some(memory * 100.0);
    segs.extend([
        text("UTIL ", muted),
        Seg::Bar(gpu.util.map_or(f64::NAN, |u| u / 100.0), Hue::Green),
        text(format!(" {:>4}", fmt::known(gpu.util, percent)), value),
        text("  MEM ", muted),
        Seg::Bar(gpu.mem_fraction(), Hue::Purple),
        text(format!(" {:>4}", fmt::known(memory, percent)), value),
        text(
            format!("  {:>5}", fmt::known(gpu.power, |w| format!("{w:.0} W"))),
            value,
        ),
        text(format!("  {:>4}", fmt::known(gpu.temp, celsius)), value),
        text("  ", value),
        text(
            format!("{:<7}", status_text(cx, severity, &word)),
            severity_style(cx, severity),
        ),
    ]);
    segs
}

/// The one-GPU card: bars for UTIL, MEM and PWR and the temperature, then
/// clocks, P-state, link, fan and throttle reasons.
fn card_rows(cx: &Cx<'_>, gpu: &Gpu<'_>) -> [Vec<Seg>; 2] {
    let (muted, value) = (cx.theme.role(Role::Muted), cx.theme.role(Role::Text));
    let index = text(format!(" {}  ", gpu.info.index), value);
    if gpu.lost {
        let line = text(
            format!("{} lost: the GPU does not answer", cx.glyphs.fail),
            cx.theme.role(Role::Alert),
        );
        return [vec![index, line], Vec::new()];
    }
    // A bar without a known whole (no power limit) is left out, not drawn empty.
    let bar = |fraction: f64, hue| fraction.is_finite().then_some(Seg::Bar(fraction, hue));
    let mut first = vec![
        index,
        text("UTIL ", muted),
        Seg::Bar(gpu.util.map_or(f64::NAN, |u| u / 100.0), Hue::Green),
        text(format!(" {:>4}", fmt::known(gpu.util, percent)), value),
        text("  MEM ", muted),
    ];
    first.extend(bar(gpu.mem_fraction(), Hue::Purple));
    first.extend([
        text(format!(" {}", gpu.memory()), value),
        text("  PWR ", muted),
    ]);
    let power_bar = bar(gpu.power_fraction(), Hue::Cyan);
    let gap = if power_bar.is_some() { " " } else { "" };
    first.extend(power_bar);
    first.extend([
        text(format!("{gap}{}", gpu.power_text()), value),
        text("  TEMP ", muted),
        text(fmt::known(gpu.temp, celsius), value),
    ]);
    let mut facts: Vec<String> = Vec::new();
    if let Some(sm) = gpu.sm {
        facts.push(format!("SM {}", megahertz(sm)));
    }
    if let Some(p) = gpu.pstate {
        facts.push(format!("P{p}"));
    }
    facts.extend(gpu.link());
    if let Some(fan) = gpu.fan {
        facts.push(format!("fan {}", percent(fan)));
    }
    let mut second = vec![text(format!("    {}", facts.join(" · ")), muted)];
    if let Some(bits) = gpu
        .throttle
        .filter(|b| throttle::decode(*b).next().is_some())
    {
        let worst = throttle::decode(bits)
            .map(|r| r.severity)
            .max()
            .unwrap_or(Severity::Quiet);
        let sep = if facts.is_empty() { "" } else { " · " };
        second.push(text(sep, muted));
        second.push(text(throttle::describe(bits), severity_style(cx, worst)));
    }
    [first, second]
}

/// `12 GPUs   UTIL 64% mean   HOTTEST GPU 3 78°C   MEM …   2 need a look`.
fn many_items(gpus: &[Gpu<'_>]) -> Vec<Item> {
    let utils: Vec<f64> = gpus.iter().filter_map(|g| g.util).collect();
    let mean = (!utils.is_empty()).then(|| utils.iter().sum::<f64>() / utils.len() as f64);
    let hottest = gpus
        .iter()
        .filter_map(|g| Some((g.info.index, g.temp?)))
        .max_by(|a, b| a.1.total_cmp(&b.1));
    let (used, total) = gpus.iter().fold((0.0, 0.0), |(u, t), g| {
        (
            u + g.mem_used.unwrap_or(0.0),
            t + g.mem_total.unwrap_or(0.0),
        )
    });
    let troubled = gpus
        .iter()
        .filter(|g| g.status().0 >= Severity::Notice)
        .count();
    let mut items = vec![
        Item::new("", format!("{} GPUs", gpus.len())),
        Item::new("UTIL", format!("{} mean", fmt::known(mean, percent))),
    ];
    if let Some((index, temp)) = hottest {
        items.push(Item::new(
            "HOTTEST",
            format!("GPU {index} {}", celsius(temp)),
        ));
    }
    if total > 0.0 {
        items.push(Item::new("MEM", fmt::bytes_of(used, total)));
    }
    if troubled > 0 {
        items.push(Item::new("", format!("{troubled} need a look")));
    }
    items
}

fn one_line(cx: &Cx<'_>, area: Rect, buf: &mut Buffer, line: &str) {
    let style = cx.theme.role(Role::Muted);
    buf.set_stringn(
        area.x,
        area.y,
        format!(" {line}"),
        usize::from(area.width),
        style,
    );
}

/// One summary line per GPU, for compact mode.
fn summary_lines(cx: &Cx<'_>, gpus: &[Gpu<'_>]) -> Vec<Line<'static>> {
    gpus.iter()
        .map(|g| {
            let items = if g.lost {
                vec![
                    Item::new("GPU", g.info.index.to_string()),
                    Item::new("", "lost".to_owned()),
                ]
            } else {
                vec![
                    Item::new("GPU", g.info.index.to_string()),
                    Item::new("UTIL", fmt::known(g.util, percent)),
                    Item::new("MEM", g.memory()),
                    Item::new("POWER", g.power_text()),
                    Item::new("TEMP", fmt::known(g.temp, celsius)),
                    Item::new("", status_text(cx, g.status().0, &g.status().1)),
                ]
            };
            items_line(&items, ItemStyle::of(cx.theme), usize::from(cx.width))
        })
        .collect()
}

/// The full-width GPU band on the Overview: a card for one GPU, a row per GPU
/// for up to eight, a summary line beyond that, or one line saying why there
/// are no GPU figures.
pub struct GpuBand;

impl Panel for GpuBand {
    fn id(&self) -> &'static str {
        "gpu.band"
    }

    fn needs(&self) -> &[&'static Metric] {
        NEEDS
    }

    fn needs_facts(&self) -> Vec<TypeId> {
        vec![TypeId::of::<GpuInventory>()]
    }

    fn place(&self) -> Place {
        Place::full(Page::OVERVIEW, 50, 7)
    }

    fn rows(&self, cx: &Cx<'_>) -> Rows {
        Rows::Fixed(match shown(cx.store) {
            Shown::Line(_) => 1,
            Shown::Gpus(gpus) => match gpus.len() {
                1 => 4,
                n if n <= MAX_LISTED => u16::try_from(n).unwrap_or(0) + 2,
                _ => 3,
            },
        })
    }

    fn render(&self, cx: &Cx<'_>, area: Rect, buf: &mut Buffer) {
        let infos = match shown(cx.store) {
            Shown::Line(line) => return one_line(cx, area, buf, &line),
            Shown::Gpus(infos) => infos,
        };
        let gpus: Vec<Gpu<'_>> = infos.iter().map(|i| Gpu::read(cx.store, i)).collect();
        if let [gpu] = gpus.as_slice() {
            let unified = if gpu.info.integrated {
                " · unified"
            } else {
                ""
            };
            let title = Line::styled(format!(" GPU · {}{unified} ", gpu.info.name), bold(cx));
            let inner = PanelFrame::new(title).render(cx, area, buf);
            for (y, segs) in (inner.y..inner.bottom()).zip(card_rows(cx, gpu)) {
                draw_row(cx, Rect { y, ..inner }, buf, &segs);
            }
            return;
        }
        let title = Line::styled(format!(" GPUS · {} ", gpus.len()), bold(cx));
        let inner = PanelFrame::new(title).render(cx, area, buf);
        if gpus.len() > MAX_LISTED {
            let line = items_line(
                &many_items(&gpus),
                ItemStyle::of(cx.theme),
                usize::from(inner.width),
            );
            buf.set_line(inner.x, inner.y, &line, inner.width);
            return;
        }
        let cols = Columns::of(&gpus);
        for (y, gpu) in (inner.y..inner.bottom()).zip(&gpus) {
            draw_row(cx, Rect { y, ..inner }, buf, &box_row(cx, gpu, &cols, None));
        }
    }

    fn summary(&self, cx: &Cx<'_>) -> Vec<Line<'static>> {
        match shown(cx.store) {
            Shown::Line(line) => vec![Line::styled(format!(" {line}"), cx.theme.role(Role::Muted))],
            Shown::Gpus(infos) => {
                let gpus: Vec<Gpu<'_>> = infos.iter().map(|i| Gpu::read(cx.store, i)).collect();
                summary_lines(cx, &gpus)
            }
        }
    }

    fn severity(&self, cx: &Cx<'_>) -> Severity {
        cx.store.worst(alarms::ALL)
    }

    fn visible(&self, store: &Store) -> bool {
        store.health(NAME) != Health::Pending
    }
}

/// The GPU page's list of GPUs, with the selected one marked; shown for two
/// or more GPUs.
pub struct GpuList;

const LIST_KEYS: &[KeyHint] = &[KeyHint {
    keys: "[ ]",
    what: "gpu",
}];

impl Panel for GpuList {
    fn id(&self) -> &'static str {
        "gpu.list"
    }

    fn needs(&self) -> &[&'static Metric] {
        NEEDS
    }

    fn needs_facts(&self) -> Vec<TypeId> {
        vec![TypeId::of::<GpuInventory>()]
    }

    fn place(&self) -> Place {
        Place::full(Page::GPU, 10, 9)
    }

    fn rows(&self, cx: &Cx<'_>) -> Rows {
        let count = cx
            .store
            .fact::<GpuInventory>()
            .map_or(0, |i| i.gpus.len().min(MAX_LISTED));
        Rows::Fixed(u16::try_from(count).unwrap_or(0) + 2)
    }

    fn render(&self, cx: &Cx<'_>, area: Rect, buf: &mut Buffer) {
        let Some(inventory) = cx.store.fact::<GpuInventory>() else {
            return;
        };
        let gpus: Vec<Gpu<'_>> = inventory
            .gpus
            .iter()
            .map(|i| Gpu::read(cx.store, i))
            .collect();
        let title = Line::styled(format!(" GPUS · {} ", gpus.len()), bold(cx));
        let inner = PanelFrame::new(title).render(cx, area, buf);
        let chosen = selected(cx.store, cx.ui).map(|g| g.index);
        let at = gpus
            .iter()
            .position(|g| Some(g.info.index) == chosen)
            .unwrap_or(0);
        let rows = usize::from(inner.height);
        let first = (at + 1).saturating_sub(rows);
        let cols = Columns::of(&gpus);
        for (y, gpu) in (inner.y..inner.bottom()).zip(gpus.iter().skip(first)) {
            let marker = Some(Some(gpu.info.index) == chosen);
            draw_row(
                cx,
                Rect { y, ..inner },
                buf,
                &box_row(cx, gpu, &cols, marker),
            );
        }
    }

    fn keys(&self) -> &[KeyHint] {
        LIST_KEYS
    }

    /// With more GPUs than rows the list pages: `↑` `↓` move the selection.
    fn focusable(&self, store: &Store) -> bool {
        store
            .fact::<GpuInventory>()
            .is_some_and(|i| i.gpus.len() > MAX_LISTED)
    }

    fn on_key(&mut self, key: KeyEvent, ui: &mut UiState, store: &Store) -> bool {
        let step: isize = match key.code {
            KeyCode::Up => -1,
            KeyCode::Down => 1,
            _ => return false,
        };
        let Some(inventory) = store.fact::<GpuInventory>() else {
            return false;
        };
        let count = inventory.gpus.len() as isize;
        let at = inventory
            .gpus
            .iter()
            .position(|g| usize::from(g.index) == ui.gpu_selected)
            .unwrap_or(0) as isize;
        let next = (at + step).clamp(0, count - 1) as usize;
        ui.gpu_selected = usize::from(inventory.gpus[next].index);
        true
    }

    fn severity(&self, cx: &Cx<'_>) -> Severity {
        cx.store.worst(alarms::ALL)
    }

    fn visible(&self, store: &Store) -> bool {
        store
            .fact::<GpuInventory>()
            .is_some_and(|i| i.gpus.len() >= 2)
    }
}

/// Everything about the selected GPU that the band has no room for.
pub struct GpuDetail;

impl GpuDetail {
    fn lines(gpu: &Gpu<'_>) -> [Vec<Item>; 2] {
        let max = |current: Option<f64>, max: Option<f64>| match (current, max) {
            (Some(c), Some(m)) => Some(format!("{c:.0} / {}", megahertz(m))),
            (Some(c), None) => Some(megahertz(c)),
            _ => None,
        };
        let mut first = Vec::new();
        let push = |items: &mut Vec<Item>, label, value: Option<String>| {
            if let Some(value) = value {
                items.push(Item::new(label, value));
            }
        };
        push(&mut first, "SM", max(gpu.sm, gpu.info.max_sm_mhz));
        push(
            &mut first,
            "MEM CLOCK",
            max(gpu.mem_clock, gpu.info.max_mem_mhz),
        );
        push(&mut first, "P-STATE", gpu.pstate.map(|p| format!("P{p}")));
        let link_max = match (gpu.info.link_gen_max, gpu.info.link_width_max) {
            (Some(g), Some(w)) => format!(" (link max Gen{g} x{w})"),
            _ => String::new(),
        };
        push(&mut first, "", gpu.link().map(|l| format!("{l}{link_max}")));
        if let (Some(rx), Some(tx)) = (gpu.pcie_rx, gpu.pcie_tx) {
            first.push(Item::noted(
                "",
                format!("RX {} · TX {}", fmt::byte_rate(rx), fmt::byte_rate(tx)),
                "(20 ms sample)".to_owned(),
            ));
        }
        push(&mut first, "FAN", gpu.fan.map(percent));
        let mut second = Vec::new();
        push(&mut second, "MEM", Some(gpu.memory()));
        push(&mut second, "RESERVED", gpu.mem_reserved.map(fmt::bytes));
        push(&mut second, "MEM BUSY", gpu.mem_busy.map(percent));
        push(&mut second, "POWER", Some(gpu.power_text()));
        let slowdown = gpu
            .info
            .slowdown_c
            .map_or_else(String::new, |s| format!(" (slowdown {})", celsius(s)));
        push(
            &mut second,
            "TEMP",
            gpu.temp.map(|t| format!("{}{slowdown}", celsius(t))),
        );
        push(
            &mut second,
            "NVENC",
            gpu.enc.filter(|v| *v > 0.0).map(percent),
        );
        push(
            &mut second,
            "NVDEC",
            gpu.dec.filter(|v| *v > 0.0).map(percent),
        );
        [first, second]
    }
}

impl Panel for GpuDetail {
    fn id(&self) -> &'static str {
        "gpu.detail"
    }

    fn needs(&self) -> &[&'static Metric] {
        NEEDS
    }

    fn needs_facts(&self) -> Vec<TypeId> {
        vec![TypeId::of::<GpuInventory>()]
    }

    fn place(&self) -> Place {
        Place::full(Page::GPU, 60, 6)
    }

    fn rows(&self, _cx: &Cx<'_>) -> Rows {
        Rows::Fixed(5)
    }

    fn severity(&self, cx: &Cx<'_>) -> Severity {
        selected(cx.store, cx.ui).map_or(Severity::Quiet, |gpu| {
            cx.store.worst_at(alarms::ALL, &Instance::Index(gpu.index))
        })
    }

    fn render(&self, cx: &Cx<'_>, area: Rect, buf: &mut Buffer) {
        let Some(info) = selected(cx.store, cx.ui) else {
            return;
        };
        let gpu = Gpu::read(cx.store, info);
        let mut title = format!(" GPU {} · {}", info.index, info.name);
        if let Some(bus_id) = info.bus_id {
            title.push_str(&format!(" · {bus_id}"));
        }
        if info.integrated {
            title.push_str(" · unified");
        }
        title.push(' ');
        let mut frame = PanelFrame::new(Line::styled(title, bold(cx)));
        if let Some(driver) = cx
            .store
            .fact::<GpuInventory>()
            .and_then(|i| i.driver.as_deref())
        {
            frame = frame.top_right(Line::styled(
                format!(" driver {driver} "),
                cx.theme.role(Role::Muted),
            ));
        }
        let inner = frame.render(cx, area, buf);
        let (muted, value) = (cx.theme.role(Role::Muted), cx.theme.role(Role::Text));
        let width = usize::from(inner.width);
        if gpu.lost {
            let line = format!(" {} lost: the GPU does not answer", cx.glyphs.fail);
            buf.set_stringn(inner.x, inner.y, line, width, cx.theme.role(Role::Alert));
            return;
        }
        let mut y = inner.y;
        for items in GpuDetail::lines(&gpu) {
            if y < inner.bottom() {
                buf.set_line(
                    inner.x,
                    y,
                    &items_line(&items, ItemStyle::of(cx.theme), width),
                    inner.width,
                );
                y += 1;
            }
        }
        if y < inner.bottom() {
            let bits = gpu.throttle.unwrap_or(0);
            let worst = throttle::decode(bits)
                .map(|r| r.severity)
                .max()
                .unwrap_or(Severity::Quiet);
            let reasons = match gpu.throttle {
                Some(bits) => throttle::describe(bits),
                None => UNKNOWN.to_owned(),
            };
            let line = Line::from(vec![
                Span::styled(" THROTTLE ", muted),
                Span::styled(
                    reasons,
                    if worst == Severity::Quiet {
                        value
                    } else {
                        severity_style(cx, worst)
                    },
                ),
            ]);
            buf.set_line(inner.x, y, &line, inner.width);
        }
    }

    fn summary(&self, cx: &Cx<'_>) -> Vec<Line<'static>> {
        let Some(info) = selected(cx.store, cx.ui) else {
            return Vec::new();
        };
        let gpu = Gpu::read(cx.store, info);
        let [first, _] = GpuDetail::lines(&gpu);
        vec![items_line(
            &first,
            ItemStyle::of(cx.theme),
            usize::from(cx.width),
        )]
    }

    fn visible(&self, store: &Store) -> bool {
        store
            .fact::<GpuInventory>()
            .is_some_and(|i| !i.gpus.is_empty())
    }
}

/// Processes on the GPUs shown, largest memory first; `↑` `↓` scroll.
#[derive(Default)]
pub struct ProcessTable {
    scroll: Cell<usize>,
}

const TABLE_KEYS: &[KeyHint] = &[KeyHint {
    keys: "↑↓",
    what: "scroll",
}];

/// Widths of the fixed columns: marker, PID, gaps, type, GPU, memory.
const TABLE_FIXED: usize = 3 + 8 + 2 + 2 + 4 + 1 + 3 + 2 + 10;

impl ProcessTable {
    fn row(cx: &Cx<'_>, proc: &GpuProc, name_width: usize) -> Line<'static> {
        let (muted, value) = (cx.theme.role(Role::Muted), cx.theme.role(Role::Text));
        let ours = proc.name.as_deref().is_some_and(|n| n.starts_with("flare"));
        let accent = cx.theme.role(Role::Accent);
        let name = proc
            .name
            .clone()
            .unwrap_or_else(|| format!("pid {}", proc.pid));
        let name = if name.chars().count() > name_width {
            let kept: String = name.chars().take(name_width.saturating_sub(1)).collect();
            format!("{kept}…")
        } else {
            name
        };
        let memory = proc
            .mem
            .filter(|m| *m > 0)
            .map_or_else(|| UNKNOWN.to_owned(), |m| fmt::bytes(m as f64));
        Line::from(vec![
            Span::styled(if ours { " ▸ " } else { "   " }, accent),
            Span::styled(format!("{:>8}  ", proc.pid), value),
            Span::styled(
                format!("{name:<name_width$}"),
                match (ours, proc.name.is_some()) {
                    (true, _) => accent,
                    (false, true) => value,
                    (false, false) => muted,
                },
            ),
            Span::styled(format!("  {:<4} ", proc.kind.code()), muted),
            Span::styled(format!("{:>3}  ", proc.gpu), value),
            Span::styled(format!("{memory:>10}"), value),
        ])
    }
}

impl Panel for ProcessTable {
    fn id(&self) -> &'static str {
        "gpu.processes"
    }

    fn needs(&self) -> &[&'static Metric] {
        NEEDS
    }

    fn needs_facts(&self) -> Vec<TypeId> {
        vec![TypeId::of::<GpuProcs>()]
    }

    fn place(&self) -> Place {
        Place::full(Page::GPU, 70, 4)
    }

    fn rows(&self, _cx: &Cx<'_>) -> Rows {
        Rows::Fill(4)
    }

    fn render(&self, cx: &Cx<'_>, area: Rect, buf: &mut Buffer) {
        let procs = cx.store.fact::<GpuProcs>().map_or(&[][..], |p| &p.0);
        let title = Line::styled(format!(" PROCESSES · {} ", procs.len()), bold(cx));
        let inner = PanelFrame::new(title).render(cx, area, buf);
        if inner.height == 0 {
            return;
        }
        let muted = cx.theme.role(Role::Muted);
        let name_width = usize::from(inner.width)
            .saturating_sub(TABLE_FIXED)
            .clamp(4, 40);
        let header = format!(
            "   {:>8}  {:<name_width$}  {:<4} {:>3}  {:>10}",
            "PID", "NAME", "TYPE", "GPU", "MEMORY"
        );
        buf.set_stringn(inner.x, inner.y, header, usize::from(inner.width), muted);
        if procs.is_empty() {
            if inner.height > 1 {
                let line = "   no processes are using the GPUs";
                buf.set_stringn(inner.x, inner.y + 1, line, usize::from(inner.width), muted);
            }
            return;
        }
        let rows = usize::from(inner.height - 1);
        let last_start = procs.len().saturating_sub(rows);
        let start = self.scroll.get().min(last_start);
        self.scroll.set(start);
        for (y, proc) in (inner.y + 1..inner.bottom()).zip(procs.iter().skip(start)) {
            buf.set_line(
                inner.x,
                y,
                &ProcessTable::row(cx, proc, name_width),
                inner.width,
            );
        }
        if start + rows < procs.len() {
            let more = format!(" +{} more ", procs.len() - start - rows);
            let width = u16::try_from(more.chars().count()).unwrap_or(0);
            let x = area.right().saturating_sub(width + 2);
            buf.set_stringn(x, area.bottom() - 1, more, usize::from(width), muted);
        }
    }

    fn summary(&self, cx: &Cx<'_>) -> Vec<Line<'static>> {
        let procs = cx.store.fact::<GpuProcs>().map_or(&[][..], |p| &p.0);
        procs
            .iter()
            .take(3)
            .map(|p| ProcessTable::row(cx, p, 16))
            .collect()
    }

    fn keys(&self) -> &[KeyHint] {
        TABLE_KEYS
    }

    fn focusable(&self, _store: &Store) -> bool {
        true
    }

    fn on_key(&mut self, key: KeyEvent, _ui: &mut UiState, _store: &Store) -> bool {
        let scroll = self.scroll.get();
        match key.code {
            KeyCode::Up => self.scroll.set(scroll.saturating_sub(1)),
            KeyCode::Down => self.scroll.set(scroll.saturating_add(1)),
            _ => return false,
        }
        true
    }

    fn visible(&self, store: &Store) -> bool {
        store.fact::<GpuProcs>().is_some()
    }
}
