//! `GpuSource`: the schedule around a `GpuBackend`. The inventory is read once
//! and filtered by `--gpu`; every poll reads the fast figures, every 2 s the
//! process lists, every fifth poll the fan. The PCIe lane is the same type on
//! its own thread: each PCIe read takes two 20 ms samples per GPU, which must
//! never hold up the fast figures, so it polls every `max(2 s, interval)`. When NVML is missing or fails the
//! source says why and retries on a back-off counted in polls, so it never
//! reads the clock.

use std::time::Duration;

use crate::{
    cli::GpuSelector,
    model::{
        batch::Batch,
        metric::Metric,
        source::{Source, SourceError},
    },
};

use super::{
    GpuBackend, GpuError, GpuInfo, GpuInventory, Inventory, NAME, PCIE, Want, metrics, procs,
    publish, publish_pcie,
};

/// The process lists are read this often.
const MEDIUM: Duration = Duration::from_secs(2);
/// The fan is read every this many polls.
const FAN_EVERY: u64 = 5;
/// The PCIe lane polls at least this far apart.
const PCIE_PERIOD: Duration = Duration::from_secs(2);

/// Which figures a source reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lane {
    /// Everything but PCIe throughput; publishes the inventory and processes.
    Fast,
    /// PCIe throughput only.
    Pcie,
}

/// Polls GPUs through a backend.
pub struct GpuSource<B: GpuBackend> {
    backend: B,
    lane: Lane,
    selectors: Vec<GpuSelector>,
    tick: Duration,
    shown: Option<GpuInventory>,
    polls: u64,
    /// Polls to skip before the next attempt after a failure.
    wait: u64,
    /// Failed attempts in a row, for the back-off.
    failures: u32,
    last_error: Option<GpuError>,
    /// The last fan reading per GPU, repeated between fan reads.
    fans: Vec<(u16, f64)>,
}

impl<B: GpuBackend> GpuSource<B> {
    /// A source reading the GPUs `selectors` match (all when empty), polled every `tick`.
    pub fn new(backend: B, selectors: Vec<GpuSelector>, tick: Duration) -> GpuSource<B> {
        GpuSource::with_lane(backend, Lane::Fast, selectors, tick)
    }

    /// The PCIe lane for the same GPUs: throughput only, every `max(2 s, tick)`.
    pub fn pcie(backend: B, selectors: Vec<GpuSelector>, tick: Duration) -> GpuSource<B> {
        GpuSource::with_lane(backend, Lane::Pcie, selectors, tick.max(PCIE_PERIOD))
    }

    fn with_lane(
        backend: B,
        lane: Lane,
        selectors: Vec<GpuSelector>,
        tick: Duration,
    ) -> GpuSource<B> {
        GpuSource {
            backend,
            lane,
            selectors,
            tick,
            shown: None,
            polls: 0,
            wait: 0,
            failures: 0,
            last_error: None,
            fans: Vec::new(),
        }
    }

    fn fail(&mut self, error: GpuError) -> SourceError {
        self.failures = self.failures.saturating_add(1);
        self.wait = error
            .retry_after(self.failures)
            .map_or(u64::MAX, |d| polls_in(d, self.tick).saturating_sub(1));
        let reported = error.to_source();
        self.last_error = Some(error);
        reported
    }
}

