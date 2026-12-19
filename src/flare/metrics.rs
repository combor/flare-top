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

// Server page, requests.

/// Requests waiting for readmission.
pub const PARKED_REQUESTS: Metric = Metric::gauge("flare_parked_requests", "PARKED", Unit::Count);
/// Parked requests whose KV was preempted.
pub const SWAPPED_REQUESTS: Metric =
    Metric::gauge("flare_swapped_requests", "SWAPPED", Unit::Count);
/// Request slots draining before they close.
pub const RETIRING_SLOTS: Metric =
    Metric::gauge("flare_retiring_request_slots", "RETIRING", Unit::Count);
/// Requests turned away because a queue limit was full, by `reason`.
pub const ADMISSION_REJECTIONS: Metric =
    Metric::counter("flare_admission_rejections_total", "REJECTED", Unit::PerSec)
        .by_label("reason");
/// Requests admitted.
pub const REQUESTS_ADMITTED: Metric =
    Metric::counter("flare_requests_admitted_total", "ADMITTED", Unit::PerSec);
/// Requests cancelled.
pub const REQUESTS_CANCELLED: Metric =
    Metric::counter("flare_requests_cancelled_total", "CANCELLED", Unit::PerSec);
/// Requests whose KV was preempted.
pub const PREEMPTIONS: Metric =
    Metric::counter("flare_preemptions_total", "PREEMPTED", Unit::PerSec);
/// Finished generations, by `finish_reason`.
pub const REQUESTS_FINISHED: Metric =
    Metric::counter("flare_requests_finished_total", "FINISHED", Unit::PerSec)
        .by_label("finish_reason");
/// HTTP admission slots in use.
pub const HTTP_INFLIGHT: Metric =
    Metric::gauge("flare_http_inflight_requests", "HTTP", Unit::Count);
/// HTTP admission slots.
pub const HTTP_CAPACITY: Metric =
    Metric::gauge("flare_http_request_capacity", "HTTP SLOTS", Unit::Count);
/// HTTP requests, by `api`.
pub const HTTP_REQUESTS: Metric =
    Metric::counter("flare_http_requests_total", "BY API", Unit::PerSec).by_label("api");
/// Tokens generated during the last minute, sampled every five seconds.
pub const GENERATED_LAST_MINUTE: Metric = Metric::gauge(
    "flare_generated_tokens_last_minute",
    "LAST MINUTE",
    Unit::Count,
);
/// Samples behind the first-response median.
pub const FIRST_RESPONSE_SAMPLES: Metric =
    Metric::gauge("flare_first_response_samples", "SAMPLES", Unit::Count);

// Server page, latency histograms (observed once per completed request).

/// Scheduler arrival to the first generated token.
pub const TIME_TO_FIRST_TOKEN: Metric = Metric::counter(
    "flare_time_to_first_token_seconds_bucket",
    "FIRST TOKEN",
    Unit::Seconds,
)
.buckets();
/// Time between committed tokens.
pub const INTER_TOKEN: Metric = Metric::counter(
    "flare_inter_token_latency_seconds_bucket",
    "INTER-TOKEN",
    Unit::Seconds,
)
.buckets();
/// Decode time per output token after the first.
pub const PER_OUTPUT_TOKEN: Metric = Metric::counter(
    "flare_time_per_output_token_seconds_bucket",
    "PER TOKEN",
    Unit::Seconds,
)
.buckets();
/// Admission to completed response.
pub const END_TO_END: Metric = Metric::counter(
    "flare_request_e2e_seconds_bucket",
    "END TO END",
    Unit::Seconds,
)
.buckets();
/// Time spent queued.
pub const QUEUE_TIME: Metric =
    Metric::counter("flare_request_queue_seconds_bucket", "QUEUE", Unit::Seconds).buckets();

// Server page, engine.

/// Execution time, over every scheduler `reason`.
pub const EXECUTION_NANOSECONDS: Metric = Metric::counter(
    "flare_scheduler_execution_nanoseconds_total",
    "EXECUTION",
    Unit::PerSec,
)
.summed();
/// Executions, over every scheduler `reason`.
pub const EXECUTIONS: Metric =
    Metric::counter("flare_scheduler_executions_total", "STEPS", Unit::PerSec).summed();

