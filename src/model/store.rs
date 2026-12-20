//! The store: every figure, owned by the UI thread. Panels only ever read it.
//!
//! Counters become per-second rates over a baseline window. A restart (a boot
//! id change, or a raw counter going backwards) clears that source's
//! baselines and leaves a gap in its series; history is kept. A silence longer
//! than the gap limit also restarts the baselines, so no rate averages across
//! a hole. Figures keep their last values through a short outage and read as
//! unknown after the gap limit.
//!
//! Counters also keep their raw totals for the last minute, for changes over
//! that minute ("3 rejected in 60 s"), and histograms keep their cumulative
//! buckets for the same minute, for quantiles.

use std::{
    any::{Any, TypeId},
    collections::{HashMap, HashSet, VecDeque},
    time::{Duration, Instant},
};

use super::{
    alarm::{Alarm, Severity},
    batch::{Histogram, Parts, Reading, SourceEvent},
    derived::{Derived, Window},
    metric::{Agg, Instance, Kind, Metric},
    series::Series,
    source::SourceError,
};

/// The rate window is `max(2 s, 2 x interval)`; the baseline is the oldest
/// sample within 1.25 times that of the newest.
const WINDOW_SLACK: f64 = 1.25;

/// How far back `recent` changes and quantiles look (longer only when the
/// rate window is).
pub const RECENT: Duration = Duration::from_secs(60);

/// A source's state as the store last saw it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Health {
    /// Nothing heard yet.
    Pending,
    /// The last poll succeeded.
    Ok {
        /// When the last good sample was taken.
        at: Instant,
        /// How long that poll took.
        latency: Duration,
    },
    /// The last poll failed.
    Failing {
        /// When the failures started.
        since: Instant,
        /// The last good sample, if any.
        last_ok: Option<Instant>,
        /// The latest error.
        error: SourceError,
    },
}

struct Entry {
    source: &'static str,
    kind: Kind,
    /// Gauge values or counter rates; NaN is a gap.
    series: Series,
    /// The current figure: gauge value or counter rate. Kept through failures.
    value: Option<f64>,
    /// The latest gauge value or raw counter total.
    total: Option<f64>,
    /// Counters: raw totals of the last `RECENT` (or rate window, if longer).
    raw: VecDeque<(Instant, f64)>,
    /// The source poll that last carried this entry.
    seq: u64,
}

struct Hist {
    source: &'static str,
    seq: u64,
    bounds: Vec<f64>,
    /// Cumulative counts of the last `RECENT`, oldest first.
    samples: VecDeque<(Instant, Vec<f64>)>,
}

#[derive(Default)]
struct SourceState {
    health: Option<Health>,
    seq: u64,
    boot: Option<u64>,
    last_ok: Option<Instant>,
    restarted: Option<Instant>,
}

#[derive(Default)]
struct AlarmState {
    streak: u8,
    active: bool,
    last_true: Option<Instant>,
}

