//! The extension recipes of docs/design.md section 4.6, compiled and run
//! against the real types, so the recipes stay true. Recipes for panels join
//! with the `Panel` trait.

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
};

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

// Recipe B: a new source is one module plus one line in the feature list.
pub const MEM_TOTAL: Metric = Metric::gauge("host_mem_total", "HOST MEM", Unit::Bytes);
pub const MEM_AVAILABLE: Metric = Metric::gauge("host_mem_available", "MEM AVAILABLE", Unit::Bytes);
// Recipe D: a derived figure is one entry in the feature.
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
    }
}

#[test]
fn recipe_b_and_d_a_new_source_and_derived_figure_reach_the_store() {
    let Feature {
        mut sources,
        derived,
        alarms,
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
}
