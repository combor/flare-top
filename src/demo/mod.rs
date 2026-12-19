//! `--demo`: a synthetic Flare and synthetic GPUs. Flare answers through the
//! real scanner and `FlareSource`, the GPUs through the real `GpuSource`, so
//! the demo exercises production code. The figures are a deterministic
//! function of the sample number: prefill bursts, a wavy generation rate,
//! steady speculative decoding, busy GPUs of which the last (of two or more)
//! is held back by a software thermal limit.

use std::time::{Duration, Instant};

use crate::{
    cli::{Demo, GpuSelector, PciBusId},
    feature::Feature,
    flare::{
        self,
        fetch::{Fetch, Response},
        source::FlareSource,
    },
    gpu::{
        self, FieldReport, GpuBackend, GpuError, GpuFrame, GpuInfo, GpuReading, Inventory, Want,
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
/// The name every discrete demo GPU reports.
const GPU_NAME: &str = "NVIDIA RTX PRO 2000 Blackwell";
/// The name of the `--demo=gb10` GPU.
const GB10_NAME: &str = "NVIDIA GB10";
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

/// The GPU feature (fast figures and PCIe lane) around synthetic GPUs.
pub fn gpu_feature(kind: Demo, selectors: Vec<GpuSelector>, interval: Duration) -> Feature {
    gpu::feature_with(vec![
        Box::new(GpuSource::new(
            DemoGpus::new(kind),
            selectors.clone(),
            interval,
        )),
        Box::new(GpuSource::pcie(DemoGpus::new(kind), selectors, interval)),
    ])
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

/// Request-time bucket bounds, in seconds, as Flare uses them.
const REQUEST_BOUNDS: &[f64] = &[
    0.001, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0, 20.0, 40.0, 80.0, 160.0,
    320.0, 640.0, 1280.0, 2560.0,
];
/// Token-time bucket bounds, in seconds, as Flare uses them.
const TOKEN_BOUNDS: &[f64] = &[
    0.001, 0.0025, 0.005, 0.0075, 0.01, 0.015, 0.02, 0.03, 0.04, 0.05, 0.075, 0.1, 0.15, 0.2, 0.3,
    0.5, 1.0, 2.5,
];

/// A synthetic Prometheus histogram.
struct Histogram {
    name: &'static str,
    bounds: &'static [f64],
    /// Observations per bucket (not cumulative), the `+Inf` bucket last.
    counts: Vec<u64>,
    sum: f64,
}

impl Histogram {
    fn new(name: &'static str, bounds: &'static [f64]) -> Histogram {
        Histogram {
            name,
            bounds,
            counts: vec![0; bounds.len() + 1],
            sum: 0.0,
        }
    }

    fn observe(&mut self, value: f64) {
        let bucket = self.bounds.partition_point(|&b| b < value);
        self.counts[bucket] += 1;
        self.sum += value;
    }

    /// `_bucket{le}` lines, `_sum` and `_count`, as Flare writes them.
    fn render(&self, out: &mut String) {
        let mut cumulative = 0;
        for (i, count) in self.counts.iter().enumerate() {
            cumulative += count;
            let le = self
                .bounds
                .get(i)
                .map_or_else(|| "+Inf".to_owned(), |b| b.to_string());
            out.push_str(&format!(
                "{}_bucket{{le=\"{le}\"}} {cumulative}\n",
                self.name
            ));
        }
        out.push_str(&format!(
            "{name}_sum {sum}\n{name}_count {cumulative}\n",
            name = self.name,
            sum = self.sum
        ));
    }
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
    host_lookups: f64,
    bytes_out: f64,
    bytes_in: f64,
    lookups: f64,
    hits: f64,
    execution_ns: f64,
    executions: f64,
    cancelled: f64,
    preemptions: f64,
    rejected: f64,
    offload_bytes: f64,
    disk_bytes: f64,
    commands: f64,
    engram_hits: f64,
    engram_misses: f64,
    engram_disk: f64,
    cpu: f64,
    histograms: [Histogram; 5],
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
            host_lookups: 500.0,
            bytes_out: 12.0 * GIB,
            bytes_in: 9.5 * GIB,
            lookups: 4000.0,
            hits: 2400.0,
            execution_ns: 7.0e12,
            executions: 300_000.0,
            cancelled: 5.0,
            preemptions: 1.0,
            rejected: 3.0,
            offload_bytes: 400.0 * GIB,
            disk_bytes: 40.0 * GIB,
            commands: 900_000.0,
            engram_hits: 9.0e6,
            engram_misses: 1.0e6,
            engram_disk: 60.0 * GIB,
            cpu: 9800.0,
            histograms: [
                Histogram::new("flare_time_to_first_token_seconds", REQUEST_BOUNDS),
                Histogram::new("flare_inter_token_latency_seconds", TOKEN_BOUNDS),
                Histogram::new("flare_time_per_output_token_seconds", TOKEN_BOUNDS),
                Histogram::new("flare_request_e2e_seconds", REQUEST_BOUNDS),
                Histogram::new("flare_request_queue_seconds", REQUEST_BOUNDS),
            ],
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
        let step = self.step;
        let burst = step % 29;
        let prefill = if burst < 3 {
            18_000.0 - 4000.0 * burst as f64
        } else {
            60.0 + 20.0 * wave(step, 9)
        };
        let generation = 129.0 + 14.0 * wave(step, 30) + 6.0 * wave(step, 7);
        let verify = 37.8 + 4.0 * wave(step, 48);
        let acceptance = 2.41 + 0.15 * wave(step, 90);
        let active = 1 + (step / 11) % 3;
        let busy = 0.82 + 0.08 * wave(step, 41);

        self.prefill += prefill;
        self.generated += generation;
        self.reused += prefill * 0.7;
        self.rounds += verify;
        self.accepted += verify * acceptance;
        self.verified += verify * 3.0;
        self.completed += active as f64 * 0.3;
        self.host_hits += 3.0;
        self.host_lookups += 5.0;
        self.host_reused += 400.0;
        self.bytes_out += 1.2e8;
        self.bytes_in += 9.5e7;
        self.lookups += 3.0;
        self.hits += if step.is_multiple_of(5) { 1.0 } else { 2.0 };
        self.execution_ns += busy * 1e9;
        self.executions += verify;
        self.cancelled += f64::from(step.is_multiple_of(43));
        self.preemptions += f64::from(step.is_multiple_of(89));
        self.rejected += f64::from(step.is_multiple_of(97));
        self.offload_bytes += 1.8e8 + 4.0e7 * wave(step, 19);
        self.disk_bytes += 2.0e7;
        self.commands += 120.0;
        self.engram_hits += 9000.0 + 600.0 * wave(step, 33);
        self.engram_misses += 1000.0;
        self.engram_disk += 1.2e8;
        self.cpu += 1.12 + 0.1 * wave(step, 27);
        // One request completes about every three seconds; token times every second.
        if step.is_multiple_of(3) {
            let [ttft, _, _, e2e, queue] = &mut self.histograms;
            ttft.observe(0.30 + 0.12 * wave(step, 17) + 0.6 * f64::from(step.is_multiple_of(31)));
            e2e.observe(6.0 + 2.5 * wave(step, 23));
            queue
                .observe(0.004 + 0.003 * wave(step, 13) + 0.2 * f64::from(step.is_multiple_of(37)));
        }
        for k in 0..4 {
            let [_, itl, tpot, _, _] = &mut self.histograms;
            itl.observe(0.026 + 0.006 * wave(step + k * 5, 11));
            tpot.observe(0.024 + 0.004 * wave(step + k * 3, 19));
        }
        self.step += 1;

        let pending = u64::from(self.step % 37 < 3);
        let free_kv = 262_144 - active * 4096;
        // Pages of 128 tokens: 2048 on the GPU, 2048 in host memory.
        let in_use_pages = (524_288 - 98_304 - free_kv) / 128;
        let free_pages = free_kv / 128;
        let mut text = format!(
            "flare_active_requests {active}\n\
             flare_pending_requests {pending}\n\
             flare_free_request_slots {free}\n\
             flare_requests_completed_total {completed}\n\
             flare_requests_failed_total 2\n\
             flare_first_response_median_seconds {median}\n\
             flare_first_response_samples {samples}\n\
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
             flare_host_cache_lookups_total {host_lookups}\n\
             flare_host_cache_reused_tokens_total {host_reused}\n\
             flare_host_cache_memory_records 42\n\
             flare_host_cache_disk_records 118\n\
             flare_host_cache_memory_bytes 13314398618\n\
             flare_host_cache_disk_bytes 126701535232\n\
             flare_host_cache_store_failed_total 0\n\
             flare_host_cache_fetch_failed_total 0\n\
             flare_host_cache_bytes_out_total {bytes_out}\n\
             flare_host_cache_bytes_in_total {bytes_in}\n\
             flare_parked_requests {pending}\n\
             flare_swapped_requests 0\n\
             flare_retiring_request_slots 0\n\
             flare_admission_rejections_total{{reason=\"generation_capacity\"}} 0\n\
             flare_admission_rejections_total{{reason=\"http_slots\"}} 0\n\
             flare_admission_rejections_total{{reason=\"request_queue\"}} {rejected}\n\
             flare_requests_admitted_total {admitted}\n\
             flare_requests_cancelled_total {cancelled}\n\
             flare_preemptions_total {preemptions}\n\
             flare_requests_finished_total{{finish_reason=\"stop\"}} {stopped}\n\
             flare_requests_finished_total{{finish_reason=\"length\"}} {length}\n\
             flare_requests_finished_total{{finish_reason=\"tool_calls\"}} 0\n\
             flare_http_inflight_requests {inflight}\n\
             flare_http_request_capacity 64\n\
             flare_http_requests_total{{api=\"chat\"}} {chat}\n\
             flare_http_requests_total{{api=\"completions\"}} 37\n\
             flare_http_requests_total{{api=\"messages\"}} 0\n\
             flare_generated_tokens_last_minute {last_minute}\n\
             flare_scheduler_execution_nanoseconds_total{{reason=\"ordinary\"}} {execution_ns}\n\
             flare_scheduler_execution_nanoseconds_total{{reason=\"discovery\"}} 41000000000\n\
             flare_scheduler_executions_total{{reason=\"ordinary\"}} {executions}\n\
             flare_scheduler_executions_total{{reason=\"discovery\"}} 2100\n\
             flare_request_kv_pages {request_pages}\n\
             flare_reserved_kv_pages 40\n\
             flare_total_kv_pages 4096\n\
             flare_cached_kv_pages_pinned 128\n\
             flare_cached_kv_pages_idle 640\n\
             flare_device_kv_pages 2048\n\
             flare_free_device_kv_pages {free_device}\n\
             flare_host_kv_pages 2048\n\
             flare_free_host_kv_pages 1500\n\
             flare_kv_page_tokens 128\n\
             flare_kv_cache_usage_ratio {usage}\n\
             flare_cache_lookups_total {lookups}\n\
             flare_cache_hits_total {hits}\n\
             flare_async_transfer_bytes_host_to_dev_total{{channel=\"kv\",rank=\"0\"}} {offload_kv}\n\
             flare_async_transfer_bytes_host_to_dev_total{{channel=\"weights\",rank=\"0\"}} {offload_weights}\n\
             flare_async_transfer_bytes_disk_to_host_total{{channel=\"kv\",rank=\"0\"}} 0\n\
             flare_async_transfer_bytes_disk_to_dev_total{{channel=\"weights\",rank=\"0\"}} {disk_bytes}\n\
             flare_async_transfer_device_pool_bytes{{channel=\"kv\",rank=\"0\"}} 2147483648\n\
             flare_async_transfer_device_pool_bytes{{channel=\"weights\",rank=\"0\"}} 2147483648\n\
             flare_async_transfer_host_pool_bytes{{channel=\"kv\",rank=\"0\"}} 34359738368\n\
             flare_async_transfer_submitted_cmds_total{{channel=\"kv\",rank=\"0\"}} {commands}\n\
             flare_async_transfer_completed_cmds_total{{channel=\"kv\",rank=\"0\"}} {commands}\n\
             flare_async_transfer_rejected_cmds_total{{channel=\"kv\",rank=\"0\"}} 0\n\
             flare_async_transfer_canceled_cmds_total{{channel=\"kv\",rank=\"0\"}} 0\n\
             flare_async_transfer_last_error{{channel=\"kv\",rank=\"0\"}} 0\n\
             flare_engram_row_cache_hits_total {engram_hits}\n\
             flare_engram_row_cache_misses_total {engram_misses}\n\
             flare_engram_row_cache_bytes 12884901888\n\
             flare_engram_row_cache_resident_rows 1200000\n\
             flare_engram_row_cache_capacity_rows 2000000\n\
             flare_engram_disk_bytes_total {engram_disk}\n\
             flare_engram_gather_outcomes_total{{outcome=\"cache\"}} {gathers_cache}\n\
             flare_engram_gather_outcomes_total{{outcome=\"ram\"}} {gathers_ram}\n\
             process_cpu_seconds_total {cpu}\n\
             process_resident_memory_bytes 13314398618\n\
             process_open_fds 312\n",
            free = 8 - active,
            completed = self.completed.floor(),
            median = 0.42 + 0.03 * wave(self.step, 120),
            samples = 38 + self.step % 7,
            uptime = 8820 + self.step,
            prefill = self.prefill.floor(),
            generated = self.generated.floor(),
            reused = self.reused.floor(),
            rounds = self.rounds.floor(),
            accepted = self.accepted.floor(),
            verified = self.verified.floor(),
            host_hits = self.host_hits.floor(),
            host_lookups = self.host_lookups.floor(),
            host_reused = self.host_reused.floor(),
            bytes_out = self.bytes_out.floor(),
            bytes_in = self.bytes_in.floor(),
            rejected = self.rejected,
            admitted = self.completed.floor() + 3.0 + self.cancelled,
            cancelled = self.cancelled,
            preemptions = self.preemptions,
            stopped = (self.completed * 0.9).floor(),
            length = (self.completed * 0.1).floor(),
            inflight = active + pending,
            chat = self.completed.floor() - 32.0,
            last_minute = (generation * 60.0 / 5.0).round() * 5.0,
            execution_ns = self.execution_ns.floor(),
            executions = self.executions.floor(),
            request_pages = in_use_pages - 40,
            free_device = free_pages - 1500,
            usage = in_use_pages as f64 / 4096.0,
            lookups = self.lookups,
            hits = self.hits,
            offload_kv = (self.offload_bytes * 0.75).floor(),
            offload_weights = (self.offload_bytes * 0.25).floor(),
            disk_bytes = self.disk_bytes.floor(),
            commands = self.commands,
            engram_hits = self.engram_hits.floor(),
            engram_misses = self.engram_misses,
            engram_disk = self.engram_disk.floor(),
            gathers_cache = 9 * self.step,
            gathers_ram = self.step,
            cpu = (self.cpu * 100.0).floor() / 100.0,
        );
        for histogram in &self.histograms {
            histogram.render(&mut text);
        }
        text
    }
}

/// Synthetic GPUs for `GpuSource`: busy and deterministic. With two or more
/// discrete GPUs the last one throttles (software thermal, running warm);
/// `--demo=gb10` is one integrated GPU whose memory is the system's.
pub struct DemoGpus {
    kind: Demo,
    step: u64,
}

impl DemoGpus {
    /// The GPUs `kind` describes.
    pub fn new(kind: Demo) -> DemoGpus {
        DemoGpus { kind, step: 0 }
    }

    fn count(&self) -> u16 {
        match self.kind {
            Demo::Gpus(count) => count,
            Demo::Gb10 => 1,
        }
    }

    fn throttles(&self, index: u16) -> bool {
        self.count() > 1 && index + 1 == self.count()
    }
}

impl GpuBackend for DemoGpus {
    fn inventory(&mut self) -> Result<Inventory, GpuError> {
        if self.count() == 0 {
            return Err(GpuError::NoDevices);
        }
        let gpus = match self.kind {
            Demo::Gb10 => vec![GpuInfo {
                index: 0,
                name: GB10_NAME.to_owned(),
                uuid: "GPU-00000000-0000-4000-8000-00000000gb10".to_owned(),
                bus_id: None,
                max_sm_mhz: Some(3003.0),
                max_mem_mhz: None,
                slowdown_c: Some(95.0),
                link_gen_max: None,
                link_width_max: None,
                integrated: true,
            }],
            Demo::Gpus(count) => (0..count)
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
                .collect(),
        };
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
            .map(|g| {
                let mut reading = match (want.fast, g.integrated) {
                    (false, _) => GpuReading {
                        index: g.index,
                        ..GpuReading::default()
                    },
                    (true, true) => gb10_reading(step, want),
                    (true, false) => demo_reading(g.index, step, self.throttles(g.index), want),
                };
                if want.pcie && !g.integrated {
                    let phase = step + u64::from(g.index) * 7;
                    reading.pcie_rx = Some((1.2e9 + 3.0e8 * wave(phase, 11)).round());
                    reading.pcie_tx = Some((4.0e8 + 1.0e8 * wave(phase, 17)).round());
                }
                reading
            })
            .collect();
        let procs = want.procs.then(|| {
            let mut procs: Vec<GpuProc> = gpus
                .iter()
                .map(|g| GpuProc {
                    pid: 41822,
                    name: Some("flare".to_owned()),
                    kind: ProcKind::Compute,
                    gpu: g.index,
                    mem: Some(
                        (match (g.integrated, self.throttles(g.index)) {
                            (true, _) => 58,
                            (false, true) => 11,
                            (false, false) => 13,
                        }) << 30,
                    ),
                })
                .collect();
            if gpus.iter().any(|g| g.index == 0 && !g.integrated) {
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
            fields: want.fast.then(FieldReport::default),
        })
    }
}

/// One synthetic discrete GPU at sample `step`; GPUs are out of phase.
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
        pcie_rx: None,
        pcie_tx: None,
    }
}

/// The synthetic GB10: memory is the system's 119.7 GiB, no PCIe link, no fan.
fn gb10_reading(step: u64, _want: Want) -> GpuReading {
    let util = 78.0 + 6.0 * wave(step, 29);
    GpuReading {
        index: 0,
        lost: false,
        util: Some(util.round()),
        mem_busy: Some((util * 0.6).round()),
        mem_used: Some(((61.5 + 0.8 * wave(step, 53)) * GIB).round()),
        mem_total: Some(119.7 * GIB),
        mem_reserved: None,
        power_w: Some((38.0 + 3.0 * wave(step, 19)).round()),
        power_limit_w: None,
        temp_c: Some((64.0 + 2.0 * wave(step, 41)).round()),
        sm_mhz: Some(2405.0),
        mem_mhz: None,
        pstate: Some(0),
        throttle: Some(0),
        link_gen: None,
        link_width: None,
        fan_pct: None,
        enc_pct: Some(0.0),
        dec_pct: Some(0.0),
        pcie_rx: None,
        pcie_tx: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        flare::{metrics, prom::Scanner},
        model::metric::{Instance, Kind},
    };
    use std::collections::HashMap;

    #[test]
    fn every_flare_metric_is_present_and_nothing_is_skipped() {
        let mut server = Server::default();
        let mut batch = Batch::default();
        let stats = Scanner::new(metrics::ALL).scan(&server.next(), &mut batch);
        // Only the histograms' `_sum` and `_count` lines go unread.
        assert_eq!((stats.unknown, stats.malformed), (10, 0));
        for metric in metrics::ALL {
            assert!(batch.carries(metric), "{} is missing", metric.id);
        }
        assert_eq!(batch.histograms().len(), 5);
    }

    #[test]
    fn counters_only_go_up_and_the_sequence_is_deterministic() {
        let (mut a, mut b) = (Server::default(), Server::default());
        let mut previous: HashMap<(&str, Instance), f64> = HashMap::new();
        for step in 0..400 {
            let text = a.next();
            assert_eq!(text, b.next());
            let mut batch = Batch::default();
            Scanner::new(metrics::ALL).scan(&text, &mut batch);
            for r in batch.readings() {
                if r.metric.kind == Kind::Counter {
                    let last = previous.insert((r.metric.id, r.instance.clone()), r.value);
                    assert!(
                        last.is_none_or(|last| r.value >= last),
                        "{} {:?} went back at step {step}",
                        r.metric.id,
                        r.instance
                    );
                }
            }
            for h in batch.histograms() {
                assert!(h.counts.is_sorted(), "{} is cumulative", h.metric.id);
            }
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
