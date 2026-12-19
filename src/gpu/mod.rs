//! GPUs: what NVML reports, published as ordinary metrics and facts.
//!
//! `nvml.rs` is the only file that touches the vendor library; it produces the
//! plain structs below. `GpuSource` owns the schedule and turns them into
//! metrics (one instance per GPU index) and facts. `--demo` runs the same
//! source over a synthetic backend.

pub mod alarms;
pub mod metrics;
#[cfg(feature = "nvml")]
pub mod nvml;
pub mod panels;
pub mod procs;
pub mod source;
pub mod throttle;
pub mod unified;

use std::{fmt, time::Duration};

use crate::{
    cli::{GpuSelector, PciBusId},
    feature::Feature,
    model::{
        batch::Batch,
        metric::{Instance, Metric},
        source::{Source, SourceError},
    },
};

use procs::{GpuProc, GpuProcs};
use source::GpuSource;

/// The GPU source's name.
pub const NAME: &str = "gpu";
/// The PCIe lane's name.
pub const PCIE: &str = "pcie";

/// The GPU feature: NVML behind two `GpuSource`s, the fast figures and the
/// slow PCIe lane (one NVML session), and the GPU panels.
pub fn feature(selectors: Vec<GpuSelector>, interval: Duration) -> Feature {
    #[cfg(feature = "nvml")]
    let backend = nvml::NvmlBackend::default;
    #[cfg(not(feature = "nvml"))]
    let backend = || NoNvml;
    feature_with(vec![
        Box::new(GpuSource::new(backend(), selectors.clone(), interval)),
        Box::new(GpuSource::pcie(backend(), selectors, interval)),
    ])
}

/// The same feature around other sources (`--demo`).
pub fn feature_with(sources: Vec<Box<dyn Source>>) -> Feature {
    Feature {
        sources,
        derived: Vec::new(),
        alarms: alarms::alarms(),
        panels: panels::panels(),
    }
}

/// Static facts about one GPU, read once.
#[derive(Clone, Debug, PartialEq)]
pub struct GpuInfo {
    /// NVML index, as `nvidia-smi` numbers GPUs.
    pub index: u16,
    /// Marketing name.
    pub name: String,
    /// `GPU-…`; GPUs are keyed by it.
    pub uuid: String,
    /// PCI address; integrated GPUs have none.
    pub bus_id: Option<PciBusId>,
    /// Highest SM clock.
    pub max_sm_mhz: Option<f64>,
    /// Highest memory clock.
    pub max_mem_mhz: Option<f64>,
    /// Temperature at which the GPU slows itself down.
    pub slowdown_c: Option<f64>,
    /// Highest PCIe generation of the link.
    pub link_gen_max: Option<u8>,
    /// Widest PCIe link.
    pub link_width_max: Option<u8>,
    /// Shares system memory (GB10, Tegra): no memory figures of its own.
    pub integrated: bool,
}

/// What the backend finds at start-up.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Inventory {
    /// Every GPU, in index order.
    pub gpus: Vec<GpuInfo>,
    /// Driver version, for the diagnostics.
    pub driver: Option<String>,
    /// NVML version, for the diagnostics.
    pub nvml: Option<String>,
}

/// The GPUs shown (after `--gpu`), as a fact the panels read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GpuInventory {
    /// The GPUs shown, in index order.
    pub gpus: Vec<GpuInfo>,
    /// Set when `--gpu` matched nothing: what to say instead.
    pub unmatched: Option<String>,
    /// Driver version.
    pub driver: Option<String>,
    /// NVML version.
    pub nvml: Option<String>,
}

impl GpuInventory {
    /// The GPU with this index, if shown.
    pub fn get(&self, index: u16) -> Option<&GpuInfo> {
        self.gpus.iter().find(|g| g.index == index)
    }
}

/// One GPU's fast figures. `None` means unsupported or unread, never 0.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GpuReading {
    /// NVML index.
    pub index: u16,
    /// NVML says the GPU fell off the bus, or it can no longer be found.
    pub lost: bool,
    /// GPU utilisation, %.
    pub util: Option<f64>,
    /// Memory-controller busy time, %.
    pub mem_busy: Option<f64>,
    /// Memory used, bytes (what `nvidia-smi` shows).
    pub mem_used: Option<f64>,
    /// Memory total, bytes.
    pub mem_total: Option<f64>,
    /// Memory reserved by the driver, bytes.
    pub mem_reserved: Option<f64>,
    /// Power draw, W.
    pub power_w: Option<f64>,
    /// Enforced power limit, W.
    pub power_limit_w: Option<f64>,
    /// Temperature, °C.
    pub temp_c: Option<f64>,
    /// SM clock, MHz.
    pub sm_mhz: Option<f64>,
    /// Memory clock, MHz.
    pub mem_mhz: Option<f64>,
    /// P-state, 0 (fastest) to 15.
    pub pstate: Option<u8>,
    /// Clock-event (throttle) reasons, raw bits.
    pub throttle: Option<u64>,
    /// Current PCIe generation.
    pub link_gen: Option<u8>,
    /// Current PCIe width.
    pub link_width: Option<u8>,
    /// Fan speed, % (medium tier).
    pub fan_pct: Option<f64>,
    /// Encoder utilisation, %.
    pub enc_pct: Option<f64>,
    /// Decoder utilisation, %.
    pub dec_pct: Option<f64>,
    /// PCIe receive, bytes per second over a 20 ms sample (PCIe lane).
    pub pcie_rx: Option<f64>,
    /// PCIe transmit, bytes per second over a 20 ms sample (PCIe lane).
    pub pcie_tx: Option<f64>,
}

