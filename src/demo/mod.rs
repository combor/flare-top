//! `--demo`: a synthetic Flare and synthetic GPUs. Flare answers through the
//! real scanner and `FlareSource`, the GPUs through the real `GpuSource`, so
//! the demo exercises production code. The figures are a deterministic
//! function of the sample number: prefill bursts, a wavy generation rate,
//! steady speculative decoding, busy GPUs of which the last (of two or more)
//! is held back by a software thermal limit.

use std::time::{Duration, Instant};

use crate::{
    cli::{GpuSelector, PciBusId},
    feature::Feature,
    flare::{
        self,
        fetch::{Fetch, Response},
        source::FlareSource,
    },
    gpu::{
        self, GpuBackend, GpuError, GpuFrame, GpuInfo, GpuReading, Inventory, Want,
        procs::{GpuProc, ProcKind},
        source::GpuSource,
    },
    model::{
        batch::{Batch, SourceEvent},
        source::Source,
        store::Store,
    },
};

/// What the header shows as the address.
pub const ADDRESS: &str = "demo";
/// The latency the demo reports for backfilled Flare samples.
const LATENCY: Duration = Duration::from_millis(12);
/// The latency the demo reports for backfilled GPU samples.
const GPU_LATENCY: Duration = Duration::from_millis(1);
const MODELS: &str =
    r#"{"data":[{"id":"demo","root":"demo-model-8b","flare":{"max_concurrency":8}}]}"#;
/// The name every demo GPU reports.
const GPU_NAME: &str = "NVIDIA RTX PRO 2000 Blackwell";
const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
const MIB: f64 = 1024.0 * 1024.0;

/// Flare's feature around the synthetic source.
pub fn feature() -> Feature {
    flare::feature_with(Box::new(source()))
}

/// A `FlareSource` answered by the synthetic server.
pub fn source() -> FlareSource {
    FlareSource::with_fetch(ADDRESS, fetch(), None)
}

/// The GPU feature around `gpus` synthetic GPUs.
pub fn gpu_feature(gpus: u16, selectors: Vec<GpuSelector>, interval: Duration) -> Feature {
    gpu::feature_with(Box::new(GpuSource::new(
        DemoGpus::new(gpus),
        selectors,
        interval,
    )))
}

/// Polls each source `samples` times, one simulated second apart, ending at
/// `end`, so the plots start full. Does nothing if `end` is too close to the
/// clock's origin to go back that far.
pub fn backfill(sources: &mut [Box<dyn Source>], store: &mut Store, end: Instant, samples: u32) {
    let Some(start) = end.checked_sub(Duration::from_secs(u64::from(samples.saturating_sub(1))))
    else {
        return;
    };
    for i in 0..samples {
        let at = start + Duration::from_secs(u64::from(i));
        for source in sources.iter_mut() {
            let mut batch = Batch::default();
            let result = source.poll(&mut batch).map(|()| batch);
            let latency = if source.name() == gpu::NAME {
                GPU_LATENCY
            } else {
                LATENCY
            };
            store.ingest(SourceEvent {
                source: source.name(),
                at,
                latency,
                result,
            });
        }
    }
}

fn fetch() -> Fetch {
    let mut server = Server::default();
    Box::new(move |path, _| {
        let body = if path == "/v1/models" {
            MODELS.to_owned()
        } else {
            server.next()
        };
        Ok(Response { status: 200, body })
    })
}

/// The synthetic server's running totals.
struct Server {
    step: u64,
    prefill: f64,
    generated: f64,
    reused: f64,
    rounds: f64,
    accepted: f64,
    verified: f64,
    completed: f64,
    host_hits: f64,
    host_reused: f64,
    bytes_out: f64,
    bytes_in: f64,
}

impl Default for Server {
    fn default() -> Server {
        Server {
            step: 0,
            prefill: 2_600_000.0,
            generated: 320_000.0,
            reused: 1_900_000.0,
            rounds: 90_000.0,
            accepted: 217_000.0,
            verified: 270_000.0,
            completed: 1300.0,
            host_hits: 300.0,
            host_reused: 1_200_000.0,
            bytes_out: 12.0 * 1024.0 * 1024.0 * 1024.0,
            bytes_in: 9.5 * 1024.0 * 1024.0 * 1024.0,
        }
    }
}

/// A triangle wave in -1..=1 with a period of `period` samples. Only exact
/// arithmetic, so every platform produces the same figures (unlike `sin`,
/// whose last bit depends on the C library) and snapshots match everywhere.
fn wave(step: u64, period: u64) -> f64 {
    let half = period / 2;
    let phase = step % period;
    let rise = if phase < half { phase } else { period - phase };
    rise as f64 / half as f64 * 2.0 - 1.0
}

