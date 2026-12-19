//! The Overview's text lines: the live rates, and Flare's four ledger lines in
//! its order. An item whose metric was never seen is left out; a known metric
//! with no value reads `—`.

use crate::model::{fmt, metric::Metric, store::Store};

use super::metrics::{
    ACCEPTANCE, ACTIVE_REQUESTS, CACHE_REUSED_TOKENS, CACHED_KV_TOKENS, DECODE_WEIGHT_BYTES, DEPTH,
    FIRST_RESPONSE_MEDIAN, FREE_KV_TOKENS, FREE_REQUEST_SLOTS, GENERATED_TOKENS,
    HOST_CACHE_BYTES_IN, HOST_CACHE_BYTES_OUT, HOST_CACHE_DISK_RECORDS, HOST_CACHE_HITS,
    HOST_CACHE_MEMORY_RECORDS, HOST_CACHE_REUSED_TOKENS, PENDING_REQUESTS, PREFILL_TOKENS,
    REQUESTS_COMPLETED, REQUESTS_FAILED, SPECULATIVE_ROUNDS, TOTAL_KV_TOKENS, WEIGHT_BANDWIDTH,
};

/// One `LABEL value` item; an empty label prints the value alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// Uppercase label.
    pub label: &'static str,
    /// Formatted value with its unit.
    pub value: String,
}

fn item(label: &'static str, value: String) -> Item {
    Item { label, value }
}

/// Rates as the plot titles show them: PREFILL, GENERATION, VERIFY,
/// ACCEPTANCE, DEPTH.
pub fn rates(store: &Store) -> Vec<Item> {
    let rate =
        |m: &Metric, unit: &str| format!("{} {unit}", fmt::known(store.latest(m), fmt::sig3));
    let mut items = Vec::new();
    if store.has(&PREFILL_TOKENS) {
        items.push(item("PREFILL", rate(&PREFILL_TOKENS, "tok/s")));
    }
    if store.has(&GENERATED_TOKENS) {
        items.push(item("GENERATION", rate(&GENERATED_TOKENS, "tok/s")));
    }
    if store.has(&SPECULATIVE_ROUNDS) {
        items.push(item("VERIFY", rate(&SPECULATIVE_ROUNDS, "steps/s")));
    }
    if store.has(&ACCEPTANCE) {
        items.push(item(
            "ACCEPTANCE",
            fmt::known(store.latest(&ACCEPTANCE), fmt::sig3),
        ));
    }
    if store.has(&DEPTH) {
        items.push(item("DEPTH", fmt::known(store.latest(&DEPTH), fmt::sig3)));
    }
    items
}

/// Flare's four ledger lines: requests; token totals and weights; KV tokens;
/// host cache. A line with no seen metric is empty.
pub fn ledger(store: &Store) -> [Vec<Item>; 4] {
    let count = |m: &Metric| fmt::known(store.total(m), fmt::count);
    let mut requests = Vec::new();
    for (metric, label) in [
        (&ACTIVE_REQUESTS, "ACTIVE"),
        (&PENDING_REQUESTS, "QUEUED"),
        (&FREE_REQUEST_SLOTS, "FREE SLOTS"),
        (&REQUESTS_COMPLETED, "COMPLETE"),
        (&REQUESTS_FAILED, "FAILED"),
    ] {
        if store.has(metric) {
            requests.push(item(label, count(metric)));
        }
    }
    if let Some(median) = store.latest(&FIRST_RESPONSE_MEDIAN) {
        requests.push(item("1ST RESP", fmt::latency(median)));
    }

    let mut totals = Vec::new();
    for (metric, label) in [
        (&PREFILL_TOKENS, "PREFILL"),
        (&GENERATED_TOKENS, "GENERATED"),
        (&CACHE_REUSED_TOKENS, "REUSED"),
    ] {
        if store.has(metric) {
            totals.push(item(label, count(metric)));
        }
    }
    let declares_weights = store.latest(&DECODE_WEIGHT_BYTES).is_some_and(|b| b > 0.0);
    if declares_weights {
        totals.push(item(
            "WEIGHTS",
            format!(
                "≈{}",
                fmt::known(store.latest(&WEIGHT_BANDWIDTH), fmt::byte_rate)
            ),
        ));
    }

    let mut kv = Vec::new();
    if store.has(&TOTAL_KV_TOKENS) {
        kv.push(item(
            "KV TOKENS",
            format!(
                "{} cached / {} free / {} total",
                count(&CACHED_KV_TOKENS),
                count(&FREE_KV_TOKENS),
                count(&TOTAL_KV_TOKENS)
            ),
        ));
    }

    let mut host = Vec::new();
    if store.has(&HOST_CACHE_HITS) {
        let bytes = |m: &Metric| fmt::known(store.total(m), fmt::bytes);
        host.push(item(
            "HOST CACHE",
            format!("{} hits", count(&HOST_CACHE_HITS)),
        ));
        host.push(item(
            "",
            format!("{} reused", count(&HOST_CACHE_REUSED_TOKENS)),
        ));
        host.push(item(
            "",
            format!(
                "{} in memory / {} on disk",
                count(&HOST_CACHE_MEMORY_RECORDS),
                count(&HOST_CACHE_DISK_RECORDS)
            ),
        ));
        host.push(item(
            "",
            format!(
                "{} out / {} in",
                bytes(&HOST_CACHE_BYTES_OUT),
                bytes(&HOST_CACHE_BYTES_IN)
            ),
        ));
    }
    [requests, totals, kv, host]
}