// Server page, KV cache.

/// KV pages held by requests.
pub const REQUEST_KV_PAGES: Metric =
    Metric::gauge("flare_request_kv_pages", "REQUEST PAGES", Unit::Count);
/// KV pages reserved for admitted requests.
pub const RESERVED_KV_PAGES: Metric =
    Metric::gauge("flare_reserved_kv_pages", "RESERVED PAGES", Unit::Count);
/// KV pages in all.
pub const TOTAL_KV_PAGES: Metric = Metric::gauge("flare_total_kv_pages", "PAGES", Unit::Count);
/// Cached KV pages that cannot be reclaimed.
pub const CACHED_KV_PAGES_PINNED: Metric =
    Metric::gauge("flare_cached_kv_pages_pinned", "PINNED", Unit::Count);
/// Cached KV pages that can be reclaimed.
pub const CACHED_KV_PAGES_IDLE: Metric =
    Metric::gauge("flare_cached_kv_pages_idle", "IDLE", Unit::Count);
/// KV pages on the GPU.
pub const DEVICE_KV_PAGES: Metric = Metric::gauge("flare_device_kv_pages", "DEVICE", Unit::Count);
/// Free KV pages on the GPU.
pub const FREE_DEVICE_KV_PAGES: Metric =
    Metric::gauge("flare_free_device_kv_pages", "DEVICE FREE", Unit::Count);
/// KV pages in host memory.
pub const HOST_KV_PAGES: Metric = Metric::gauge("flare_host_kv_pages", "HOST", Unit::Count);
/// Free KV pages in host memory.
pub const FREE_HOST_KV_PAGES: Metric =
    Metric::gauge("flare_free_host_kv_pages", "HOST FREE", Unit::Count);
/// Tokens per KV page.
pub const KV_PAGE_TOKENS: Metric =
    Metric::gauge("flare_kv_page_tokens", "PAGE TOKENS", Unit::Count);
/// KV cache in use, 0 to 1.
pub const KV_USAGE: Metric = Metric::gauge("flare_kv_cache_usage_ratio", "KV USE", Unit::Ratio);

// Server page, prefix and host caches.

/// Prefix-cache lookups.
pub const CACHE_LOOKUPS: Metric =
    Metric::counter("flare_cache_lookups_total", "LOOKUPS", Unit::PerSec);
/// Prefix-cache hits.
pub const CACHE_HITS: Metric = Metric::counter("flare_cache_hits_total", "HITS", Unit::PerSec);
/// Host-cache lookups.
pub const HOST_CACHE_LOOKUPS: Metric =
    Metric::counter("flare_host_cache_lookups_total", "LOOKUPS", Unit::PerSec);
/// Host-cache bytes in memory.
pub const HOST_CACHE_MEMORY_BYTES: Metric =
    Metric::gauge("flare_host_cache_memory_bytes", "MEMORY", Unit::Bytes);
/// Host-cache bytes on disk.
pub const HOST_CACHE_DISK_BYTES: Metric =
    Metric::gauge("flare_host_cache_disk_bytes", "DISK", Unit::Bytes);
/// Host-cache stores that failed.
pub const HOST_CACHE_STORE_FAILED: Metric = Metric::counter(
    "flare_host_cache_store_failed_total",
    "STORE FAILED",
    Unit::PerSec,
);
/// Host-cache fetches that failed.
pub const HOST_CACHE_FETCH_FAILED: Metric = Metric::counter(
    "flare_host_cache_fetch_failed_total",
    "FETCH FAILED",
    Unit::PerSec,
);

// Server page, offload (async transfer, per `{channel,rank}`, summed).