impl Server {
    /// The exposition for the current second, then one second on.
    fn next(&mut self) -> String {
        let burst = self.step % 29;
        let prefill = if burst < 3 {
            18_000.0 - 4000.0 * burst as f64
        } else {
            60.0 + 20.0 * wave(self.step, 9)
        };
        let generation = 129.0 + 14.0 * wave(self.step, 30) + 6.0 * wave(self.step, 7);
        let verify = 37.8 + 4.0 * wave(self.step, 48);
        let acceptance = 2.41 + 0.15 * wave(self.step, 90);
        let active = 1 + (self.step / 11) % 3;

        self.prefill += prefill;
        self.generated += generation;
        self.reused += prefill * 0.7;
        self.rounds += verify;
        self.accepted += verify * acceptance;
        self.verified += verify * 3.0;
        self.completed += active as f64 * 0.3;
        self.host_hits += 0.3;
        self.host_reused += 400.0;
        self.bytes_out += 1.2e8;
        self.bytes_in += 9.5e7;
        self.step += 1;

        let pending = u64::from(self.step % 37 < 3);
        let free_kv = 262_144 - active * 4096;
        format!(
            "flare_active_requests {active}\n\
             flare_pending_requests {pending}\n\
             flare_free_request_slots {free}\n\
             flare_requests_completed_total {completed}\n\
             flare_requests_failed_total 2\n\
             flare_first_response_median_seconds {median}\n\
             flare_sleeping 0\n\
             flare_uptime_seconds {uptime}\n\
             process_start_time_seconds 1766150000\n\
             flare_prefill_tokens_total {prefill}\n\
             flare_generated_tokens_total {generated}\n\
             flare_cache_reused_tokens_total {reused}\n\
             flare_speculative_rounds_total{{batch=\"1\",width=\"8\"}} {rounds}\n\
             flare_speculative_draft_tokens 3\n\
             flare_accepted_draft_tokens_total {accepted}\n\
             flare_draft_request_rounds_total {rounds}\n\
             flare_verification_draft_tokens_total {verified}\n\
             flare_verification_request_rounds_total {rounds}\n\
             flare_decode_weight_bytes 2990000000\n\
             flare_cached_kv_tokens 98304\n\
             flare_free_kv_tokens {free_kv}\n\
             flare_total_kv_tokens 524288\n\
             flare_host_cache_hits_total {host_hits}\n\
             flare_host_cache_reused_tokens_total {host_reused}\n\
             flare_host_cache_memory_records 42\n\
             flare_host_cache_disk_records 118\n\
             flare_host_cache_bytes_out_total {bytes_out}\n\
             flare_host_cache_bytes_in_total {bytes_in}\n",
            free = 8 - active,
            completed = self.completed.floor(),
            median = 0.42 + 0.03 * wave(self.step, 120),
            uptime = 8820 + self.step,
            prefill = self.prefill.floor(),
            generated = self.generated.floor(),
            reused = self.reused.floor(),
            rounds = self.rounds.floor(),
            accepted = self.accepted.floor(),
            verified = self.verified.floor(),
            host_hits = self.host_hits.floor(),
            host_reused = self.host_reused.floor(),
            bytes_out = self.bytes_out.floor(),
            bytes_in = self.bytes_in.floor(),
        )
    }
}

/// Synthetic GPUs for `GpuSource`: busy, deterministic, and with two or more
/// the last one throttles (software thermal, running warm).
pub struct DemoGpus {
    gpus: u16,
    step: u64,
}

impl DemoGpus {
    /// `gpus` synthetic GPUs.
    pub fn new(gpus: u16) -> DemoGpus {
        DemoGpus { gpus, step: 0 }
    }

    fn throttles(&self, index: u16) -> bool {
        self.gpus > 1 && index + 1 == self.gpus
    }
}

impl GpuBackend for DemoGpus {
    fn inventory(&mut self) -> Result<Inventory, GpuError> {
        if self.gpus == 0 {
            return Err(GpuError::NoDevices);
        }
        let gpus = (0..self.gpus)
            .map(|index| GpuInfo {
                index,
                name: GPU_NAME.to_owned(),
                uuid: format!("GPU-00000000-0000-4000-8000-{index:012x}"),
                bus_id: Some(PciBusId {
                    domain: 0,
                    bus: u8::try_from(0x65 + u32::from(index)).unwrap_or(u8::MAX),
                    device: 0,
                    function: 0,
                }),
                max_sm_mhz: Some(3090.0),
                max_mem_mhz: Some(14001.0),
                slowdown_c: Some(95.0),
                link_gen_max: Some(5),
                link_width_max: Some(8),
                integrated: false,
            })
            .collect();
        Ok(Inventory {
            gpus,
            driver: Some("demo".to_owned()),
            nvml: Some("demo".to_owned()),
        })
    }

