//! The only file that touches NVML. It reads and never writes: every call
//! here is a getter, and clippy bans the setters.
//!
//! `nvml-wrapper` loads `libnvidia-ml.so.1` at run time, so the binary starts
//! without a driver. The handle is created once, shared by both GPU sources,
//! and leaked: `nvmlShutdown` is never called, since each init/shutdown cycle
//! can leak an eventfd and dropping the handle unloads the library. GPUs are
//! looked up by UUID on every read, so a renumbering cannot mix them up.
//!
//! A figure NVML does not support on a GPU is asked once and then never
//! again (the capability cache); one that fails for another reason reads `—`,
//! is retried, and its reason goes to the diagnostics.

use std::{collections::HashSet, ffi::OsStr, path::Path, sync::OnceLock};

use nvml_wrapper::{
    Device, Nvml,
    enum_wrappers::device::{Clock, PcieUtilCounter, TemperatureSensor, TemperatureThreshold},
    enums::device::UsedGpuMemory,
    error::NvmlError,
    struct_wrappers::device::ProcessInfo,
};

use crate::cli::PciBusId;

use super::{
    FieldReport, GpuBackend, GpuError, GpuFrame, GpuInfo, GpuReading, Inventory, Want,
    procs::{self, GpuProc},
    unified,
};

/// The versioned name: the unversioned `libnvidia-ml.so` only comes with
/// development packages.
const LIBRARY: &str = "libnvidia-ml.so.1";
/// NVML reports PCIe throughput in KiB per second.
const KIB: f64 = 1024.0;

static SESSION: OnceLock<&'static Nvml> = OnceLock::new();

/// The NVML handle, started on first use.
fn session() -> Result<&'static Nvml, GpuError> {
    if let Some(nvml) = SESSION.get() {
        return Ok(nvml);
    }
    let nvml = Nvml::builder()
        .lib_path(OsStr::new(LIBRARY))
        .init()
        .map_err(classify)?;
    Ok(SESSION.get_or_init(|| Box::leak(Box::new(nvml))))
}

/// Why NVML did not start.
fn classify(error: NvmlError) -> GpuError {
    match error {
        NvmlError::LibloadingError(_) | NvmlError::LibraryNotFound => {
            if !Path::new("/proc/driver/nvidia").exists() {
                GpuError::NoDriver
            } else if Path::new("/.dockerenv").exists() || Path::new("/run/.containerenv").exists()
            {
                GpuError::LibraryMissingInContainer
            } else {
                GpuError::NoLibrary
            }
        }
        NvmlError::DriverNotLoaded => GpuError::NoDriver,
        other => GpuError::InitFailed(other.to_string()),
    }
}

/// What a failed figure means for the next read.
#[derive(Debug, PartialEq, Eq)]
enum Failure {
    /// Never supported here: do not ask again.
    Permanent,
    /// Busy or not ready: ask again next time, quietly.
    Transient,
    /// Anything else: ask again, and say why in the diagnostics.
    Reported,
}

fn failure(error: &NvmlError) -> Failure {
    match error {
        NvmlError::NotSupported
        | NvmlError::FunctionNotFound
        | NvmlError::FailedToLoadSymbol(_)
        | NvmlError::UnexpectedVariant(24 | 26) => Failure::Permanent,
        NvmlError::NotFound
        | NvmlError::Timeout
        | NvmlError::InUse
        | NvmlError::UnexpectedVariant(27) => Failure::Transient,
        _ => Failure::Reported,
    }
}