/// Bytes copied from host memory to the GPU.
pub const OFFLOAD_HOST_TO_DEV: Metric = Metric::counter(
    "flare_async_transfer_bytes_host_to_dev_total",
    "RAM→GPU",
    Unit::BytesPerSec,
)
.summed();
/// Bytes read from disk into host memory.
pub const OFFLOAD_DISK_TO_HOST: Metric = Metric::counter(
    "flare_async_transfer_bytes_disk_to_host_total",
    "DISK→RAM",
    Unit::BytesPerSec,
)
.summed();
/// Bytes read from disk straight to the GPU.
pub const OFFLOAD_DISK_TO_DEV: Metric = Metric::counter(
    "flare_async_transfer_bytes_disk_to_dev_total",
    "DISK→GPU",
    Unit::BytesPerSec,
)
.summed();
/// Transfer pool bytes on the GPU.
pub const OFFLOAD_DEVICE_POOL: Metric = Metric::gauge(
    "flare_async_transfer_device_pool_bytes",
    "GPU POOL",
    Unit::Bytes,
)
.summed();
/// Transfer pool bytes in host memory.
pub const OFFLOAD_HOST_POOL: Metric = Metric::gauge(
    "flare_async_transfer_host_pool_bytes",
    "RAM POOL",
    Unit::Bytes,
)
.summed();
/// Transfer commands submitted.
pub const OFFLOAD_SUBMITTED: Metric = Metric::counter(
    "flare_async_transfer_submitted_cmds_total",
    "COMMANDS",
    Unit::PerSec,
)
.summed();
/// Transfer commands completed.
pub const OFFLOAD_COMPLETED: Metric = Metric::counter(
    "flare_async_transfer_completed_cmds_total",
    "COMPLETED",
    Unit::PerSec,
)
.summed();
/// Transfer commands rejected.
pub const OFFLOAD_REJECTED: Metric = Metric::counter(
    "flare_async_transfer_rejected_cmds_total",
    "REJECTED",
    Unit::PerSec,
)
.summed();
/// Transfer commands canceled.
pub const OFFLOAD_CANCELED: Metric = Metric::counter(
    "flare_async_transfer_canceled_cmds_total",
    "CANCELED",
    Unit::PerSec,
)
.summed();
/// The latest non-zero transfer error code, latched until restart (0 none).
pub const OFFLOAD_LAST_ERROR: Metric =
    Metric::gauge("flare_async_transfer_last_error", "LAST ERROR", Unit::Count).max_of();

// Server page, engram row cache.

/// Row-cache hits.
pub const ENGRAM_HITS: Metric =
    Metric::counter("flare_engram_row_cache_hits_total", "HITS", Unit::PerSec);
/// Row-cache misses.
pub const ENGRAM_MISSES: Metric = Metric::counter(
    "flare_engram_row_cache_misses_total",
    "MISSES",
    Unit::PerSec,
);
/// Row-cache bytes.
pub const ENGRAM_BYTES: Metric =
    Metric::gauge("flare_engram_row_cache_bytes", "CACHE", Unit::Bytes);
/// Rows resident in the row cache.
pub const ENGRAM_RESIDENT_ROWS: Metric =
    Metric::gauge("flare_engram_row_cache_resident_rows", "ROWS", Unit::Count);
/// Row-cache capacity in rows.
pub const ENGRAM_CAPACITY_ROWS: Metric = Metric::gauge(
    "flare_engram_row_cache_capacity_rows",
    "CAPACITY",
    Unit::Count,
);
/// Bytes read from disk.
pub const ENGRAM_DISK_BYTES: Metric =
    Metric::counter("flare_engram_disk_bytes_total", "DISK", Unit::BytesPerSec);
/// Gathers, by where the rows came from (`outcome`).
pub const ENGRAM_OUTCOMES: Metric = Metric::counter(
    "flare_engram_gather_outcomes_total",
    "GATHERS",
    Unit::PerSec,
)
.by_label("outcome");

// Server page, the Flare process.

/// CPU seconds the process used.
pub const PROCESS_CPU: Metric = Metric::counter("process_cpu_seconds_total", "CPU", Unit::PerSec);
/// Resident memory.
pub const PROCESS_RSS: Metric = Metric::gauge("process_resident_memory_bytes", "RSS", Unit::Bytes);
/// Open file descriptors.
pub const PROCESS_FDS: Metric = Metric::gauge("process_open_fds", "OPEN FILES", Unit::Count);