/// Every figure, rate, fact and source health.
pub struct Store {
    window: Duration,
    recent: Duration,
    gap: Duration,
    /// The latest time an event or `advance` brought; `None` before the first.
    /// Never read from the wall clock, so samples stamped before the store
    /// was made (the demo's history) are as fresh as their timestamps say.
    now: Option<Instant>,
    entries: HashMap<(&'static str, Instance), Entry>,
    hists: HashMap<&'static str, Hist>,
    /// The source each metric id comes from.
    owners: HashMap<&'static str, &'static str>,
    seen: HashSet<&'static str>,
    facts: HashMap<TypeId, Box<dyn Any + Send>>,
    sources: HashMap<&'static str, SourceState>,
    derived: Vec<Derived>,
    alarms: Vec<Alarm>,
    alarm_state: HashMap<(&'static str, Instance), AlarmState>,
}

impl Store {
    /// A store for sources polled every `interval`, with these derived figures and alarms.
    pub fn new(interval: Duration, derived: Vec<Derived>, alarms: Vec<Alarm>) -> Store {
        let window = (interval * 2).max(Duration::from_secs(2));
        Store {
            window,
            recent: RECENT.max(window.mul_f64(WINDOW_SLACK)),
            gap: (interval * 5).max(Duration::from_secs(10)),
            now: None,
            entries: HashMap::new(),
            hists: HashMap::new(),
            owners: HashMap::new(),
            seen: HashSet::new(),
            facts: HashMap::new(),
            sources: HashMap::new(),
            derived,
            alarms,
            alarm_state: HashMap::new(),
        }
    }

    /// Applies one poll result: health, restart and gap rules, rates, facts,
    /// derived figures and alarms.
    pub fn ingest(&mut self, event: SourceEvent) {
        let SourceEvent {
            source,
            at,
            latency,
            result,
        } = event;
        self.now = Some(self.now.map_or(at, |n| n.max(at)));
        let state = self.sources.entry(source).or_default();
        let batch = match result {
            Err(error) => {
                let since = match &state.health {
                    Some(Health::Failing { since, .. }) => *since,
                    _ => at,
                };
                state.health = Some(Health::Failing {
                    since,
                    last_ok: state.last_ok,
                    error,
                });
                self.gap_source(source, at);
                return;
            }
            Ok(batch) => batch,
        };
        let Parts {
            readings,
            histograms,
            facts,
            boot,
        } = batch.into_parts();

        let quiet = state
            .last_ok
            .is_some_and(|t| at.saturating_duration_since(t) > self.gap);
        let new_boot = matches!((state.boot, boot), (Some(old), Some(new)) if old != new);
        if boot.is_some() {
            state.boot = boot;
        }
        state.seq += 1;
        state.last_ok = Some(at);
        state.health = Some(Health::Ok { at, latency });
        let seq = state.seq;

        let restart = new_boot || self.counter_went_back(source, &readings);
        if let (true, Some(state)) = (restart, self.sources.get_mut(source)) {
            state.restarted = Some(at);
        }
        if restart || quiet {
            self.reset_source(source, at);
        }

        let mut ids = HashSet::new();
        for reading in &readings {
            ids.insert(reading.metric.id);
            self.apply(source, seq, at, reading);
        }
        for histogram in histograms {
            ids.insert(histogram.metric.id);
            self.apply_histogram(source, seq, at, histogram);
        }
        for (type_id, fact) in facts {
            self.facts.insert(type_id, fact);
        }
        self.update_derived(source, seq, at, &ids);
        self.update_alarms(Some(&ids));
    }

    /// Moves the store's clock; figures from sources silent longer than the
    /// gap limit read as unknown, and their series end with a gap.
    pub fn advance(&mut self, now: Instant) {
        let now = self.now.map_or(now, |n| n.max(now));
        self.now = Some(now);
        let quiet: Vec<&'static str> = self
            .sources
            .iter()
            .filter(|(_, s)| !self.fresh(s.last_ok) && s.last_ok.is_some())
            .map(|(name, _)| *name)
            .collect();
        for source in quiet {
            self.gap_source(source, now);
        }
        self.update_alarms(None);
    }

    /// The store's clock: the latest event or `advance`, or the wall clock
    /// before there was any.
    pub fn now(&self) -> Instant {
        self.now.unwrap_or_else(Instant::now)
    }

    /// Whether the metric was ever seen in this run.
    pub fn has(&self, metric: &Metric) -> bool {
        self.seen.contains(metric.id)
    }

    /// The gauge value or counter rate; `None` if unknown, gone from the last
    /// poll, or silent longer than the gap limit.
    pub fn latest(&self, metric: &Metric) -> Option<f64> {
        self.latest_at(metric, &Instance::Whole)
    }

    /// `latest` for one instance.
    pub fn latest_at(&self, metric: &Metric, instance: &Instance) -> Option<f64> {
        self.current(metric, instance).and_then(|e| e.value)
    }

    /// The latest gauge value or raw counter total (ledger lines), under the same rules as `latest`.
    pub fn total(&self, metric: &Metric) -> Option<f64> {
        self.total_at(metric, &Instance::Whole)
    }

    /// `total` for one instance.
    pub fn total_at(&self, metric: &Metric, instance: &Instance) -> Option<f64> {
        self.current(metric, instance).and_then(|e| e.total)
    }

    /// A counter's change over the last `RECENT`; `None` until two samples
    /// span some time, and after a restart until they do again.
    pub fn recent(&self, metric: &Metric) -> Option<f64> {
        self.recent_at(metric, &Instance::Whole)
    }

    /// `recent` for one instance.
    pub fn recent_at(&self, metric: &Metric, instance: &Instance) -> Option<f64> {
        let entry = self.current(metric, instance)?;
        let &(newest, last) = entry.raw.back()?;
        let (start, first) = baseline(&entry.raw, self.recent)?;
        (start < newest).then_some(last - first)
    }

    /// The `q` quantile (0 to 1) of a histogram's observations over the last
    /// `RECENT`, in the unit of its bounds; `None` without observations.
    pub fn quantile(&self, metric: &Metric, q: f64) -> Option<f64> {
        let (bounds, delta) = self.bucket_delta(metric)?;
        bucket_quantile(bounds, &delta, q)
    }

    /// How many observations a histogram gained over the last `RECENT`.
    pub fn observations(&self, metric: &Metric) -> Option<f64> {
        self.bucket_delta(metric)?.1.last().copied()
    }

    /// How far back `recent` and `quantile` look.
    pub fn recent_window(&self) -> Duration {
        self.recent
    }

    /// The history of a metric's values or rates.
    pub fn series(&self, metric: &Metric) -> Option<&Series> {
        self.series_at(metric, &Instance::Whole)
    }

    /// `series` for one instance.
    pub fn series_at(&self, metric: &Metric, instance: &Instance) -> Option<&Series> {
        self.entries
            .get(&(metric.id, instance.clone()))
            .map(|e| &e.series)
    }

    /// The instances seen for a metric.
    pub fn instances(&self, metric: &Metric) -> impl Iterator<Item = &Instance> {
        let id = metric.id;
        self.entries
            .keys()
            .filter(move |(k, _)| *k == id)
            .map(|(_, i)| i)
    }

    /// The latest fact of type `T`.
    pub fn fact<T: Any>(&self) -> Option<&T> {
        self.facts
            .get(&TypeId::of::<T>())
            .and_then(|f| f.downcast_ref::<T>())
    }

    /// Whether an alarm is raised for an instance (debounced).
    pub fn active(&self, alarm: &str, instance: &Instance) -> bool {
        self.alarm_state
            .iter()
            .any(|((name, i), state)| *name == alarm && i == instance && state.active)
    }

    /// A source's health; `Pending` until it is first heard.
    pub fn health(&self, source: &str) -> Health {
        self.sources
            .get(source)
            .and_then(|s| s.health.clone())
            .unwrap_or(Health::Pending)
    }

    /// When the source last restarted, if it did.
    pub fn restarted(&self, source: &str) -> Option<Instant> {
        self.sources.get(source).and_then(|s| s.restarted)
    }

    /// Time since the source of `metric` (any instance, histograms and derived
    /// figures included) last answered.
    pub fn age(&self, metric: &Metric) -> Option<Duration> {
        let source = self.owners.get(metric.id)?;
        let last_ok = self.sources.get(source)?.last_ok?;
        Some(self.now?.saturating_duration_since(last_ok))
    }

    /// The worst level among the raised alarms named in `names`, for any instance.
    pub fn worst(&self, names: &[&str]) -> Severity {
        self.worst_where(names, |_| true)
    }

    /// `worst` for one instance.
    pub fn worst_at(&self, names: &[&str], instance: &Instance) -> Severity {
        self.worst_where(names, |i| i == instance)
    }

    fn worst_where(&self, names: &[&str], keep: impl Fn(&Instance) -> bool) -> Severity {
        self.alarm_state
            .iter()
            .filter(|((name, instance), state)| {
                state.active && names.contains(name) && keep(instance)
            })
            .filter_map(|((name, _), _)| self.alarms.iter().find(|a| a.name == *name))
            .map(|alarm| alarm.level)
            .max()
            .unwrap_or(Severity::Quiet)
    }

    /// Ends a pause at `at`: every series gets a gap, rate baselines start
    /// again, and staleness counts from `at` (samples that arrived during the
    /// pause were dropped, not missed).
    pub fn resume(&mut self, at: Instant) {
        self.now = Some(self.now.map_or(at, |n| n.max(at)));
        let names: Vec<&'static str> = self.sources.keys().copied().collect();
        for source in names {
            self.reset_source(source, at);
            if let Some(state) = self.sources.get_mut(source)
                && state.last_ok.is_some()
            {
                state.last_ok = Some(at);
            }
        }
    }

    /// Drops all history (`r`); rates keep their baselines.
    pub fn clear_history(&mut self) {
        for entry in self.entries.values_mut() {
            entry.series.clear();
        }
    }

    /// The rate window in use.
    pub fn rate_window(&self) -> Duration {
        self.window
    }

    fn current(&self, metric: &Metric, instance: &Instance) -> Option<&Entry> {
        let entry = self.entries.get(&(metric.id, instance.clone()))?;
        let state = self.sources.get(entry.source)?;
        (entry.seq == state.seq && self.fresh(state.last_ok)).then_some(entry)
    }

    /// Raw counter change over the rate window, for derived figures.
    pub(crate) fn delta(&self, metric: &Metric) -> Option<f64> {
        let entry = self.current(metric, &Instance::Whole)?;
        let &(newest, last) = entry.raw.back()?;
        let (start, first) = baseline(&entry.raw, self.window.mul_f64(WINDOW_SLACK))?;
        (start < newest).then_some(last - first)
    }

    /// The bounds of a fresh histogram and its bucket changes over the window.
    fn bucket_delta(&self, metric: &Metric) -> Option<(&[f64], Vec<f64>)> {
        let hist = self.hists.get(metric.id)?;
        let state = self.sources.get(hist.source)?;
        if hist.seq != state.seq || !self.fresh(state.last_ok) || hist.samples.len() < 2 {
            return None;
        }
        let ((_, first), (_, last)) = (hist.samples.front()?, hist.samples.back()?);
        let delta = last.iter().zip(first).map(|(l, f)| l - f).collect();
        Some((&hist.bounds, delta))
    }

    fn counter_went_back(&self, source: &str, readings: &[Reading]) -> bool {
        readings.iter().any(|r| {
            r.metric.kind == Kind::Counter
                && r.metric.agg != Agg::Sum
                && self
                    .entries
                    .get(&(r.metric.id, r.instance.clone()))
                    .is_some_and(|e| e.source == source && e.total.is_some_and(|t| r.value < t))
        })
    }

    fn reset_source(&mut self, source: &str, at: Instant) {
        for entry in self.entries.values_mut().filter(|e| e.source == source) {
            entry.raw.clear();
            entry.series.gap(at);
        }
        for hist in self.hists.values_mut().filter(|h| h.source == source) {
            hist.samples.clear();
        }
    }

    fn gap_source(&mut self, source: &str, at: Instant) {
        for entry in self.entries.values_mut().filter(|e| e.source == source) {
            entry.series.gap(at);
        }
    }

    fn apply(&mut self, source: &'static str, seq: u64, at: Instant, reading: &Reading) {
        let metric = reading.metric;
        self.seen.insert(metric.id);
        self.owners.insert(metric.id, source);
        let window = self.window.mul_f64(WINDOW_SLACK);
        let keep = self.recent;
        let entry = self
            .entries
            .entry((metric.id, reading.instance.clone()))
            .or_insert_with(|| Entry {
                source,
                kind: metric.kind,
                series: Series::default(),
                value: None,
                total: None,
                raw: VecDeque::new(),
                seq,
            });
        entry.seq = seq;
        let value = reading.value.is_finite().then_some(reading.value);
        match entry.kind {
            Kind::Gauge => {
                entry.value = value;
                entry.total = value;
            }
            Kind::Counter => {
                let rate = value.and_then(|total| {
                    if entry.raw.back().is_some_and(|&(_, last)| total < last) {
                        // A sum that lost a label: restart its baseline, never a negative rate.
                        entry.raw.clear();
                    }
                    entry.raw.push_back((at, total));
                    while entry
                        .raw
                        .front()
                        .is_some_and(|&(t, _)| at.saturating_duration_since(t) > keep)
                    {
                        entry.raw.pop_front();
                    }
                    let (t0, first) = baseline(&entry.raw, window)?;
                    let seconds = at.saturating_duration_since(t0).as_secs_f64();
                    (seconds > 0.0).then(|| ((total - first) / seconds).max(0.0))
                });
                entry.value = rate;
                entry.total = value;
            }
        }
        entry.series.push(at, entry.value.unwrap_or(f64::NAN));
    }

    fn apply_histogram(
        &mut self,
        source: &'static str,
        seq: u64,
        at: Instant,
        histogram: Histogram,
    ) {
        let Histogram {
            metric,
            bounds,
            counts,
        } = histogram;
        self.seen.insert(metric.id);
        self.owners.insert(metric.id, source);
        let keep = self.recent;
        let hist = self.hists.entry(metric.id).or_insert_with(|| Hist {
            source,
            seq,
            bounds: bounds.clone(),
            samples: VecDeque::new(),
        });
        hist.seq = seq;
        let went_back = hist.samples.back().is_some_and(|(_, last)| {
            last.len() != counts.len() || last.iter().zip(&counts).any(|(old, new)| new < old)
        });
        if went_back || hist.bounds != bounds {
            // A reset histogram, or new buckets: start the window again.
            hist.samples.clear();
            hist.bounds = bounds;
        }
        hist.samples.push_back((at, counts));
        while hist
            .samples
            .front()
            .is_some_and(|(t, _)| at.saturating_duration_since(*t) > keep)
        {
            hist.samples.pop_front();
        }
    }

    fn update_derived(
        &mut self,
        source: &'static str,
        seq: u64,
        at: Instant,
        ids: &HashSet<&'static str>,
    ) {
        let window = Window::new(self);
        let results: Vec<(&'static Metric, Option<f64>)> = self
            .derived
            .iter()
            .filter(|d| d.needs.iter().any(|m| ids.contains(m.id)))
            .map(|d| (d.out, (d.calc)(&window)))
            .collect();
        for (out, value) in results {
            let reading = Reading {
                metric: out,
                instance: Instance::Whole,
                value: value.unwrap_or(f64::NAN),
            };
            self.apply(source, seq, at, &reading);
        }
    }

    /// Whether a source last answered within the gap limit.
    fn fresh(&self, last_ok: Option<Instant>) -> bool {
        match (self.now, last_ok) {
            (Some(now), Some(t)) => now.saturating_duration_since(t) <= self.gap,
            _ => false,
        }
    }

    /// Evaluates the alarms. After a poll (`carried` holds the metrics it
    /// carried) an alarm over one of them counts a sample towards raising; a
    /// clock tick (`None`) only lets raised alarms clear once their hold is over.
    fn update_alarms(&mut self, carried: Option<&HashSet<&'static str>>) {
        let Some(now) = self.now else {
            return;
        };
        let mut hits = Vec::new();
        for (index, alarm) in self.alarms.iter().enumerate() {
            let sample = carried.is_some_and(|ids| ids.contains(alarm.over.id));
            if carried.is_some() && !sample {
                continue;
            }
            let mut instances: Vec<Instance> = self.instances(alarm.over).cloned().collect();
            if instances.is_empty() {
                instances.push(Instance::Whole);
            }
            for instance in instances {
                let hit = (alarm.test)(self, &instance);
                hits.push((index, instance, hit, sample));
            }
        }
        for (index, instance, hit, sample) in hits {
            let alarm = &self.alarms[index];
            let state = self.alarm_state.entry((alarm.name, instance)).or_default();
            if hit {
                state.last_true = Some(now);
                if sample {
                    state.streak = state.streak.saturating_add(1);
                    if state.streak >= alarm.raise_after {
                        state.active = true;
                    }
                }
            } else {
                if sample {
                    state.streak = 0;
                }
                if state.active
                    && state
                        .last_true
                        .is_none_or(|t| now.saturating_duration_since(t) >= alarm.hold)
                {
                    state.active = false;
                }
            }
        }
    }
}

/// The oldest sample within `window` of the newest one.
fn baseline(raw: &VecDeque<(Instant, f64)>, window: Duration) -> Option<(Instant, f64)> {
    let &(newest, _) = raw.back()?;
    let start = raw.partition_point(|&(t, _)| newest.saturating_duration_since(t) > window);
    raw.get(start).copied()
}

/// Prometheus' `histogram_quantile` over bucket changes: the first bucket whose
/// cumulative change reaches `q` of the total, interpolated linearly between
/// its lower bound (0 for the first bucket) and its upper bound. A quantile in
/// the `+Inf` bucket reads as the highest finite bound. `None` without
/// observations, or when the counts are not cumulative.
pub fn bucket_quantile(bounds: &[f64], delta: &[f64], q: f64) -> Option<f64> {
    let total = *delta.last()?;
    let cumulative = delta.first().is_some_and(|&d| d >= 0.0) && delta.is_sorted();
    if bounds.len() != delta.len() || total <= 0.0 || !cumulative {
        return None;
    }
    let rank = q.clamp(0.0, 1.0) * total;
    let i = delta.iter().position(|&count| count >= rank)?;
    let (lower, below) = match i.checked_sub(1) {
        Some(prev) => (bounds[prev], delta[prev]),
        None => (0.0, 0.0),
    };
    let upper = bounds[i];
    if upper.is_infinite() {
        return (i > 0).then_some(lower);
    }
    let inside = delta[i] - below;
    if inside <= 0.0 {
        return Some(upper);
    }
    Some(lower + (upper - lower) * (rank - below) / inside)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{alarm::Severity, batch::Batch, metric::Unit};

    const TOKENS: Metric = Metric::counter("test_tokens_total", "TOKENS", Unit::TokensPerSec);
    const ROUNDS: Metric = Metric::counter("test_rounds_total", "ROUNDS", Unit::PerSec).summed();
    const LEVEL: Metric = Metric::gauge("test_level", "LEVEL", Unit::Count);
    const BOTH: Metric = Metric::gauge("test_tokens_per_round", "PER ROUND", Unit::Ratio);

    fn store() -> Store {
        let derived = vec![Derived {
            out: &BOTH,
            needs: &[&TOKENS, &ROUNDS],
            calc: |w| w.ratio(&TOKENS, &ROUNDS),
        }];
        Store::new(Duration::from_secs(1), derived, Vec::new())
    }

    fn ok(at: Instant, boot: u64, values: &[(&'static Metric, f64)]) -> SourceEvent {
        let mut batch = Batch::default();
        batch.boot_id(boot);
        for &(m, v) in values {
            batch.push(m, v);
        }
        SourceEvent {
            source: "test",
            at,
            latency: Duration::from_millis(4),
            result: Ok(batch),
        }
    }

    fn failed(at: Instant) -> SourceEvent {
        SourceEvent {
            source: "test",
            at,
            latency: Duration::from_millis(4),
            result: Err(SourceError::Unreachable("connection refused".to_owned())),
        }
    }

    fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn counters_become_rates_over_the_window() {
        let t0 = Instant::now();
        let mut store = store();
        store.ingest(ok(t0, 1, &[(&TOKENS, 100.0)]));
        assert_eq!(store.latest(&TOKENS), None, "no rate from one sample");
        assert_eq!(store.total(&TOKENS), Some(100.0));
        store.ingest(ok(t0 + secs(1), 1, &[(&TOKENS, 150.0)]));
        assert_eq!(store.latest(&TOKENS), Some(50.0));
        store.ingest(ok(t0 + secs(2), 1, &[(&TOKENS, 250.0)]));
        assert_eq!(
            store.latest(&TOKENS),
            Some(75.0),
            "baseline is the oldest sample within 2.5 s"
        );
        store.ingest(ok(t0 + secs(3), 1, &[(&TOKENS, 260.0)]));
        assert_eq!(
            store.latest(&TOKENS),
            Some(55.0),
            "the t0 sample left the window"
        );
    }

    #[test]
    fn gauges_are_stored_as_read_and_nan_is_unknown() {
        let t0 = Instant::now();
        let mut store = store();
        store.ingest(ok(t0, 1, &[(&LEVEL, 7.0)]));
        assert_eq!(store.latest(&LEVEL), Some(7.0));
        store.ingest(ok(t0 + secs(1), 1, &[(&LEVEL, f64::NAN)]));
        assert_eq!(store.latest(&LEVEL), None);
        assert!(store.has(&LEVEL));
        assert!(!store.has(&TOKENS));
    }

    #[test]
    fn a_metric_missing_from_the_last_poll_is_gone() {
        let t0 = Instant::now();
        let mut store = store();
        store.ingest(ok(t0, 1, &[(&LEVEL, 7.0)]));
        store.ingest(ok(t0 + secs(1), 1, &[]));
        assert_eq!(store.latest(&LEVEL), None);
        assert!(store.has(&LEVEL));
    }

    #[test]
    fn a_boot_id_change_restarts_rates_without_a_spike_and_keeps_history() {
        let t0 = Instant::now();
        let mut store = store();
        store.ingest(ok(t0, 1, &[(&TOKENS, 1000.0)]));
        store.ingest(ok(t0 + secs(1), 1, &[(&TOKENS, 1100.0)]));
        store.ingest(ok(t0 + secs(2), 2, &[(&TOKENS, 1105.0)]));
        assert_eq!(
            store.latest(&TOKENS),
            None,
            "the first sample after a restart has no rate"
        );
        assert_eq!(store.restarted("test"), Some(t0 + secs(2)));
        store.ingest(ok(t0 + secs(3), 2, &[(&TOKENS, 1115.0)]));
        assert_eq!(store.latest(&TOKENS), Some(10.0));
        let points: Vec<f64> = store
            .series(&TOKENS)
            .into_iter()
            .flat_map(|s| s.iter().map(|(_, v)| v))
            .collect();
        assert!(
            points.iter().any(|v| v.is_nan()),
            "a gap marks the restart: {points:?}"
        );
        assert!(
            points.contains(&100.0),
            "history before the restart is kept: {points:?}"
        );
    }

    #[test]
    fn a_raw_counter_going_back_is_a_restart() {
        let t0 = Instant::now();
        let mut store = store();
        store.ingest(ok(t0, 1, &[(&TOKENS, 500.0)]));
        store.ingest(ok(t0 + secs(1), 1, &[(&TOKENS, 10.0)]));
        assert_eq!(store.restarted("test"), Some(t0 + secs(1)));
        assert_eq!(store.latest(&TOKENS), None);
    }

    #[test]
    fn a_sum_that_loses_a_label_is_not_a_restart_and_never_negative() {
        let t0 = Instant::now();
        let mut store = store();
        store.ingest(ok(t0, 1, &[(&ROUNDS, 500.0)]));
        store.ingest(ok(t0 + secs(1), 1, &[(&ROUNDS, 400.0)]));
        assert_eq!(store.restarted("test"), None);
        assert_eq!(store.latest(&ROUNDS), None);
        store.ingest(ok(t0 + secs(2), 1, &[(&ROUNDS, 410.0)]));
        assert_eq!(store.latest(&ROUNDS), Some(10.0));
    }

    #[test]
    fn values_survive_a_short_outage_and_expire_after_the_gap_limit() {
        let t0 = Instant::now();
        let mut store = store();
        store.ingest(ok(t0, 1, &[(&LEVEL, 3.0)]));
        store.ingest(failed(t0 + secs(1)));
        assert_eq!(store.latest(&LEVEL), Some(3.0));
        assert!(
            matches!(store.health("test"), Health::Failing { since, .. } if since == t0 + secs(1))
        );
        store.ingest(failed(t0 + secs(2)));
        assert!(
            matches!(store.health("test"), Health::Failing { since, .. } if since == t0 + secs(1))
        );
        store.advance(t0 + secs(11));
        assert_eq!(store.latest(&LEVEL), None);
    }

    #[test]
    fn a_long_silence_restarts_the_baseline_without_a_restart_chip() {
        let t0 = Instant::now();
        let mut store = store();
        store.ingest(ok(t0, 1, &[(&TOKENS, 100.0)]));
        store.ingest(ok(t0 + secs(1), 1, &[(&TOKENS, 110.0)]));
        store.ingest(ok(t0 + secs(30), 1, &[(&TOKENS, 900.0)]));
        assert_eq!(store.latest(&TOKENS), None);
        assert_eq!(store.restarted("test"), None);
    }

    #[test]
    fn derived_figures_use_window_deltas() {
        let t0 = Instant::now();
        let mut store = store();
        store.ingest(ok(t0, 1, &[(&TOKENS, 0.0), (&ROUNDS, 0.0)]));
        assert_eq!(store.latest(&BOTH), None);
        store.ingest(ok(t0 + secs(1), 1, &[(&TOKENS, 30.0), (&ROUNDS, 10.0)]));
        assert_eq!(store.latest(&BOTH), Some(3.0));
        store.ingest(ok(t0 + secs(2), 1, &[(&TOKENS, 30.0), (&ROUNDS, 10.0)]));
        assert_eq!(
            store.latest(&BOTH),
            Some(3.0),
            "the window still holds the change"
        );
        store.ingest(ok(t0 + secs(4), 1, &[(&TOKENS, 30.0), (&ROUNDS, 10.0)]));
        assert_eq!(store.latest(&BOTH), None, "no rounds in the window");
    }

    #[test]
    fn ratio_or_zero_reads_an_idle_window_as_zero() {
        let derived = vec![Derived {
            out: &BOTH,
            needs: &[&TOKENS, &ROUNDS],
            calc: |w| w.ratio_or_zero(&TOKENS, &ROUNDS),
        }];
        let mut store = Store::new(secs(1), derived, Vec::new());
        let t0 = Instant::now();
        store.ingest(ok(t0, 1, &[(&TOKENS, 0.0), (&ROUNDS, 0.0)]));
        assert_eq!(store.latest(&BOTH), None, "no baseline yet");
        store.ingest(ok(t0 + secs(1), 1, &[(&TOKENS, 30.0), (&ROUNDS, 10.0)]));
        assert_eq!(store.latest(&BOTH), Some(3.0));
        for n in 2..=4 {
            store.ingest(ok(t0 + secs(n), 1, &[(&TOKENS, 30.0), (&ROUNDS, 10.0)]));
        }
        assert_eq!(store.latest(&BOTH), Some(0.0), "no rounds in the window");
        store.ingest(failed(t0 + secs(5)));
        store.advance(t0 + secs(20));
        assert_eq!(store.latest(&BOTH), None, "stale data stays unknown");
    }

    #[test]
    fn facts_are_replaced() {
        let t0 = Instant::now();
        let mut store = store();
        let mut batch = Batch::default();
        batch.fact("first".to_owned());
        store.ingest(SourceEvent {
            source: "test",
            at: t0,
            latency: Duration::ZERO,
            result: Ok(batch),
        });
        let mut batch = Batch::default();
        batch.fact("second".to_owned());
        store.ingest(SourceEvent {
            source: "test",
            at: t0,
            latency: Duration::ZERO,
            result: Ok(batch),
        });
        assert_eq!(store.fact::<String>().map(String::as_str), Some("second"));
    }

    #[test]
    fn alarms_raise_after_n_samples_and_clear_after_the_hold() {
        let alarm = Alarm {
            name: "level high",
            level: Severity::Notice,
            over: &LEVEL,
            raise_after: 2,
            hold: secs(5),
            test: |store, _| store.latest(&LEVEL).is_some_and(|v| v > 10.0),
        };
        let t0 = Instant::now();
        let mut store = Store::new(secs(1), Vec::new(), vec![alarm]);
        store.ingest(ok(t0, 1, &[(&LEVEL, 20.0)]));
        assert!(!store.active("level high", &Instance::Whole));
        store.ingest(ok(t0 + secs(1), 1, &[(&LEVEL, 20.0)]));
        assert!(store.active("level high", &Instance::Whole));
        store.ingest(ok(t0 + secs(2), 1, &[(&LEVEL, 1.0)]));
        assert!(store.active("level high", &Instance::Whole), "held");
        store.ingest(ok(t0 + secs(7), 1, &[(&LEVEL, 1.0)]));
        assert!(!store.active("level high", &Instance::Whole));
    }

    const LATENCY: Metric =
        Metric::counter("test_latency_seconds_bucket", "LATENCY", Unit::Seconds).buckets();
    const BOUNDS: [f64; 4] = [0.1, 0.5, 1.0, f64::INFINITY];

    fn histogram(at: Instant, counts: [f64; 4]) -> SourceEvent {
        let mut batch = Batch::default();
        batch.boot_id(1);
        batch.histogram(&LATENCY, BOUNDS.to_vec(), counts.to_vec());
        SourceEvent {
            source: "test",
            at,
            latency: Duration::from_millis(4),
            result: Ok(batch),
        }
    }

    #[test]
    fn bucket_quantiles_interpolate_within_a_bucket() {
        let bounds = BOUNDS;
        // 10 observations: 4 below 0.1, 4 in (0.1, 0.5], 2 in (0.5, 1].
        let delta = [4.0, 8.0, 10.0, 10.0];
        let q = |q| bucket_quantile(&bounds, &delta, q);
        assert_eq!(q(0.2), Some(0.05));
        assert_eq!(q(0.5), Some(0.1 + 0.4 * 0.25));
        assert_eq!(q(0.9), Some(0.75));
        assert_eq!(q(1.0), Some(1.0));
        let tail = [0.0, 0.0, 1.0, 4.0];
        assert_eq!(
            bucket_quantile(&bounds, &tail, 0.95),
            Some(1.0),
            "+Inf reads as the highest finite bound"
        );
        assert_eq!(
            bucket_quantile(&bounds, &[0.0; 4], 0.5),
            None,
            "no observations"
        );
        assert_eq!(
            bucket_quantile(&bounds, &[3.0, 2.0, 4.0, 4.0], 0.5),
            None,
            "not cumulative"
        );
    }

    #[test]
    fn quantiles_cover_the_last_minute_and_restart_with_the_histogram() {
        let mut store = store();
        let t0 = Instant::now();
        store.ingest(histogram(t0, [100.0, 100.0, 100.0, 100.0]));
        assert_eq!(
            store.quantile(&LATENCY, 0.5),
            None,
            "one scrape has no window"
        );
        assert!(store.has(&LATENCY));
        store.ingest(histogram(t0 + secs(1), [100.0, 104.0, 104.0, 104.0]));
        assert_eq!(store.observations(&LATENCY), Some(4.0));
        let near = |v: Option<f64>, want: f64| v.is_some_and(|v| (v - want).abs() < 1e-9);
        assert!(near(store.quantile(&LATENCY, 0.5), 0.3));
        // A minute of polls later the first two scrapes have left the window.
        for s in 2..62 {
            store.ingest(histogram(t0 + secs(s), [100.0, 104.0, 104.0, 104.0]));
        }
        store.ingest(histogram(t0 + secs(62), [100.0, 104.0, 106.0, 106.0]));
        assert_eq!(store.observations(&LATENCY), Some(2.0));
        assert!(near(store.quantile(&LATENCY, 0.5), 0.75));
        // A reset histogram starts the window again.
        store.ingest(histogram(t0 + secs(63), [1.0, 1.0, 1.0, 1.0]));
        assert_eq!(store.observations(&LATENCY), None);
        store.ingest(failed(t0 + secs(64)));
        store.advance(t0 + secs(80));
        assert_eq!(
            store.quantile(&LATENCY, 0.5),
            None,
            "silent past the gap limit"
        );
    }

    #[test]
    fn recent_changes_span_a_minute_and_rates_their_window() {
        let mut store = store();
        let t0 = Instant::now();
        for s in 0..=90 {
            store.ingest(ok(t0 + secs(s), 1, &[(&TOKENS, s as f64 * 10.0)]));
        }
        assert_eq!(
            store.latest(&TOKENS),
            Some(10.0),
            "the rate keeps its window"
        );
        assert_eq!(store.recent(&TOKENS), Some(600.0), "the last 60 s");
        assert_eq!(store.total(&TOKENS), Some(900.0));
        store.ingest(ok(t0 + secs(91), 2, &[(&TOKENS, 5.0)]));
        assert_eq!(
            store.recent(&TOKENS),
            None,
            "a restart starts the minute again"
        );
    }

    #[test]
    fn samples_from_before_the_store_was_made_are_fresh() {
        // The demo backfills two minutes of history that ends before the store's first draw.
        let Some(t0) = Instant::now().checked_sub(secs(100)) else {
            return;
        };
        let mut store = store();
        for s in 0..3 {
            let v = s as f64;
            store.ingest(ok(
                t0 + secs(s),
                1,
                &[(&TOKENS, v * 10.0), (&ROUNDS, v * 5.0)],
            ));
        }
        assert_eq!(store.latest(&BOTH), Some(2.0), "derived while backfilling");
        let last = store.series(&BOTH).and_then(|s| s.last()).map(|(_, v)| v);
        assert_eq!(last, Some(2.0), "and plotted, not a gap");
        store.advance(Instant::now());
        assert_eq!(store.latest(&BOTH), None, "stale once the clock catches up");
    }

    #[test]
    fn alarms_count_samples_not_clock_ticks() {
        let alarm = Alarm {
            name: "level high",
            level: Severity::Alert,
            over: &LEVEL,
            raise_after: 2,
            hold: secs(5),
            test: |store, _| store.latest(&LEVEL).is_some_and(|v| v > 10.0),
        };
        let t0 = Instant::now();
        let mut store = Store::new(secs(1), Vec::new(), vec![alarm]);
        store.ingest(ok(t0, 1, &[(&LEVEL, 20.0)]));
        for ms in 1..30 {
            store.advance(t0 + Duration::from_millis(ms * 33));
        }
        assert!(
            !store.active("level high", &Instance::Whole),
            "redraws are not samples"
        );
        store.ingest(ok(t0 + secs(1), 1, &[(&LEVEL, 20.0)]));
        assert_eq!(store.worst(&["level high"]), Severity::Alert);
        assert_eq!(store.worst(&["something else"]), Severity::Quiet);
        // The source goes quiet: the figure expires, and a tick clears the alarm after its hold.
        store.advance(t0 + secs(20));
        assert!(!store.active("level high", &Instance::Whole));
    }

    #[test]
    fn resuming_leaves_a_gap_and_counts_staleness_from_then() {
        let mut store = store();
        let t0 = Instant::now();
        store.ingest(ok(t0, 1, &[(&TOKENS, 0.0)]));
        store.ingest(ok(t0 + secs(1), 1, &[(&TOKENS, 10.0)]));
        store.resume(t0 + secs(30));
        assert_eq!(store.age(&TOKENS), Some(Duration::ZERO));
        let last = store.series(&TOKENS).and_then(|s| s.last()).map(|(_, v)| v);
        assert!(last.is_some_and(f64::is_nan), "a gap where the pause was");
        store.ingest(ok(t0 + secs(31), 1, &[(&TOKENS, 400.0)]));
        assert_eq!(store.latest(&TOKENS), None, "no rate across the pause");
    }
}
