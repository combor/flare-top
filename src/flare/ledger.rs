//! Flare's four ledger lines, in its order: requests; token totals and
//! weights; KV tokens and host cache. An item whose metric was never seen is
//! left out; a known metric with no value reads `—`.

use crate::{
    model::{fmt, metric::Metric, store::Store},
    ui::panels::Item,
};

use super::metrics::{
    ACTIVE_REQUESTS, CACHE_REUSED_TOKENS, CACHED_KV_TOKENS, DECODE_WEIGHT_BYTES,
    FIRST_RESPONSE_MEDIAN, FREE_KV_TOKENS, FREE_REQUEST_SLOTS, GENERATED_TOKENS,
    HOST_CACHE_BYTES_IN, HOST_CACHE_BYTES_OUT, HOST_CACHE_DISK_RECORDS, HOST_CACHE_HITS,
    HOST_CACHE_MEMORY_RECORDS, HOST_CACHE_REUSED_TOKENS, PENDING_REQUESTS, PREFILL_TOKENS,
    REQUESTS_COMPLETED, REQUESTS_FAILED, TOTAL_KV_TOKENS, WEIGHT_BANDWIDTH,
};

/// The metrics of the requests line.
pub const REQUESTS_NEEDS: &[&Metric] = &[
    &ACTIVE_REQUESTS,
    &PENDING_REQUESTS,
    &FREE_REQUEST_SLOTS,
    &REQUESTS_COMPLETED,
    &REQUESTS_FAILED,
    &FIRST_RESPONSE_MEDIAN,
];
/// The metrics of the totals line.
pub const TOTALS_NEEDS: &[&Metric] = &[
    &PREFILL_TOKENS,
    &GENERATED_TOKENS,
    &CACHE_REUSED_TOKENS,
    &WEIGHT_BANDWIDTH,
];
/// The metrics of the two cache lines.
pub const CACHES_NEEDS: &[&Metric] = &[
    &CACHED_KV_TOKENS,
    &FREE_KV_TOKENS,
    &TOTAL_KV_TOKENS,
    &HOST_CACHE_HITS,
    &HOST_CACHE_REUSED_TOKENS,
    &HOST_CACHE_MEMORY_RECORDS,
    &HOST_CACHE_DISK_RECORDS,
    &HOST_CACHE_BYTES_OUT,
    &HOST_CACHE_BYTES_IN,
];

fn count(store: &Store, metric: &Metric) -> String {
    fmt::known(store.total(metric), fmt::count)
}

/// `ACTIVE 1   QUEUED 0   FREE SLOTS 7   COMPLETE 1325   FAILED 2   1ST RESP 420 ms`.
pub fn requests(store: &Store) -> Vec<Vec<Item>> {
    let mut items = Vec::new();
    for (metric, label) in [
        (&ACTIVE_REQUESTS, "ACTIVE"),
        (&PENDING_REQUESTS, "QUEUED"),
        (&FREE_REQUEST_SLOTS, "FREE SLOTS"),
        (&REQUESTS_COMPLETED, "COMPLETE"),
        (&REQUESTS_FAILED, "FAILED"),
    ] {
        if store.has(metric) {
            items.push(Item::new(label, count(store, metric)));
        }
    }
    if let Some(median) = store.latest(&FIRST_RESPONSE_MEDIAN) {
        items.push(Item::new("1ST RESP", fmt::latency(median)));
    }
    vec![items]
}

/// `PREFILL 2623466   GENERATED 322237   REUSED 1904128   WEIGHTS ≈113 GB/s`;
/// weights only when the server declares its decode weight bytes.
pub fn totals(store: &Store) -> Vec<Vec<Item>> {
    let mut items = Vec::new();
    for (metric, label) in [
        (&PREFILL_TOKENS, "PREFILL"),
        (&GENERATED_TOKENS, "GENERATED"),
        (&CACHE_REUSED_TOKENS, "REUSED"),
    ] {
        if store.has(metric) {
            items.push(Item::new(label, count(store, metric)));
        }
    }
    if store.latest(&DECODE_WEIGHT_BYTES).is_some_and(|b| b > 0.0) {
        let weights = fmt::known(store.latest(&WEIGHT_BANDWIDTH), fmt::byte_rate);
        items.push(Item::new("WEIGHTS", format!("≈{weights}")));
    }
    vec![items]
}

/// `KV TOKENS … cached / … free / … total` and `HOST CACHE … hits   … reused   …`.
pub fn caches(store: &Store) -> Vec<Vec<Item>> {
    let mut kv = Vec::new();
    if store.has(&TOTAL_KV_TOKENS) {
        kv.push(Item::new(
            "KV TOKENS",
            format!(
                "{} cached / {} free / {} total",
                count(store, &CACHED_KV_TOKENS),
                count(store, &FREE_KV_TOKENS),
                count(store, &TOTAL_KV_TOKENS)
            ),
        ));
    }
    let mut host = Vec::new();
    if store.has(&HOST_CACHE_HITS) {
        let bytes = |m: &Metric| fmt::known(store.total(m), fmt::bytes);
        host.push(Item::new(
            "HOST CACHE",
            format!("{} hits", count(store, &HOST_CACHE_HITS)),
        ));
        host.push(Item::new(
            "",
            format!("{} reused", count(store, &HOST_CACHE_REUSED_TOKENS)),
        ));
        host.push(Item::new(
            "",
            format!(
                "{} in memory / {} on disk",
                count(store, &HOST_CACHE_MEMORY_RECORDS),
                count(store, &HOST_CACHE_DISK_RECORDS)
            ),
        ));
        host.push(Item::new(
            "",
            format!(
                "{} out / {} in",
                bytes(&HOST_CACHE_BYTES_OUT),
                bytes(&HOST_CACHE_BYTES_IN)
            ),
        ));
    }
    vec![kv, host]
}
