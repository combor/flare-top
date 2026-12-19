//! The Server page: requests, latency, engine, KV cache, prefix and host
//! caches, offload, engram and the Flare process. Each panel hides until its
//! metrics appear, so an older Flare shows what it has.

use std::any::TypeId;

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier, Style},
    text::Line,
};

use crate::{
    model::{
        alarm::Severity,
        fmt,
        metric::{Instance, Metric},
        store::Store,
    },
    ui::{
        frame::PanelFrame,
        panel::{Cx, Page, Panel, Place, Rows},
        panels::{Item, ItemStyle, PlotPanel, PlotSeries, items_line},
        theme::{Hue, Role},
        widgets::splitbar::{self, Part},
    },
};

use super::{
    alarms,
    metrics::{
        ACTIVE_REQUESTS, ADMISSION_REJECTIONS, CACHE_LOOKUPS, CACHE_REUSED_TOKENS,
        CACHED_KV_PAGES_IDLE, CACHED_KV_PAGES_PINNED, CACHED_KV_TOKENS, DEVICE_KV_PAGES,
        END_TO_END, ENGINE_BUSY, ENGRAM_BYTES, ENGRAM_CAPACITY_ROWS, ENGRAM_DISK_BYTES,
        ENGRAM_HIT_RATE, ENGRAM_OUTCOMES, ENGRAM_RESIDENT_ROWS, EXECUTIONS, FIRST_RESPONSE_MEDIAN,
        FIRST_RESPONSE_SAMPLES, FLARE_CPU, FREE_DEVICE_KV_PAGES, FREE_HOST_KV_PAGES,
        FREE_KV_TOKENS, FREE_REQUEST_SLOTS, GENERATED_LAST_MINUTE, HOST_CACHE_BYTES_IN,
        HOST_CACHE_BYTES_OUT, HOST_CACHE_DISK_BYTES, HOST_CACHE_FETCH_FAILED,
        HOST_CACHE_MEMORY_BYTES, HOST_CACHE_STORE_FAILED, HOST_HIT_RATE, HOST_KV_PAGES,
        HTTP_CAPACITY, HTTP_INFLIGHT, HTTP_REQUESTS, INTER_TOKEN, KV_PAGE_TOKENS, KV_USAGE,
        OFFLOAD_CANCELED, OFFLOAD_DEVICE_POOL, OFFLOAD_DISK_TO_DEV, OFFLOAD_DISK_TO_HOST,
        OFFLOAD_HOST_POOL, OFFLOAD_HOST_TO_DEV, OFFLOAD_LAST_ERROR, OFFLOAD_REJECTED,
        OFFLOAD_SUBMITTED, PARKED_REQUESTS, PENDING_REQUESTS, PER_OUTPUT_TOKEN, PREEMPTIONS,
        PREFIX_HIT_RATE, PROCESS_FDS, PROCESS_RSS, QUEUE_TIME, REQUEST_KV_PAGES, REQUESTS_ADMITTED,
        REQUESTS_CANCELLED, REQUESTS_COMPLETED, REQUESTS_FAILED, REQUESTS_FINISHED,
        RESERVED_KV_PAGES, RETIRING_SLOTS, STEP_TIME, SWAPPED_REQUESTS, TIME_TO_FIRST_TOKEN,
        TOTAL_KV_PAGES, TOTAL_KV_TOKENS,
    },
    source::ModelInfo,
};

