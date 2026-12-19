//! GPU figures. Each is published once per GPU, as `Instance::Index(n)`.

use crate::model::metric::{Metric, Unit};

/// GPU utilisation.
pub const UTIL: Metric = Metric::gauge("gpu_utilization_percent", "UTIL", Unit::Percent);
/// Memory-controller busy time (not bandwidth).
pub const MEM_BUSY: Metric = Metric::gauge("gpu_memory_busy_percent", "MEM BUSY", Unit::Percent);
/// Memory used, as `nvidia-smi` shows it.
pub const MEM_USED: Metric = Metric::gauge("gpu_memory_used_bytes", "MEM", Unit::Bytes);
/// Memory total.
pub const MEM_TOTAL: Metric = Metric::gauge("gpu_memory_total_bytes", "MEM TOTAL", Unit::Bytes);
/// Memory the driver reserves.
pub const MEM_RESERVED: Metric =
    Metric::gauge("gpu_memory_reserved_bytes", "RESERVED", Unit::Bytes);
/// Power draw.
pub const POWER: Metric = Metric::gauge("gpu_power_watts", "POWER", Unit::Watts);
/// Enforced power limit.
pub const POWER_LIMIT: Metric = Metric::gauge("gpu_power_limit_watts", "LIMIT", Unit::Watts);
/// Temperature.
pub const TEMP: Metric = Metric::gauge("gpu_temperature_celsius", "TEMP", Unit::Celsius);
/// SM clock.
pub const SM_CLOCK: Metric = Metric::gauge("gpu_sm_clock_mhz", "SM", Unit::Megahertz);
/// Memory clock.
pub const MEM_CLOCK: Metric = Metric::gauge("gpu_memory_clock_mhz", "MEM CLOCK", Unit::Megahertz);
/// P-state, 0 to 15.
pub const PSTATE: Metric = Metric::gauge("gpu_pstate", "P-STATE", Unit::Count);
/// Clock-event reasons, raw bits (decoded by `throttle`).
pub const THROTTLE: Metric = Metric::gauge("gpu_throttle_reasons", "THROTTLE", Unit::Count);
/// Current PCIe generation.
pub const LINK_GEN: Metric = Metric::gauge("gpu_pcie_link_gen", "PCIE GEN", Unit::Count);
/// Current PCIe width.
pub const LINK_WIDTH: Metric = Metric::gauge("gpu_pcie_link_width", "PCIE WIDTH", Unit::Count);
/// Fan speed.
pub const FAN: Metric = Metric::gauge("gpu_fan_percent", "FAN", Unit::Percent);
/// Encoder utilisation.
pub const ENCODER: Metric = Metric::gauge("gpu_encoder_percent", "NVENC", Unit::Percent);
/// Decoder utilisation.
pub const DECODER: Metric = Metric::gauge("gpu_decoder_percent", "NVDEC", Unit::Percent);
/// 1 while the GPU does not answer, else 0.
pub const LOST: Metric = Metric::gauge("gpu_lost", "LOST", Unit::Count);

/// Every metric of the GPU source (the PCIe lane has its own).
pub const ALL: &[&Metric] = &[
    &UTIL,
    &MEM_BUSY,
    &MEM_USED,
    &MEM_TOTAL,
    &MEM_RESERVED,
    &POWER,
    &POWER_LIMIT,
    &TEMP,
    &SM_CLOCK,
    &MEM_CLOCK,
    &PSTATE,
    &THROTTLE,
    &LINK_GEN,
    &LINK_WIDTH,
    &FAN,
    &ENCODER,
    &DECODER,
    &LOST,
];

/// PCIe receive over a 20 ms sample (the PCIe lane).
pub const PCIE_RX: Metric = Metric::gauge("gpu_pcie_rx_bytes_per_second", "RX", Unit::BytesPerSec);
/// PCIe transmit over a 20 ms sample (the PCIe lane).
pub const PCIE_TX: Metric = Metric::gauge("gpu_pcie_tx_bytes_per_second", "TX", Unit::BytesPerSec);

/// The PCIe lane's metrics.
pub const PCIE_ALL: &[&Metric] = &[&PCIE_RX, &PCIE_TX];
