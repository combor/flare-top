//! The only file that touches NVML. It reads and never writes: every call
//! here is a getter, and clippy bans the setters.
//!
//! `nvml-wrapper` loads `libnvidia-ml.so.1` at run time, so the binary starts
//! without a driver. The handle is created once and leaked: `nvmlShutdown` is
//! never called, since each init/shutdown cycle can leak an eventfd and
//! dropping the handle unloads the library. GPUs are looked up by UUID on
//! every read, so a renumbering cannot mix them up.

use std::{ffi::OsStr, path::Path, sync::OnceLock};

use nvml_wrapper::{
    Device, Nvml,
    enum_wrappers::device::{Clock, TemperatureSensor, TemperatureThreshold},
    enums::device::UsedGpuMemory,
    error::NvmlError,
    struct_wrappers::device::ProcessInfo,
};

use crate::cli::PciBusId;

use super::{
    GpuBackend, GpuError, GpuFrame, GpuInfo, GpuReading, Inventory, Want,
    procs::{self, GpuProc},
};

/// The versioned name: the unversioned `libnvidia-ml.so` only comes with
/// development packages.
const LIBRARY: &str = "libnvidia-ml.so.1";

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

/// NVML through `nvml-wrapper`.
pub struct NvmlBackend;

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
        let mut frame = GpuFrame {
            gpus: Vec::with_capacity(gpus.len()),
            procs: want.procs.then(Vec::new),
        };
        let mut last_error = None;
        for gpu in gpus {
            match nvml.device_by_uuid(gpu.uuid.as_str()) {
                Ok(device) => {
                    frame.gpus.push(reading(&device, gpu.index, want));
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

/// The fast tier for one GPU, plus the fan when asked.
fn reading(device: &Device<'_>, index: u16, want: Want) -> GpuReading {
    let utilization = device.utilization_rates().ok();
    let memory = device
        .memory_info()
        .ok()
        .filter(|m| m.total != 0 && m.total != u64::MAX);
    let watts = |milliwatts: u32| f64::from(milliwatts) / 1000.0;
    let fan = || {
        let fans = device.num_fans().ok()?;
        (fans > 0).then(|| device.fan_speed(0).ok().map(f64::from))?
    };
    GpuReading {
        index,
        lost: false,
        util: utilization.as_ref().map(|u| f64::from(u.gpu)),
        mem_busy: utilization.as_ref().map(|u| f64::from(u.memory)),
        mem_used: memory.as_ref().map(|m| m.used as f64),
        mem_total: memory.as_ref().map(|m| m.total as f64),
        mem_reserved: memory.as_ref().map(|m| m.reserved as f64),
        power_w: device.power_usage().ok().map(watts),
        power_limit_w: device.enforced_power_limit().ok().map(watts),
        temp_c: device
            .temperature(TemperatureSensor::Gpu)
            .ok()
            .map(f64::from),
        sm_mhz: device.clock_info(Clock::SM).ok().map(f64::from),
        mem_mhz: device.clock_info(Clock::Memory).ok().map(f64::from),
        pstate: device
            .performance_state()
            .ok()
            .map(|p| p.as_c())
            .filter(|p| *p <= 15)
            .and_then(small),
        throttle: device.current_throttle_reasons().ok().map(|r| r.bits()),
        link_gen: device.current_pcie_link_gen().ok().and_then(small),
        link_width: device.current_pcie_link_width().ok().and_then(small),
        fan_pct: if want.fan { fan() } else { None },
        enc_pct: device
            .encoder_utilization()
            .ok()
            .map(|u| f64::from(u.utilization)),
        dec_pct: device
            .decoder_utilization()
            .ok()
            .map(|u| f64::from(u.utilization)),
    }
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
}