/// Every Server page panel, in page order.
pub fn panels() -> Vec<Box<dyn Panel>> {
    let one = |metric, hue| {
        vec![PlotSeries {
            metric,
            hue,
            unit: "",
        }]
    };
    let page = |order, keep| Place::half(Page::SERVER, order, keep);
    vec![
        Box::new(Requests),
        Box::new(Latency),
        Box::new(
            PlotPanel::new("flare.engine", one(&ENGINE_BUSY, Hue::Green), page(30, 6))
                .format(percent)
                .floor(100.0)
                .footer(engine, 1),
        ),
        Box::new(KvBar),
        Box::new(
            PlotPanel::new(
                "flare.prefix",
                one(&PREFIX_HIT_RATE, Hue::Cyan),
                page(50, 5),
            )
            .format(percent)
            .floor(100.0)
            .footer(prefix_cache, 1),
        ),
        Box::new(
            PlotPanel::new(
                "flare.host_cache",
                vec![
                    PlotSeries {
                        metric: &HOST_CACHE_BYTES_IN,
                        hue: Hue::Cyan,
                        unit: "",
                    },
                    PlotSeries {
                        metric: &HOST_CACHE_BYTES_OUT,
                        hue: Hue::Purple,
                        unit: "",
                    },
                ],
                page(60, 4),
            )
            .title("HOST CACHE")
            .format(fmt::byte_rate)
            .footer(host_cache, 1)
            .alarms(&[alarms::HOST_CACHE_FAILED]),
        ),
        Box::new(
            PlotPanel::new(
                "flare.offload",
                one(&OFFLOAD_HOST_TO_DEV, Hue::Purple),
                page(70, 3),
            )
            .format(fmt::byte_rate)
            .footer(offload, 2)
            .alarms(alarms::OFFLOAD_ALARMS),
        ),
        Box::new(
            PlotPanel::new(
                "flare.engram",
                one(&ENGRAM_HIT_RATE, Hue::Gold),
                page(80, 2),
            )
            .format(percent)
            .floor(100.0)
            .footer(engram, 1),
        ),
        Box::new(
            PlotPanel::new("flare.process", one(&FLARE_CPU, Hue::Green), page(90, 4))
                .format(percent)
                .floor(100.0)
                .footer(process, 1),
        ),
    ]
}

fn percent(value: f64) -> String {
    format!("{value:.0}%")
}

fn per_second(value: f64) -> String {
    format!("{}/s", fmt::sig3(value))
}

fn tokens(value: f64) -> String {
    format!("{} tok", fmt::sig3(value))
}

fn count(store: &Store, metric: &Metric) -> String {
    fmt::known(store.total(metric), fmt::count)
}

/// The change over the last minute, as a count.
fn recent(store: &Store, metric: &Metric) -> String {
    fmt::known(store.recent(metric), fmt::count)
}

/// `level` when the metric rose over the last minute, else quiet.
fn rose(store: &Store, metric: &Metric, level: Severity) -> Severity {
    if store.recent(metric).is_some_and(|d| d > 0.0) {
        level
    } else {
        Severity::Quiet
    }
}

fn bold(cx: &Cx<'_>) -> Style {
    cx.theme.role(Role::Text).add_modifier(Modifier::BOLD)
}

/// The style and glyph of a bar's empty cells in this look.
fn track(cx: &Cx<'_>) -> (Style, &'static str) {
    let glyph = if cx.theme.track_is_glyph() {
        cx.glyphs.track
    } else {
        " "
    };
    (cx.theme.role(Role::Track), glyph)
}

/// The current instances of a labelled counter as `(label, value)`, sorted by
/// label with `_` read as a space: the last minute's change when `recent`
/// (unknown until two scrapes span some time), else the total.
fn by_label(store: &Store, metric: &Metric, recent: bool) -> Vec<(String, Option<f64>)> {
    let mut values: Vec<(String, Option<f64>)> = store
        .instances(metric)
        .filter_map(|instance| {
            let Instance::Label(label) = instance else {
                return None;
            };
            let total = store.total_at(metric, instance)?;
            let value = if recent {
                store.recent_at(metric, instance)
            } else {
                Some(total)
            };
            Some((label.replace('_', " "), value))
        })
        .collect();
    values.sort_by(|a, b| a.0.cmp(&b.0));
    values
}

/// `stop 1200 · length 125`: largest first, zeros left out.
fn largest_first(values: Vec<(String, Option<f64>)>) -> String {
    let mut values: Vec<(String, f64)> = values
        .into_iter()
        .filter_map(|(label, v)| Some((label, v.filter(|v| *v > 0.0)?)))
        .collect();
    values.sort_by(|a, b| b.1.total_cmp(&a.1));
    let parts: Vec<String> = values
        .iter()
        .map(|(label, v)| format!("{label} {}", fmt::count(*v)))
        .collect();
    parts.join(" · ")
}

