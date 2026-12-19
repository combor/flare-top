//! The store: every figure, owned by the UI thread. Panels only ever read it.
//!
//! Counters become per-second rates over a baseline window. A restart (a boot
//! id change, or a raw counter going backwards) clears that source's
//! baselines and leaves a gap in its series; history is kept. A silence longer
//! than the gap limit also restarts the baselines, so no rate averages across
//! a hole. Figures keep their last values through a short outage and read as
//! unknown after the gap limit.

use std::{
    any::{Any, TypeId},
    collections::{HashMap, HashSet, VecDeque},
    time::{Duration, Instant},
};

use super::{
    alarm::Alarm,
    batch::{Reading, SourceEvent},
    derived::{Derived, Window},
    metric::{Agg, Instance, Kind, Metric},
    series::Series,
    source::SourceError,
};

/// The rate window is `max(2 s, 2 x interval)`; the baseline is the oldest
/// sample within 1.25 times that of the newest.
const WINDOW_SLACK: f64 = 1.25;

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
    /// Counters: raw totals within the baseline window.
    raw: VecDeque<(Instant, f64)>,
    /// The source poll that last carried this entry.
    seq: u64,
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
    gap: Duration,
    now: Instant,
    entries: HashMap<(&'static str, Instance), Entry>,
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
        Store {
            window: (interval * 2).max(Duration::from_secs(2)),
            gap: (interval * 5).max(Duration::from_secs(10)),
            now: Instant::now(),
            entries: HashMap::new(),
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
        self.now = self.now.max(at);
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
        let (readings, facts, boot) = batch.into_parts();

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
        for (type_id, fact) in facts {
            self.facts.insert(type_id, fact);
        }
        self.update_derived(source, seq, at, &ids);
        self.update_alarms();
    }

    /// Moves the store's clock; figures from sources silent longer than the
    /// gap limit read as unknown, and their series end with a gap.
    pub fn advance(&mut self, now: Instant) {
        self.now = self.now.max(now);
        let quiet: Vec<&'static str> = self
            .sources
            .iter()
            .filter(|(_, s)| {
                s.last_ok
                    .is_some_and(|t| self.now.saturating_duration_since(t) > self.gap)
            })
            .map(|(name, _)| *name)
            .collect();
        for source in quiet {
            self.gap_source(source, now);
        }
        self.update_alarms();
    }

    /// The store's clock.
    pub fn now(&self) -> Instant {
        self.now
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
        self.current(metric, &Instance::Whole).and_then(|e| e.total)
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

    /// Time since the metric's source last answered.
    pub fn age(&self, metric: &Metric) -> Option<Duration> {
        let entry = self.entries.get(&(metric.id, Instance::Whole))?;
        let last_ok = self.sources.get(entry.source)?.last_ok?;
        Some(self.now.saturating_duration_since(last_ok))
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
        let fresh = state
            .last_ok
            .is_some_and(|t| self.now.saturating_duration_since(t) <= self.gap);
        (entry.seq == state.seq && fresh).then_some(entry)
    }

    /// Raw counter change over the rate window, for derived figures.
    pub(crate) fn delta(&self, metric: &Metric) -> Option<f64> {
        let entry = self.current(metric, &Instance::Whole)?;
        let (&(_, first), &(_, last)) = (entry.raw.front()?, entry.raw.back()?);
        (entry.raw.len() >= 2).then_some(last - first)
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
    }

    fn gap_source(&mut self, source: &str, at: Instant) {
        for entry in self.entries.values_mut().filter(|e| e.source == source) {
            entry.series.gap(at);
        }
    }

    fn apply(&mut self, source: &'static str, seq: u64, at: Instant, reading: &Reading) {
        let metric = reading.metric;
        self.seen.insert(metric.id);
        let window = self.window.mul_f64(WINDOW_SLACK);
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
                        .is_some_and(|&(t, _)| at.saturating_duration_since(t) > window)
                    {
                        entry.raw.pop_front();
                    }
                    let &(t0, first) = entry.raw.front()?;
                    let seconds = at.saturating_duration_since(t0).as_secs_f64();
                    (entry.raw.len() >= 2 && seconds > 0.0)
                        .then(|| ((total - first) / seconds).max(0.0))
                });
                entry.value = rate;
                entry.total = value;
            }
        }
        entry.series.push(at, entry.value.unwrap_or(f64::NAN));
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

    fn update_alarms(&mut self) {
        let now = self.now;
        let mut hits = Vec::new();
        for (index, alarm) in self.alarms.iter().enumerate() {
            let mut instances: Vec<Instance> = self.instances(alarm.over).cloned().collect();
            if instances.is_empty() {
                instances.push(Instance::Whole);
            }
            for instance in instances {
                let hit = (alarm.test)(self, &instance);
                hits.push((index, instance, hit));
            }
        }
        for (index, instance, hit) in hits {
            let alarm = &self.alarms[index];
            let state = self.alarm_state.entry((alarm.name, instance)).or_default();
            if hit {
                state.streak = state.streak.saturating_add(1);
                state.last_true = Some(now);
                if state.streak >= alarm.raise_after {
                    state.active = true;
                }
            } else {
                state.streak = 0;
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
}
