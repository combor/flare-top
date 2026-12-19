//! One `pub const Metric` per Flare figure. The id is the Prometheus series
//! name, so adding a figure is one const plus one entry in `ALL`.

use crate::model::metric::{Metric, Unit};

/// Requests being generated now.
pub const ACTIVE_REQUESTS: Metric = Metric::gauge("flare_active_requests", "ACTIVE", Unit::Count);
/// Requests waiting for a slot.
pub const PENDING_REQUESTS: Metric = Metric::gauge("flare_pending_requests", "QUEUED", Unit::Count);
/// Request slots free now.
pub const FREE_REQUEST_SLOTS: Metric =
    Metric::gauge("flare_free_request_slots", "FREE SLOTS", Unit::Count);
/// Completed requests.
pub const REQUESTS_COMPLETED: Metric =
    Metric::counter("flare_requests_completed_total", "COMPLETE", Unit::PerSec);
/// Failed requests.
pub const REQUESTS_FAILED: Metric =
    Metric::counter("flare_requests_failed_total", "FAILED", Unit::PerSec);
/// Median time to first answer over the last 60 s; absent after 60 s idle.
pub const FIRST_RESPONSE_MEDIAN: Metric = Metric::gauge(
    "flare_first_response_median_seconds",
    "1ST RESP",
    Unit::Seconds,
);
/// 1 while the server sleeps.
pub const SLEEPING: Metric = Metric::gauge("flare_sleeping", "SLEEPING", Unit::Count);
/// Seconds since the HTTP listener started.
pub const UPTIME: Metric = Metric::gauge("flare_uptime_seconds", "UP", Unit::Seconds);
/// Process start time since the Unix epoch: the boot id.
pub const PROCESS_START: Metric =
    Metric::gauge("process_start_time_seconds", "STARTED", Unit::Seconds);

/// Prompt tokens prefilled.
pub const PREFILL_TOKENS: Metric =
    Metric::counter("flare_prefill_tokens_total", "PREFILL", Unit::TokensPerSec);
/// Tokens generated.
pub const GENERATED_TOKENS: Metric = Metric::counter(
    "flare_generated_tokens_total",
    "GENERATION",
    Unit::TokensPerSec,
);
/// Prompt tokens served from the prefix cache.
pub const CACHE_REUSED_TOKENS: Metric = Metric::counter(
    "flare_cache_reused_tokens_total",
    "REUSED",
    Unit::TokensPerSec,
);

/// Speculative verify rounds, over every `{batch,width}`; absent until the
/// first round and on a non-speculative model.
pub const SPECULATIVE_ROUNDS: Metric =
    Metric::counter("flare_speculative_rounds_total", "VERIFY", Unit::PerSec).summed();
/// Draft tokens per step; always present, 0 when speculation is off.
pub const SPECULATIVE_DRAFT_TOKENS: Metric = Metric::gauge(
    "flare_speculative_draft_tokens",
    "DRAFT TOKENS",
    Unit::Count,
);
/// Draft tokens accepted.
pub const ACCEPTED_DRAFT_TOKENS: Metric = Metric::counter(
    "flare_accepted_draft_tokens_total",
    "ACCEPTED",
    Unit::PerSec,
);
/// Request rounds that offered drafts.
pub const DRAFT_REQUEST_ROUNDS: Metric = Metric::counter(
    "flare_draft_request_rounds_total",
    "DRAFT ROUNDS",
    Unit::PerSec,
);
/// Draft tokens verified.
pub const VERIFICATION_DRAFT_TOKENS: Metric = Metric::counter(
    "flare_verification_draft_tokens_total",
    "VERIFIED",
    Unit::PerSec,
);
/// Request rounds verified, zero-draft rounds included.
pub const VERIFICATION_REQUEST_ROUNDS: Metric = Metric::counter(
    "flare_verification_request_rounds_total",
    "VERIFY ROUNDS",
    Unit::PerSec,
);
/// Decode weight bytes per step as the server declares them; 0 if undeclared.
pub const DECODE_WEIGHT_BYTES: Metric =
    Metric::gauge("flare_decode_weight_bytes", "WEIGHT BYTES", Unit::Bytes);

/// KV tokens held by the prefix cache.
pub const CACHED_KV_TOKENS: Metric = Metric::gauge("flare_cached_kv_tokens", "CACHED", Unit::Count);
/// KV tokens free.
pub const FREE_KV_TOKENS: Metric = Metric::gauge("flare_free_kv_tokens", "FREE", Unit::Count);
/// KV token capacity.
pub const TOTAL_KV_TOKENS: Metric = Metric::gauge("flare_total_kv_tokens", "TOTAL", Unit::Count);

/// Host-cache hits.
pub const HOST_CACHE_HITS: Metric =
    Metric::counter("flare_host_cache_hits_total", "HITS", Unit::PerSec);
/// Prompt tokens served from the host cache.
pub const HOST_CACHE_REUSED_TOKENS: Metric = Metric::counter(
    "flare_host_cache_reused_tokens_total",
    "REUSED",
    Unit::TokensPerSec,
);
/// Host-cache records in memory.
pub const HOST_CACHE_MEMORY_RECORDS: Metric =
    Metric::gauge("flare_host_cache_memory_records", "IN MEMORY", Unit::Count);
/// Host-cache records on disk.
pub const HOST_CACHE_DISK_RECORDS: Metric =
    Metric::gauge("flare_host_cache_disk_records", "ON DISK", Unit::Count);
/// Bytes moved out to the host cache.
pub const HOST_CACHE_BYTES_OUT: Metric =
    Metric::counter("flare_host_cache_bytes_out_total", "OUT", Unit::BytesPerSec);
/// Bytes moved in from the host cache.
pub const HOST_CACHE_BYTES_IN: Metric =
    Metric::counter("flare_host_cache_bytes_in_total", "IN", Unit::BytesPerSec);

/// Drafts accepted per round (derived).
pub const ACCEPTANCE: Metric = Metric::gauge("flare_top_acceptance", "ACCEPTANCE", Unit::Ratio);
/// Drafts per verify step (derived).
pub const DEPTH: Metric = Metric::gauge("flare_top_depth", "DEPTH", Unit::Ratio);
/// Estimated decode weight bandwidth (derived).
pub const WEIGHT_BANDWIDTH: Metric =
    Metric::gauge("flare_top_weight_bandwidth", "WEIGHTS", Unit::BytesPerSec);

/// Every series `FlareSource` reads from `/metrics`.
pub const ALL: &[&Metric] = &[
    &ACTIVE_REQUESTS,
    &PENDING_REQUESTS,
    &FREE_REQUEST_SLOTS,
    &REQUESTS_COMPLETED,
    &REQUESTS_FAILED,
    &FIRST_RESPONSE_MEDIAN,
    &SLEEPING,
    &UPTIME,
    &PROCESS_START,
    &PREFILL_TOKENS,
    &GENERATED_TOKENS,
    &CACHE_REUSED_TOKENS,
    &SPECULATIVE_ROUNDS,
    &SPECULATIVE_DRAFT_TOKENS,
    &ACCEPTED_DRAFT_TOKENS,
    &DRAFT_REQUEST_ROUNDS,
    &VERIFICATION_DRAFT_TOKENS,
    &VERIFICATION_REQUEST_ROUNDS,
    &DECODE_WEIGHT_BYTES,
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
