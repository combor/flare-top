# flare-top: handover

This document is the full brief for building the first version of flare-top. It assumes no other context.

## Goal

`flare-top` is a full-screen terminal monitor, in the spirit of `htop` and `nvtop`, for one [Flare](https://github.com/NVIDIA/hyperflare-inference) inference server and the NVIDIA GPUs on the same machine. It combines two sources:

1. Flare's Prometheus endpoint (`GET /metrics`), for throughput, requests, KV cache, prefix cache, expert offload traffic and embedding-cache figures.
2. NVML, NVIDIA's management library, for each GPU's load, memory, power, temperature, clocks, PCIe link and traffic, video engines and processes.

It only reads. It never changes Flare or GPU settings.

## Non-goals

- Monitoring several hosts, or a Flare cluster as a whole.
- Storing history beyond what is on screen. Prometheus and Grafana already do that.
- Controlling anything: no power limits, no request cancelling, no process killing.
- Windows and macOS. The target is Linux on x86_64 and aarch64.

## Data sources

### Flare HTTP endpoints

- `GET /metrics`: Prometheus text exposition format 0.0.4, about 800 lines, served as plain HTTP.
- `GET /v1/models`: OpenAI-compatible list. Show `data[0].id` as the model name, and all ids if there are several.
- `GET /health`: optional liveness check.

The metric set depends on the model and the Flare version. Treat every metric as optional, ignore unknown ones, and hide a section when its metrics are missing. Never fail because a metric is absent.

### Flare metrics to use

Counters end in `_total`; take per-second rates from consecutive scrapes. Everything else is a gauge.

| Area | Metrics | Show |
|---|---|---|
| State | `flare_uptime_seconds`, `flare_sleeping` | Uptime. Status SLEEPING when `flare_sleeping` is 1, RUNNING when `flare_active_requests` > 0, otherwise READY. |
| Requests | `flare_active_requests`, `flare_pending_requests`, `flare_free_request_slots`, `flare_swapped_requests` | Current values |
| | `flare_requests_admitted_total`, `flare_requests_completed_total`, `flare_requests_failed_total`, `flare_requests_cancelled_total`, `flare_preemptions_total`, `flare_requests_finished_total{finish_reason}` | Totals, and failures per minute |
| | `flare_http_inflight_requests`, `flare_http_requests_total{api}` | HTTP requests per second, by API |
| Throughput | `flare_prefill_tokens_total`, `flare_generated_tokens_total` | Prefill tok/s and generation tok/s, with 120 s history plots |
| | `flare_generated_tokens_last_minute` | Tokens generated in the last minute |
| Speculative decoding | `flare_accepted_draft_tokens_total` ÷ `flare_draft_request_rounds_total` | Acceptance, in drafts per round (deltas over the rate window; show "—" when the round delta is 0) |
| | `flare_verification_draft_tokens_total` ÷ `flare_verification_request_rounds_total` | Verify depth, in drafts per step (same rule) |
| | Sum of `flare_speculative_rounds_total{batch,width}` over all labels | Verify steps per second |
| | Verify steps/s × `flare_decode_weight_bytes` | Weight read bandwidth in GB/s ("—" when `flare_decode_weight_bytes` is 0) |
| KV cache | `flare_total_kv_tokens`, `flare_free_kv_tokens`, `flare_cached_kv_tokens` | Bar: cached / in use / free tokens |
| | `flare_device_kv_pages`, `flare_free_device_kv_pages`, `flare_host_kv_pages`, `flare_free_host_kv_pages`, `flare_kv_page_tokens` | Device and host tiers, when the host tier is non-zero |
| Prefix cache | `flare_cache_lookups_total`, `flare_cache_hits_total`, `flare_cache_reused_tokens_total` | Hit rate over the window, reused tok/s |
| Host cache | `flare_host_cache_bytes_in_total`, `flare_host_cache_bytes_out_total`, `flare_host_cache_memory_bytes`, `flare_host_cache_disk_bytes`, `flare_host_cache_hits_total` | In/out MB/s, sizes, hits/s |
| Expert offload | per `{channel,rank}`: `flare_async_transfer_bytes_host_to_dev_total`, `flare_async_transfer_bytes_disk_to_host_total`, `flare_async_transfer_bytes_disk_to_dev_total` | RAM→GPU, disk→RAM and disk→GPU in GB/s, with a 120 s history plot for RAM→GPU |
| | `flare_async_transfer_device_pool_bytes`, `flare_async_transfer_host_pool_bytes` | Pool sizes |
| | `flare_async_transfer_submitted_cmds_total`, `flare_async_transfer_completed_cmds_total`, `flare_async_transfer_rejected_cmds_total`, `flare_async_transfer_canceled_cmds_total`, `flare_async_transfer_last_error` | Commands/s; highlight rejected or cancelled > 0 and a non-zero `last_error` |
| Embedding cache | `flare_engram_row_cache_hits_total`, `flare_engram_row_cache_misses_total` | Hit rate |
| | `flare_engram_row_cache_bytes`, `flare_engram_row_cache_resident_rows`, `flare_engram_row_cache_capacity_rows`, `flare_engram_disk_bytes_total`, `flare_engram_gather_outcomes_total{outcome}` | Size, fill, disk read MB/s, outcome mix |
| Process | `process_cpu_seconds_total`, `process_resident_memory_bytes`, `process_open_fds` | CPU % (100% = one core), resident memory, open files |

Rates: compute each rate from the oldest sample in the last 2 seconds to the newest one, using a monotonic clock. Keep 120 seconds of points for the plots.

Restarts: if any counter goes down, or `flare_uptime_seconds` goes down, treat it as a server restart. Drop the rate baselines and history, and never show a negative rate.

### NVML, per GPU

- Name, UUID, PCI bus id
- GPU and memory-controller utilisation
- Memory used and total (use the v2 memory query where available)
- Power draw and enforced power limit
- Temperature, fan speed
- SM and memory clocks, current and maximum; performance state
- Clock-event (throttle) reasons, decoded to short labels such as "power cap", "thermal" and "sw slowdown"
- PCIe link generation and width, current and maximum; PCIe RX and TX throughput
- Encoder and decoder (NVENC/NVDEC) utilisation
- Running compute and graphics processes with their GPU memory. Take names from `/proc/<pid>/comm`, blank when unreadable. Highlight processes named `flare`.

Load NVML at runtime, not at link time, so the binary builds and starts on machines without the NVIDIA driver.

## Screen

Use a full-screen terminal UI that redraws once per interval.

- **Header:** `flare-top`, Flare URL, model name, status (READY / RUNNING / SLEEPING / UNREACHABLE), Flare uptime, refresh interval, local time.
- **GPU panel,** one per GPU: gauges for utilisation, memory, power against its limit, and temperature. A line with clocks, PCIe link (shown as current/maximum, e.g. `Gen4 x8 / Gen5 x16`) and PCIe RX/TX MB/s, encoder/decoder %, and active throttle reasons.
- **Throughput:** prefill and generation tok/s with 120 s plots; acceptance, verify depth, weight bandwidth.
- **Requests:** active, queued, free slots, totals, failures, preemptions.
- **Memory and caches:** KV token bar, prefix-cache hit rate, host cache, embedding cache.
- **Expert offload:** transfer rates with a plot, pool sizes, command counts, errors.
- **Processes:** table of PID, name, type (compute/graphics) and GPU memory.

Below 100×30 cells, switch to a compact text layout without plots, still showing every figure that fits. Honour `NO_COLOR`. Colours must stay readable on dark and light terminal themes.

Keys:
- `q`, `Esc`, `Ctrl-C`: quit
- space: pause or resume sampling
- `r`: clear history

## Command line

```
flare-top [--url URL] [--interval SECONDS] [--gpu INDEX|UUID]... [--no-gpu] [--once]
```

- `--url`: the Flare base URL. Default `http://127.0.0.1:8000`, Flare's default port. The environment variable `FLARE_TOP_URL` overrides the default; the flag overrides both.
- `--interval`: seconds between samples. Default 1.0, minimum 0.2.
- `--gpu`: repeatable; limits the GPU panels to the GPUs given. Default: all GPUs.
- `--no-gpu`: skip NVML entirely.
- `--once`: take two samples one interval apart, print one plain-text report of every figure to stdout, and exit. No terminal UI. Exit non-zero if neither Flare nor NVML could be read.
- `--version`, `--help`.

## Failure behaviour

- **Flare unreachable or returning errors:** show UNREACHABLE with the last error, keep the GPU panels live, and retry every interval. HTTP timeouts are no longer than the interval.
- **NVML missing or failing:** show one line with the reason and keep the Flare sections live.
- **Malformed metric lines:** skip them and count them, shown in a status line; never crash on them.
- **Restoring the terminal:** on normal exit, on a panic (install a panic hook) and on SIGTERM.

## Implementation

- **Language and structure:** Rust, stable toolchain, edition 2024, one binary crate. Suggested modules: `prom` (text-format parser), `flare` (scrape and derived figures), `gpu` (NVML), `history` (ring buffers and rates), `ui`, `cli`.
- **Suggested crates:** `ratatui` with `crossterm`, `nvml-wrapper`, `ureq` for blocking plain-HTTP requests, `clap` with derive, `serde_json` for `/v1/models`.
  - No async runtime.
  - Keep the dependency list short and turn off default features that aren't needed.
  - Commit `Cargo.lock`.
- **Performance:** one scrape of each source per interval. Under 1% of one CPU core at the default interval. Wait for keys with a timeout, not a busy loop.
- **Original code:** write the code from this brief. Do not copy code from Flare's own dashboard or any other Flare source.
- **No Python** anywhere in the repository, including scripts and CI helpers.

## Tests

- **Unit tests:**
  - The Prometheus parser: comments, `HELP`/`TYPE` lines, labels with escaped characters, `NaN`/`+Inf`, histogram series, empty input.
  - Rates, including restart detection.
  - Acceptance and depth with zero denominators.
  - Byte, rate and duration formatting.
  - Throttle-reason decoding.
- **Fixture:** a hand-written `tests/fixtures/metrics.txt` that covers every metric in the table above. Write it by hand; do not paste output from a real server.
- **Render tests:** with ratatui's `TestBackend` at 160×48 and 80×24. Check for no panic, that the key labels are present, and that the compact layout is used at the small size.
- **No hardware needed:** all tests must pass without a GPU or a Flare server.

## Repository and CI

- **Branch:** work on a branch and open one pull request for the first version. Don't push to `main` directly.
- **CI workflow:** `.github/workflows/ci.yml`, running on pull requests, on pushes to `main` and on `v*` tags.
  - Top-level `permissions: contents: read`, and `timeout-minutes` on every job.
  - `actions/checkout` with `persist-credentials: false`.
  - Jobs: `cargo fmt --check`; `cargo clippy --all-targets --locked -- -D warnings`; `cargo test --locked`; `cargo build --release --locked`; a dependency vulnerability audit.
- **Action pinning:** pin every action to a release tag and lock it with `gh actions-lock`, which writes `.github/workflows/actions.lock`. Re-run it after any `uses:` change.
- **Workflow lint:** a `zizmor` job (`zizmorcore/zizmor-action`) that must pass with no findings.
- **Dependabot:** `.github/dependabot.yml` covering `cargo` and `github-actions`, weekly.

## Documentation

- **README:** what the tool does, its requirements (an NVIDIA driver for the GPU panels; a Flare server with `/metrics`), how to build and install it (`cargo install --git https://github.com/combor/flare-top`), and the flags, keys and screen sections. Keep the line saying flare-top is not affiliated with NVIDIA.
- **Style:** docs and comments describe the current state only, with no history ("now", "no longer", "instead of").
- **When finished:** replace the README's "being built" line with the usage documentation, and delete this file in the same pull request.

## Done when

- `cargo test`, `cargo clippy` and `cargo fmt --check` pass locally and in CI, and the zizmor job is clean.
- Against a running Flare server on an NVIDIA GPU:
  - the full-screen view shows every section;
  - its figures move under load;
  - `--once` prints a full report;
  - stopping Flare shows UNREACHABLE without exiting, and starting it again recovers.
- The pull request description lists what was tested by hand and anything left out.
