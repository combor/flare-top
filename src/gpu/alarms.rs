//! GPU alarms (docs/design.md, section 2.11), one state per GPU. Hardware
//! throttling and heat must persist for two samples to raise and stay raised
//! five seconds after they clear, so a single odd reading does not flash.

use std::time::Duration;

use crate::model::{
    alarm::{Alarm, Severity},
    metric::{Instance, Metric},
    store::Store,
};

use super::{
    GpuInventory,
    metrics::{LOST, MEM_TOTAL, MEM_USED, TEMP, THROTTLE},
};

/// Hardware slowdown, thermal or power-brake throttling.
pub const HW_THROTTLE: &str = "gpu.hw_throttle";
/// At or above the slowdown temperature.
pub const HOT: &str = "gpu.hot";
/// Memory 97% or more used.
pub const MEMORY_FULL: &str = "gpu.memory_full";
/// The GPU does not answer.
pub const GONE: &str = "gpu.lost";
/// Software thermal throttling.
pub const SW_THERMAL: &str = "gpu.sw_thermal";
/// Within 10°C of the slowdown temperature.
pub const WARM: &str = "gpu.warm";
/// Memory 90% or more used.
pub const MEMORY_HIGH: &str = "gpu.memory_high";

/// Every GPU alarm name, for panels that show all GPUs.
pub const ALL: &[&str] = &[
    HW_THROTTLE,
    HOT,
    MEMORY_FULL,
    GONE,
    SW_THERMAL,
    WARM,
    MEMORY_HIGH,
];

/// The hardware clock-event bits: slowdown, thermal, power brake.
const HW_BITS: u64 = 0x8 | 0x40 | 0x80;
/// Software thermal.
const SW_THERMAL_BIT: u64 = 0x20;

fn bits(store: &Store, instance: &Instance) -> u64 {
    store
        .latest_at(&THROTTLE, instance)
        .filter(|v| *v >= 0.0)
        .map_or(0, |v| v as u64)
}

/// Degrees below the slowdown threshold.
fn headroom(store: &Store, instance: &Instance) -> Option<f64> {
    let Instance::Index(index) = instance else {
        return None;
    };
    let slowdown = store.fact::<GpuInventory>()?.get(*index)?.slowdown_c?;
    Some(slowdown - store.latest_at(&TEMP, instance)?)
}

fn memory(store: &Store, instance: &Instance) -> Option<f64> {
    let total = store.latest_at(&MEM_TOTAL, instance).filter(|t| *t > 0.0)?;
    Some(store.latest_at(&MEM_USED, instance)? / total)
}

fn alarm(
    name: &'static str,
    level: Severity,
    over: &'static Metric,
    debounced: bool,
    test: fn(&Store, &Instance) -> bool,
) -> Alarm {
    let (raise_after, hold) = if debounced {
        (2, Duration::from_secs(5))
    } else {
        (1, Duration::ZERO)
    };
    Alarm {
        name,
        level,
        over,
        raise_after,
        hold,
        test,
    }
}

/// Every GPU alarm.
pub fn alarms() -> Vec<Alarm> {
    use Severity::{Alert, Notice};
    vec![
        alarm(HW_THROTTLE, Alert, &THROTTLE, true, |s, i| {
            bits(s, i) & HW_BITS != 0
        }),
        alarm(HOT, Alert, &TEMP, true, |s, i| {
            headroom(s, i).is_some_and(|h| h <= 0.0)
        }),
        alarm(MEMORY_FULL, Alert, &MEM_USED, false, |s, i| {
            memory(s, i).is_some_and(|m| m >= 0.97)
        }),
        alarm(GONE, Alert, &LOST, false, |s, i| {
            s.latest_at(&LOST, i).is_some_and(|v| v >= 1.0)
        }),
        alarm(SW_THERMAL, Notice, &THROTTLE, false, |s, i| {
            bits(s, i) & SW_THERMAL_BIT != 0
        }),
        alarm(WARM, Notice, &TEMP, false, |s, i| {
            headroom(s, i).is_some_and(|h| h <= 10.0)
        }),
        alarm(MEMORY_HIGH, Notice, &MEM_USED, false, |s, i| {
            memory(s, i).is_some_and(|m| m >= 0.90)
        }),
    ]
}