impl GpuReading {
    /// A GPU that no longer answers.
    pub fn lost(index: u16) -> GpuReading {
        GpuReading {
            index,
            lost: true,
            ..GpuReading::default()
        }
    }
}

/// One read of every GPU shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GpuFrame {
    /// One reading per GPU shown.
    pub gpus: Vec<GpuReading>,
    /// The processes on them, when this read covered the medium tier.
    pub procs: Option<Vec<GpuProc>>,
    /// Which figures NVML cannot give, and which failed this read.
    pub fields: Option<FieldReport>,
}

/// Per-GPU figures NVML does not support (asked once, never again) and
/// figures whose last read failed, with why: a fact for the diagnostics.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FieldReport {
    /// `(GPU index, figure)` NVML does not support.
    pub unsupported: Vec<(u16, &'static str)>,
    /// `(GPU index, figure, reason)` that failed this read.
    pub failing: Vec<(u16, &'static str, String)>,
}

/// What a read covers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Want {
    /// The fast figures (every poll of the GPU source).
    pub fast: bool,
    /// The process lists (every 2 s).
    pub procs: bool,
    /// The fan speed (every fifth poll).
    pub fan: bool,
    /// PCIe throughput: two 20 ms samples, so it has a lane of its own.
    pub pcie: bool,
}

/// The seam between the schedule and the vendor library: NVML, or `--demo`.
pub trait GpuBackend: Send + 'static {
    /// The static tier, once (and again after a failure).
    fn inventory(&mut self) -> Result<Inventory, GpuError>;

    /// Reads the GPUs in `gpus`. A GPU that stops answering is a `lost`
    /// reading; an error means none could be read.
    fn read(&mut self, gpus: &[GpuInfo], want: Want) -> Result<GpuFrame, GpuError>;
}

/// Why there are no GPU figures.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GpuError {
    /// `libnvidia-ml.so.1` is not installed.
    NoLibrary,
    /// No NVIDIA kernel driver (`/proc/driver/nvidia` is missing).
    NoDriver,
    /// The driver is on the host but the library is not in this container.
    LibraryMissingInContainer,
    /// NVML loaded but did not start.
    InitFailed(String),
    /// NVML started but reports no GPU.
    NoDevices,
    /// Every GPU stopped answering.
    Lost(String),
    /// This build has no NVML support (the `nvml` feature is off).
    BuiltWithout,
}

impl GpuError {
    /// How long to wait before the `attempt`-th retry (1-based); `None` never.
    pub fn retry_after(&self, attempt: u32) -> Option<Duration> {
        let secs = match self {
            GpuError::BuiltWithout => return None,
            GpuError::InitFailed(_) => 30u64
                .saturating_mul(1u64 << attempt.saturating_sub(1).min(4))
                .min(300),
            GpuError::Lost(_) => match attempt {
                0 | 1 => 1,
                2 => 5,
                _ => 30,
            },
            GpuError::NoLibrary
            | GpuError::NoDriver
            | GpuError::LibraryMissingInContainer
            | GpuError::NoDevices => 30,
        };
        Some(Duration::from_secs(secs))
    }

    /// The error as a source error: permanent ones stop the source.
    pub fn to_source(&self) -> SourceError {
        match self {
            GpuError::BuiltWithout => SourceError::Unavailable(self.to_string()),
            _ => SourceError::Unreachable(self.to_string()),
        }
    }
}

impl fmt::Display for GpuError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GpuError::NoLibrary => f.write_str(
                "libnvidia-ml.so.1 not found (no NVIDIA driver, or a container without NVIDIA_DRIVER_CAPABILITIES=utility)",
            ),
            GpuError::NoDriver => f.write_str("no NVIDIA driver is loaded"),
            GpuError::LibraryMissingInContainer => f.write_str(
                "libnvidia-ml.so.1 is not in this container (start it with NVIDIA_DRIVER_CAPABILITIES=utility)",
            ),
            GpuError::InitFailed(why) => write!(f, "NVML did not start: {why}"),
            GpuError::NoDevices => f.write_str("NVML found no GPU"),
            GpuError::Lost(why) => write!(f, "the GPUs stopped answering: {why}"),
            GpuError::BuiltWithout => f.write_str("this build of flare-top has no NVML support"),
        }
    }
}