impl<B: GpuBackend> Source for GpuSource<B> {
    fn name(&self) -> &'static str {
        match self.lane {
            Lane::Fast => NAME,
            Lane::Pcie => PCIE,
        }
    }

    fn metrics(&self) -> &'static [&'static Metric] {
        match self.lane {
            Lane::Fast => metrics::ALL,
            Lane::Pcie => metrics::PCIE_ALL,
        }
    }

    fn essential(&self) -> bool {
        self.lane == Lane::Fast
    }

    fn period(&self, _tick: Duration) -> Duration {
        self.tick
    }

    fn poll(&mut self, out: &mut Batch) -> Result<(), SourceError> {
        if self.shown.is_none() {
            if let (Some(error), true) = (&self.last_error, self.wait > 0) {
                self.wait -= 1;
                return Err(error.to_source());
            }
            match self.backend.inventory() {
                Ok(inventory) => {
                    self.shown = Some(select(inventory, &self.selectors));
                    self.failures = 0;
                    self.last_error = None;
                }
                Err(error) => return Err(self.fail(error)),
            }
        }
        let Some(shown) = &self.shown else {
            return Ok(());
        };
        if self.lane == Lane::Pcie {
            // Integrated GPUs have no PCIe link to measure.
            let gpus: Vec<GpuInfo> = shown
                .gpus
                .iter()
                .filter(|g| !g.integrated)
                .cloned()
                .collect();
            if gpus.is_empty() {
                return Ok(());
            }
            let want = Want {
                pcie: true,
                ..Want::default()
            };
            return match self.backend.read(&gpus, want) {
                Ok(frame) => {
                    publish_pcie(&frame, out);
                    Ok(())
                }
                Err(error) => {
                    self.shown = None;
                    Err(self.fail(error))
                }
            };
        }
        out.fact(shown.clone());
        if shown.gpus.is_empty() {
            return Ok(());
        }
        let want = Want {
            fast: true,
            procs: self.polls.is_multiple_of(polls_in(MEDIUM, self.tick)),
            fan: self.polls.is_multiple_of(FAN_EVERY),
            pcie: false,
        };
        self.polls += 1;
        match self.backend.read(&shown.gpus, want) {
            Ok(mut frame) => {
                for gpu in &mut frame.gpus {
                    match (want.fan, gpu.fan_pct) {
                        (true, Some(pct)) => remember(&mut self.fans, gpu.index, pct),
                        (true, None) => self.fans.retain(|(i, _)| *i != gpu.index),
                        (false, _) => {
                            gpu.fan_pct = self
                                .fans
                                .iter()
                                .find(|(i, _)| *i == gpu.index)
                                .map(|(_, pct)| *pct);
                        }
                    }
                }
                if let Some(list) = &mut frame.procs {
                    procs::sort(list);
                }
                publish(frame, out);
                Ok(())
            }
            Err(error) => {
                self.shown = None;
                Err(self.fail(error))
            }
        }
    }
}

fn remember(fans: &mut Vec<(u16, f64)>, index: u16, pct: f64) {
    match fans.iter_mut().find(|(i, _)| *i == index) {
        Some(entry) => entry.1 = pct,
        None => fans.push((index, pct)),
    }
}

/// How many polls of `tick` cover `span`, at least one.
fn polls_in(span: Duration, tick: Duration) -> u64 {
    if tick.is_zero() {
        return 1;
    }
    let polls = (span.as_secs_f64() / tick.as_secs_f64()).ceil();
    // A float-to-int `as` saturates; the interval bounds keep this small anyway.
    (polls as u64).max(1)
}

/// The GPUs `selectors` match, and what to say when they match none.
fn select(inventory: Inventory, selectors: &[GpuSelector]) -> GpuInventory {
    let available: Vec<String> = inventory.gpus.iter().map(|g| g.index.to_string()).collect();
    let gpus: Vec<GpuInfo> = inventory
        .gpus
        .into_iter()
        .filter(|g| selectors.is_empty() || selectors.iter().any(|s| matches(s, g)))
        .collect();
    let unmatched = (gpus.is_empty() && !selectors.is_empty()).then(|| {
        let asked: Vec<String> = selectors.iter().map(|s| format!("--gpu {s}")).collect();
        format!(
            "no GPU matches {} (available: {})",
            asked.join(" "),
            available.join(", ")
        )
    });
    GpuInventory {
        gpus,
        unmatched,
        driver: inventory.driver,
        nvml: inventory.nvml,
    }
}