    fn read(&mut self, gpus: &[GpuInfo], want: Want) -> Result<GpuFrame, GpuError> {
        let step = self.step;
        self.step += 1;
        let readings = gpus
            .iter()
            .map(|g| demo_reading(g.index, step, self.throttles(g.index), want))
            .collect();
        let procs = want.procs.then(|| {
            let mut procs: Vec<GpuProc> = gpus
                .iter()
                .map(|g| GpuProc {
                    pid: 41822,
                    name: Some("flare".to_owned()),
                    kind: ProcKind::Compute,
                    gpu: g.index,
                    mem: Some((if self.throttles(g.index) { 11 } else { 13 }) << 30),
                })
                .collect();
            if gpus.iter().any(|g| g.index == 0) {
                procs.push(GpuProc {
                    pid: 1873,
                    name: Some("Xorg".to_owned()),
                    kind: ProcKind::Graphics,
                    gpu: 0,
                    mem: Some(18 << 20),
                });
            }
            procs
        });
        Ok(GpuFrame {
            gpus: readings,
            procs,
        })
    }
}

/// One synthetic GPU at sample `step`; GPUs are out of phase with each other.
fn demo_reading(index: u16, step: u64, throttled: bool, want: Want) -> GpuReading {
    let phase = step + u64::from(index) * 17;
    let held = if throttled { 1.0 } else { 0.0 };
    let util = 86.0 + 4.0 * wave(phase, 23) - 9.0 * held;
    let mem_used = ((13.8 + 0.25 * wave(phase, 61) - 2.5 * held) * GIB).round();
    GpuReading {
        index,
        lost: false,
        util: Some(util.round()),
        mem_busy: Some((util * 0.47).round()),
        mem_used: Some(mem_used),
        mem_total: Some(16.0 * GIB),
        mem_reserved: Some(345.0 * MIB),
        power_w: Some((61.0 + 4.0 * wave(phase, 13) - 7.0 * held).round()),
        power_limit_w: Some(70.0),
        temp_c: Some((71.0 + 2.0 * wave(phase, 47) + 13.0 * held).round()),
        sm_mhz: Some(2850.0 - 450.0 * held),
        mem_mhz: Some(14001.0),
        pstate: Some(0),
        throttle: Some(if throttled { 0x20 } else { 0x4 }),
        link_gen: Some(5),
        link_width: Some(8),
        fan_pct: want
            .fan
            .then(|| (35.0 + 3.0 * wave(phase, 37) + 20.0 * held).round()),
        enc_pct: Some(0.0),
        dec_pct: Some(0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flare::{metrics, prom::Scanner};

    #[test]
    fn every_flare_metric_is_present_and_nothing_is_skipped() {
        let mut server = Server::default();
        let mut batch = Batch::default();
        let stats = Scanner::new(metrics::ALL).scan(&server.next(), &mut batch);
        assert_eq!((stats.unknown, stats.malformed), (0, 0));
        for metric in metrics::ALL {
            assert!(batch.value(metric).is_some(), "{} is missing", metric.id);
        }
    }

    #[test]
    fn counters_only_go_up_and_the_sequence_is_deterministic() {
        let (mut a, mut b) = (Server::default(), Server::default());
        let mut previous = 0.0;
        for _ in 0..200 {
            let text = a.next();
            assert_eq!(text, b.next());
            let mut batch = Batch::default();
            Scanner::new(metrics::ALL).scan(&text, &mut batch);
            let prefill = batch.value(&metrics::PREFILL_TOKENS).unwrap_or_default();
            assert!(prefill >= previous);
            previous = prefill;
        }
    }

    #[test]
    fn backfill_fills_the_plots() {
        let Feature {
            mut sources,
            derived,
            alarms,
            ..
        } = feature();
        let mut store = Store::new(Duration::from_secs(1), derived, alarms);
        let end = Instant::now() + Duration::from_secs(121);
        backfill(&mut sources, &mut store, end, 121);
        store.advance(end);
        let points = store
            .series(&metrics::GENERATED_TOKENS)
            .map_or(0, |s| s.len());
        assert!(points >= 120, "{points} points");
        assert!(
            store
                .latest(&metrics::GENERATED_TOKENS)
                .is_some_and(|r| (100.0..160.0).contains(&r))
        );
        assert!(
            store
                .latest(&metrics::ACCEPTANCE)
                .is_some_and(|a| (2.0..3.0).contains(&a))
        );
    }
}