/// Lines of items in a frame's inner area, the first one bright.
fn draw_lines(cx: &Cx<'_>, inner: Rect, buf: &mut Buffer, lines: &[Vec<Item>]) {
    for (y, items) in (inner.y..inner.bottom()).zip(lines) {
        let line = items_line(items, ItemStyle::of(cx.theme), usize::from(inner.width));
        buf.set_line(inner.x, y, &line, inner.width);
    }
}

fn summary_lines(cx: &Cx<'_>, lines: &[Vec<Item>]) -> Vec<Line<'static>> {
    lines
        .iter()
        .map(|items| items_line(items, ItemStyle::of(cx.theme), usize::from(cx.width)))
        .collect()
}

/// Slots, queues, totals, the last minute's failures and rejections, finish
/// reasons and HTTP traffic.
pub struct Requests;

impl Requests {
    /// Active requests and the slot total; the total is an estimate (active
    /// plus free) when `/v1/models` gave no `max_concurrency`.
    fn slots(store: &Store) -> Option<(f64, f64, bool)> {
        let active = store.latest(&ACTIVE_REQUESTS)?;
        match store.fact::<ModelInfo>().and_then(|m| m.max_concurrency) {
            Some(total) => Some((active, total as f64, false)),
            None => Some((active, active + store.latest(&FREE_REQUEST_SLOTS)?, true)),
        }
    }

    fn lines(store: &Store) -> Vec<Vec<Item>> {
        let mut lines = Vec::new();

        let mut slots = Vec::new();
        if let Some((active, total, estimate)) = Requests::slots(store) {
            let total = format!("{}{}", if estimate { "≈" } else { "" }, fmt::count(total));
            slots.push(Item::new(
                "SLOTS",
                format!("{} / {total} active", fmt::count(active)),
            ));
        }
        if store.has(&PENDING_REQUESTS) {
            let stuck = store.worst(&[alarms::QUEUE_STUCK]);
            slots.push(Item::new("QUEUED", count(store, &PENDING_REQUESTS)).tone(stuck));
        }
        if store.has(&PARKED_REQUESTS) {
            slots.push(Item::new("PARKED", count(store, &PARKED_REQUESTS)));
        }
        if let (Some(item), true) = (slots.last_mut(), store.has(&SWAPPED_REQUESTS)) {
            item.note = Some(format!("({} swapped)", count(store, &SWAPPED_REQUESTS)));
        }
        if store.has(&RETIRING_SLOTS) {
            slots.push(Item::new("RETIRING", count(store, &RETIRING_SLOTS)));
        }
        if store.has(&HTTP_INFLIGHT) {
            let capacity = fmt::known(store.latest(&HTTP_CAPACITY), fmt::count);
            slots.push(Item::new(
                "HTTP",
                format!("{} / {capacity} in flight", count(store, &HTTP_INFLIGHT)),
            ));
        }
        lines.push(slots);

        let mut totals = Vec::new();
        for (metric, label) in [
            (&REQUESTS_ADMITTED, "ADMITTED"),
            (&REQUESTS_COMPLETED, "COMPLETE"),
        ] {
            if store.has(metric) {
                totals.push(Item::new(label, count(store, metric)));
            }
        }
        if let Some(tokens) = store.latest(&GENERATED_LAST_MINUTE) {
            totals.push(Item::new(
                "GENERATED",
                format!("{} tok last minute", fmt::sig3(tokens)),
            ));
        }
        if let Some(median) = store.latest(&FIRST_RESPONSE_MEDIAN) {
            let item = match store.latest(&FIRST_RESPONSE_SAMPLES) {
                Some(n) => Item::noted(
                    "1ST RESP",
                    fmt::latency(median),
                    format!("(median of {})", fmt::count(n)),
                ),
                None => Item::new("1ST RESP", fmt::latency(median)),
            };
            totals.push(item);
        }
        lines.push(totals);

        let mut trouble = vec![Item::new("IN 60 s", String::new())];
        for (metric, label, level) in [
            (&REQUESTS_FAILED, "FAILED", Severity::Alert),
            (&REQUESTS_CANCELLED, "CANCELLED", Severity::Notice),
            (&PREEMPTIONS, "PREEMPTED", Severity::Notice),
        ] {
            if store.has(metric) {
                let item = Item::noted(
                    label,
                    recent(store, metric),
                    format!("({} since start)", count(store, metric)),
                );
                trouble.push(item.tone(rose(store, metric, level)));
            }
        }
        if trouble.len() > 1 {
            lines.push(trouble);
        }

        if store.has(&ADMISSION_REJECTIONS) {
            // One item per reason, so a narrow window loses the last ones, not all.
            let mut rejected = vec![Item::new("REJECTED IN 60 s", String::new())];
            for (reason, v) in by_label(store, &ADMISSION_REJECTIONS, true) {
                let tone = if v.is_some_and(|v| v > 0.0) {
                    Severity::Notice
                } else {
                    Severity::Quiet
                };
                let item = Item::new("", format!("{reason} {}", fmt::known(v, fmt::count)));
                rejected.push(item.tone(tone));
            }
            let total: f64 = by_label(store, &ADMISSION_REJECTIONS, false)
                .iter()
                .filter_map(|(_, v)| *v)
                .sum();
            rejected.push(Item::new("SINCE START", fmt::count(total)));
            lines.push(rejected);
        }

        let mut traffic = Vec::new();
        for (metric, label) in [(&REQUESTS_FINISHED, "FINISHED"), (&HTTP_REQUESTS, "BY API")] {
            let parts = largest_first(by_label(store, metric, false));
            if !parts.is_empty() {
                traffic.push(Item::new(label, parts));
            }
        }
        if !traffic.is_empty() {
            lines.push(traffic);
        }
        lines.retain(|items| !items.is_empty());
        lines
    }
}

/// Width of the slots bar.
const SLOTS_BAR: u16 = 16;

impl Panel for Requests {
    fn id(&self) -> &'static str {
        "flare.requests"
    }

    fn needs(&self) -> &[&'static Metric] {
        &[
            &ACTIVE_REQUESTS,
            &PENDING_REQUESTS,
            &PARKED_REQUESTS,
            &REQUESTS_ADMITTED,
            &HTTP_INFLIGHT,
        ]
    }

    fn needs_facts(&self) -> Vec<TypeId> {
        vec![TypeId::of::<ModelInfo>()]
    }

    fn place(&self) -> Place {
        Place::full(Page::SERVER, 10, 9)
    }

    fn severity(&self, cx: &Cx<'_>) -> Severity {
        cx.store.worst(alarms::REQUEST_ALARMS)
    }

    fn rows(&self, cx: &Cx<'_>) -> Rows {
        let lines = Requests::lines(cx.store).len();
        Rows::Fixed(u16::try_from(lines).unwrap_or(0) + 2)
    }

    fn render(&self, cx: &Cx<'_>, area: Rect, buf: &mut Buffer) {
        let inner = PanelFrame::new(Line::styled(" REQUESTS ", bold(cx))).render(cx, area, buf);
        let mut lines = Requests::lines(cx.store);
        let slots = Requests::slots(cx.store);
        let has_bar = lines
            .first()
            .and_then(|l| l.first())
            .is_some_and(|i| i.label == "SLOTS");
        if let (Some((active, total, _)), true, true) =
            (slots, has_bar, inner.width > SLOTS_BAR + 40)
        {
            // ` SLOTS ████░░░░ 3 / 8 active   QUEUED 0 …`: the bar sits between label and value.
            let muted = cx.theme.role(Role::Muted);
            buf.set_stringn(inner.x, inner.y, " SLOTS ", 7, muted);
            let bar = Rect::new(inner.x + 7, inner.y, SLOTS_BAR, 1);
            let fraction = if total > 0.0 { active / total } else { 0.0 };
            let (track_style, track_glyph) = track(cx);
            let fill = [Part {
                fraction,
                glyph: "█",
                style: cx.theme.hue(Hue::Green),
            }];
            splitbar::draw(bar, buf, &fill, track_style, track_glyph);
            if let Some(first) = lines.first_mut().and_then(|l| l.first_mut()) {
                first.label = "";
            }
            let rest = Rect {
                x: bar.right(),
                width: inner.right().saturating_sub(bar.right()),
                ..inner
            };
            draw_lines(cx, Rect { height: 1, ..rest }, buf, &lines[..1]);
            let below = Rect {
                y: inner.y + 1,
                height: inner.height.saturating_sub(1),
                ..inner
            };
            draw_lines(cx, below, buf, &lines[1..]);
        } else {
            draw_lines(cx, inner, buf, &lines);
        }
    }

    fn summary(&self, cx: &Cx<'_>) -> Vec<Line<'static>> {
        summary_lines(cx, &Requests::lines(cx.store))
    }
}

/// The request histograms as p50 and p95 over the last minute.
pub struct Latency;

const LATENCIES: &[&Metric] = &[
    &TIME_TO_FIRST_TOKEN,
    &INTER_TOKEN,
    &PER_OUTPUT_TOKEN,
    &END_TO_END,
    &QUEUE_TIME,
];

impl Latency {
    /// `(label, p50, p95)` for each histogram seen.
    fn rows(store: &Store) -> Vec<(&'static str, String, String)> {
        LATENCIES
            .iter()
            .filter(|m| store.has(m))
            .map(|m| {
                let q = |q| fmt::known(store.quantile(m, q), fmt::latency);
                (m.label, q(0.5), q(0.95))
            })
            .collect()
    }
}

impl Panel for Latency {
    fn id(&self) -> &'static str {
        "flare.latency"
    }

    fn needs(&self) -> &[&'static Metric] {
        LATENCIES
    }

    fn place(&self) -> Place {
        Place::half(Page::SERVER, 20, 8)
    }

    fn rows(&self, cx: &Cx<'_>) -> Rows {
        Rows::Fixed(u16::try_from(Latency::rows(cx.store).len()).unwrap_or(0) + 2)
    }

    fn render(&self, cx: &Cx<'_>, area: Rect, buf: &mut Buffer) {
        const TITLE: &str = " LATENCY  p50 / p95 · 60 s ";
        let mut frame = PanelFrame::new(Line::styled(TITLE, bold(cx)));
        if let Some(n) = cx.store.observations(&END_TO_END) {
            let label = format!(" {} requests ", fmt::count(n));
            // Only when it fits beside the title, corners included.
            if TITLE.chars().count() + label.len() + 2 <= usize::from(area.width) {
                frame = frame.top_right(Line::styled(label, cx.theme.role(Role::Muted)));
            }
        }
        let inner = frame.render(cx, area, buf);
        let (muted, value) = (cx.theme.role(Role::Muted), cx.theme.role(Role::Text));
        let width = usize::from(inner.width);
        for (y, (label, p50, p95)) in (inner.y..inner.bottom()).zip(Latency::rows(cx.store)) {
            let x = buf
                .set_stringn(inner.x, y, format!(" {label:<12}"), width, muted)
                .0;
            let left = width.saturating_sub(usize::from(x - inner.x));
            buf.set_stringn(x, y, format!("{p50:>9} / {p95}"), left, value);
        }
    }

    fn summary(&self, cx: &Cx<'_>) -> Vec<Line<'static>> {
        let lines: Vec<Vec<Item>> = Latency::rows(cx.store)
            .into_iter()
            .map(|(label, p50, p95)| vec![Item::new(label, format!("p50 {p50} / p95 {p95}"))])
            .collect();
        summary_lines(cx, &lines)
    }
}

/// The KV cache as a bar of in use, cached and free, with the figures and,
/// when Flare reports pages, the GPU and host tiers.
pub struct KvBar;

impl KvBar {
    /// The share in use, and whether it is an estimate: request plus reserved
    /// pages over all pages, else Flare's usage ratio, else what is neither
    /// cached nor free.
    pub(crate) fn in_use(store: &Store) -> Option<(f64, bool)> {
        let pages = (
            store.latest(&REQUEST_KV_PAGES),
            store.latest(&RESERVED_KV_PAGES),
            store.latest(&TOTAL_KV_PAGES),
        );
        if let (Some(request), Some(reserved), Some(total)) = pages
            && total > 0.0
        {
            return Some(((request + reserved) / total, false));
        }
        if let Some(ratio) = store.latest(&KV_USAGE) {
            return Some((ratio, false));
        }
        let total = store.latest(&TOTAL_KV_TOKENS).filter(|t| *t > 0.0)?;
        let cached = store.latest(&CACHED_KV_TOKENS)?;
        let free = store.latest(&FREE_KV_TOKENS)?;
        Some(((total - cached - free).max(0.0) / total, true))
    }

    fn lines(store: &Store) -> Vec<Vec<Item>> {
        let latest = |m: &Metric| store.latest(m);
        let mut figures = Vec::new();
        let total = latest(&TOTAL_KV_TOKENS);
        if let (Some((share, estimate)), Some(total)) = (KvBar::in_use(store), total) {
            let mark = if estimate { "≈" } else { "" };
            let item = Item::new("IN USE", format!("{mark}{}", tokens(share * total)));
            figures.push(item.tone(store.worst(&[alarms::KV_HIGH])));
        }
        if let Some(cached) = latest(&CACHED_KV_TOKENS) {
            let item = match (
                latest(&CACHED_KV_PAGES_PINNED),
                latest(&CACHED_KV_PAGES_IDLE),
            ) {
                (Some(pinned), Some(idle)) => Item::noted(
                    "CACHED",
                    tokens(cached),
                    format!(
                        "({} pinned · {} idle pages)",
                        fmt::count(pinned),
                        fmt::count(idle)
                    ),
                ),
                _ => Item::new("CACHED", tokens(cached)),
            };
            figures.push(item);
        }
        if let Some(free) = latest(&FREE_KV_TOKENS) {
            figures.push(Item::new("FREE", tokens(free)));
        }
        if let Some(total) = total {
            figures.push(Item::new("TOTAL", tokens(total)));
        }
        let mut tiers = Vec::new();
        let tier = |free: &Metric, all: &Metric| {
            Some(format!(
                "{} / {} pages free",
                fmt::count(latest(free)?),
                fmt::count(latest(all)?)
            ))
        };
        if let Some(text) = tier(&FREE_DEVICE_KV_PAGES, &DEVICE_KV_PAGES) {
            tiers.push(Item::new("GPU", text));
        }
        if let (Some(text), true) = (
            tier(&FREE_HOST_KV_PAGES, &HOST_KV_PAGES),
            latest(&HOST_KV_PAGES).is_some_and(|p| p > 0.0),
        ) {
            tiers.push(Item::new("RAM", text));
        }
        if let (Some(page), false) = (latest(&KV_PAGE_TOKENS), tiers.is_empty()) {
            tiers.push(Item::new("PAGE", tokens(page)));
        }
        let mut lines = vec![figures, tiers];
        lines.retain(|items| !items.is_empty());
        lines
    }
}

impl Panel for KvBar {
    fn id(&self) -> &'static str {
        "flare.kv"
    }

    fn needs(&self) -> &[&'static Metric] {
        &[&TOTAL_KV_TOKENS]
    }

    fn place(&self) -> Place {
        Place::full(Page::SERVER, 40, 8)
    }

    fn severity(&self, cx: &Cx<'_>) -> Severity {
        cx.store.worst(&[alarms::KV_HIGH])
    }

    fn rows(&self, cx: &Cx<'_>) -> Rows {
        Rows::Fixed(u16::try_from(KvBar::lines(cx.store).len()).unwrap_or(0) + 3)
    }

    fn render(&self, cx: &Cx<'_>, area: Rect, buf: &mut Buffer) {
        let in_use = KvBar::in_use(cx.store);
        let title = match in_use {
            Some((share, estimate)) => format!(
                " KV CACHE  {}{} in use ",
                if estimate { "≈" } else { "" },
                percent(share * 100.0)
            ),
            None => " KV CACHE ".to_owned(),
        };
        let inner = PanelFrame::new(Line::styled(title, bold(cx))).render(cx, area, buf);
        if inner.height == 0 || inner.width < 3 {
            return;
        }
        let total = cx.store.latest(&TOTAL_KV_TOKENS).filter(|t| *t > 0.0);
        let share = |m: &Metric| match (cx.store.latest(m), total) {
            (Some(v), Some(t)) => v / t,
            _ => 0.0,
        };
        let parts = [
            Part {
                fraction: in_use.map_or(0.0, |(s, _)| s),
                glyph: "█",
                style: cx.theme.hue(Hue::Cyan),
            },
            Part {
                fraction: share(&CACHED_KV_TOKENS),
                glyph: "▒",
                style: cx.theme.hue(Hue::Purple),
            },
        ];
        let (track_style, _) = track(cx);
        let bar = Rect::new(inner.x + 1, inner.y, inner.width - 2, 1);
        let free_glyph = if cx.theme.track_is_glyph() {
            "░"
        } else {
            " "
        };
        splitbar::draw(bar, buf, &parts, track_style, free_glyph);
        let below = Rect {
            y: inner.y + 1,
            height: inner.height - 1,
            ..inner
        };
        draw_lines(cx, below, buf, &KvBar::lines(cx.store));
    }

    fn summary(&self, cx: &Cx<'_>) -> Vec<Line<'static>> {
        summary_lines(cx, &KvBar::lines(cx.store))
    }
}

/// `STEP 21.7 ms   STEPS 37.8/s`.
fn engine(store: &Store) -> Vec<Vec<Item>> {
    vec![vec![
        Item::new("STEP", fmt::known(store.latest(&STEP_TIME), fmt::latency)),
        Item::new("STEPS", fmt::known(store.latest(&EXECUTIONS), per_second)),
    ]]
}

/// `REUSED 42.0 tok/s   LOOKUPS 3.00/s`.
fn prefix_cache(store: &Store) -> Vec<Vec<Item>> {
    vec![vec![
        Item::new(
            "REUSED",
            fmt::known(store.latest(&CACHE_REUSED_TOKENS), |v| {
                format!("{v:.0} tok/s")
            }),
        ),
        Item::new(
            "LOOKUPS",
            fmt::known(store.latest(&CACHE_LOOKUPS), per_second),
        ),
    ]]
}

/// `HITS 60%   MEMORY 12.4 GiB   DISK 118 GiB   FAILED IN 60 s 0 stores · 0 fetches`.
fn host_cache(store: &Store) -> Vec<Vec<Item>> {
    let mut items = vec![Item::new(
        "HITS",
        fmt::known(store.latest(&HOST_HIT_RATE), percent),
    )];
    for (metric, label) in [
        (&HOST_CACHE_MEMORY_BYTES, "MEMORY"),
        (&HOST_CACHE_DISK_BYTES, "DISK"),
    ] {
        if store.has(metric) {
            items.push(Item::new(
                label,
                fmt::known(store.latest(metric), fmt::bytes),
            ));
        }
    }
    if store.has(&HOST_CACHE_STORE_FAILED) {
        let item = Item::new(
            "FAILED IN 60 s",
            format!(
                "{} stores · {} fetches",
                recent(store, &HOST_CACHE_STORE_FAILED),
                recent(store, &HOST_CACHE_FETCH_FAILED)
            ),
        );
        items.push(item.tone(store.worst(&[alarms::HOST_CACHE_FAILED])));
    }
    vec![items]
}

/// Disk rates and pools, then commands, rejections and the latched error.
fn offload(store: &Store) -> Vec<Vec<Item>> {
    let rate = |m: &Metric| fmt::known(store.latest(m), fmt::byte_rate);
    let bytes = |m: &Metric| fmt::known(store.latest(m), fmt::bytes);
    let first = vec![
        Item::new("DISK→RAM", rate(&OFFLOAD_DISK_TO_HOST)),
        Item::new("DISK→GPU", rate(&OFFLOAD_DISK_TO_DEV)),
        Item::new(
            "POOLS",
            format!(
                "{} GPU · {} RAM",
                bytes(&OFFLOAD_DEVICE_POOL),
                bytes(&OFFLOAD_HOST_POOL)
            ),
        ),
    ];
    // The latched error first: when the line is too narrow, the rest gives way.
    let second = vec![
        Item::new(
            "LAST ERROR",
            fmt::known(store.latest(&OFFLOAD_LAST_ERROR), transfer_error),
        )
        .tone(store.worst(&[alarms::OFFLOAD_FATAL, alarms::OFFLOAD_ERROR])),
        Item::new(
            "IN 60 s",
            format!(
                "{} rejected · {} canceled",
                recent(store, &OFFLOAD_REJECTED),
                recent(store, &OFFLOAD_CANCELED)
            ),
        )
        .tone(rose(store, &OFFLOAD_REJECTED, Severity::Alert).max(rose(
            store,
            &OFFLOAD_CANCELED,
            Severity::Notice,
        ))),
        Item::new(
            "COMMANDS",
            fmt::known(store.latest(&OFFLOAD_SUBMITTED), per_second),
        ),
    ];
    vec![first, second]
}

/// `FILL 60% (1.20M of 2.00M rows)   CACHE 12.0 GiB   DISK 120 MB/s   GATHERS cache 90% · ram 10%`.
fn engram(store: &Store) -> Vec<Vec<Item>> {
    let mut items = Vec::new();
    if let (Some(rows), Some(capacity)) = (
        store.latest(&ENGRAM_RESIDENT_ROWS),
        store.latest(&ENGRAM_CAPACITY_ROWS).filter(|c| *c > 0.0),
    ) {
        items.push(Item::noted(
            "FILL",
            percent(rows / capacity * 100.0),
            format!("({} of {} rows)", fmt::sig3(rows), fmt::sig3(capacity)),
        ));
    }
    items.push(Item::new(
        "CACHE",
        fmt::known(store.latest(&ENGRAM_BYTES), fmt::bytes),
    ));
    items.push(Item::new(
        "DISK",
        fmt::known(store.latest(&ENGRAM_DISK_BYTES), fmt::byte_rate),
    ));
    let outcomes: Vec<(String, f64)> = by_label(store, &ENGRAM_OUTCOMES, true)
        .into_iter()
        .filter_map(|(outcome, v)| Some((outcome, v?)))
        .collect();
    let all: f64 = outcomes.iter().map(|(_, v)| v).sum();
    if all > 0.0 {
        let mut shares = outcomes;
        shares.retain(|(_, v)| *v > 0.0);
        shares.sort_by(|a, b| b.1.total_cmp(&a.1));
        let parts: Vec<String> = shares
            .iter()
            .map(|(outcome, v)| format!("{outcome} {}", percent(v / all * 100.0)))
            .collect();
        items.push(Item::new("GATHERS", parts.join(" · ")));
    }
    vec![items]
}

/// `RSS 12.4 GiB   OPEN FILES 312`.
fn process(store: &Store) -> Vec<Vec<Item>> {
    vec![vec![
        Item::new("RSS", fmt::known(store.latest(&PROCESS_RSS), fmt::bytes)),
        Item::new(
            "OPEN FILES",
            fmt::known(store.latest(&PROCESS_FDS), fmt::count),
        ),
    ]]
}

/// What `flare_async_transfer_last_error` means. Flare stores only non-zero
/// codes and keeps the latest until it restarts; 9 to 11 are fatal.
pub fn transfer_error(code: f64) -> String {
    let name = match code as u32 {
        0 => return "none".to_owned(),
        1 => "invalid opcode",
        2 => "invalid priority",
        3 => "extent out of range",
        4 => "completion slot out of range",
        5 => "unaligned",
        6 => "host range out of bounds",
        7 => "device range out of bounds",
        8 => "length mismatch",
        9 => "I/O failure",
        10 => "CUDA failure",
        11 => "ring overrun",
        12 => "invalid signal value",
        _ => "unknown code",
    };
    let fatal = if (9.0..=11.0).contains(&code) {
        "fatal, "
    } else {
        ""
    };
    format!("{code:.0} {name} ({fatal}latched since start)")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transfer_errors_say_what_they_mean() {
        assert_eq!(transfer_error(0.0), "none");
        assert_eq!(transfer_error(5.0), "5 unaligned (latched since start)");
        assert_eq!(
            transfer_error(10.0),
            "10 CUDA failure (fatal, latched since start)"
        );
        assert_eq!(
            transfer_error(99.0),
            "99 unknown code (latched since start)"
        );
    }
}