fn matches(selector: &GpuSelector, gpu: &GpuInfo) -> bool {
    match selector {
        GpuSelector::Index(index) => u32::from(gpu.index) == *index,
        GpuSelector::BusId(bus_id) => gpu.bus_id == Some(*bus_id),
        GpuSelector::Uuid(prefix) => {
            let uuid = gpu.uuid.to_ascii_lowercase();
            let prefix = prefix.to_ascii_lowercase();
            uuid.starts_with(&prefix)
                || uuid
                    .strip_prefix("gpu-")
                    .is_some_and(|rest| rest.starts_with(&prefix))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        cli::PciBusId,
        gpu::{GpuFrame, GpuReading, PCIE, procs::GpuProcs},
        model::metric::Instance,
    };

    fn info(index: u16, uuid: &str, bus: u8) -> GpuInfo {
        GpuInfo {
            index,
            name: format!("GPU {index}"),
            uuid: uuid.to_owned(),
            bus_id: Some(PciBusId {
                domain: 0,
                bus,
                device: 0,
                function: 0,
            }),
            max_sm_mhz: None,
            max_mem_mhz: None,
            slowdown_c: None,
            link_gen_max: None,
            link_width_max: None,
            integrated: false,
        }
    }

    /// A backend that fails `failures` times, then answers with two GPUs.
    struct Fake {
        failures: u32,
        inventories: u32,
        wants: Vec<Want>,
    }

    impl GpuBackend for Fake {
        fn inventory(&mut self) -> Result<Inventory, GpuError> {
            self.inventories += 1;
            if self.failures > 0 {
                self.failures -= 1;
                return Err(GpuError::NoLibrary);
            }
            Ok(Inventory {
                gpus: vec![info(0, "GPU-aa11", 0x65), info(1, "GPU-bb22", 0xb3)],
                driver: Some("620.85.02".to_owned()),
                nvml: None,
            })
        }

        fn read(&mut self, gpus: &[GpuInfo], want: Want) -> Result<GpuFrame, GpuError> {
            self.wants.push(want);
            Ok(GpuFrame {
                gpus: gpus
                    .iter()
                    .map(|g| GpuReading {
                        index: g.index,
                        util: Some(50.0),
                        fan_pct: want.fan.then_some(30.0),
                        pcie_rx: want.pcie.then_some(1.0e6),
                        pcie_tx: want.pcie.then_some(2.0e5),
                        ..GpuReading::default()
                    })
                    .collect(),
                procs: want.procs.then(Vec::new),
                fields: None,
            })
        }
    }

    fn fake(failures: u32) -> Fake {
        Fake {
            failures,
            inventories: 0,
            wants: Vec::new(),
        }
    }

    fn value(batch: &Batch, metric: &Metric, index: u16) -> Option<f64> {
        batch
            .readings()
            .iter()
            .find(|r| r.metric.id == metric.id && r.instance == Instance::Index(index))
            .map(|r| r.value)
    }

    #[test]
    fn selectors_match_index_uuid_prefix_and_bus_id() {
        let inventory = || Inventory {
            gpus: vec![info(0, "GPU-aa11", 0x65), info(1, "GPU-BB22", 0xb3)],
            ..Inventory::default()
        };
        let shown = |raw: &[&str]| {
            let selectors: Vec<GpuSelector> = raw
                .iter()
                .map(|s| GpuSelector::parse(s).expect("a selector"))
                .collect();
            select(inventory(), &selectors)
        };
        let indices = |inv: GpuInventory| inv.gpus.iter().map(|g| g.index).collect::<Vec<u16>>();
        assert_eq!(indices(shown(&[])), [0, 1]);
        assert_eq!(indices(shown(&["1"])), [1]);
        assert_eq!(indices(shown(&["bb2"])), [1], "without GPU-, any case");
        assert_eq!(indices(shown(&["GPU-aa"])), [0]);
        assert_eq!(indices(shown(&["65:00.0"])), [0]);
        assert_eq!(indices(shown(&["0", "b3:00.0"])), [0, 1]);
        let none = shown(&["7"]);
        assert!(none.gpus.is_empty());
        assert_eq!(
            none.unmatched.as_deref(),
            Some("no GPU matches --gpu 7 (available: 0, 1)")
        );
    }

    #[test]
    fn retries_on_a_back_off_counted_in_polls() {
        let mut source = GpuSource::new(fake(2), Vec::new(), Duration::from_secs(10));
        let mut results = Vec::new();
        for _ in 0..8 {
            let mut batch = Batch::default();
            results.push(source.poll(&mut batch).is_ok());
        }
        // A missing library is retried every 30 s: every third poll at 10 s.
        assert_eq!(
            results,
            [false, false, false, false, false, false, true, true]
        );
        assert_eq!(source.backend.inventories, 3);
    }

    #[test]
    fn schedules_processes_every_two_seconds_and_repeats_the_fan() {
        let mut source = GpuSource::new(fake(0), Vec::new(), Duration::from_millis(500));
        let mut fans = Vec::new();
        let mut proc_facts = 0;
        for _ in 0..10 {
            let mut batch = Batch::default();
            source.poll(&mut batch).expect("a poll");
            fans.push(value(&batch, &metrics::FAN, 1));
            let facts = batch.into_parts().facts;
            proc_facts += facts
                .iter()
                .filter(|(t, _)| *t == std::any::TypeId::of::<GpuProcs>())
                .count();
            assert!(
                facts
                    .iter()
                    .any(|(t, _)| *t == std::any::TypeId::of::<GpuInventory>())
            );
        }
        let wants: Vec<(bool, bool)> = source
            .backend
            .wants
            .iter()
            .map(|w| (w.procs, w.fan))
            .collect();
        assert_eq!(
            wants[..6],
            [
                (true, true),
                (false, false),
                (false, false),
                (false, false),
                (true, false),
                (false, true),
            ]
        );
        assert_eq!(proc_facts, 3, "every fourth poll at 0.5 s");
        assert!(fans.iter().all(|f| *f == Some(30.0)), "{fans:?}");
    }

    #[test]
    fn an_unmatched_selector_reads_nothing() {
        let selectors = vec![GpuSelector::Index(7)];
        let mut source = GpuSource::new(fake(0), selectors, Duration::from_secs(1));
        let mut batch = Batch::default();
        assert!(source.poll(&mut batch).is_ok());
        assert!(batch.readings().is_empty());
        assert!(source.backend.wants.is_empty());
    }

    #[test]
    fn the_pcie_lane_reads_only_throughput_on_its_own_period() {
        let mut fast = GpuSource::new(fake(0), Vec::new(), Duration::from_millis(500));
        let mut lane = GpuSource::pcie(fake(0), Vec::new(), Duration::from_millis(500));
        assert_eq!((fast.name(), lane.name()), (NAME, PCIE));
        assert!(fast.essential() && !lane.essential());
        assert_eq!(
            lane.period(Duration::from_millis(500)),
            Duration::from_secs(2)
        );
        assert_eq!(
            GpuSource::pcie(fake(0), Vec::new(), Duration::from_secs(5))
                .period(Duration::from_secs(5)),
            Duration::from_secs(5),
            "never faster than the interval"
        );
        let mut batch = Batch::default();
        lane.poll(&mut batch).expect("a poll");
        assert_eq!(
            lane.backend.wants[0],
            Want {
                pcie: true,
                ..Want::default()
            }
        );
        assert_eq!(batch.readings().len(), 4, "RX and TX for two GPUs");
        assert!(
            batch
                .readings()
                .iter()
                .all(|r| r.metric.id.starts_with("gpu_pcie_")),
            "the fast source owns every other GPU metric"
        );
        let facts = batch.into_parts().facts;
        assert!(facts.is_empty(), "no inventory or processes from the lane");
        let mut batch = Batch::default();
        fast.poll(&mut batch).expect("a poll");
        assert!(fast.backend.wants[0].fast && !fast.backend.wants[0].pcie);
    }
}
