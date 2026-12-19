//! Flare's alarms (docs/design.md, section 2.11). The store debounces them;
//! panels ask for the worst raised level among the names they show.
//!
//! Totals are never alarming on their own, only their change over the last
//! minute: a server that failed twice yesterday is not failing now.

use std::time::Duration;

use crate::model::{
    alarm::{Alarm, Severity},
    metric::{Instance, Metric},
    store::Store,
};

use super::{
    metrics::{
        ADMISSION_REJECTIONS, FREE_REQUEST_SLOTS, HOST_CACHE_FETCH_FAILED, HOST_CACHE_STORE_FAILED,
        OFFLOAD_CANCELED, OFFLOAD_LAST_ERROR, OFFLOAD_REJECTED, PENDING_REQUESTS, PREEMPTIONS,
        REQUESTS_CANCELLED, REQUESTS_FAILED, TOTAL_KV_TOKENS,
    },
    server::KvBar,
};

/// Requests failed in the last minute.
pub const FAILED: &str = "flare.failed";
/// Requests cancelled in the last minute.
pub const CANCELLED: &str = "flare.cancelled";
/// Requests preempted in the last minute.
pub const PREEMPTED: &str = "flare.preempted";
/// Requests rejected in the last minute (per reason).
pub const REJECTED: &str = "flare.rejected";
/// Requests queued while no slot is free, for about ten samples.
pub const QUEUE_STUCK: &str = "flare.queue_stuck";
/// KV cache 90% or more in use.
pub const KV_HIGH: &str = "flare.kv_high";
/// Host-cache stores or fetches failed in the last minute.
pub const HOST_CACHE_FAILED: &str = "flare.host_cache_failed";
/// Transfer commands rejected in the last minute.
pub const OFFLOAD_REJECTED_RECENTLY: &str = "flare.offload_rejected";
/// Transfer commands canceled in the last minute.
pub const OFFLOAD_CANCELED_RECENTLY: &str = "flare.offload_canceled";
/// A fatal transfer fault (9 I/O, 10 CUDA, 11 ring overrun), latched until restart.
pub const OFFLOAD_FATAL: &str = "flare.offload_fatal";
/// Any other transfer error, latched until restart.
pub const OFFLOAD_ERROR: &str = "flare.offload_error";

/// The alarms of the Requests panel and ledger line.
pub const REQUEST_ALARMS: &[&str] = &[FAILED, CANCELLED, PREEMPTED, REJECTED, QUEUE_STUCK];
/// The alarms of the Offload panel.
pub const OFFLOAD_ALARMS: &[&str] = &[
    OFFLOAD_FATAL,
    OFFLOAD_REJECTED_RECENTLY,
    OFFLOAD_ERROR,
    OFFLOAD_CANCELED_RECENTLY,
];

const fn alarm(
    name: &'static str,
    level: Severity,
    over: &'static Metric,
    raise_after: u8,
    hold: Duration,
    test: fn(&Store, &Instance) -> bool,
) -> Alarm {
    Alarm {
        name,
        level,
        over,
        raise_after,
        hold,
        test,
    }
}

fn rose(store: &Store, metric: &Metric, instance: &Instance) -> bool {
    store.recent_at(metric, instance).is_some_and(|d| d > 0.0)
}

fn fatal(code: f64) -> bool {
    (9.0..=11.0).contains(&code)
}

/// Every Flare alarm.
pub fn alarms() -> Vec<Alarm> {
    use Severity::{Alert, Notice};
    const NOW: Duration = Duration::ZERO;
    vec![
        alarm(FAILED, Alert, &REQUESTS_FAILED, 1, NOW, |s, i| {
            rose(s, &REQUESTS_FAILED, i)
        }),
        alarm(
            OFFLOAD_REJECTED_RECENTLY,
            Alert,
            &OFFLOAD_REJECTED,
            1,
            NOW,
            |s, i| rose(s, &OFFLOAD_REJECTED, i),
        ),
        // Latched until Flare restarts, so it clears only with a new boot.
        alarm(OFFLOAD_FATAL, Alert, &OFFLOAD_LAST_ERROR, 2, NOW, |s, i| {
            s.latest_at(&OFFLOAD_LAST_ERROR, i).is_some_and(fatal)
        }),
        alarm(
            OFFLOAD_ERROR,
            Notice,
            &OFFLOAD_LAST_ERROR,
            1,
            NOW,
            |s, i| {
                s.latest_at(&OFFLOAD_LAST_ERROR, i)
                    .is_some_and(|code| code != 0.0 && !fatal(code))
            },
        ),
        alarm(CANCELLED, Notice, &REQUESTS_CANCELLED, 1, NOW, |s, i| {
            rose(s, &REQUESTS_CANCELLED, i)
        }),
        alarm(PREEMPTED, Notice, &PREEMPTIONS, 1, NOW, |s, i| {
            rose(s, &PREEMPTIONS, i)
        }),
        alarm(REJECTED, Notice, &ADMISSION_REJECTIONS, 1, NOW, |s, i| {
            rose(s, &ADMISSION_REJECTIONS, i)
        }),
        alarm(
            OFFLOAD_CANCELED_RECENTLY,
            Notice,
            &OFFLOAD_CANCELED,
            1,
            NOW,
            |s, i| rose(s, &OFFLOAD_CANCELED, i),
        ),
        alarm(
            HOST_CACHE_FAILED,
            Notice,
            &HOST_CACHE_STORE_FAILED,
            1,
            NOW,
            |s, i| rose(s, &HOST_CACHE_STORE_FAILED, i) || rose(s, &HOST_CACHE_FETCH_FAILED, i),
        ),
        alarm(KV_HIGH, Notice, &TOTAL_KV_TOKENS, 1, NOW, |s, _| {
            KvBar::in_use(s).is_some_and(|(share, _)| share >= 0.9)
        }),
        alarm(QUEUE_STUCK, Notice, &PENDING_REQUESTS, 10, NOW, |s, _| {
            s.latest(&PENDING_REQUESTS).is_some_and(|q| q > 0.0)
                && s.latest(&FREE_REQUEST_SLOTS) == Some(0.0)
        }),
    ]
}