/// NVML through `nvml-wrapper`, with a capability cache per GPU and figure.
#[derive(Default)]
pub struct NvmlBackend {
    unsupported: HashSet<(u16, &'static str)>,
    failing: Vec<(u16, &'static str, String)>,
}

impl NvmlBackend {
    /// Reads one figure unless NVML said it is unsupported on this GPU.
    fn get<T>(
        &mut self,
        gpu: u16,
        figure: &'static str,
        call: impl FnOnce() -> Result<T, NvmlError>,
    ) -> Option<T> {
        if self.unsupported.contains(&(gpu, figure)) {
            return None;
        }
        match call() {
            Ok(value) => Some(value),
            Err(error) => {
                match failure(&error) {
                    Failure::Permanent => {
                        self.unsupported.insert((gpu, figure));
                    }
                    Failure::Transient => {}
                    Failure::Reported => self.failing.push((gpu, figure, error.to_string())),
                }
                None
            }
        }
    }

    /// The fast tier for one GPU, plus the fan when asked.
    fn fast(&mut self, device: &Device<'_>, gpu: &GpuInfo, want: Want) -> GpuReading {
        let i = gpu.index;
        let utilization = self.get(i, "utilization", || device.utilization_rates());
        let memory = if gpu.integrated {
            unified::memory().map(|(used, total)| (used, total, None))
        } else {
            self.get(i, "memory", || device.memory_info())
                .filter(|m| m.total != 0 && m.total != u64::MAX)
                .map(|m| (m.used as f64, m.total as f64, Some(m.reserved as f64)))
        };
        let watts = |milliwatts: u32| f64::from(milliwatts) / 1000.0;
        let fan = if want.fan {
            self.get(i, "fan count", || device.num_fans())
                .filter(|n| *n > 0)
                .and_then(|_| self.get(i, "fan", || device.fan_speed(0)))
                .map(f64::from)
        } else {
            None
        };
        let link = |this: &mut Self, figure, call: fn(&Device<'_>) -> Result<u32, NvmlError>| {
            if gpu.integrated {
                None
            } else {
                this.get(i, figure, || call(device)).and_then(small)
            }
        };
        GpuReading {
            index: i,
            lost: false,
            util: utilization.as_ref().map(|u| f64::from(u.gpu)),
            mem_busy: utilization.as_ref().map(|u| f64::from(u.memory)),
            mem_used: memory.map(|m| m.0),
            mem_total: memory.map(|m| m.1),
            mem_reserved: memory.and_then(|m| m.2),
            power_w: self.get(i, "power", || device.power_usage()).map(watts),
            power_limit_w: self
                .get(i, "power limit", || device.enforced_power_limit())
                .map(watts),
            temp_c: self
                .get(i, "temperature", || {
                    device.temperature(TemperatureSensor::Gpu)
                })
                .map(f64::from),
            sm_mhz: self
                .get(i, "SM clock", || device.clock_info(Clock::SM))
                .map(f64::from),
            mem_mhz: self
                .get(i, "memory clock", || device.clock_info(Clock::Memory))
                .map(f64::from),
            pstate: self
                .get(i, "P-state", || device.performance_state())
                .map(|p| p.as_c())
                .filter(|p| *p <= 15)
                .and_then(small),
            throttle: self
                .get(i, "throttle", || device.current_throttle_reasons())
                .map(|r| r.bits()),
            link_gen: link(self, "PCIe gen", |d| d.current_pcie_link_gen()),
            link_width: link(self, "PCIe width", |d| d.current_pcie_link_width()),
            fan_pct: fan,
            enc_pct: self
                .get(i, "encoder", || device.encoder_utilization())
                .map(|u| f64::from(u.utilization)),
            dec_pct: self
                .get(i, "decoder", || device.decoder_utilization())
                .map(|u| f64::from(u.utilization)),
            pcie_rx: None,
            pcie_tx: None,
        }
    }

    /// PCIe throughput: a 20 ms sample each way.
    fn pcie(&mut self, device: &Device<'_>, gpu: &GpuInfo) -> GpuReading {
        let i = gpu.index;
        let rate = |kib: u32| f64::from(kib) * KIB;
        GpuReading {
            index: i,
            pcie_rx: self
                .get(i, "PCIe RX", || {
                    device.pcie_throughput(PcieUtilCounter::Receive)
                })
                .map(rate),
            pcie_tx: self
                .get(i, "PCIe TX", || {
                    device.pcie_throughput(PcieUtilCounter::Send)
                })
                .map(rate),
            ..GpuReading::default()
        }
    }

    fn report(&self) -> FieldReport {
        let mut unsupported: Vec<(u16, &'static str)> = self.unsupported.iter().copied().collect();
        unsupported.sort_unstable();
        FieldReport {
            unsupported,
            failing: self.failing.clone(),
        }
    }
}

impl GpuBackend for NvmlBackend {
    fn inventory(&mut self) -> Result<Inventory, GpuError> {
        let nvml = session()?;
        let count = nvml
            .device_count()
            .map_err(|e| GpuError::InitFailed(e.to_string()))?;
        let gpus: Vec<GpuInfo> = (0..count)
            .filter_map(|index| {
                let device = nvml.device_by_index(index).ok()?;
                info(&device, u16::try_from(index).ok()?)
            })
            .collect();
        if gpus.is_empty() {
            return Err(GpuError::NoDevices);
        }
        Ok(Inventory {
            gpus,
            driver: nvml.sys_driver_version().ok(),
            nvml: nvml.sys_nvml_version().ok(),
        })
    }

    fn read(&mut self, gpus: &[GpuInfo], want: Want) -> Result<GpuFrame, GpuError> {
        let nvml = session()?;
        self.failing.clear();
        let mut frame = GpuFrame {
            gpus: Vec::with_capacity(gpus.len()),
            procs: want.procs.then(Vec::new),
            fields: None,
        };
        let mut last_error = None;
        for gpu in gpus {
            match nvml.device_by_uuid(gpu.uuid.as_str()) {
                Ok(device) => {
                    let mut reading = if want.fast {
                        self.fast(&device, gpu, want)
                    } else {
                        GpuReading {
                            index: gpu.index,
                            ..GpuReading::default()
                        }
                    };
                    if want.pcie {
                        let pcie = self.pcie(&device, gpu);
                        reading.pcie_rx = pcie.pcie_rx;
                        reading.pcie_tx = pcie.pcie_tx;
                    }
                    frame.gpus.push(reading);
                    if let Some(list) = &mut frame.procs {
                        list.extend(processes(&device, gpu.index));
                    }
                }
                Err(error) => {
                    last_error = Some(error);
                    frame.gpus.push(GpuReading::lost(gpu.index));
                }
            }
        }
        if want.fast {
            frame.fields = Some(self.report());
        }
        match last_error {
            Some(error) if frame.gpus.iter().all(|g| g.lost) => {
                Err(GpuError::Lost(error.to_string()))
            }
            _ => Ok(frame),
        }
    }
}

/// The static tier for one GPU; `None` if it has no UUID to key it by.
fn info(device: &Device<'_>, index: u16) -> Option<GpuInfo> {
    let uuid = device.uuid().ok()?;
    let integrated = match device.memory_info() {
        Ok(memory) => memory.total == 0 || memory.total == u64::MAX,
        Err(error) => matches!(error, NvmlError::NotSupported),
    };
    Some(GpuInfo {
        index,
        name: device.name().unwrap_or_else(|_| format!("GPU {index}")),
        uuid,
        bus_id: device
            .pci_info()
            .ok()
            .and_then(|pci| PciBusId::parse(&pci.bus_id)),
        max_sm_mhz: device.max_clock_info(Clock::SM).ok().map(f64::from),
        max_mem_mhz: device.max_clock_info(Clock::Memory).ok().map(f64::from),
        slowdown_c: device
            .temperature_threshold(TemperatureThreshold::Slowdown)
            .ok()
            .map(f64::from),
        link_gen_max: device.max_pcie_link_gen().ok().and_then(small),
        link_width_max: device.max_pcie_link_width().ok().and_then(small),
        integrated,
    })
}

/// Compute, MPS and graphics processes, merged by PID.
fn processes(device: &Device<'_>, index: u16) -> Vec<GpuProc> {
    let pairs = |list: Result<Vec<ProcessInfo>, NvmlError>| {
        list.unwrap_or_default().into_iter().map(|p| {
            let memory = match p.used_gpu_memory {
                UsedGpuMemory::Used(bytes) => Some(bytes),
                UsedGpuMemory::Unavailable => None,
            };
            (p.pid, memory)
        })
    };
    let compute = pairs(device.running_compute_processes())
        .chain(pairs(device.mps_running_compute_processes()));
    let graphics = pairs(device.running_graphics_processes());
    procs::merge(index, compute, graphics, procs::comm)
}

fn small(value: u32) -> Option<u8> {
    u8::try_from(value).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_library_is_classified() {
        let error = classify(NvmlError::LibraryNotFound);
        assert!(matches!(
            error,
            GpuError::NoDriver | GpuError::NoLibrary | GpuError::LibraryMissingInContainer
        ));
        assert_eq!(classify(NvmlError::DriverNotLoaded), GpuError::NoDriver);
        assert!(matches!(
            classify(NvmlError::NoPermission),
            GpuError::InitFailed(_)
        ));
    }

    #[test]
    fn unsupported_figures_are_asked_once() {
        let mut backend = NvmlBackend::default();
        let mut calls = 0;
        for _ in 0..3 {
            let value: Option<u32> = backend.get(0, "fan", || {
                calls += 1;
                Err(NvmlError::NotSupported)
            });
            assert_eq!(value, None);
        }
        assert_eq!(calls, 1, "the cache answers after the first refusal");
        let busy: Option<u32> = backend.get(0, "power", || Err(NvmlError::Timeout));
        assert_eq!(busy, None);
        let odd: Option<u32> = backend.get(1, "power", || Err(NvmlError::Unknown));
        assert_eq!(odd, None);
        let report = backend.report();
        assert_eq!(report.unsupported, [(0, "fan")]);
        assert_eq!(
            report.failing.len(),
            1,
            "only the unexplained failure is reported"
        );
        assert_eq!(report.failing[0].0, 1);
        assert_eq!(
            failure(&NvmlError::UnexpectedVariant(26)),
            Failure::Permanent
        );
        assert_eq!(
            failure(&NvmlError::UnexpectedVariant(27)),
            Failure::Transient
        );
    }
}