/// The backend of a build without the `nvml` feature.
#[cfg(not(feature = "nvml"))]
struct NoNvml;

#[cfg(not(feature = "nvml"))]
impl GpuBackend for NoNvml {
    fn inventory(&mut self) -> Result<Inventory, GpuError> {
        Err(GpuError::BuiltWithout)
    }

    fn read(&mut self, _gpus: &[GpuInfo], _want: Want) -> Result<GpuFrame, GpuError> {
        Err(GpuError::BuiltWithout)
    }
}

/// Turns one frame into metrics (one instance per GPU index) and, when the
/// frame has them, the process list.
pub fn publish(frame: GpuFrame, out: &mut Batch) {
    use metrics::*;
    for gpu in &frame.gpus {
        let instance = Instance::Index(gpu.index);
        let mut put = |metric: &'static Metric, value: Option<f64>| {
            if let Some(value) = value {
                out.push_at(metric, instance.clone(), value);
            }
        };
        if gpu.lost {
            put(&LOST, Some(1.0));
            continue;
        }
        put(&LOST, Some(0.0));
        put(&UTIL, gpu.util);
        put(&MEM_BUSY, gpu.mem_busy);
        put(&MEM_USED, gpu.mem_used);
        put(&MEM_TOTAL, gpu.mem_total);
        put(&MEM_RESERVED, gpu.mem_reserved);
        put(&POWER, gpu.power_w);
        put(&POWER_LIMIT, gpu.power_limit_w);
        put(&TEMP, gpu.temp_c);
        put(&SM_CLOCK, gpu.sm_mhz);
        put(&MEM_CLOCK, gpu.mem_mhz);
        put(&PSTATE, gpu.pstate.map(f64::from));
        // Exact: the defined bits are far below 2^53.
        put(&THROTTLE, gpu.throttle.map(|bits| bits as f64));
        put(&LINK_GEN, gpu.link_gen.map(f64::from));
        put(&LINK_WIDTH, gpu.link_width.map(f64::from));
        put(&FAN, gpu.fan_pct);
        put(&ENCODER, gpu.enc_pct);
        put(&DECODER, gpu.dec_pct);
    }
    if let Some(procs) = frame.procs {
        out.fact(GpuProcs(procs));
    }
    if let Some(fields) = frame.fields {
        out.fact(fields);
    }
}

/// Turns a PCIe-lane frame into its two metrics, and nothing else: the fast
/// source owns every other GPU metric.
pub fn publish_pcie(frame: &GpuFrame, out: &mut Batch) {
    for gpu in frame.gpus.iter().filter(|g| !g.lost) {
        let instance = Instance::Index(gpu.index);
        for (metric, value) in [
            (&metrics::PCIE_RX, gpu.pcie_rx),
            (&metrics::PCIE_TX, gpu.pcie_tx),
        ] {
            if let Some(value) = value {
                out.push_at(metric, instance.clone(), value);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retries_back_off_per_kind() {
        let secs = |e: &GpuError, n| e.retry_after(n).map(|d| d.as_secs());
        let init = GpuError::InitFailed("x".to_owned());
        assert_eq!(
            (1..=6).map(|n| secs(&init, n)).collect::<Vec<_>>(),
            [30, 60, 120, 240, 300, 300].map(Some)
        );
        let lost = GpuError::Lost("x".to_owned());
        assert_eq!(
            (1..=4).map(|n| secs(&lost, n)).collect::<Vec<_>>(),
            [1, 5, 30, 30].map(Some)
        );
        assert_eq!(secs(&GpuError::NoLibrary, 9), Some(30));
        assert_eq!(secs(&GpuError::BuiltWithout, 1), None);
        assert!(matches!(
            GpuError::BuiltWithout.to_source(),
            SourceError::Unavailable(_)
        ));
    }

    #[test]
    fn a_lost_gpu_publishes_only_that_it_is_lost() {
        let frame = GpuFrame {
            gpus: vec![
                GpuReading {
                    index: 0,
                    util: Some(87.0),
                    throttle: Some(0x4),
                    ..GpuReading::default()
                },
                GpuReading::lost(1),
            ],
            procs: Some(Vec::new()),
            fields: None,
        };
        let mut batch = Batch::default();
        publish(frame, &mut batch);
        let at = |m: &Metric, i: u16| {
            batch
                .readings()
                .iter()
                .find(|r| r.metric.id == m.id && r.instance == Instance::Index(i))
                .map(|r| r.value)
        };
        assert_eq!(at(&metrics::UTIL, 0), Some(87.0));
        assert_eq!(at(&metrics::THROTTLE, 0), Some(4.0));
        assert_eq!(at(&metrics::POWER, 0), None, "unread stays absent");
        assert_eq!(at(&metrics::LOST, 1), Some(1.0));
        assert_eq!(at(&metrics::UTIL, 1), None);
    }
}