/// Drafts accepted per round (derived).
pub const ACCEPTANCE: Metric = Metric::gauge("flare_top_acceptance", "ACCEPTANCE", Unit::Ratio);
/// Drafts per verify step (derived).
pub const DEPTH: Metric = Metric::gauge("flare_top_depth", "DEPTH", Unit::Ratio);
/// Estimated decode weight bandwidth (derived).
pub const WEIGHT_BANDWIDTH: Metric =
    Metric::gauge("flare_top_weight_bandwidth", "WEIGHTS", Unit::BytesPerSec);
/// Engine busy time, % (derived).
pub const ENGINE_BUSY: Metric =
    Metric::gauge("flare_top_engine_busy", "ENGINE BUSY", Unit::Percent);
/// Time per scheduler step (derived).
pub const STEP_TIME: Metric = Metric::gauge("flare_top_step_time", "STEP", Unit::Seconds);
/// Prefix-cache hit rate, % (derived).
pub const PREFIX_HIT_RATE: Metric =
    Metric::gauge("flare_top_prefix_hit_rate", "PREFIX HITS", Unit::Percent);
/// Host-cache hit rate, % (derived).
pub const HOST_HIT_RATE: Metric = Metric::gauge("flare_top_host_hit_rate", "HITS", Unit::Percent);
/// Engram row-cache hit rate, % (derived).
pub const ENGRAM_HIT_RATE: Metric =
    Metric::gauge("flare_top_engram_hit_rate", "ENGRAM HITS", Unit::Percent);
/// Flare's CPU use, % of one core (derived).
pub const FLARE_CPU: Metric = Metric::gauge("flare_top_flare_cpu", "FLARE CPU", Unit::Percent);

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
    &PARKED_REQUESTS,
    &SWAPPED_REQUESTS,
    &RETIRING_SLOTS,
    &ADMISSION_REJECTIONS,
    &REQUESTS_ADMITTED,
    &REQUESTS_CANCELLED,
    &PREEMPTIONS,
    &REQUESTS_FINISHED,
    &HTTP_INFLIGHT,
    &HTTP_CAPACITY,
    &HTTP_REQUESTS,
    &GENERATED_LAST_MINUTE,
    &FIRST_RESPONSE_SAMPLES,
    &TIME_TO_FIRST_TOKEN,
    &INTER_TOKEN,
    &PER_OUTPUT_TOKEN,
    &END_TO_END,
    &QUEUE_TIME,
    &EXECUTION_NANOSECONDS,
    &EXECUTIONS,
    &REQUEST_KV_PAGES,
    &RESERVED_KV_PAGES,
    &TOTAL_KV_PAGES,
    &CACHED_KV_PAGES_PINNED,
    &CACHED_KV_PAGES_IDLE,
    &DEVICE_KV_PAGES,
    &FREE_DEVICE_KV_PAGES,
    &HOST_KV_PAGES,
    &FREE_HOST_KV_PAGES,
    &KV_PAGE_TOKENS,
    &KV_USAGE,
    &CACHE_LOOKUPS,
    &CACHE_HITS,
    &HOST_CACHE_LOOKUPS,
    &HOST_CACHE_MEMORY_BYTES,
    &HOST_CACHE_DISK_BYTES,
    &HOST_CACHE_STORE_FAILED,
    &HOST_CACHE_FETCH_FAILED,
    &OFFLOAD_HOST_TO_DEV,
    &OFFLOAD_DISK_TO_HOST,
    &OFFLOAD_DISK_TO_DEV,
    &OFFLOAD_DEVICE_POOL,
    &OFFLOAD_HOST_POOL,
    &OFFLOAD_SUBMITTED,
    &OFFLOAD_COMPLETED,
    &OFFLOAD_REJECTED,
    &OFFLOAD_CANCELED,
    &OFFLOAD_LAST_ERROR,
    &ENGRAM_HITS,
    &ENGRAM_MISSES,
    &ENGRAM_BYTES,
    &ENGRAM_RESIDENT_ROWS,
    &ENGRAM_CAPACITY_ROWS,
    &ENGRAM_DISK_BYTES,
    &ENGRAM_OUTCOMES,
    &PROCESS_CPU,
    &PROCESS_RSS,
    &PROCESS_FDS,
];
