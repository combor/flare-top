# flare-top design

Status: approved by the owner on 2026-12-19 with the answers recorded in section 10; ready for an implementer to build. Written 2026-12-16 and revised after three independent checks (Flare facts, a compile check of the core types, a completeness review). Flare reference: source line references are to `NVIDIA/hyperflare-inference` commit `a0df39b` (two commits after tag `v0.7.5`, checked with `gh api compare` [V]), cloned at `$FLARE` (see Appendix A). The tested and pinned release is `v0.7.7` (`7af4768`): the diff from `a0df39b` adds metrics and removes or renames none, and every Flare fact the transport depends on was re-checked there [V, Appendix A]. Toolchain: rustc/cargo 1.100.1.

Evidence tags used below. **[V]** checked or measured in this research (a compiled prototype, `cargo info`, Flare source at the commit or at a release tag, a pty run). **[R]** reported by a research teammate and not re-run. **[U]** unverified: confirm early (Appendix B lists them).

---

## 1. What it is, and the design principles

### 1.1 What it is

`flare-top` is a full-screen terminal monitor in the spirit of htop, nvtop and btop. It watches one Flare LLM inference server (HTTP metrics) and the NVIDIA GPUs on the same Linux machine (NVML), on x86_64 and aarch64. It looks like the dashboard Flare itself draws when `flare run` is started in the foreground: Flare's palette, pill tabs, rounded panels with the live value in the title, braille line plots and a four-line text ledger. By default it keeps the terminal's own background; `--theme flare` paints Flare's navy canvas as well. It adds a GPU band, two more pages, a hint bar, a help overlay and honest failure states.

It only watches. It sends HTTP `GET` requests and NVML read calls. It never changes Flare or a GPU.

Non-goals: several hosts or a cluster; storing history beyond what is on screen; controlling anything; Windows and macOS.

### 1.2 Design principles

| Principle | What it means here | How it is enforced |
|---|---|---|
| Performant | Under 0.5% of one core with one GPU at the default 1 s interval. Blocks when idle, redraws only when something changed, one `write(2)` per steady frame. | Dirty-flag loop, bounded channel, preallocated series. Byte-level frame test, a CPU check script and a measured budget (section 5). |
| Beautiful | Matches Flare's look and then improves its weak spots: roomier plots, state shown by glyph and word as well as colour, no unknown plotted as zero. | One palette, one `PanelFrame`, snapshot tests at 160x48 and 80x24. |
| Pluggable | A new panel on an existing page is one file plus one line. A new source or page is one module plus one `features.push(..)` line in `main`. A new metric on an existing source is one `const` plus one list entry in that source's `metrics.rs`. | Open `Metric` consts, `Batch`, generic `Store`, `Panel` and `Source` traits; `Page` is data, not an enum. A compiled integration test keeps the recipes honest. |
| Abstracted | Layers know only the layer below: `model` knows no terminal, HTTP or NVML; `ui` knows no Flare or NVML. Vendor libraries sit behind one file each. The app shell names `flare::status` for the header badge and title: flare-top is a Flare monitor, so that is its one deliberate sideways import. | `tests/layering.rs` greps `src/model`, `src/ui` and `src/flare` for forbidden imports; only `gpu/nvml.rs` imports `nvml_wrapper`; `app/draw.rs` is the one file allowed to import `flare::status`. |
| Readable | One package (a library plus a thin `main.rs`), plain `std` threads, one channel, one state owner, no async, no macros for control flow, no `unsafe`. A newcomer can read it in an afternoon. | `unsafe_code = "forbid"`, clippy `all`, a one-page `docs/ARCHITECTURE.md`. Estimated 4 to 5k lines [U]; the prototype was 2k lines without the Server page, CLI or help overlay. |
| Human-friendly | Error messages say what failed, why, and what to try. Keys are shown on screen. `?` explains colours and shows diagnostics. | Hint bar, help overlay, `--once --verbose`, `--demo`, `--snapshot`. |
| Read-only | No write path exists in the program. | Only `GET`. clippy `disallowed-methods` lists every `Device` setter and every non-GET `ureq` call by exact path; a grep test bans `.set_*(`, `.reset_*(`, `.clear_*(` calls and `mut Device` bindings in `gpu/nvml.rs`. |

### 1.3 Scope of v1

| In v1 | After v1 (designed for, not built) |
|---|---|
| Overview, GPU and Server pages. Text metrics from `/metrics?format=prometheus`. `/v1/models` for the model name and slot count. NVML via `nvml-wrapper`. `--demo`, `--once`, `--snapshot` (text, ANSI, SVG). Looks: `terminal` (default: the terminal's own background and foreground with Flare's colours), `flare` (`--theme flare`: Flare's painted navy canvas), 16-colour, mono. | `/health` and `/v1/worker` (a Parallax page; `flare parallax` already covers the worker standalone). `?format=json` lite source. `flare-light` look and OSC 11 background detection. TOML config. Alert/event log. GPM and the raw-call shim for throttle bits 0x200/0x400. `--once --json`. A watchdog thread if real hangs show up. |

### 1.4 Where this design departs from the earlier spec

The earlier spec (`git show HEAD:HANDOVER.md`) is the baseline for the metric table, CLI, failure behaviour, tests and CI. These are the departures, each justified in the section noted. This table and Appendix B are review material: they stay out of the repository docs, which describe the current state only.

| Earlier spec | This design | Why |
|---|---|---|
| Every section on one screen; compact text layout below 100x30 | Flare's own Overview (2x2 grid, ledger) plus a GPU band; GPU and Server detail on their own pages; compact below 64 columns or 12 body rows. 80x24 is not compact: it shows plots and drops rows by priority | Matches the owner's request to look like Flare's dashboard. Flare's own switch is 64 columns or 22 body rows, but flare-top has one more chrome row (the hint bar). 12 is one plot row (7) plus a one-GPU card (4) plus the first ledger line (1) (section 4.4) |
| HTTP timeout at most the interval | 2 s global timeout, fixed delay between polls, `slow 1.4 s` chip, UNREACHABLE only on error or timeout | Flare serves HTTP on 2 tokio workers (`helios/src/server.rs:774`); a short timeout would flap UNREACHABLE when it is busy (section 3.1) |
| Restart clears history | Restart keeps history and inserts a gap; `r` clears | The minutes before a crash are what an operator wants to see (section 3.5) |
| Counters recognised by `_total`; `# TYPE` | Kind comes from each `Metric`'s own declaration | Six Flare families are untyped; `flare_host_cache_slots_total` is a gauge (section 3.4) |
| `/v1/models` `data[0].id` | `data[0].root`, else `id`; also `flare.max_concurrency`; optional Bearer key from `FLARE_TOP_API_KEY`; 401 means no name, not an error | `root` is what Flare's own title uses (`server.rs:994-997`); `/v1/models` sits behind the auth layer (`server.rs:1099-1102`) |
| Weight bandwidth only in the table | Shown in the ledger as `≈113 GB/s`, `≈` meaning estimate; the item is dropped when the server declares 0 decode weight bytes | It is verify steps/s times declared decode weight bytes, not a hardware counter (`docs/orbit.md:214-215`) |
| Restart detection by counters and uptime | Plus `process_start_time_seconds` as boot id, with a 5 s tolerance | Catches restarts after a long outage without firing on a clock step (section 3.5) |
| No first-response latency | `flare_first_response_median_seconds` (60 s median) in the ledger; on Flare `v0.7.7` and later, p50 and p95 of time to first token, inter-token latency, time per output token, end-to-end and queue time from Flare's histograms on the Server page | Flare's own latency signals (section 3.2) |
| (not stated) | Header title `flare-top` in bold cyan, no ` FLARE ` chip | Decision 3: it never looks like an NVIDIA product |
| (not stated) | The terminal's own background by default; `--theme flare` paints Flare's navy canvas | Decision 5 (section 2.8) |
| `--interval` default 1.0, minimum 0.2 | Same; rate window is `max(2 s, 2 x interval)` | Keeps 2 to 3 samples in the window |
| Under 1% of a core | Under 0.5% with 1 GPU, about 1.5% with 8 GPUs, no tiering tricks | Measured and estimated; NVML scales per GPU (section 5) |
| Header: Flare uptime, refresh interval, local time | The same three. Uptime is labelled `up`; local `HH:MM` comes from `jiff`; the interval moves to the hint bar when the header is narrow | Decision 13; Flare's own header shows the age of its dashboard thread and no wall clock |
| Highlight rejected or cancelled counts above 0 | Highlight the 60 s delta, with the lifetime total beside it in muted text (`since start 3`) | A lifetime total above 0 would stay highlighted for days after one old event (section 2.11) |
| Memory used and total, v2 query | `used` from `memory_info()` (what `nvidia-smi` shows); `reserved` in the GPU detail | `nvml-wrapper` 0.13 calls the v2 query only; `total - free` is `used + reserved` and reads 400 MiB higher on the test GPU [V] |
| `--once`: non-zero if neither Flare nor NVML could be read | Same, defined by `Source::essential()` (Flare and the GPU source) | Without it a host-memory source would always succeed (section 7.1) |
| One pull request | Stacked milestones M0a to M7, each demoable, committed directly to `main` | Owner decisions 1 and 19, section 10 |
| (not stated) | Draw to stdout; `--demo`, `--snapshot`, `--color`, `--theme` | Hardware-free runs, screenshots |

---

## 2. Look and feel

### 2.1 What Flare's built-in dashboard looks like (the target)

No screenshot or recording of it exists in the Flare repo or docs; the only images are a fire-themed brand banner (`docs/images/hyperflare.png`). This description is read from `helios/src/server/dashboard.rs` and checked against a ratatui 0.29 scratch rebuild [V]. It appears when `flare run` is started in a terminal, after the start-up phase lines (`flare-cli/src/main.rs:892`), and draws on an alternate screen on **stderr** (`:98-110`).

- **Canvas.** Every cell is painted background `#0D121C`, foreground `#DDE8F2` (`:339`, `:575`), so the look is identical in any terminal theme. Palette constants are at `:52-58`.
- **Row 0, header** (`:536-565`). A bold dark-on-cyan ` FLARE ` chip, then ` / HELIOS ` in cyan, `● RUNNING` (active requests above 0) or `● READY` in green, a muted `HH:MM:SS`, and a muted `model · host:port`. The clock is the age of the dashboard thread, not server uptime.
- **Row 1, tabs** (`:349-377`). A muted ` ← → `, the active tab as a cyan chip (dark bold text), the other tabs muted. Tabs are Overview, Scheduler and, only when a persistent worker exists, a third tab: ` Parallax ` if an expert mover is present, else ` Worker ` (`worker.rs:108-114`). With a worker present the Overview plot rows shrink to `Min(7)` and a 4-row worker panel is added (`:605-612`).
- **Overview body** (`:567-686`). A 2x2 grid of rounded panels with muted borders: PREFILL (cyan), GENERATION (green), VERIFY (purple), and ACCEPTANCE (gold) plus DEPTH (cyan) in one plot. The grid splits 50/50 in both directions; an odd row goes to the top, an odd column to the left [V]. Each title is bold off-white and carries the live value, for example ` GENERATION  104.0 tok/s `.
- **Plot chrome** (`:716-720`, `:740-756`). Each plot is a ratatui `Chart`: a braille line, no fill, no grid. Chrome costs four rows (border, x-axis line, a label row with `−120s` left and `now` right, border). A left y-gutter has two muted labels on its top two rows: the peak value and, under it, the word `max`. The y range is 0 to 1.15 times the visible peak (floor 1.0). The two named series of the ACCEPTANCE plot (`accepted` gold, `depth` cyan) make ratatui draw a boxed legend in the plot's top-right corner; it appears at 80x19 and larger and is hidden at 40 columns or at 15 rows and fewer [V, scratch test]. The ACCEPTANCE title has one space after the word: ` ACCEPTANCE {a} / DEPTH {d} `.
- **Ledger** (`:658-682`). Four borderless lines under the grid, uppercase labels, plain integers: line 1 bright (`ACTIVE QUEUED COMPLETE FAILED`), lines 2 to 4 muted (`PREFILL GENERATED REUSED`; `KV TOKENS … cached / … free / … total`; `HOST CACHE …`). Long lines are clipped at the right edge.
- **Compact mode.** When the body is narrower than 64 columns or shorter than 22 rows (`:585`; the body excludes the two header rows) the Overview is a plain label and value list with a short "enlarge" hint at the end.
- **Behaviour.** Samples every 500 ms, rates over a 2 s window, 120 s of history (`:49-51`). It redraws every 500 ms because every sample sets `redraw`, and on a key or resize; it wakes 20 times a second only to poll input and the stop channel (`:136-187`). ratatui's cell diff keeps the bytes small. Keys: Left, Right, Tab and Shift-Tab change tab; Up and Down scroll the request list on the Scheduler tab only (`:290-330`). There are no digit keys. There is no quit key and no pause: the terminal keeps `ISIG`, so Ctrl-C reaches the server's own SIGINT handler. The Overview has no footer; the Scheduler tab has a two-line muted footer (`scheduler.rs:243-247`). The thread runs at nice 10 (`:118`).
- **Weak spots flare-top fixes.** No `NO_COLOR` or colour-depth fallback; no red; unknown acceptance and depth plotted as 0 (`:654-655`); failure logs can write over the screen; plot chrome costs four rows per panel; no GPU data at all (the remote `flare orbit dashboard` shows GPUs only as a plain-text table, `flare-cli/src/orbit/dashboard.rs:666-730`).
- **Not reproducible over HTTP.** Flare's Scheduler tab and its GPU-time-apportioned PREFILL curve come from an in-process trace. flare-top's PREFILL is the plain token-counter rate (what `flare orbit dashboard` also plots, `flare-cli/src/orbit/dashboard.rs:602-609`), so it is spikier. The README says so. That dashboard is fed by agents over a `frame::METRICS` session, not by HTTP (`:318`; the agents scrape `/metrics?format=json`, `docs/orbit.md:~210`).
- **Sibling monitors in the same look.** `flare parallax` (alias `flare worker`) is an HTTP monitor over `GET /v1/worker` with `--url` (default `http://127.0.0.1:8000`), `--interval-ms` (100 to 10000), `--json` and `--plain` (also the automatic fallback when stderr is not a TTY). Its badges are `● CONNECTING` (cyan), `● LIVE` (green), `● NO WORKER` and `● RECONNECTING (<error>)` (gold); its header shows `up HH:MM:SS` and `[q] Quit` (`flare-cli/src/parallax.rs:98-125`, `cli.rs:84-101`). `flare orbit dashboard` has a hint footer (` ↑ ↓ select group   q leave`) and shows `UNREACHABLE` and `sleeping (L1)` in gold. flare-top reuses this vocabulary.

### 2.2 How the Overview matches Flare, and where it differs

Kept exactly: Flare's colours for series, states, chrome and chips (the canvas too, under `--theme flare`), the header's left-side order (title, state badge, `up` uptime, `model · host:port`), pill tabs, rounded muted panels with the live value in the bold title, braille lines, y scale `0 .. 1.15 x peak`, `−120s … now`, the same four ledger lines in the same order (first bright, rest muted; items are formatted by flare-top's own formatter), odd-row and odd-column rules, compact switch near 64 columns.

| Change | Reason |
|---|---|
| The background is the terminal's own; `--theme flare` paints Flare's navy canvas on every cell | Owner decision 5: respect the user's terminal theme. Chips and badges carry their own background, so they read the same on any theme (section 2.8). |
| Title `flare-top` in bold cyan where Flare has a dark-on-cyan ` FLARE ` chip and ` / HELIOS ` | Owner decision 3: flare-top never looks like an NVIDIA product. |
| Peak (`peak 18.0k`) sits on the top border and `−120s … now` on the bottom border; no y gutter, no axis rows | Reclaims about four rows and six columns per plot for the GPU band. Flare's gutter labels (peak and `max`) carry the same fact. |
| Two-series plot: the title carries the names in their colours (`ACCEPTANCE 2.41` gold, `DEPTH 3.00` cyan) instead of Flare's boxed legend; in Mono and 16 colours the second series is drawn dashed | The box vanishes below about 15 rows; names in the title survive and never rely on colour alone. All titles use two spaces between label and value (Flare's ACCEPTANCE title uses one): the title is built from labels, so it needs no per-panel code. |
| Header shows real server uptime (`flare_uptime_seconds`, labelled `up`), local time at the right edge, and `flare ● 12 ms · nvml ● 1 ms · every 1.0 s` | Operator trust. Below about 100 columns the health chip and the clock drop first and `every 1.0 s` moves to the hint bar; the badge and uptime never drop. |
| Full-width GPU band between the grid and the ledger | Flare has none; GPUs are half of this tool's job. |
| Bottom hint bar and `?` help | The Overview has no key hints in Flare, but Flare's own `orbit dashboard` and `parallax` monitors show them, so this is on-brand. |
| Added red `#F0506E` for failures | Flare has no red; gold means "warning" there. |
| Bar tracks are a muted `░` glyph in the default look, 16 colours and Mono; under `--theme flare` they are `#324050` cell backgrounds | The terminal look paints no backgrounds except chips. On Flare's navy a `░` glyph is only 1.77:1 contrast and terminals with minimum-contrast features may brighten it, so the painted look uses a background. |
| State is always a glyph and a word as well as a colour | Green and gold are nearly indistinguishable under protanopia. |
| Unknown is `—` or a gap, never 0 | Flare plots unknown acceptance and depth as 0. |
| Weights shown in the ledger, marked `≈`, only when the server declares them | Flare shows them only in compact mode. The owner's build declares 0 bytes, so the item stays out of the ledger there. |

### 2.3 Mock-up at 160x48, Overview, one GPU

The frame comes from the prototype's real layout planner and widgets with synthetic data [V]; `flare-top --demo=1 --snapshot 160x48` renders the equivalent frame from the finished build. Bar tracks are the muted `░` shown here (cell backgrounds under `--theme flare`), colours are as in section 2.7, and braille shapes are synthetic. The `WEIGHTS` item appears only on servers that declare decode weight bytes; the owner's build declares 0, so there the ledger line ends after `REUSED`.

```
 flare-top  ● RUNNING       up 02:27:00    deepseek-ai/DeepSeek-V4.1-Flash · 127.0.0.1:8000                   flare ● 12 ms · nvml ● 1 ms · every 1.0 s   14:05 
 ← →  Overview   GPU   Server
╭ PREFILL  62.9 tok/s ───────────────────────────────────────────── peak 18.0k ╮╭ GENERATION  129 tok/s ───────────────────────────────────────────── peak 146 ╮
│                                                                              ││                                                                              │
│                                                                              ││                                                                              │
│            ⢰⠒⠒⡆                                     ⡖⠒⢲                      ││       ⡤⡀ ⡠⠢⡀                                ⡠⠒⠤⠤⡀                            │
│            ⢸  ⡇                                     ⡇ ⢸                      ││     ⢀⡜ ⠈⠉  ⠈⠱⣀⡀                         ⡠⠒⠒⠒⠁   ⠱⡀                           │
│            ⡎  ⡇                                     ⡇ ⢸                      ││   ⢠⠊⠁        ⠁⠘⡄                      ⢀⠎         ⠈⠑⢄⡀                     ⢀⡠⠊│
│            ⡇  ⡇                                     ⡇ ⢸                      ││ ⡠⠒⠁            ⠈⢢                   ⣀⠎⠁             ⠱⢄⡀                  ⡠⠃  │
│            ⡇  ⢸                                    ⢸   ⡇                     ││⠐⠁                ⠓⠢⡀              ⢀⠜                  ⠸⡀               ⣀⠎    │
│           ⢀⠇  ⢸                                    ⢸   ⡇                     ││                    ⠉⠑⡄           ⡔⠁                    ⡇              ⡜      │
│           ⢸   ⢸                                    ⢸   ⡇                     ││                      ⢱⡀         ⡜                      ⢸           ⢠⠒⠊       │
│           ⢸   ⢸                                    ⢸   ⡇                     ││                       ⠈⠢⠒⡆    ⡔⠉                       ⠘⡄   ⢀⠤⢄⠤⡠⠤⠔⠁         │
│           ⢸   ⢸                                    ⢸   ⡇                     ││                          ⢇    ⡇                         ⡇   ⡜                │
│           ⢸   ⢸                                    ⡜   ⢣                     ││                          ⢸   ⢸                          ⢣  ⢠⠃                │
│           ⢸   ⢸                                    ⡇   ⢸                     ││                          ⢸   ⢸                          ⢸  ⢸                 │
│           ⡎   ⠈⡆                                   ⡇   ⢸                     ││                          ⠸⡀  ⡇                           ⠣⡀⡎                 │
│           ⡇    ⡇                                   ⡇   ⢸                     ││                           ⡇ ⢠⠃                            ⠈⠃                 │
│           ⡇    ⡇                                  ⢸     ⡇                    ││                           ⠓⠔⠊                                                │
│⢀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⡇    ⣇⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣸     ⣇⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀││                                                                              │
╰ −120s ────────────────────────────────────────────────────────────────── now ╯╰ −120s ────────────────────────────────────────────────────────────────── now ╯
╭ VERIFY  37.8 steps/s ───────────────────────────────────────────── peak 42.8 ╮╭ ACCEPTANCE  2.41 / DEPTH 3.00 ──────────────────────────────────── peak 3.00 ╮
│                                                                              ││                                                                              │
│                                                                              ││                                                                              │
│       ⡤⢄⢀⠔⠒⢄                                ⡔⠑⠒⠒⡄                            ││⠈⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉│
│    ⢀⡠⠜  ⠁   ⠑⡤⢄                        ⢀⠤⠋⠑⠊    ⠘⢄⡀                         ⢀││                                                                              │
│   ⡔⠁          ⠈⢆                     ⢀⡠⠃          ⠈⠢⡄                     ⡠⠊⠁││ ⣀ ⣀ ⣀    ⣀  ⣀  ⣀⡀  ⢀⣀⡠⢄⢠⡀  ⢀  ⡠⠤⡀    ⡤⡀⡀    ⡀      ⣀⡀  ⡠⢄  ⡀ ⡠⡀  ⢀  ⡤⡀⡀ ⢀⠤⠤⣀⣀│
│⢀⠔⠉              ⠱⣀⡀                ⢀⠔⠁              ⠘⠒⢢                 ⢀⠔⠁  ││⠈ ⠉ ⠑⠁⠉⠒⠒⠜ ⠣⠒⠁⠓⠊ ⠈⠢⠒⠁   ⠁⠘⠤⠊⠁⠑⠉  ⠱⠔⠊⠉⠊ ⠈⠈⠢⠊⠉⠒⠉⠢⠋⠢⠒⠢⠊ ⠘⠒⠒⠁⠈⠊⠉⠈⠉ ⠈⠉⠖⠊⠑⠜ ⠈⠈⠑⠁    │
│                  ⠁⠈⢆⡀            ⢀⠤⠊                  ⠈⡆              ⢀⠤⠃    ││                                                                              │
│                     ⠈⡆          ⢠⠃                     ⢱            ⣀⡠⠃      ││                                                                              │
│                      ⠘⠢⢄⣀⡀    ⢀⠤⠃                      ⠸⡀      ⢀  ⢠⠊         ││                                                                              │
│                        ⠈ ⡇    ⡇                         ⡇   ⡸⠉⠑⠁⠉⠉⠁          ││                                                                              │
│                          ⢸   ⢠⠃                         ⢇  ⢀⠇                ││                                                                              │
│                          ⢸   ⢸                          ⢸  ⢸                 ││                                                                              │
│                          ⠸⡀  ⡎                          ⠈⠦⡀⡜                 ││                                                                              │
│                           ⡇ ⢠⠃                            ⠈⠇                 ││                                                                              │
│                           ⠓⠤⠊                                                ││                                                                              │
│                                                                              ││                                                                              │
╰ −120s ────────────────────────────────────────────────────────────────── now ╯╰ −120s ────────────────────────────────────────────────────────────────── now ╯
╭ GPU · NVIDIA RTX PRO 2000 Blackwell ─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│ 0  UTIL ████████████████████████▍░░░  87%  MEM █████████████████████████▎░░ 14.4/16.0 GiB  PWR ██████████████████▎░░ 61/70 W  TEMP 71°C                      │
│    SM 2850 MHz · P0 · PCIe Gen3 x8 · fan 35% · sw power cap                                                                                                  │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
 ACTIVE 1   QUEUED 0   FREE SLOTS 7   COMPLETE 1325   FAILED 2   1ST RESP 0.42 s
 PREFILL 2623466   GENERATED 322237   REUSED 1904128   WEIGHTS ≈113 GB/s
 KV TOKENS 98304 cached / 262144 free / 524288 total
 HOST CACHE 311 hits   1204992 reused   42 in memory / 118 on disk   12.4 GiB out / 9.8 GiB in
 ←→ page   space pause   r reset   ? help   q quit
```

Row map (0-based). Row 0 header, row 1 tabs, rows 2 to 20 top plots (19), rows 21 to 38 bottom plots (18), rows 39 to 42 GPU band (4), rows 43 to 44 ledger lines 1 and 2, rows 45 to 46 the two-line cache ledger, row 47 hint bar.

Colours. No cell has a background except the active tab chip. Row 0: `flare-top` bold cyan; `● RUNNING` green; `up …`, model, address, clock and the right-hand health chip muted (its `●` green while healthy). Row 1: `Overview` cyan chip, other tabs and `← →` muted. Borders, `peak …`, `−120s`, `now` muted; titles bold in the terminal's own foreground. Lines: PREFILL cyan, GENERATION green, VERIFY purple, ACCEPTANCE gold, DEPTH cyan. GPU bars: UTIL green, MEM purple, PWR cyan, on a muted `░` track. Ledger line 1 bright, the rest muted. Hint bar: keys bright, labels muted.

### 2.4 Mock-up at 80x24, Overview, two GPUs

(`--demo=2 --snapshot 80x24`; the last demo GPU is throttling.) The body is 21 rows. Plots shrink to 8 and 7 rows, the GPU band becomes one line per GPU, and the two-line cache ledger (the lowest `keep`) is dropped. The model name is ellipsized, the health chip and clock are dropped, and `every 1.0 s` moves to the hint bar.

```
 flare-top  ● RUNNING       up 02:27:00    deepseek-ai/DeepSee… · 127.0.0.1:8000
 ← →  Overview   GPU ▲   Server
╭ PREFILL  62.9 tok/s ───── peak 18.0k ╮╭ GENERATION  129 tok/s ───── peak 146 ╮
│      ⣀⡀                 ⢀⣀⡀          ││     ⣀                ⣀⣀              │
│      ⡇⡇                 ⢸ ⡇          ││ ⣀⠤⠋⠉ ⠑⠢⡄         ⢀⡰⠊⠚⠁ ⠣⢄          ⢠⠔│
│     ⢰⠁⢸                 ⢸ ⡇          ││⠈       ⠘⠱⢤     ⢠⠖⠁       ⠉⡆     ⢀⡠⠚⠁ │
│     ⢸ ⢸                 ⢸ ⡇          ││           ⠙⠲⡀ ⡞⠁          ⢸ ⢰⠒⠒⠒⠁    │
│     ⢸ ⠘⡄                ⡸ ⢣          ││             ⡇⢸             ⢇⡸        │
│⢀⣀⣀⣀⣀⣸  ⣇⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⡇ ⢸⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀││             ⠓⠚              ⠁        │
╰ −120s ────────────────────────── now ╯╰ −120s ────────────────────────── now ╯
╭ VERIFY  37.8 steps/s ───── peak 42.8 ╮╭ ACCEPTANCE  2.41 / DEPTH 3.00 ───────╮
│   ⢀⣀⣀⡀               ⣄⣀⡀             ││⠠⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤│
│⢠⠤⠒⠁⠈ ⠉⠑⢆⣀        ⡤⠞⠉⠉  ⠑⠲⠤⡀       ⢀⠴⠊││⠠⠤⠤⠤⢤⢤⠤⠤⠤⡠⠤⠤⢄⡤⠤⠔⢤⠤⠤⠤⡠⠤⠤⢄⢤⠤⠤⠤⠤⠤⠴⢤⠤⡔⠤⠤⠲⠤│
│         ⠈⠙⠤⣠  ⣠⠜⠉         ⢣ ⢀⣀⣀⣀⠔⠚⠁  ││                                      │
│             ⡇⢰⠁           ⠘⡄⡸        ││                                      │
│             ⠣⠚             ⠈⠁        ││                                      │
╰ −120s ────────────────────────── now ╯╰ −120s ────────────────────────── now ╯
╭ GPUS · 2 ────────────────────────────────────────────────────────────────────╮
│ 0  UTIL ██████▏  87%  MEM ██████▎ 14.4/16.0 GiB  61/70 W  TEMP 71°C  P0      │
│ 1  UTIL █████▌░  78%  MEM █████░░ 11.6/16.0 GiB  54/70 W  TEMP 67°C  ▲ therm │
╰──────────────────────────────────────────────────────────────────────────────╯
 ACTIVE 1   QUEUED 0   FREE SLOTS 7   COMPLETE 1325   FAILED 2   1ST RESP 0.42 s
 PREFILL 2623466   GENERATED 322237   REUSED 1904128   WEIGHTS ≈113 GB/s
 ←→ page   space pause   r reset   ? help   q quit                  every 1.0 s 
```

### 2.5 How many GPUs are laid out

The `GpuBand` panel chooses its own height from the GPU count (`rows()` receives the render context). The GPU page lists every GPU. Every row of the 2 to 8 GPU band ends with one fixed 7-cell status field: the P-state (`P0`) when all is well, otherwise a severity glyph and a short reason (`▲ therm`, `✕ hw`, `✕ hot`), so a throttling GPU is visible from the Overview.

| GPUs | Overview band | GPU page |
|---|---|---|
| none / NVML absent | One muted line: `GPU unavailable: <reason>   (--no-gpu hides this)` | Page not listed |
| 1 | Card, 4 rows: UTIL, MEM, PWR bars and TEMP; second line with SM clock, P-state, PCIe link, fan, throttle reason | Full detail |
| 2 to 4 | Box, one line per GPU (`n + 2` rows): index, UTIL bar and %, MEM bar and used/total, power, temperature, status field | `GpuList` strip, `[` `]` select, detail for the selection |
| 5 to 8 | Same box, narrower columns (UTIL %, MEM %, W, °C, status); at most 10 rows | Same |
| 9 or more | Box with one summary line: count, mean util, hottest GPU, memory used/total, throttled count (3 rows) | Paged `GpuList` with `↑↓`, detail for the selection |

When the planner cannot fit the band it drops it (`keep` 7) and the GPUs still appear in compact mode through `summary()`. If `--gpu` matches nothing the band reads `no GPU matches --gpu 7 (available: 0, 1)`.

### 2.6 Pages

Tabs are `←` `→` `Tab` `Shift-Tab` (as in Flare) or `1` to `3` (flare-top's addition; Flare has no digit keys). A page is listed only if at least one of its panels is visible; Overview is always listed and shows the waiting, unreachable or wrong-server message when nothing is visible yet. A tab label carries a marker for the worst severity of its panels (`Server ▲`, `GPU ✕`), so an alert on another page is never invisible.

| Page | Panels (order) | Notes |
|---|---|---|
| **Overview** | PREFILL, GENERATION, VERIFY, ACCEPTANCE/DEPTH plots; GPU band; 4 ledger lines | The Flare look. A plot hides only if its metrics were never seen. VERIFY and ACCEPTANCE/DEPTH are visible (flat) on a non-speculative model; see the VERIFY note in 3.2. |
| **GPU** | `GpuList` (2 or more GPUs); four plots for the selected GPU (UTIL green, MEM purple, POWER cyan, TEMP gold); `GpuDetail` (clocks current/max, P-state, PCIe current/link-max and RX/TX, NVENC/NVDEC when non-zero, memory-controller busy, reserved memory, decoded throttle reasons); `ProcessTable` | Process table: PID, name, type (C/G), GPU, memory; sorted by GPU memory descending; names starting with `flare` highlighted cyan with `▸`. Unreadable name shows `pid N`; 0 bytes for a live process shows `—`. |
| **Server** | `Requests` (slots bar, counters, parked and rejected requests, HTTP in flight and by API, finish reasons); `Latency` (p50 and p95 over 60 s of time to first token, inter-token latency, time per output token, end-to-end and queue time; Flare `v0.7.7` and later); `Engine` (busy %, step time); `KvBar` (in use, cached pinned/idle, free; device and host tiers); `PrefixCache` (hit rate plot, reused tok/s); `HostCache`; `Offload` (RAM→GPU plot, disk rates, pools, commands, decoded `last_error`); `Engram` (row-cache hit rate, fill, disk MB/s); `FlareProcess` (CPU %, RSS, open files) | Each hides when its metrics are absent. |

Keys on the GPU and Server pages go to the focused panel (section 2.10).

`flare parallax` already shows the persistent worker (`GET /v1/worker`) as a standalone monitor in the same look, so a Parallax page is not needed in v1. If the owner wants it inside flare-top, it is the first post-v1 plug-in and doubles as the documented worked example; the README links `flare parallax` either way.

### 2.7 Palette

Values for the first eight rows are Flare's own colours (`helios/src/server/dashboard.rs:52-58`). `#324050` is Flare's dim colour for the idle-bin `·` glyph in the Scheduler timeline (`dashboard/scheduler.rs:182`, `:350`); flare-top reuses it as the bar track under `--theme flare`. The 256-colour and 16-colour columns are explicit values, never computed by downsampling. The RGB and 256 columns apply to both looks; the "terminal look" column says what the default look does differently. Only `--theme flare` paints the canvas.

| Ink | RGB | 256 | 16-colour | Terminal look (default) | Used for |
|---|---|---|---|---|---|
| Canvas | `#0D121C` | 233 | not painted | not painted; still the ink on chips and badges | full-screen fill under `--theme flare`; ink on chips |
| Text | `#DDE8F2` | 254 | default fg | default fg | values, titles |
| Muted | `#7E92A6` | 246 | default fg + DIM (never bright-black) | as RGB/256 | borders, labels, units, clock |
| Track | `#324050` | 237 | `░` glyph on plain cells | muted `░` glyph | bar tracks (cell background under `--theme flare`) |
| Cyan | `#54D6DF` | 80 | cyan | as RGB/256 | title `flare-top`, active tab, PREFILL, DEPTH, process highlight, `◌ CONNECTING` |
| Green | `#91DE8B` | 114 | green | as RGB/256 | `● RUNNING`, GENERATION, UTIL |
| Purple | `#BF9DF5` | 183 | magenta | as RGB/256 | VERIFY, MEM, cached KV, `◌ SLEEPING` |
| Gold | `#F4C470` | 222 | yellow | as RGB/256 | ACCEPTANCE, TEMP line, Notice |
| Alert (new) | `#F0506E` | 204 | red | as RGB/256 | failures, hardware throttle, UNREACHABLE after 10 s |
| Raised (help popup) | `#161F2E` | 234 | not painted | not painted; the overlay clears its area and draws a border | overlay background |
| Selected (table row) | `#1A2536` | 235 | reverse video | reverse video | selected row |

Theme model. `Hue` is series identity and never changes between panels: Cyan, Green, Purple, Gold. `Role` is state and chrome: Canvas, Raised, Selected, Track, Muted, Text, Accent (cyan), Ok (green), Notice (gold), Alert, Sleep (purple). A `Theme` resolves every role and hue once at start-up into a `[Style; N]` table, so drawing does no colour maths. Panels never name an RGB value. Each role has a layer (foreground or background: Canvas, Raised, Selected and Track are backgrounds) and carries attributes such as DIM and REVERSED only at 16 colours and in Mono, so TrueColor and 256 never dim an already muted colour twice (section 4.4). The `Look` (`Terminal` or `Flare`) is resolved into the same table: `Terminal` turns every background role into `Color::Reset` (Selected becomes reverse video, Track a glyph) and Text into the terminal's default foreground.

Rules.
- **Colour is state, not magnitude.** A busy GPU is the goal, so utilisation is never warm. Warm colours are for temperature, memory and KV pressure, throttling and faults. A plot line never changes colour.
- **Never colour alone.** State is a glyph plus a word: `● RUNNING`, `◌ SLEEPING`, `✕ UNREACHABLE`, `▲` notice, reverse badge for alert. Without a track colour (the terminal look, Mono, 16 colours) the track is `░`, and the KV split bar uses three distinct glyphs (`█` in use, `▒` cached, `░` free).
- **Muted is for chrome.** It has 6.55:1 contrast on black, 5.85:1 on Flare's navy and 3.21:1 on white [V: computed]; never use it for anything the operator must read (errors, values).
- **Badge ink** is `#0D121C` on the badge colour in both looks (10.8:1 on cyan, 11.6:1 on gold, 5.4:1 on alert), so a chip or badge reads the same on any terminal background. In 16-colour mode it is black on the colour.

### 2.8 Colour depth, light terminals, `NO_COLOR`

`detect_depth(env, flags, stdout_is_tty) -> (Depth, why)` is a pure function with a table test. First match wins.

| # | Condition | Result |
|---|---|---|
| 1 | `--color truecolor\|256\|16\|never`, then `FLARE_TOP_COLOR` | as given (`never` is Mono) |
| 2 | `NO_COLOR` non-empty (unless `--color` is given) | Mono |
| 3 | stdin or stdout not a TTY, `TERM=dumb`, or `TERM` empty | no TUI; print the `--once` report |
| 4 | `COLORTERM` contains `truecolor` or `24bit`; or `TERM` ends `-direct` | TrueColor |
| 5 | `TERM` contains `256color` | Xterm256 |
| 6 | anything else | Ansi16 |

`ssh` and `sudo` drop `COLORTERM`, so the help overlay and `--once --verbose` print the chosen depth and why, and name `FLARE_TOP_COLOR=truecolor` as the override.

- **Looks.** `--theme terminal|flare` (or `FLARE_TOP_THEME`) picks the look; depth decides how it is drawn. The default `terminal` look never paints the background: the terminal's own background shows through, text and titles use its default foreground, and series, states, chrome and chips use Flare's colours (RGB at TrueColor, the 256 column at Xterm256, the theme's ANSI colours at Ansi16). `flare` paints Flare's navy canvas on every cell, exactly as Flare does (`dashboard.rs:339`), so it looks identical in any terminal; it needs TrueColor or Xterm256 and falls back to the terminal look at Ansi16. Mono gives bold, dim and reverse only, whatever the look.
- **Light terminals.** In the terminal look, text stays readable on any background because it is the terminal's own foreground, and Muted keeps 3.21:1 on white. Flare's hues have only 1.6 to 3.5:1 contrast on white [V: computed], so on a light theme plot lines and accents are faint. Two fixes exist in v1: `--theme flare` brings its own navy background, and `--color 16` uses the 16 ANSI colours that the user's own theme already makes readable. A `flare-light` hue set (values still to be chosen) and OSC 11 background detection are post-v1.
- **`NO_COLOR` and Mono.** Hierarchy comes from bold, dim and reverse plus glyphs. Badges are reverse video, Alert is reverse plus bold, tracks are `░`, nothing is painted. Braille and block bars need no colour.
- **crossterm quirk.** With ratatui 0.30.2 and crossterm 0.29.0, `NO_COLOR` makes crossterm emit an empty-parameter reset `ESC[;m` that cancels bold and reverse whenever the foreground or background changes between adjacent cells [V: byte-level test by a reviewer]. A pure Mono look never changes colour, so only the trailing `ESC[m` appears; a forced `--color 256` under `NO_COLOR` would lose attributes. flare-top calls `crossterm::style::force_color_output(true)` at start-up and resolves to `Color::Reset` plus modifiers itself (`crossterm-0.29.0/src/style.rs:191`). crossterm memoizes the `NO_COLOR` check once per process, and `std::env::set_var` is `unsafe` in edition 2024, so the byte test runs a child process per case. crossterm writes ANSI-16 colours as `38;5;N`, not `3N`.
- **Glyphs.** Braille, `─│╭╮╰╯`, `█▏▎▍▌▋▊▉░▒`, `●◌✕▲▸←→·—−°`. No emoji, no Nerd Font. `●`, `█`, `─`, `←` are East-Asian ambiguous width and break CJK-wide terminals. `Glyphs` carries a charset from M2 (detection of `TERM=linux` and non-UTF-8 locales, shown in the diagnostics); the ASCII table, `--ascii` and block plots arrive in M7. The Linux console has no braille, so until M7 the README says to use a terminal emulator.

### 2.9 Numbers and typography

- Labels are short uppercase muted words, values bright text, units dim. Bold only on panel titles, the headline value, the active tab and badges.
- Rates and gauges use three significant digits, right-aligned in a 5-cell field, so the screen does not jitter. **Round to three significant digits first, then choose the tier**: 9.996 prints `10.0`, 99.96 prints `100`, 999.6 prints `1.00k`, 9996 prints `10.0k`. The table test has a case on each side of every boundary (9.995, 99.95, 999.5, 9995, 99950).

| Range (after rounding) | Format | Example |
|---|---|---|
| below 0.005 | `0` | `0` |
| below 10 | 2 decimals | `1.24` |
| below 100 | 1 decimal | `12.4` |
| below 1000 | integer | `812` |
| below 10k | `x.xxk` | `1.24k` |
| below 100k | `xx.xk` | `12.4k` |
| 100k and up | `xxxk`, then `M` | `812k`, `9.81M` |

- Ledger counts are exact integers, as in Flare. Memory is IEC (`KiB`, `MiB`, `GiB`, switching at 1024), rates are SI (`KB/s`, `MB/s`, `GB/s`, switching at 1000; PCIe rates show MB/s below 1 GB/s), always with the unit. Temperature `71°C`, power `61/70 W`, latency `420 ms` or `1.24 s`, uptime `HH:MM:SS` (hours not wrapped) or `2d 04:12` after a day.
- `—` means the metric exists but is undefined (a zero denominator, the first interval). A panel whose metric was never seen is hidden. `≈` marks an estimate.
- Ledger lines are lists of whole items ordered by importance; items that do not fit are dropped whole, never cut mid-word.

### 2.10 Keys, hint bar and help

| Key | Action |
|---|---|
| `q`, `Ctrl-C`, `Esc` | Quit (`Esc` closes help first) |
| `?` | Help overlay |
| `←` `→` `Tab` `Shift-Tab`, `1`-`3` | Change page |
| `Space` | Pause or resume (`PAUSED` chip in the header) |
| `r` | Clear history |
| `[` `]` | Select GPU (GPU page) |
| `f` | Move focus to the next scrollable panel on the page |
| `↑` `↓` | Scroll the focused panel (process table or GPU list) |

Mouse capture is off so text selection works. Key-release events are ignored. No keyboard-enhancement query is sent, because it can block 2 s on terminals that do not answer [R]. Keys are dispatched in this order: global keys (quit, help, page, pause, reset), then `[` `]`, then the focused panel's `on_key`. The GPU page focuses the process table unless there are 9 or more GPUs, in which case it focuses the GPU list first.

**Hint bar** (last row): bright keys, muted labels, from the global keys plus the current page's `Panel::keys()`. The right side shows `every 1.0 s` when the header chip is dropped, and `skipped N lines · <last error>` only when there is something to say.

**Help overlay** (`?`) has three parts: the keys; a legend (state glyphs, what each colour means, `≈` estimate, `—` unknown, severity rules, that PCIe RX/TX is a 20 ms sample and memory is `used`); and a diagnostics block (colour depth and why, charset, terminal size and tier, URL and interval, NVML and driver versions, skipped-line count, last error per source). `--once --verbose` prints the diagnostics block without a terminal. The block is the support line a user pastes into an issue; any URL in it has its user and password removed.

### 2.11 States: error, empty, stale

Header badge, in precedence order. The vocabulary follows Flare's own remote monitors (`flare parallax`, `flare orbit dashboard`): CONNECTING in cyan, UNREACHABLE and RECONNECTING in gold.

| State | Rule | Badge |
|---|---|---|
| CONNECTING | no Flare sample yet | `◌ CONNECTING`, cyan |
| UNREACHABLE | last Flare poll failed | `✕ UNREACHABLE 7s`, gold; Alert red after 10 s |
| SLEEPING | `flare_sleeping == 1` | `◌ SLEEPING`, purple; rate figures show `—` |
| RUNNING | `flare_active_requests > 0` | `● RUNNING`, green |
| READY | otherwise | `● READY`, green |

The sleep level (L1 or L2) is not in Prometheus; it exists only in the JSON snapshot, `/health` and `GET /v1/sleep`, so v1 shows `SLEEPING` without a level.

Extra chips: `slow 1.4 s` (poll latency above the interval; not an error), `PAUSED` (reverse gold), `↻ restarted` (for 10 s after a restart), `✕ 1 alert` (when any panel reports Alert).

| Situation | Behaviour |
|---|---|
| Flare refused, reset or timed out | Badge as above. Flare panels keep their last values, dim, and plots end with a gap. Footer: `cannot reach http://127.0.0.1:8000/metrics: connection refused. Is Flare running? Use --url or FLARE_TOP_URL.` GPU panels stay live. Retry every interval. |
| `/metrics` returns 404 or HTML, or no known metric | `http://HOST:PORT/metrics returned 404: this does not look like a Flare server.` Same display. |
| 401 on `/v1/models` | No model name and no slot total (slots fall back to active + free, marked `≈`); header shows the address. Not an error. |
| Metric absent | Panel hidden (or `—` for a single figure). Never 0. |
| Malformed lines | Skipped, counted; hint bar shows `skipped 3 lines`. |
| Stale | After `max(3 s, 3 x interval)` a panel's text goes muted and its top-right label reads `stale 7s`. |
| No data | After `max(10 s, 5 x interval)` figures read `—`. |
| NVML missing | One muted line in the band: `GPU unavailable: libnvidia-ml.so.1 not found (no NVIDIA driver, or a container without NVIDIA_DRIVER_CAPABILITIES=utility)   (--no-gpu hides this)`. Flare panels unaffected. |
| A GPU stops answering | Its fields show `—`; stale rules apply. `GPU 1 lost` when NVML reports it lost. |
| Terminal too small | Rows drop by priority, then the compact list. Sizes 1x1 and 0x0 never panic. |
| First 100 ms | Header and tabs paint at once; body reads `waiting for first sample…`; band reads `probing GPUs…`. |
| Idle server | Flat baseline plots and zeros; no walls of `0.0`. |

**Severity.** `Panel::severity(&self, cx)` is pure: Quiet, Notice (gold `▲`), Alert (red, reverse badge). Debounce is state, so it lives in the `Store`, not in panels: a feature registers `Alarm { name, level, over, raise_after, hold, test }`; the `Store` evaluates each alarm once per instance of its `over` metric after every ingest (one instance for server alarms, one per GPU for GPU alarms) and panels read `store.active(name, &instance)`. The app shell takes the worst severity per page for the tab markers and the header chip.

| Level | Rule | Debounce |
|---|---|---|
| Alert | UNREACHABLE over 10 s | raise 2 samples, hold 5 s |
| Alert | hardware throttle bits 0x8 slowdown, 0x40 thermal, 0x80 power brake | raise 2, hold 5 s |
| Alert | `flare_async_transfer_last_error` 9, 10 or 11 (fatal channel faults). Flare latches the code until restart, so there is no clear rule: it clears only when the boot id changes | raise 2, no hold |
| Alert | GPU temperature at or above its slowdown threshold | raise 2, hold 5 s |
| Alert | GPU memory at 97% or more; Δ`flare_requests_failed_total` or Δ`flare_async_transfer_rejected_cmds_total` above 0 in 60 s | none |
| Notice | software thermal 0x20; temperature within 10°C of slowdown; GPU memory or KV at 90% or more; Δ`flare_preemptions_total`, Δ`flare_requests_cancelled_total`, Δ`flare_admission_rejections_total` (requests turned away at a full queue) or Δ`flare_async_transfer_canceled_cmds_total` above 0 in 60 s; a non-zero `last_error` other than 9 to 11 (shown as `latched since start`, never cleared); queue above 0 with 0 free slots for 10 s; stale data; restart | none |
| Quiet | idle, software power cap 0x4 under load, sleeping, utilisation, hit rates, cumulative totals | n/a |

A non-zero throttle mask does not mean throttled: an idle GPU reads 0x400 [R]. Cumulative totals are never coloured, only deltas in the window; the lifetime total sits beside the figure in muted text (`since start 3`). `flare_async_transfer_last_error` is a sticky latch (`async_transfer/worker.rs:1536`, `:1745` only ever store non-zero codes), so recency comes from the command counters, not from the code.

### 2.12 Panel chrome and plots

`PanelFrame` draws chrome once for every panel: rounded muted border, bold title with the live value, `peak …` top-right (or `stale 7s`), `−120s … now` on the bottom border (plots only), muted body when stale. It returns the inner `Rect`.

The plot widget is flare-top's own braille renderer, about 80 lines, not ratatui's `Chart`:
- **Time mapping.** x is proportional to time over `[now − 120 s, now]` (as Flare's `[-120, 0]` bounds), not to the sample index, so a pause does not distort the axis. Each dot column is a time bucket (0.77 s at 160x48, 1.7 s at 80x24); its value is the maximum in the bucket, so peaks survive coarse buckets. Adjacent non-empty buckets are joined by a straight segment; a bucket with no sample, or a NaN, breaks the line; when samples are sparser than dot columns the segments simply stretch. This is a pure function `plot_points(series, width_dots, now)` with table tests.
- y range `0 .. max(peak, floor) x 1.15`, `floor` 1.0 by default.
- Up to two series per plot (ACCEPTANCE and DEPTH share one); the title is built from the metrics' labels and units, so ` PREFILL  62.9 tok/s ` and ` ACCEPTANCE  2.41 / DEPTH 3.00 ` need no per-panel code. In Mono and 16 colours the second series is drawn on every other dot column so it differs without colour.
- `Meter` draws eighth-block bars with the track as cell background (or `░` where there is none); `SplitBar` draws KV in use / cached / free.

---

## 3. Data

### 3.1 Sources and endpoints

| Call | When | Used for | Notes |
|---|---|---|---|
| `GET /metrics?format=prometheus` | every interval | everything in section 3.2 | Always send `?format=`: without it the `Accept` header decides (`helios/src/server/metrics.rs:203-252`; a bad value is a 400). About 50 KB and 772 lines in a real capture from a pre-`v0.7.5` build; `v0.7.7`'s request histograms add roughly 400 lines (counted from their bucket arrays in `metrics.rs` [U: re-measure on a live `v0.7.7`]); up to about 120 KB for wide-draft models [R]. Unauthenticated. |
| `GET /v1/models` | first success, after any failure, and when the boot id changes | model name `data[0].root`, else `data[0].id`; `data[0].flare.max_concurrency` (the exact request-slot total, `models.rs:107`); `max_model_len` | Behind Flare's auth layer (`server.rs:1099-1102` puts only `/health`, `/metrics`, `/v1/worker` outside it). `Authorization: Bearer` from `FLARE_TOP_API_KEY` only, never argv, sent only to `/v1/*`. A 401 is stored as "no name, no slot total" and not retried until the next failure or boot-id change. Flare returns exactly one card (`models.rs:455-457`), so flare-top shows `root`; if several ever appear it joins their ids with ` + `. |
| `/health`, `/v1/worker`, `/metrics?format=json` | not in v1 | later plug-ins | `flare_sleeping` and `flare_async_transfer_last_error` already carry the actionable states. `/health` answers 503 when the runtime is unhealthy while `/metrics` may still answer; no metric carries that state. |

**Why Prometheus text, not JSON.** Text carries what JSON lacks: uptime, boot id, free and retiring slots, HTTP in-flight, offload, engram and process metrics. The JSON snapshot (34 keys before `first_response`) is a viable lite source for the Overview and the KV figures: it has the KV breakdown (`cached_pages`, `cached_pages_pinned`, `cached_pages_idle`, `request_kv_pages`, `reserved_kv_pages`, `free_pages`, `total_pages`, `page_tokens`), `first_response`, `sleep{is_sleeping,level}`, `learned_drafter` and 23 `input_*` counters (`metrics.rs:101-198`, `server.rs:1717-1740`). Its weak points are that "metric absent" is invisible when it is deserialised into the `Snapshot` struct (`#[serde(default)]` makes missing fields 0; reading through `serde_json::Value` keeps absence visible) and that Flare's text and JSON can differ in naming. JSON is 1.6 KB against 50 KB, which only matters over a slow tunnel; it can be a separate `Source` later.

**Transport.** One keep-alive `ureq` agent per source thread, plain HTTP/1.1 (Flare builds axum with `http1` only and no compression layer, `helios/Cargo.toml:60`). Global timeout 2 s, connect timeout 750 ms, `.proxy(None)` so loopback never goes through `$http_proxy` (without it ureq 3.6 reads `http_proxy` and a loopback poll fails [V]), `http_status_as_error(false)` so flare-top classifies statuses itself, body capped at 4 MiB into a reused buffer (a 5 MiB body is rejected [V]). A refused port is classified in 0.2 ms and a black hole times out at 2.03 s [V]. `--url` accepts `host:port`, a trailing `/` or `/v1`; `https://` is refused with a message suggesting a local port-forward; any user and password in the URL are stripped from every displayed or logged form. The default is `http://127.0.0.1:8000` (`helios/src/server/config.rs:617`).

**Why 2 s.** Flare serves HTTP on two tokio worker threads shared with streaming (`server.rs:774`). A timeout equal to the interval would show UNREACHABLE whenever it is merely busy. Each source polls sequentially, so requests never overlap. The next poll starts at the previous start plus the interval (fixed delay, no catch-up burst). If latency exceeds the interval the header shows `slow 1.4 s`. UNREACHABLE appears only on error or timeout. Retry is every interval with no backoff: a refused loopback connection costs about 4 ms [R].

**Safe to leave running.** `/metrics`, `/health` and `/v1/models` never call `touch_activity` (defined at `server.rs:418`; its callers are generation admission, `:1958` and `:1975`, the wake and sleep paths, `:1254`, `:1424`, `:1463-1508`, and `websocket.rs:316`), so polling never wakes a sleeping server or resets its idle-sleep timer.

**No version endpoint.** Flare has no `/version`, build-info metric or version header. Capability is detected by metric presence. Release gating is real [V: names diffed across the `v0.6.0`, `v0.7.4` and `v0.7.5` tags of `helios/src/server/metrics.rs`]: async-transfer metrics exist at `v0.6.0`; the device and host KV page gauges first appear in `v0.7.4`; `flare_swapped_requests`, `flare_requests_finished_total`, `flare_kv_cache_usage_ratio`, `flare_request_kv_pages`, `flare_reserved_kv_pages` and `flare_speculative_draft_tokens` first appear in `v0.7.5`; the request histograms (`flare_time_to_first_token_seconds`, `flare_time_to_first_response_seconds`, `flare_time_per_output_token_seconds`, `flare_inter_token_latency_seconds`, `flare_request_{e2e,queue,prefill,decode,inference}_seconds` and token-count histograms), `flare_admission_rejections_total{reason}` and `flare_parked_requests` first appear in `v0.7.7` [V: every quoted name in `metrics.rs` diffed between `a0df39b`, `v0.7.6` and `v0.7.7`; `v0.7.6` adds none that flare-top uses, and no name is removed or renamed]. `flare_sleeping` and `process_*` live in other files and stay [R]. The owner's installed build is `flare-inference-local 0.7.4.r20261214.g15547d8`: 63 commits after `v0.7.4` and 35 before `v0.7.5` [V: `gh api compare`]. Its capture has `swapped_requests` and `requests_finished_total` but lacks `flare_kv_cache_usage_ratio` and `request_kv_pages`, as expected for that position. Hiding a panel when its metrics are missing is therefore mandatory. The README names the tested Flare release, `v0.7.7`.

### 3.2 Flare figures

Names are the Prometheus series; `Σ` means summed over labels; "rate" means per-second over the rate window. A `Metric` const exists for each row, declared in `flare/metrics.rs`; the const's id is the Prometheus name.

**Header and state**

| Figure | Series | Notes |
|---|---|---|
| State badge | `flare_active_requests`, `flare_sleeping`, source health | section 2.11 |
| Uptime | `flare_uptime_seconds` | gauge; whole seconds since the HTTP listener started, not process or model-load time |
| Boot id (not shown) | `process_start_time_seconds` | restart detection (section 3.5) |
| Model | `/v1/models` | see 3.1 |

**Overview**

| Panel figure | Series | Derivation |
|---|---|---|
| PREFILL tok/s | `flare_prefill_tokens_total` | counter rate |
| GENERATION tok/s | `flare_generated_tokens_total` | counter rate |
| VERIFY steps/s | `flare_speculative_rounds_total{batch,width}` | Σ then rate. The family is skipped for batch 0 and for any batch whose rounds are all 0 (`metrics.rs:1264-1288`), so it is absent before the first speculative round and for ever on a non-speculative model. The scanner therefore reports a total of 0 when `flare_speculative_draft_tokens` (always emitted, 0 when speculation is off, `:1293`) is present and the family is not. VERIFY is visible when that gauge or any rounds series has been seen. |
| ACCEPTANCE (drafts per round) | `flare_accepted_draft_tokens_total`, `flare_draft_request_rounds_total` | Δ accepted ÷ Δ rounds; both counters are always emitted |
| DEPTH (drafts per step) | `flare_verification_draft_tokens_total`, `flare_verification_request_rounds_total` | Δ drafts ÷ Δ rounds |
| Ledger 1 | `flare_active_requests`, `flare_pending_requests`, `flare_free_request_slots`, `flare_requests_completed_total`, `flare_requests_failed_total`, `flare_first_response_median_seconds` | gauges; totals as exact integers; `1ST RESP 0.42 s` (60 s median) appended when present. The median series disappears after 60 s idle (the companion `flare_first_response_samples` stays). |
| Ledger 2 | `flare_prefill_tokens_total`, `flare_generated_tokens_total`, `flare_cache_reused_tokens_total`; WEIGHTS | totals; weights `≈` estimate, omitted when `flare_decode_weight_bytes` is 0 |
| Ledger 3 | `flare_cached_kv_tokens`, `flare_free_kv_tokens`, `flare_total_kv_tokens` | gauges |
| Ledger 4 | `flare_host_cache_hits_total`, `flare_host_cache_reused_tokens_total`, `flare_host_cache_memory_records`, `flare_host_cache_disk_records`, `flare_host_cache_bytes_out_total`, `flare_host_cache_bytes_in_total` | totals; bytes as GiB |

**Server page**

| Panel | Series |
|---|---|
| Requests | `flare_active_requests`, `flare_pending_requests`, `flare_free_request_slots`, `flare_parked_requests` (waiting for readmission; `v0.7.7`), `flare_swapped_requests` (its KV-preempted subset, so never above parked), `flare_retiring_request_slots`; `flare_admission_rejections_total{reason}` (`v0.7.7`; reasons `http_slots`, `generation_capacity`, `request_queue`, read as labels and never hard-coded; shown as the 60 s delta per reason); `flare_requests_admitted_total`, `_completed_`, `_failed_`, `_cancelled_total`; `flare_preemptions_total`; `flare_requests_finished_total{finish_reason}`; `flare_http_inflight_requests`, `flare_http_request_capacity`, `flare_http_requests_total{api}`; `flare_generated_tokens_last_minute`; `flare_first_response_median_seconds`, `_samples`. Slots bar total: `max_concurrency` from `/v1/models` (exact), else active + free marked `≈` (a slot can be both live and retiring, so the sum is not guaranteed). |
| Latency (`v0.7.7`) | Histograms, each a `_bucket{le}` family plus `_sum` and `_count`: `flare_time_to_first_token_seconds` (scheduler arrival to first generated token), `flare_inter_token_latency_seconds` (one observation per committing step after the first), `flare_time_per_output_token_seconds` (decode time ÷ tokens after the first), `flare_request_e2e_seconds` (admission to completed response), `flare_request_queue_seconds`. Flare observes them once per completed request (`metrics.rs:755-800` at `v0.7.7`), with fixed buckets: 1 ms to 2560 s for request times, 1 ms to 2.5 s for token times (`metrics.rs:298-313`). Shown as p50 and p95 over the last 60 s plus the number of requests completed in that window; the title reads `LATENCY  p50 / p95 · 60 s` so the window is never implied. Hidden when the histograms are absent. |
| Engine | `flare_scheduler_execution_nanoseconds_total{reason}`, `flare_scheduler_executions_total{reason}`. Always on (updated whether or not Flare's own dashboard runs [V by the fact-check]). Busy = rate of Σ ns ÷ 1e9, shown as a percentage clamped to 100 (raw execution time, which includes readiness stalls); step = ΔΣ ns ÷ ΔΣ executions, in ms (about 56 ms for `ordinary` in the capture). |
| KvBar | `flare_total_kv_tokens`, `flare_free_kv_tokens`, `flare_cached_kv_tokens`; exact pressure `flare_request_kv_pages`, `flare_reserved_kv_pages`, `flare_total_kv_pages`; `flare_cached_kv_pages_pinned` (not reclaimable) and `_idle` (reclaimable); tiers `flare_device_kv_pages`, `flare_free_device_kv_pages`, `flare_host_kv_pages`, `flare_free_host_kv_pages`, `flare_kv_page_tokens` (host tier shown when `flare_host_kv_pages` is above 0); `flare_kv_cache_usage_ratio` when present. |
| PrefixCache | `flare_cache_lookups_total`, `flare_cache_hits_total`, `flare_cache_reused_tokens_total` |
| HostCache | throughput is the rate of `flare_host_cache_bytes_in_total` and `_bytes_out_total`; `flare_host_cache_memory_bytes`, `flare_host_cache_disk_bytes`; hit rate from `flare_host_cache_hits_total` ÷ `flare_host_cache_lookups_total`; `flare_host_cache_store_failed_total`, `flare_host_cache_fetch_failed_total` (Notice on a delta). The gauges `flare_host_cache_{in,out}bound_bytes_per_second` are not throughput: each is the median of the last three transfers, seeded with a constant (3e9 or 20e9) and drifting back to the seed while idle (`selene/src/levels.rs:38-95`, `store.rs:535-536`). If shown at all they are labelled `est. link speed`. |
| Offload (per `{channel,rank}`, summed) | `flare_async_transfer_bytes_host_to_dev_total` (RAM→GPU, with plot), `_bytes_disk_to_host_total`, `_bytes_disk_to_dev_total`; `flare_async_transfer_device_pool_bytes`, `_host_pool_bytes`; `flare_async_transfer_submitted_cmds_total`, `_completed_`, `_rejected_`, `_canceled_cmds_total`; `flare_async_transfer_last_error` (max) |
| Engram | `flare_engram_row_cache_hits_total`, `_misses_total`, `_bytes`, `_resident_rows`, `_capacity_rows`; `flare_engram_disk_bytes_total`; `flare_engram_gather_outcomes_total{outcome}` |
| FlareProcess | `process_cpu_seconds_total` (rate x 100 = CPU %, 100% is one core), `process_resident_memory_bytes`, `process_open_fds` |

`flare_async_transfer_last_error` codes: 0 ok, 1 invalid opcode, 2 invalid priority, 3 extent out of range, 4 completion slot out of range, 5 unaligned, 6 host range out of bounds, 7 device range out of bounds, 8 length mismatch, 9 I/O failure, 10 CUDA failure, 11 ring overrun (fatal), 12 invalid signal value. Codes 9, 10, 11 are fatal channel faults (`async_transfer/ring.rs:141-183`). The series is a latch: it holds the most recent non-zero code until the process restarts (section 2.11).

Other always-on Flare series worth a later plug-in each, none needed in v1: `flare_replay_readiness_wait_nanoseconds_total` and `flare_grammar_readiness_wait_nanoseconds_total` (share of time stalled on embeddings or grammar), `flare_speculative_drafts_total{depth,source,outcome}` (per-depth acceptance), `flare_graph_launches_total{kind}` (prefill, decode, speculative, mixed mix), `flare_frontend_active_workers` ÷ `flare_frontend_worker_capacity` (CPU tokenizer and image workers), `flare_engram_gather_source_nanoseconds_total{source}`, `flare_reasoning_budget_cuts_total`.

The earlier spec's 59 metric names all exist at `a0df39b` and at `v0.7.7` [V]. Everything is optional.

### 3.3 GPU figures

NVML is reached only through `nvml-wrapper` 0.13.0, whose method names below were confirmed in its source and run on an RTX PRO 2000 Blackwell (driver 620.85.02) [V]. Missing readings are `None`, never 0.

| Figure | `nvml-wrapper` call | Tier |
|---|---|---|
| Name, UUID, PCI bus id | `Device::name`, `uuid`, `pci_info` (not supported on integrated GPUs) | static |
| GPU utilisation % | `utilization_rates().gpu` | fast |
| Memory-controller busy % | `utilization_rates().memory` (busy time, as `nvml.h` defines it; not bandwidth. Flare's own comments call it bandwidth, which is loose, so flare-top labels it `mem busy`) | fast |
| Memory used / total / reserved | `memory_info()`: `used` (what `nvidia-smi` shows), `total`, `reserved` (detail only). `total − free` is `used + reserved`, 400 MiB higher on the test GPU, so flare-top does not use it [V] | fast |
| Power draw, enforced limit | `power_usage()`, `enforced_power_limit()` (mW) | fast |
| Temperature; slowdown threshold | `temperature(Gpu)`; `temperature_threshold(Slowdown)` | fast; static |
| SM and memory clock, current | `clock_info(SM)`, `clock_info(Memory)` | fast |
| Max clocks | `max_clock_info(..)` (about 1.3 ms each) | static |
| P-state | `performance_state()` | fast |
| Throttle reasons | `current_throttle_reasons()` bitmask, decoded in `gpu/throttle.rs` | fast |
| PCIe link, current | `current_pcie_link_gen()`, `current_pcie_link_width()` | fast |
| PCIe link, maximum | `max_pcie_link_gen()`, `max_pcie_link_width()` (system-limited; labelled `link max`) | static |
| PCIe RX/TX | `pcie_throughput(Receive\|Send)`: a 20 ms sample taken every 2 s, not an average; shown as `now`, never plotted | own `PcieSource` |
| NVENC/NVDEC % | `encoder_utilization()`, `decoder_utilization()` (shown when non-zero) | fast |
| Fan % | `fan_speed(0)` gated by `num_fans()` | medium, every fifth round |
| Processes | `running_compute_processes()`, `running_graphics_processes()`, `mps_running_compute_processes()`; names from `/proc/<pid>/comm` | medium, 2 s |
| Versions (diagnostics) | `sys_driver_version()`, `sys_nvml_version()` | once |
| Unified memory | `/proc/meminfo` `MemTotal`, `MemAvailable`, clamped by cgroup v2 `memory.max` and `memory.current` when set (`gpu/unified.rs`) | fast, integrated GPUs only |

Rules.
- **Keys.** GPUs are keyed by UUID and shown by NVML index (what `nvidia-smi` shows). Handles are re-resolved by UUID on every poll (about 1 µs [R]). `--gpu` accepts an index, a UUID prefix or a PCI bus id.
- **Throttle decode** (raw bits): Alert 0x8 hardware slowdown, 0x40 hardware thermal, 0x80 hardware power brake; Notice 0x20 software thermal; Quiet 0x1 idle, 0x2 application clocks, 0x4 software power cap, 0x10 sync boost, 0x100 display clock. The wrapper drops bits 0x200 (board limit) and 0x400 (reliability); showing them needs a raw-call shim with `unsafe`, which is post-v1.
- **Integrated GPUs** (GB10, Tegra). NVML memory and PCI queries return `NOT_SUPPORTED` there [U: third-party reports, no hardware here]. A GPU is classed integrated only when `memory_info()` returns `NotSupported`, `total == 0` or `total == u64::MAX`. Any other error (a lost GPU, a missing symbol) means `memory unavailable: <reason>` and the GPU is not reclassified. An integrated GPU's card is tagged `unified`, reads memory from `gpu/unified.rs`, and hides the PCIe row. The unified figure is clamped by the cgroup limit because raw `/proc/meminfo` over-reports inside a memory-limited container (Flare clamps the same way, `runtime_core/memory.rs:135-139`). The rule has its own tests, written from NVML's documented behaviour.
- **Driver floor.** `nvml-wrapper` 0.13 calls `nvmlDeviceGetMemoryInfo_v2` only, with no v1 fallback. A driver without that symbol gives `FailedToLoadSymbol`, shown as `memory unavailable`. The README states the minimum driver [U: version to be found].
- **Idle PCIe link downshifts** to Gen1 at idle; show `current / link max` and never alarm on it.
- **Containers.** NVML may return host-namespace PIDs, so `/proc/<pid>/comm` fails: show `pid N`. A live process with 0 bytes is shown as `—`. The library is injected only when `NVIDIA_DRIVER_CAPABILITIES` includes `utility`.
- **Cached across polls.** Static facts, and permanent per-field failures (section 3.6).

### 3.4 Parsing rules

The Prometheus parser is hand-written (about 85 lines), scans line by line, and allocates only the result.
- Skip blank and `#` lines. Take the name up to `{` or space and look it up in a `HashMap<&str, &Metric>` that `FlareSource` builds once from its `metrics()` slice (the Prometheus name is the metric id; about 770 lookups per scrape, an estimated 25 µs [U, re-measure in M1]). Unknown names are ignored.
- **Kind and aggregation come from the `Metric` itself**, not from `# TYPE` or the `_total` suffix. Six Flare families are untyped and `flare_host_cache_slots_total` is a gauge. `Agg` is `One`, `Sum` (all label sets), `Max` (`flare_async_transfer_last_error`), `ByLabel("api")` for per-instance values, or `Buckets` for a histogram.
- **Histograms.** A `_bucket` family is declared with `Agg::Buckets` and folds by `le` into one cumulative vector per scrape: `le` is parsed as a number, `+Inf` sorts last, and the vector is checked to be non-decreasing (otherwise the scrape's histogram is dropped as malformed). Flare's bounds are fixed per family (21 for request times, 19 for token times), so a vector is at most a few dozen entries and the 64-instance cap never applies. `_sum` and `_count` are ordinary counters.
- **`One`, `Sum` and `Max` fold inside the scanner with O(1) state and have no cap**: a wide speculative model can emit more than 64 `{batch,width}` series (batch up to 64 times width up to the token capacity), and Flare's own `verify_steps` sums every width of every batch. Only `ByLabel` stores instances, capped at 64 per metric; beyond that the panel says `+N more`. A fixture with 200 `{batch,width}` series asserts the sum.
- Handle label values with `\\`, `\"`, `\n` escapes and `}` inside quotes; ignore a trailing timestamp; treat `NaN` and `±Inf` as unknown.
- Flare violates the exposition grouping rule (`packed_records_total` appears twice, lines 61 and 70 of a capture [V]). The parser is name-keyed and does not rely on grouping.
- Do not hard-code label value sets (`api` grew from 7 to 9, `kind` from 9 to 12).
- Every non-comment line is exactly one of matched, unknown or malformed. Malformed means no parsable name or value. Counts are kept as a fact and shown as `skipped N lines`.
- Parsing 50 KB takes about 50 µs with a 26-row table [V].

### 3.5 Derived figures

| Figure | Formula | Unknown when |
|---|---|---|
| Counter rate | `(total − baseline.total) / (t − baseline.t)`; baseline is the oldest sample within `W x 1.25` of the newest, where `W = max(2 s, 2 x interval)` | first sample after start or gap (shown `—`) |
| Acceptance | `Δaccepted_draft_tokens / Δdraft_request_rounds` over the window | `Δrounds == 0` |
| Depth | `Δverification_draft_tokens / Δverification_request_rounds` (counts zero-draft rounds, so a non-speculative stream reads 0.00 while rounds run) | `Δrounds == 0` |
| Weight bandwidth | `verify steps/s x flare_decode_weight_bytes / 1e9` GB/s, marked `≈` | `decode_weight_bytes == 0` or no rate |
| Prefix hit rate | `Δcache_hits / Δcache_lookups` | `Δlookups == 0` |
| Host cache hit rate | `Δhost_cache_hits / Δhost_cache_lookups` | `Δlookups == 0` |
| Engram hit rate | `Δhits / (Δhits + Δmisses)` | denominator 0 |
| KV in use | `(request_kv_pages + reserved_kv_pages) / total_kv_pages` (Flare's own definition, `metrics.rs:1795-1806`) when those series exist, else `flare_kv_cache_usage_ratio`, else `total − cached − free` marked `≈` (it can include snapshot backing pages) | `total` absent |
| Engine busy | `rate(Σ scheduler_execution_nanoseconds_total) / 1e9`, clamped to 1 | no rate |
| Step time | `ΔΣ execution ns / ΔΣ executions`, in ms | `Δexecutions == 0` |
| Failures per minute | `Δfailed x 60 / Δt` over the window | no rate |
| Flare CPU % | `Δprocess_cpu_seconds_total / Δt x 100` | no rate |
| Host cache GB/s | rate of `flare_host_cache_bytes_in_total` and `_out_total` | no rate |
| Latency p50, p95 | Prometheus `histogram_quantile` over the 60 s delta of the cumulative bucket vector: find the first bucket whose delta count reaches `q x Δcount`, then interpolate linearly between its lower bound (0 for the first bucket) and its upper bound. A quantile that lands in the `+Inf` bucket reads as the highest finite bound, as Prometheus does. Values are bucket estimates; the help overlay says so | `Δcount == 0` in the window (no request completed), or a bucket regressed (restart) |

An unknown derived value is `None`: the figure prints `—` and the plot leaves a gap. It is never plotted as 0.

**Restart handling.** A restart of the Flare source is any of: `process_start_time_seconds` moved **forward by more than 5 s**, `flare_uptime_seconds` decreased, or a raw per-instance counter went backwards. The start time is boot time (`/proc/stat` `btime`) plus start ticks (`eos/src/process.rs:88-89`), and `btime` follows the wall clock, so an NTP step or a VM resume changes it while the process keeps running; strict inequality would fire a false restart. Regression is checked on raw per-instance values, never on a `Sum`, so a label that drops out or the 64-instance cap does not look like a restart. `FlareSource` folds the first two rules into `Batch::boot_id`; the `Store` detects counter regression generically. On restart the `Store` clears every rate baseline of that source, appends a NaN gap to each of its series, and the header shows `↻ restarted` for 10 s. History is kept. Rates are never negative. `r` clears history explicitly. Tests: plus or minus 2 s of start-time jitter and a sum that loses one label are not restarts.

**Gaps.** A silence longer than `max(10 s, 5 x interval)` (pause, outage) restarts the baseline, so no rate averages across the hole.

**Pause.** `Space` drops incoming samples and freezes `Store::now`. Sources keep polling, so no control channel is needed. On resume the `Store` appends a NaN gap to all series and clears baselines, and staleness is measured from the resume time so nothing flashes `stale`.

**Timestamps.** The runner stamps each sample at the midpoint of its request (`t0 + latency / 2`). Samples never read a clock themselves, so tests inject time. The one wall-clock read is the header's local time, behind a `Clock` the app takes as a parameter.

**Counters are `f64`.** Totals stay exact up to 2^53; no mapped counter approaches that (`replay_gpu_nanoseconds_total` would after about 104 days and is not mapped). A comment and a test assert this.

### 3.6 NVML cadence

| Tier | Period | Calls | Cost [R] |
|---|---|---|---|
| Static | once, on the GPU thread | name, UUID, bus id, max clocks, power constraints, slowdown threshold, link maxima, versions; the integrated-GPU check | about 25 ms total |
| Fast | every interval | utilisation, memory, power, enforced limit, temperature, SM and memory clock, P-state, throttle mask, current link, encoder, decoder | about 0.16 ms per GPU measured in release [V]; 0.45 ms reported earlier |
| Medium | 2 s | compute, graphics and MPS process lists, merged by PID keeping the larger memory figure; `/proc/<pid>/comm`; `fan_speed` on every fifth round (1.6 ms) | about 0.27 ms |
| PCIe | own `Source` and thread, period `max(2 s, interval)` | `pcie_throughput` RX and TX | 21 ms wall per call, 1.7 ms CPU per GPU |

GPUs are polled one after another. The 21 ms PCIe calls never share a thread with the fast tier; for 8 GPUs one PCIe round is about 170 ms of wall time, well inside its 2 s period, so no scoped threads, staggering or multipliers are needed.

**Session.** `nvml-wrapper` loads `libnvidia-ml.so.1` at run time, so the binary starts without a driver (a failed load costs 73 µs [V]). One `Session` shared by both GPU sources owns the `Nvml` handle: it is leaked with `Box::leak` and `nvmlShutdown` is never called. Flare documents that each init/shutdown cycle leaks an eventfd unless the library is pinned (`helios/src/nvml.rs:6-11`); that was not reproduced on driver 620.85.02 (50 init and drop cycles left the fd count unchanged [V]), but leaking the handle is harmless, and it avoids `Drop for Nvml`, which calls `nvmlShutdown` and then `dlclose`s the library (`nvml-wrapper-0.13.0/src/lib.rs:1119-1129`). Leaking is safe code, unlike pinning with `libloading`. Absence is classified into `NoLibrary` (`NvmlError::LibloadingError`, which is what a missing library produces), `NoDriver` (no `/proc/driver/nvidia`), `LibraryMissingInContainer` (driver present, library missing), `InitFailed`, `NoDevices`, `Lost`, each with a one-line hint. Retry timing lives inside the source: no library or no driver every 30 s; init failures 30 s doubling to 300 s; a lost GPU probed at 1 s, 5 s, then 30 s.

**Per-field errors.** `NvmlError` has no `NotReady` variant; the C codes 23 to 30 arrive as `UnexpectedVariant(code)`, and a symbol missing on an old driver is `FailedToLoadSymbol(String)`, not `FunctionNotFound` (`nvml-wrapper-0.13.0/src/error.rs:48`, `:69`, `:215`, `:265`). Permanent and cached per field: `NotSupported | FunctionNotFound | FailedToLoadSymbol(_) | UnexpectedVariant(24 | 26)`. Retried next tick: `NotFound | Timeout | InUse | UnexpectedVariant(27)`. Anything else is shown as `—` with its reason in the diagnostics and retried.

---

## 4. Architecture

### 4.1 Threads, channels and state

```
 source-flare  ureq GET -> scan -> Batch ─────────┐
 source-gpu    NVML fast + medium tiers ──────────┤
 source-pcie   NVML pcie_throughput (21 ms) ──────┤   try_send: drop when full
 input         crossterm::event::read() ──────────┤────────────►  sync_channel::<Msg>(64)
 signals       SIGTERM / SIGHUP / SIGINT -> Quit ─┘   send: block                  │
                                                                                   ▼
                                                                         UI thread (main)
 each source thread:                                                     owns Store, panels,
   loop { t0=now; poll(&mut batch) under catch_unwind; stamp at t0+lat/2;   Theme, App state,
          try_send; stop_rx.recv_timeout(period − elapsed) }                the terminal
 UI loop: recv_timeout -> drain with try_recv -> update -> draw if dirty and ≥ 33 ms since last draw
 exit:    Screen::drop restores the terminal; detached threads die with the process (never joined)
```

- **One owner of state.** The UI thread owns the `Store`. There are no locks, no `Arc` on the hot path and no async runtime. Sources send owned `Batch`es.
- **Bounded memory.** The channel holds 64 messages; sources `try_send` and drop on full. A dropped sample cannot bias a rate because every sample carries its own timestamp and exact totals. `Unavailable` (a source's last message) uses blocking `send`. Input and signal threads block on `send` so keys are never lost.
- **No joins.** `event::read()` cannot be cancelled and NVML calls can hang, so exit never waits for threads; returning from `main` ends them.
- **Same objects everywhere.** `--once`, `--snapshot` and tests call `poll()` synchronously; `--demo` swaps the data for synthetic.

### 4.2 Source tree

One Cargo package: a library plus a thin binary, so integration tests in `tests/` can link the modules (a bin-only package cannot be imported [V]). Layers are top-level modules; layering is protected by a test, not by crate boundaries (a split into crates becomes worthwhile with a second binary or a published plug-in API). The data-model module is called `model`, not `core`: a crate-root module named `core` shadows the `core` crate (`use core::fmt` then fails [V]).

```
Cargo.toml        package flare-top: lib + bin; clippy.toml next to it
src/
  main.rs         fn main only: parse the CLI, call app::run
  lib.rs          declares the modules below
  cli.rs          clap derive -> Config
  once.rs         --once report (plain text, no terminal)
  snapshot.rs     --snapshot: one frame to text, ANSI or SVG; the SVG writer is about 60 lines over a Buffer
  feature.rs      Feature { sources, derived, alarms, panels }: what a module contributes
  app/
    mod.rs        App: pages, keys, pause, help; update(Msg) -> dirty; view(); run(Config) and the UI loop
    draw.rs       header, tabs, body, hint bar; empty and error states (the one file that imports flare::status)
    help.rs       '?' overlay and the --once --verbose diagnostics block
    terminal.rs   Screen (enter/leave), FrameWriter, panic hook, input thread, signal thread
  model/          no terminal, HTTP or NVML
    metric.rs     Metric, Kind, Agg, Unit, Instance
    batch.rs      Batch (readings, facts, boot id), SourceEvent
    source.rs     Source trait, SourceError
    runner.rs     spawn(): thread per source, catch_unwind, midpoint stamp, fixed delay, stop channel
    series.rs     Series (age-bounded, NaN gaps) and counter baselines -> rates
    store.rs      Store: ingest, restart and gap rules, derived metrics, alarms, facts, health
    alarm.rs      Severity, Alarm (debounce state lives in the Store)
    derived.rs    Derived, Window
    fmt.rs        numbers, units, durations; "—" for unknown (pure, table-tested)
  ui/             generic toolkit, no Flare or NVML knowledge
    panel.rs      Panel trait, Page, Place, Rows, Cx, UiState, KeyHint
    layout.rs     plan(): pure, panels in, rectangles out
    frame.rs      PanelFrame
    theme.rs      Role, Hue, Ink, Theme, Depth, Look, detect_depth
    glyphs.rs     glyph set: unicode by default; the ASCII table arrives with --ascii (M7)
    panels.rs     generic panels: PlotPanel, LedgerLine, BigValue
    widgets/      plot.rs (braille, plot_points), meter.rs, splitbar.rs, table.rs, badge.rs
  flare/
    mod.rs        feature(): FlareSource, derived, alarms, panels in one list; status() for the header
    metrics.rs    one pub const Metric per figure, plus the list FlareSource scans for
    prom.rs       Prometheus text scanner
    fetch.rs      ureq agent; the Fetch closure seam for tests and --demo
    source.rs     FlareSource (+ /v1/models probe)
    derived.rs    acceptance, depth, weights, hit rates, engine busy
    panels.rs     KvBar, Requests, Latency, Engine, HostCache, Offload, Engram, FlareProcess
  gpu/
    mod.rs        feature(); GpuBackend, GpuFrame, GpuReading; publish(frame, batch)
    metrics.rs    GPU Metric consts
    nvml.rs       the only file importing nvml_wrapper: Session, NvmlBackend, capability cache
    source.rs     GpuSource<B: GpuBackend> (schedule + publish; also used for the PCIe lane)
    unified.rs    /proc/meminfo and cgroup v2 limits for integrated GPUs
    procs.rs      process merge, /proc/<pid>/comm
    throttle.rs   clock-event bits -> label + severity
    panels.rs     GpuBand, GpuList, GpuDetail, ProcessTable
  demo/mod.rs     --demo: scripted Prometheus text through the real parser, plus DemoBackend
tests/            fixtures/metrics.txt, layering.rs, render.rs, contract.rs, extension.rs, cli.rs, pty.sh, cpu.sh
docs/             ARCHITECTURE.md, ADDING-A-PANEL.md
```

Reading order for a newcomer: `main.rs`, `app/mod.rs`, `ui/panel.rs`, `model/store.rs`, then `tests/extension.rs` and one panel.

### 4.3 Core types

The draft's types and recipes A to D were compiled (edition 2024, on 1.88.0 and 1.100.1) in a scaffold, the `verify-design` prototype [V]. Three things had to change to compile and are reflected below: metrics are `const`, not `static`; the package is lib + bin; each derive is spelled out. The later shapes (`Agg` without `Buckets`, `Alarm`, `Page` as data, `Place` holding a `Page`, `summary` returning a `Vec`, recipes A to C) were compiled against stand-in types on both toolchains [V, the `constprobe` prototype]; the ratatui-bound parts (`Cx`, `render`, `Theme`) and `GpuBackend` follow the scaffold but are not recompiled [U]. M1 therefore lands `tests/extension.rs` first, as the compile gate.

```rust
// model/metric.rs
#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum Kind { Gauge, Counter }   // Counter series hold per-second rates; raw totals are kept beside them
#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum Agg  { One, Sum, Max, ByLabel(&'static str), Buckets }   // how a labelled Prometheus family folds; Buckets: a `_bucket{le}` family
#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum Unit { Count, Percent, Ratio, Bytes, BytesPerSec, TokensPerSec, PerSec,
                                                           Watts, Celsius, Megahertz, Seconds }

/// One `pub const` per figure. A panel names the const, never a string: a typo is a compile error.
/// Identity is `id` (the Store keys by it), not the address. A `&CONST` is promoted to `&'static`, so
/// `&[&A, &B]` can be returned from `Source::metrics()`; a reference to a `static` cannot [V].
/// For counters, `unit` is the unit of the rate. For Prometheus sources `id` is the series name.
#[derive(Clone, Copy, Debug)]
pub struct Metric { pub id: &'static str, pub label: &'static str, pub kind: Kind, pub unit: Unit, pub agg: Agg }
impl Metric {
    pub const fn gauge(id: &'static str, label: &'static str, unit: Unit) -> Self;     // agg One
    pub const fn counter(id: &'static str, label: &'static str, unit: Unit) -> Self;   // agg One
    pub const fn summed(self) -> Self;  pub const fn max_of(self) -> Self;  pub const fn by_label(self, key: &'static str) -> Self;
}
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Instance { Whole, Index(u16), Label(Arc<str>) }       // GPU 0, api="chat", offload channel

// model/batch.rs: what one poll produces
pub struct Batch { /* readings, facts, boot id */ }
impl Batch {
    pub fn push(&mut self, m: &'static Metric, v: f64) -> &mut Self;                      // Instance::Whole
    pub fn push_at(&mut self, m: &'static Metric, i: Instance, v: f64) -> &mut Self;
    pub fn fact<T: Any + Send>(&mut self, v: T) -> &mut Self;     // non-numeric singleton, replaced every poll: GPU inventory, process list, model name
    pub fn boot_id(&mut self, id: u64) -> &mut Self;              // a change restarts this source's baselines
}
pub struct SourceEvent { pub source: &'static str, pub at: Instant, pub latency: Duration,
                         pub result: Result<Batch, SourceError> }

// model/source.rs: object safe; Send so it can move to its own thread
pub trait Source: Send + 'static {
    fn name(&self) -> &'static str;
    /// The metrics this source can produce: registry validation, the contract test, --once.
    fn metrics(&self) -> &'static [&'static Metric];
    /// `--once` exits 1 when no essential source produced a sample. Flare and the GPU source are essential.
    fn essential(&self) -> bool { false }
    /// Poll interval; the default is the global tick. The PCIe lane returns max(2 s, tick).
    fn period(&self, tick: Duration) -> Duration { tick }
    /// May block, but must bound itself (HTTP timeout). Must not print or read the clock.
    fn poll(&mut self, out: &mut Batch) -> Result<(), SourceError>;
}
pub enum SourceError {
    Unreachable(String),   // could not reach it, or it crashed once or twice; try again next interval
    Malformed(String),     // reached it, the answer made no sense; try again
    Unavailable(String),   // will never work here, or it crashed three times in a minute: stop polling, keep the reason
}                          // Display is hand-written: 12 lines, no thiserror

// model/runner.rs: one thread per source; dropping the Handle stops the thread (never joined)
pub fn spawn<M: From<SourceEvent> + Send + 'static>(
    source: Box<dyn Source>, tick: Duration, tx: SyncSender<M>) -> Handle;
// loop: t0 = now; poll under catch_unwind; at = t0 + latency/2; try_send; wait period - elapsed on the stop channel
pub fn poll_once(source: &mut dyn Source) -> SourceEvent;      // the same step, synchronous: --once, --snapshot, tests

// model/store.rs: owned by the UI thread; panels only ever see &Store
impl Store {
    pub fn ingest(&mut self, ev: SourceEvent);                 // rates, restart and gap rules, derived metrics, alarms
    pub fn advance(&mut self, now: Instant);                   // ages health; appends one NaN when a source goes quiet
    pub fn has(&self, m: &Metric) -> bool;                     // ever seen in this run
    pub fn latest(&self, m: &Metric) -> Option<f64>;           // gauge value or counter rate; None if unknown, NaN or gone
    pub fn latest_at(&self, m: &Metric, i: &Instance) -> Option<f64>;
    pub fn total(&self, m: &Metric) -> Option<f64>;            // raw counter total (ledger lines)
    pub fn series(&self, m: &Metric) -> Option<&Series>;       // plus series_at(m, &Instance)
    pub fn instances(&self, m: &Metric) -> impl Iterator<Item = &Instance>;
    pub fn fact<T: Any>(&self) -> Option<&T>;
    pub fn active(&self, alarm: &str, i: &Instance) -> bool;   // debounced alarm state (section 2.11)
    pub fn health(&self, source: &str) -> Health;              // Pending | Ok{at, latency} | Failing{since, last_ok, error}
    pub fn age(&self, m: &Metric) -> Option<Duration>;         // since its source last answered
    pub fn now(&self) -> Instant;
    pub fn clear_history(&mut self);                           // 'r'
}

// model/alarm.rs
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)] pub enum Severity { Quiet, Notice, Alert }
pub struct Alarm { pub name: &'static str, pub level: Severity,
                   pub over: &'static Metric,                  // evaluated once per instance of this metric
                   pub raise_after: u8, pub hold: Duration,    // samples to raise, time to clear
                   pub test: fn(&Store, &Instance) -> bool }

// model/derived.rs: acceptance, depth, hit rate, weights are ordinary metrics a PlotPanel can plot
pub struct Derived { pub out: &'static Metric, pub needs: &'static [&'static Metric],
                     pub calc: fn(&Window<'_>) -> Option<f64> }     // None => gap and "—"
impl Window<'_> {
    pub fn rate(&self, m: &Metric) -> Option<f64>;
    pub fn delta(&self, m: &Metric) -> Option<f64>;
    pub fn gauge(&self, m: &Metric) -> Option<f64>;
    pub fn ratio(&self, num: &Metric, den: &Metric) -> Option<f64>;   // None while the denominator delta is 0
    pub fn quantile(&self, buckets: &Metric, q: f64) -> Option<f64>;  // Agg::Buckets only; over the 60 s quantile window
}
```

`Buckets` metrics are the one place the `Store` keeps raw totals over time: for each it holds the cumulative bucket vectors of the last 60 s (`QUANTILE_WINDOW`; about 10 KB per histogram at 1 s), and applies the same restart and gap rules as counters. `Window::quantile` reads them; every other `Window` method uses the rate window. `Agg::Buckets` and `Window::quantile` were added after the compile check [U]; M4, which brings the Latency panel, adds them to `tests/extension.rs`.

Series are `VecDeque<(Instant, f64)>`, bounded by age (120 s), not point count, so `--interval 0.2` works. NaN is a gap. Metric ids are unique; the `Store` keys by `(id, Instance)`; a test enforces unique ids.

`Series` pruning uses only APIs available on Rust 1.88 (no `VecDeque::pop_front_if`, no `fmt::from_fn`, both unstable there [V]); the MSRV job and clippy `incompatible_msrv` enforce it.

### 4.4 UI types

```rust
// feature.rs: everything one module contributes; main collects them in a Vec
pub struct Feature { pub sources: Vec<Box<dyn Source>>, pub derived: Vec<Derived>,
                     pub alarms: Vec<Alarm>, pub panels: Vec<Box<dyn Panel>> }

// ui/panel.rs
/// A page is data: features declare their own consts, the tab bar sorts by `order`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Page { pub id: &'static str, pub title: &'static str, pub order: u8 }
impl Page { pub const OVERVIEW: Page = Page { id: "overview", title: "Overview", order: 0 };
            pub const GPU:      Page = Page { id: "gpu",      title: "GPU",      order: 1 };
            pub const SERVER:   Page = Page { id: "server",   title: "Server",   order: 2 }; }
#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum Width { Half, Full }
#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum Rows  { Fixed(u16), Fill(u16 /*minimum*/) }
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Place { pub page: Page, pub order: u16, pub width: Width, pub keep: u8 }  // higher keep is dropped last
// shorthands: Place::half(page, order, keep), Place::full(page, order, keep)
pub struct KeyHint { pub keys: &'static str, pub what: &'static str }

/// UI state owned by the app, readable by every panel: no shared cells, no hidden coupling.
pub struct UiState { pub page: Page, pub gpu_selected: usize, pub focus: usize }

pub struct Cx<'a> {
    pub store: &'a Store, pub theme: &'a Theme, pub glyphs: &'a Glyphs, pub ui: &'a UiState,
    pub compact: bool, pub width: u16,
    pub stale: Option<Duration>,    // worst age of the sources this panel needs; PanelFrame dims and labels it
}

pub trait Panel {                   // object safe; not Send: lives on the UI thread
    fn id(&self) -> &'static str;
    fn needs(&self) -> &[&'static Metric];                       // borrowed from &self so data-driven panels can build it
    fn needs_facts(&self) -> Vec<TypeId> { Vec::new() }          // the contract test covers facts too
    fn place(&self) -> Place;
    fn rows(&self, cx: &Cx) -> Rows;                             // may depend on data (GPU count)
    fn render(&self, cx: &Cx, area: Rect, buf: &mut Buffer);     // no Terminal needed: tests render into a Buffer
    fn summary(&self, _cx: &Cx) -> Vec<Line<'static>> { Vec::new() }   // one line per figure: compact mode and --once
    fn severity(&self, _cx: &Cx) -> Severity { Severity::Quiet } // pure; reads store.active(..) for debounced states
    fn keys(&self) -> &[KeyHint] { &[] }                         // feeds the hint bar and '?'
    fn on_key(&mut self, _key: KeyEvent, _ui: &mut UiState) -> bool { false }   // true = handled
    fn visible(&self, store: &Store) -> bool { self.needs().iter().any(|m| store.has(m)) }
}
```

`PlotPanel::new(series, place)` takes the metrics to draw; `.for_selected_gpu()` makes it read the instance `ui.gpu_selected` instead of `Instance::Whole`, so the four GPU-page plots use the generic panel. `needs_facts` lists the `TypeId`s of the facts a panel reads (GPU inventory, process list), so a panel that depends on one is checked like a metric panel.

**Layout engine** (`ui/layout.rs::plan`, about 80 lines, pure, unit-tested without a terminal):
1. Take the visible panels of the page in `order`.
2. Pair consecutive `Half` panels into one row. A `Half` panel left without a partner takes the full row width. In compact mode every panel is `Full`.
3. A row's `keep` is the highest `keep` among its panels. While the rows do not fit, drop the row with the lowest `keep` (ties drop the lower row first). It never refuses to draw.
4. Share leftover rows equally among `Fill` rows; the odd row goes to the top, as in Flare. An odd width gives the extra column to the left, as in Flare.

Overview panels:

| Panel | Width | Rows | `keep` |
|---|---|---|---|
| PREFILL | Half | Fill(7) | 8 |
| GENERATION | Half | Fill(7) | 9 |
| VERIFY | Half | Fill(7) | 5 |
| ACCEPTANCE/DEPTH | Half | Fill(7) | 5 |
| GPU band | Full | Fixed(1 to 10) | 7 |
| Ledger 1 (requests) | Full | Fixed(1) | 9 |
| Ledger 2 (totals, weights) | Full | Fixed(1) | 6 |
| Ledger 3 and 4 (KV tokens, host cache) | Full | Fixed(2) | 3 |

At 160x48 the rows are 19, 18, 4, 1, 1, 2. At 80x24 (body 21 rows, two GPUs) the two-line cache ledger drops and the plots get 8 and 7 rows; at 80x20 the VERIFY row drops as well; at 64x22 two plots remain with 13 rows each, the band and two ledger lines [V: a `plan()` written from these rules]. Tests: three `Half` panels, and the 80x24, 80x20 and 64x22 outcomes.

**Compact mode** is `width < 64 || body height < 12`, where the body excludes the header, tab bar and hint bar. 12 is one plot row (7) plus a one-GPU card (4) plus the first ledger line (1). Compact mode prints the current page's visible panels' `summary()` lines in descending `keep` order and ends with a one-line hint that the window is too small for plots. The row-dropping planner covers everything between.

**Theme** (`ui/theme.rs`).

```rust
pub enum Role { Canvas, Raised, Selected, Track, Muted, Text, Accent, Ok, Notice, Alert, Sleep }
pub enum Hue  { Cyan, Green, Purple, Gold }
pub enum Depth { TrueColor, Xterm256, Ansi16, Mono }
pub enum Look  { Terminal, Flare }                          // --theme; Terminal (default) paints no background but chips
pub enum Layer { Fg, Bg }                                   // Canvas, Raised, Selected, Track are Bg
pub struct Ink { pub rgb: (u8, u8, u8), pub xterm: u8, pub ansi: Option<Color>, pub layer: Layer,
                 pub attrs_16: Modifier }                   // DIM or REVERSED, applied only at Ansi16 and Mono
pub struct Theme { /* [Style; Role::COUNT], [Style; Hue::COUNT], resolved once */ }
impl Theme {
    pub fn resolve(p: &Palette, d: Depth, l: Look) -> Theme;   // Look::Flare below Xterm256 resolves as Terminal
    pub fn role(&self, r: Role) -> Style;   pub fn hue(&self, h: Hue) -> Style;
    pub fn badge(&self, h: Hue) -> Style;   // #0D121C ink on hue in both looks; REVERSED in Mono
}
```

A table test per depth and look pins the cases a single `attrs` field got wrong in the scaffold: under `Flare` at TrueColor and 256, Muted is a plain foreground (no DIM) and Selected is a background; under `Terminal`, Text and every background role are `Color::Reset`, Selected is reverse video and Track is a glyph; at 16 colours Muted is default foreground plus DIM and Selected is reverse video.

**GPU data model** (`gpu/mod.rs`). `nvml.rs` produces plain structs; `publish(&GpuFrame, &mut Batch)` turns them into metrics and facts. A small trait is the only seam between the schedule and the vendor library, so a second vendor means a second backend, not a refactor, and `--demo` runs the production `GpuSource` code:

```rust
pub enum Tier { Fast, Medium, Pcie }
pub trait GpuBackend: Send {
    fn inventory(&mut self) -> Result<Vec<GpuInfo>, GpuError>;      // static tier, once
    fn read(&mut self, tier: Tier) -> Result<GpuFrame, GpuError>;   // NvmlBackend, DemoBackend
}
pub struct GpuReading { pub index: u16,
    pub util: Option<f64>, pub mem_busy: Option<f64>, pub mem_used: Option<u64>, pub mem_total: Option<u64>,
    pub power_w: Option<f64>, pub temp_c: Option<f64>, pub sm_mhz: Option<f64>, pub mem_mhz: Option<f64>,
    pub pstate: Option<u8>, pub throttle: Option<u64>, pub link_gen: Option<u8>, pub link_width: Option<u8>,
    pub fan_pct: Option<f64>, pub enc_pct: Option<f64>, pub dec_pct: Option<f64> }   // None = unsupported or unread, never 0
pub struct GpuFrame { pub gpus: Vec<GpuReading>, pub procs: Option<Vec<GpuProc>> }
// facts: GpuInventory (names, UUIDs, bus ids, max clocks, limits, thresholds, integrated), Vec<GpuProc>, GpuNotice (why absent)
```

`GpuSource<B>` owns the cadence (section 3.6) and the PCIe lane is the same type with `Tier::Pcie` and a 2 s period.

### 4.5 The main loop

```rust
while !app.quit {
    if dirty && last_draw.elapsed() >= MIN_FRAME {            // MIN_FRAME = 33 ms
        app.set_now(Instant::now());                          // frozen while paused
        screen.draw(|buf, area| app.view(buf, area))?;        // one write(2) for a steady frame, inside DEC 2026
        (dirty, last_draw) = (false, Instant::now());
    }
    let wake = if dirty { last_draw + MIN_FRAME } else { next_tick };
    match rx.recv_timeout(wake.saturating_duration_since(Instant::now())) {
        Ok(msg) => { dirty |= app.update(msg);
                     while let Ok(m) = rx.try_recv() { dirty |= app.update(m); } }   // a burst is one frame
        Err(RecvTimeoutError::Timeout) => {}
        Err(RecvTimeoutError::Disconnected) => break,
    }
    if Instant::now() >= next_tick { dirty = true; next_tick = Instant::now() + TICK; }   // 1 s: clock, staleness
}
```

`Msg` is `Source(SourceEvent) | Key(KeyEvent) | Resize(u16, u16) | Quit`. The runner is generic over `M: From<SourceEvent>` so `model` does not know `Msg`. While paused `update` drops `Source` messages. The UI thread does no I/O. The wall clock for the header comes from a `Clock` parameter of `App`, so tests inject it.

**Output.** `FrameWriter` wraps stdout in a `BufWriter` sized at least 64 KiB and resized to width x height x 40 bytes on a resize, emits `CSI ? 2026 h` on the first write after a flush and `CSI ? 2026 l` just before `flush`. A steady frame is one `write(2)` [V: one write at 80x24, 160x48, 240x60 and 300x80]; a first full repaint of a very large terminal (400x100 truecolor is 89 KB) would otherwise split into two writes inside the sync bracket. Terminals without mode 2026 ignore the sequence, and VTE (GNOME Terminal) does not support it [V], so the single write is what prevents tearing there. ratatui emits no mode 2026 itself (ratatui issue 3002). The same sequences are what crossterm's `BeginSynchronizedUpdate` and `EndSynchronizedUpdate` commands emit (`crossterm-0.29.0/src/terminal.rs:437,490`). A forced redraw of unchanged data still writes about 41 bytes. Drawing goes to **stdout**. Nothing prints while the TUI is up: clippy `print_stdout` and `print_stderr` warn everywhere except `once.rs`, `cli.rs`, `snapshot.rs` and the exit path.

### 4.6 Recipes

Each recipe is the whole change. `tests/extension.rs` compiles recipes B and C against the real traits so they stay true.

**A. A new plot on a metric Flare already exposes (two edits).**

```rust
// flare/metrics.rs: the const, and one entry in the list FlareSource scans for
pub const EVICTIONS: Metric = Metric::counter("flare_snapshot_evictions_total", "EVICTIONS", Unit::PerSec);
pub const ALL: &[&Metric] = &[ /* … */ &EVICTIONS ];
// flare/mod.rs, inside feature()
Box::new(PlotPanel::new(&[(&EVICTIONS, Hue::Gold)], Place::half(Page::SERVER, 90, 3))),
```

The Prometheus name is the const's id, so there is no second table to keep in sorted order. Add `.summed()` to the const if the series carries labels.

**B. A new source and a panel for it** (a host-memory source; the compiled copy lives in `tests/extension.rs` and `docs/ADDING-A-PANEL.md` and is not shipped).

```rust
pub const MEM_TOTAL: Metric = Metric::gauge("host_mem_total", "HOST MEM", Unit::Bytes);
pub const MEM_AVAILABLE: Metric = Metric::gauge("host_mem_available", "MEM AVAILABLE", Unit::Bytes);

struct MemSource;
impl Source for MemSource {
    fn name(&self) -> &'static str { "mem" }
    fn metrics(&self) -> &'static [&'static Metric] { &[&MEM_TOTAL, &MEM_AVAILABLE] }
    fn poll(&mut self, out: &mut Batch) -> Result<(), SourceError> {
        let text = std::fs::read_to_string("/proc/meminfo")
            .map_err(|e| SourceError::Unavailable(format!("/proc/meminfo: {e}")))?;
        let kib = |key: &str| text.lines().find_map(|l|
            l.strip_prefix(key)?.strip_prefix(':')?.trim().strip_suffix("kB")?.trim().parse::<f64>().ok());
        match (kib("MemTotal"), kib("MemAvailable")) {
            (Some(t), Some(a)) => { out.push(&MEM_TOTAL, t * 1024.0).push(&MEM_AVAILABLE, a * 1024.0); Ok(()) }
            _ => Err(SourceError::Malformed("no MemTotal/MemAvailable".into())),
        }
    }
}
pub fn feature() -> Feature {
    Feature { sources: vec![Box::new(MemSource)], derived: vec![], alarms: vec![],
              panels: vec![Box::new(PlotPanel::new(&[(&MEM_AVAILABLE, Hue::Purple)], Place::half(Page::SERVER, 95, 2)))] }
}
// main.rs, one line:   features.push(mem::feature());
```

The runner, store, contract test and `--once` pick the source up with no other edit.

**C. A new panel with its own drawing** (`PanelFrame` gives border, title, stale dimming and the peak label).

```rust
pub struct KvBar;
impl Panel for KvBar {
    fn id(&self) -> &'static str { "flare.kv" }
    fn needs(&self) -> &[&'static Metric] { &[&TOTAL_KV_TOKENS] }
    fn place(&self) -> Place { Place::full(Page::SERVER, 20, 6) }
    fn rows(&self, _: &Cx) -> Rows { Rows::Fixed(3) }
    fn summary(&self, _cx: &Cx) -> Vec<Line<'static>> { /* "KV TOKENS 98304 cached / …" */ Vec::new() }
    fn render(&self, cx: &Cx, area: Rect, buf: &mut Buffer) {
        let inner = PanelFrame::new(cx, "KV CACHE").render(area, buf);
        /* SplitBar: in use | cached | free, labels and percentages */
    }
}
// flare/mod.rs: add Box::new(KvBar) to panels
```

**D. A new derived figure**: one `Derived { out: &HIT_RATE, needs: &[&HITS, &LOOKUPS], calc: |w| w.ratio(&HITS, &LOOKUPS) }` entry in the feature; a `PlotPanel` can then plot it.

**E. A new page**: a `Page` const (`pub const CACHE: Page = Page { id: "cache", title: "Cache", order: 3 };`) and panels with `Place { page: Page::CACHE, .. }`. The tab appears, in `order`, when one of its panels is visible.

**F. A new alarm**: one `Alarm { name, level, over, raise_after, hold, test }` entry in the feature; panels read `store.active(name, &instance)`.

**G. A new look**: a `Palette` constant of about 20 lines.

Registration is an explicit `Vec<Feature>` in `main`. Dynamic plug-ins (inventory, linkme, dylibs, WASM) are not used: with `inventory` and `linkme` a plug-in crate that the binary never references silently registers nothing [R], and WASM runtimes add 11 to 24 MB [R]. A post-v1 `ExecSource` that reads JSON lines from a child process would implement the same `Source` trait.

### 4.7 Failure handling

| Situation | Behaviour |
|---|---|
| Flare unreachable or slow | `Err(Unreachable)`; badge and message per section 2.11; GPU panels live; retry each interval; `slow` chip when latency exceeds the interval |
| Wrong server (404, HTML, no known metric) | `Err(Malformed)` with "does not look like a Flare server" |
| Flare restart | Baselines restart, gap in plots, `↻ restarted`; history kept |
| Malformed metric lines | Skipped and counted; never a crash |
| NVML missing or init fails | `GpuNotice` fact; one muted line; Flare panels live; retry per section 3.6 |
| NVML call hangs | The GPU thread stalls, its data ages and goes stale; exit is never blocked (threads are not joined) |
| Source panics | `catch_unwind` in the runner turns it into `Unreachable("<name> crashed: <message>")` and polling continues (a transient `expect()` in a wrapper should not end GPU monitoring); a third crash within a minute becomes `Unavailable` and the source stops; the hint bar says so; other sources continue |
| Panel panics | A bug: render tests at 160x48, 80x24, 64x22, 40x12, 10x3, 1x1 and 0x0 are meant to prevent it. Panels are pure functions of the `Store` and are not wrapped in `catch_unwind`: a panel panic takes the UI-thread path below, which is an honest failure, whereas wrapping would hide bugs and complicate the hook. |
| UI-thread panic | The hook restores the terminal first, then runs the default hook, which prints the message; exit code 101 [V]. |
| Panic on any other thread | The hook stores the message in a `static Mutex<Option<String>>` (hint bar and diagnostics) and does not call the default hook: otherwise "thread … panicked at …" is written onto the live alternate screen [V]. `ratatui::init()`'s global hook would also restore on a source-thread panic, so it is not used. |
| `q`, `Ctrl-C` (a key in raw mode) | Loop ends, `Screen::drop` restores |
| SIGTERM, SIGHUP, SIGINT | Signal thread sends `Quit`; same path; exit 0 |
| SIGKILL, hard crash | Cannot restore; documented (`reset`). No mouse mode or keyboard-enhancement mode is ever enabled, which limits the damage. |
| Terminal too small | Rows drop, then compact list; 1x1 and 0x0 are tested |
| stdin or stdout not a TTY, `TERM=dumb` | Print the `--once` report; no terminal state touched |

**Restore order** (pinned by a pty run [V]): sync mode off `ESC[?2026l`, leave alternate screen, show cursor, SGR reset `ESC[0m`, then disable raw mode. `restore(out)` runs from `Drop`, the panic hook and the normal exit, guarded by an `AtomicBool` so it runs once: otherwise a UI panic repeats `ESC[?1049l` after the panic text, which some terminals treat as a cursor restore. The `Terminal` is held in `ManuallyDrop` so ratatui's own drop does not write a show-cursor after the alternate screen is left [V].

There is no watchdog thread. If the UI thread blocks in `write(2)` on a stalled terminal, a second write to `/dev/tty` blocks on the same queue, so a watchdog would only mask UI bugs. If hangs from non-I/O causes appear, add one later.

`panic = "unwind"` (the default): `nvml-wrapper`'s raw helpers can `expect()` on a missing symbol [R], and the runner's `catch_unwind` is what keeps the monitor alive.

---

## 5. Performance budget and how it is met

**Target.** Under 0.5% of one core at the default 1 s interval with one GPU; about 1.5% with 8 GPUs. 160x48 truecolor.

| Item | Cost per second | Evidence |
|---|---|---|
| Flare scrape, client side | about 0.2 ms CPU | server side 0.76 ms on loopback [R] |
| Parse a 50 KB scrape | 50 µs; the hash-map lookup adds an estimated 25 µs | [V] scaffold, 49,979-byte capture, 26-row table; lookup cost [U] |
| Ingest (series push, derived) | under 5 µs for about 60 metrics | [V] 163 ns for 4 metrics plus 3 derived |
| Draw 160x48 into a `Buffer` | 73 µs in the scaffold (no GPU card); 138 µs in the prototype with it | [V] release builds. 80x24: 38 to 80 µs |
| Diff and write one frame | 0.25 to 0.5 ms with draw; about 5 KB steady at 160x48 truecolor | [R] bench; one `write(2)` |
| NVML fast + medium tiers | about 0.75 ms per GPU planned (0.16 ms measured for the fast tier alone) | [R] 16 calls on one RTX PRO 2000; [V] 13 calls plus UUID lookup 159 µs in release |
| PCIe lane | about 0.85 ms per GPU per second at the 2 s floor | [R] 1.7 ms CPU, 42 ms wall per GPU per call |
| Idle UI loop | about 0% | [R] 160x48 pty at 1 Hz: below the 10 ms tick resolution |

One GPU is about 0.2 + 0.5 + 0.1 + 1.6 = 2.4 ms per second, or 0.24%. Eight GPUs is about 0.8 + 8 x 1.6 = 13.6 ms per second, 1.4%, with GPUs polled one after another and no tiering tricks. `tests/cpu.sh` measures it: it runs `--demo` in a pty for 30 s and reads `utime + stime` from `/proc/<pid>/stat`; advisory in CI, required in the pull-request checklist. The measured NVML cost is lower than planned, so these numbers are an upper bound.

| Other budget | Value |
|---|---|
| Frame bytes, steady 160x48 | under 8 KB (5 KB measured [R]); 1.1 KB at 80x24 |
| Syscalls per frame | one `write(2)` per steady frame; a first repaint over 64 KiB grows the buffer (section 4.5) |
| Key to frame | at most 50 ms (33 ms minimum frame gap plus a 0.3 ms draw) |
| First frame | at most 50 ms; NVML init (11.9 ms measured, about 25 ms for the static tier) runs on its own thread |
| RSS | about 5 MB without NVML; loaded NVML adds 33 MB, one thread and 11 fds [V]. That is the library's cost. |
| History | 120 s by age; under 300 KB at 1 Hz, about 2 MB at the 0.2 s interval floor |
| Binary | 1.95 MB stripped with NVML and clap, 1.73 MB without NVML [V]; `jiff` adds about 0.3 MB [V, probe]. Clean release build 18.8 s [V] |
| Load on Flare | one GET per interval of 50 to 120 KB on one connection |

How it is met.
- **Blocking loop.** The UI blocks in `recv_timeout`; it never polls or spins. Flare's own loop wakes 20 times a second and redraws twice a second (`dashboard.rs:136-187`).
- **Dirty flag.** Redraw only after data, a key or a resize, with a 33 ms floor; the 1 s tick only advances the clock and staleness.
- **One write per frame**, bracketed by DEC 2026, from a pre-sized buffer; ratatui's cell diff sends only changed cells.
- **Allocation.** Series are preallocated; the parser allocates only its result; the body buffer is reused. Panels allocate small `String`s and `Span`s per frame (tens of allocations, well under a millisecond), which is not optimised in v1.
- **Own plot widget.** Avoids ratatui `Chart`'s four rows of chrome per panel; costs about 8 µs against `Chart`'s 17 µs [R].
- **No I/O on the UI thread.** HTTP and NVML each have their own thread, so a stuck call costs wall time on that thread only.
- **Capability caching:** unsupported NVML fields are never retried.
- **Styles resolved once** into tables: no colour maths per frame.

---

## 6. Dependencies

Versions confirmed with `cargo info` on 2026-12-16 [V].

```toml
[package]
name = "flare-top"
edition = "2024"
rust-version = "1.88"            # ratatui 0.30.2's MSRV; `cargo check` and `test` pass on 1.88.0 in the scaffold [V]; CI has a 1.88 job

[dependencies]
ratatui      = { version = "0.30.2", default-features = false, features = ["crossterm", "layout-cache", "underline-color"] }
ureq         = { version = "3.6", default-features = false }
nvml-wrapper = { version = "0.13", optional = true }
clap         = { version = "4.6", default-features = false, features = ["std", "derive", "help", "usage", "error-context", "suggestions"] }
serde_json   = "1"
signal-hook  = { version = "0.3", default-features = false, features = ["iterator"] }
jiff         = { version = "1.1", default-features = false, features = ["std", "tz-system", "tzdb-zoneinfo"] }

[dev-dependencies]
insta = "1.49"

[features]
default = ["nvml"]
nvml = ["dep:nvml-wrapper"]       # gates gpu/nvml.rs; without it GpuSource reports "built without NVML"

[profile.release]
lto = "thin"
codegen-units = 1
strip = true                      # panic stays "unwind"

[lints.rust]
unsafe_code = "forbid"

[lints.clippy]
all = "warn"
print_stdout = "warn"
print_stderr = "warn"
dbg_macro = "warn"
todo = "warn"
unwrap_used = "warn"
```

`clippy.toml` sits beside it: `allow-unwrap-in-tests = true` (CI runs `--all-targets`, which lints test code and would fail on `.unwrap()` there [V]) and `disallowed-methods`, one entry per exact path. Wildcards such as `Device::set_*` are not supported and only warn "does not refer to a reachable function" [V]. The list covers the `Device` `&mut self` setters (26 of them) and `ureq::Agent::{post,put,delete,patch,run}` plus `ureq::{post,put,delete,patch}`. Each dependency enters `Cargo.toml` with the milestone that first uses it, and its `disallowed-methods` entries with it (`ureq` in M1, `nvml-wrapper` in M3), because a path into a crate outside the dependency graph only warns.

| Crate | Version | Features | Why |
|---|---|---|---|
| ratatui | 0.30.2 (2026-06-19, MSRV 1.88) | `crossterm`, `layout-cache`, `underline-color`; defaults off | The only live Rust TUI framework; Flare uses it. Trimming drops the `macros` crate and the calendar `time` dependency (63 packages against 70 [V]). Use `ratatui::crossterm`; no direct `crossterm` dependency, so versions cannot split. Pin `0.30`: 0.31 will break APIs, so keep ratatui calls in `ui/`, `app/` and the `*/panels.rs` files. |
| ureq | 3.6.0 | none | Blocking plain-HTTP client, 10 packages, +0.5 MB [V]. Its defaults (rustls, aws-lc, gzip) cost +3.9 MB, 26 packages and +32 s, and Flare serves plain HTTP. |
| nvml-wrapper | 0.13.0 (2026-08-31, MIT OR Apache-2.0) | defaults | Loads `libnvidia-ml.so.1` at run time; hides all `unsafe`. Confined to `gpu/nvml.rs`. About +0.2 MB [V]. |
| clap | 4.6.x | minimal list above | Help quality, did-you-mean. About +0.5 MB. Its `env` feature is left out: `cli.rs` resolves `FLARE_TOP_*` through a lookup function, so tests pass their own environment (setting process variables is `unsafe` in edition 2024, and a developer's own `FLARE_TOP_URL` would leak into clap-read tests); the help text names each variable. |
| serde_json | 1.x | none | `/v1/models` only; read through `Value`, no serde derive. |
| signal-hook | 0.3.x | `iterator` | One signal thread. 0.3.18 is the copy crossterm 0.29 already pulls in; 0.4.6 would add a second one [V]. Switch when crossterm does. |
| jiff | 1.1.1 (Unlicense OR MIT) | `std`, `tz-system`, `tzdb-zoneinfo` | The header's local `HH:MM`. Two packages; `ZonedDateTime::now()` matched `date` under `TZ=Asia/Tokyo` [V]. Chosen over chrono (unmaintained, RUSTSEC-2026-0543, whose advisory recommends jiff). In a container without `/etc/localtime` it should read UTC [U]. |
| insta | 1.49 | | Text snapshots of rendered frames (dev only). |

The whole tree is 89 external packages; 64 lines are compiled into the binary once proc-macro crates are excluded [V]. `cargo tree -d` shows six harmless duplicates (darling 0.20 and 0.24, syn 2 and 3 at compile time; thiserror 1 and 2 linked) [V].

Deliberately left out.
- **Async:** tokio, reqwest, futures (+1 MB, +77 packages, +5 s build against ureq [R]; NVML and ureq block anyway).
- **Error and logging crates:** thiserror, anyhow, log, tracing. A three-variant error with hand-written `Display` is 12 lines; nothing may write while the TUI is up, so there is no logging in v1.
- **Time:** chrono (unmaintained, RUSTSEC-2026-0543); jiff does the one job needed.
- **Parsing:** `prometheus-parse` (silently drops bad lines, 7x slower [R]), `openmetrics-parser` (LGPL-3.0).
- **Config and tests:** toml (no config file in v1), proptest (a deterministic truncation and mutation test replaces it), unicode-width as a direct dependency.
- **Colour and terminal extras:** terminal-colorsaurus, termprofile, supports-color, `ansi_colours` (LGPL), termwiz, termina, color-eyre, tachyonfx, `ratatui::init()`, `Chart`, `Gauge`, `Sparkline`.
- **GPU alternatives:** `flare_helios` (every Flare crate is `publish = false`, the `view` module needs about 291 packages [U] plus protoc, cmake and C++, and linking it would reuse Flare's code, which the owner excluded), DCGM (needs a daemon), `nvidia-smi` (about 30 ms CPU per call, 3% of a core at 1 Hz), `nvml-wrapper-sys` directly, GPM and NVML PCIe fields 197/198 (32-bit, wrap).
- **Dynamic plug-in systems** (see 4.6).

Release binaries target `*-unknown-linux-gnu` with a low glibc floor; a static musl binary cannot `dlopen` `libnvidia-ml.so.1`.

---

## 7. Command line, configuration and `--once` output

### 7.1 Command line

```
flare-top [--url URL] [--interval SECONDS] [--gpu INDEX|UUID|BUSID]... [--no-gpu]
          [--color auto|truecolor|256|16|never] [--theme terminal|flare]
          [--once [--verbose]] [--demo[=GPUS]] [--snapshot WxH [--out FILE]]
```

The flags are modelled on `flare parallax` (`--url`, an interval, a plain-text mode); the code and tests are flare-top's own. `--ascii` and `--plot` arrive in M7; `flare-light` joins `--theme` after v1.

| Flag | Meaning |
|---|---|
| `--url` | Flare base URL. Default `http://127.0.0.1:8000`; `host:port`, a bracketed IPv6 host, a path prefix, trailing `/` and `/v1` are accepted; a missing port means 80, as in any `http://` URL; `https://` is refused with a port-forward hint; a user and password are dropped, so they are never displayed or sent. |
| `--interval` | Seconds between samples, decimals allowed. Default 1.0. Below 0.2 or above 3600 is a usage error (exit 2) that names the limit. Values under 0.5 load a server that has two HTTP workers; `--help` says so. |
| `--gpu` | Repeatable. Limits GPU panels to these GPUs. Digits only are an NVML index; `[domain:]bus:device.function` in hex is a PCI bus id (shown as `nvidia-smi` does, `00000000:65:00.0`); other letters, digits and `-` are a UUID prefix. Default all. An unmatched selector shows a muted line listing the available GPUs. Conflicts with `--no-gpu`. |
| `--no-gpu` | Skip NVML and the GPU page; it is not listed. |
| `--color` | Section 2.8; `FLARE_TOP_COLOR` sets the same. `16` uses the terminal theme's own 16 ANSI colours, `never` is Mono. |
| `--theme` | Section 2.8; `FLARE_TOP_THEME` sets the same. `terminal` (default): the terminal's own background and foreground, Flare's colours for series, states and chips. `flare`: Flare's navy canvas painted on every cell (TrueColor and 256 colours; at 16 colours and in Mono it acts as `terminal`). |
| `--once` | Poll every source twice, one interval apart, print one plain-text report of every figure, exit. No terminal UI. Exit 1 if no essential source (Flare, GPU) produced a sample; with `--no-gpu`, if Flare failed. `--verbose` appends the diagnostics block. |
| `--demo[=GPUS]` | Synthetic Flare and GPUs (default 2, at most 64; the count needs `=`; with 2 or more, the last one is throttling), deterministic; works with the TUI, `--once` and `--snapshot`. No Flare, GPU or NVML needed. `--demo=12` previews the many-GPU layouts. |
| `--snapshot WxH` | Render one frame of live data (or `--demo`) at that size and exit; each side 1 to 1000, conflicts with `--once`. Plain text on stdout, or with `--out FILE` a file whose extension picks the format: `.txt`, `.ans` (ANSI colour) or `.svg` (a small built-in writer over the ratatui `Buffer`; needs no tool outside Rust). This produces the README images and the golden files. |
| `--version`, `--help` | |

Environment: `FLARE_TOP_URL` (the flag overrides it), `FLARE_TOP_API_KEY` (never accepted on the command line), `FLARE_TOP_COLOR`, `FLARE_TOP_THEME`, `NO_COLOR`, `COLORTERM`, `TERM`. Precedence is flags, then environment, then defaults. An empty variable counts as unset; an invalid or non-UTF-8 value of a `FLARE_TOP_*` variable is a usage error (exit 2) naming the variable, unless the matching flag is given. The TUI needs stdin and stdout to be TTYs; otherwise flare-top prints the `--once` report. The hidden crash switch for the terminal-restore test is an environment variable read only in debug builds, not a flag.

Exit codes: 0 normal; 1 `--once` read nothing essential, or a runtime error; 2 usage error (clap); 101 panic on the UI thread.

### 7.2 Configuration

There is no config file in v1. After the plug-in API has survived a few real plug-ins, a TOML file at `$XDG_CONFIG_HOME/flare-top/config.toml` can add three things: a panel enable and order list, `[[plot]]` entries for unmapped Prometheus metrics, and a look override. A layout DSL is not planned: layout needs priorities and degradation, and the Rust `plan()` is shorter and clearer.

### 7.3 `--once` output

The report is the compact rendering of the same panels: each panel's `summary()` lines under its page heading, one line per figure, so it is complete (a test checks that every metric some registered panel `needs()` appears by label in the `--once --demo` output). No colour, no escape codes, UTF-8, `—` for unknown, `≈` marks an estimate and is spelled `(estimate)`. It is printed automatically when stdin or stdout is not a TTY. Rates need two samples, hence the one-interval wait. The sample is abridged: the Server section lists every figure of every visible panel.

```
flare-top  READY  up 2:27:00  deepseek-ai/DeepSeek-V4.1-Flash  127.0.0.1:8000
sources: flare ok 12 ms · gpu ok 1 ms

OVERVIEW
  Prefill        62.9 tok/s
  Generation     129 tok/s
  Verify         37.8 steps/s
  Acceptance     2.41 drafts/round
  Depth          3.00 drafts/step
  Weights        113 GB/s (estimate)
  Requests       active 1  queued 0  free slots 7  complete 1325  failed 2  1st response 0.42 s (60 s median)
  Totals         prefill 2623466  generated 322237  reused 1904128
  KV tokens      98304 cached / 262144 free / 524288 total
  Host cache     311 hits  1204992 reused  42 in memory / 118 on disk  12.4 GiB out / 9.8 GiB in

GPU
  gpu0  NVIDIA RTX PRO 2000 Blackwell  util 87%  mem 14.4/16.0 GiB  power 61/70 W  temp 71°C
        SM 2850 MHz  P0  PCIe Gen3 x8 (link max Gen3 x8)  RX 1.20 TX 0.40 GB/s (20 ms sample)  fan 35%  throttle: sw power cap
  processes
    41822  flare  compute  gpu0  14.1 GiB

SERVER
  Requests       slots 1 / 8  parked 0  swapped 0  retiring 0  admitted 1328  cancelled 1  rejected 0  preemptions 0  http in flight 1 / 64
  Latency        p50 / p95 over 60 s, 42 requests: first token 0.38 / 0.91 s  inter-token 21 / 48 ms  per output token 19 / 41 ms  end to end 6.2 / 14.0 s  queue 0.01 / 0.20 s (bucket estimates)
  Engine         busy 62%  step 56 ms
  KV cache       in use 38%  cached 98304 tok (idle 61440, pinned 36864)  free 262144 tok
  Prefix cache   hit 68%  reused 1.2k tok/s
  Host cache     hit 54%  in 0.40 GB/s  out 0.21 GB/s  failures 0
  Offload        RAM→GPU 2.31 GB/s  disk→RAM 0.00  disk→GPU 0.12  last error none (latched since start)
  Flare process  cpu 4%  rss 5.1 GiB  open files 97
```

If a source cannot be read its section is replaced by one line with the reason (`GPU unavailable: libnvidia-ml.so.1 not found …`).

---

## 8. Testing and CI

### 8.1 Tests (all pass without a GPU or a Flare server)

| Layer | What | File |
|---|---|---|
| Parser | comments, `HELP`/`TYPE`, escaped labels, `}` inside quotes, `NaN`/`+Inf`, timestamps, histograms, untyped families, non-contiguous groups, empty input, no trailing newline, 200 `{batch,width}` series summed without a cap. Deterministic truncation of the fixture at every byte offset plus seeded byte mutations: no panic, and `matched + unknown + malformed == non-comment lines` | `flare/prom.rs` unit tests |
| Metric list | metric ids unique; every const in `flare::metrics::ALL` appears in the fixture | unit + `tests/fixtures/metrics.txt` (hand-written, covers every const; never pasted from a real server) |
| Series and rates | window and slack, jitter, restart (boot id with 5 s tolerance and a plus or minus 2 s jitter case, uptime, raw counter regression, a sum that loses a label), gap rule, 120 s age bound, NaN gaps, never negative, `f64` exactness note | `model/` unit tests, time injected via `Instant` offsets |
| Alarms | raise after N samples, hold before clear, per-instance state, latched `last_error` never clears without a boot-id change | `model/alarm.rs` |
| Derived | acceptance, depth, weights with zero denominators and zero `decode_weight_bytes`; VERIFY reads 0 when only `flare_speculative_draft_tokens` is present; engine busy and step time; histogram quantile (interpolation inside a bucket, the first bucket, the `+Inf` bucket, an empty window, a bucket regression after a restart, a non-monotonic vector rejected) | unit |
| Theme | `detect_depth` table: truecolor, 256, 16, `NO_COLOR` empty and set, `TERM=dumb`, overrides; `--theme` and `FLARE_TOP_THEME` precedence; resolved `Style` per role, depth and look (`Flare`: Muted without DIM at TrueColor, Selected a background; `Terminal`: no background except badges, Text `Reset`; `Flare` at 16 colours resolves as `Terminal`) | unit |
| Throttle | bit decode and severity | unit |
| Formatting | number, unit, duration tables, with a case on each side of every rounding boundary | `model/fmt.rs` |
| Plot | `plot_points`: bucket maximum, gap breaking, sparse samples, pause | `ui/widgets/plot.rs` |
| Layout | `plan()` drop order, pairing, a lone `Half` panel, odd-row and odd-column rule, compact switch, the 80x24, 80x20 and 64x22 outcomes | unit, pure |
| Render | `Buffer` at 160x48, 120x35, 80x24, 80x20, 64x22, 63x21, 64x12, 40x12, 10x3, 1x1, 0x0 with 0, 1 and 8 GPUs: no panic, no `NaN` or `inf`, key labels present, 80x24 shows plots, 63x21 and 40x12 are compact, panels hide when metrics are absent, a demo frame where GPU 1 throttles shows its status field and a tab marker, every cell has the canvas background under `--theme flare`, and in the default look only chips and badges have a background. Flare's own test sizes are 120x35, 80x24, 80x20, 40x12, 1x1, 0x0 (`dashboard.rs:1043-1098`); the rest are flare-top's | `tests/render.rs` |
| App | one `Terminal<TestBackend>` test drives the real `App` (keys, pause, page change, resize) at 160x48 and 80x24 | `tests/render.rs` |
| Snapshots | `insta` text snapshots of `--demo` at 160x48 and 80x24, one SVG golden, plus explicit fg/bg assertions on chosen cells (`insta` text drops colour) | `tests/render.rs`, `tests/snapshots/` |
| Frame bytes | one `write(2)` per steady frame bracketed by `2026h`/`2026l`; under 8 KB per steady 160x48 frame; first frames at 160x48 and a 300x80 resize; under Mono and `NO_COLOR` no `ESC[;m` and reverse and bold survive (each `NO_COLOR` case in a child process, because crossterm memoizes the variable) | `tests/render.rs` |
| Contract | every registered panel's `needs()` and `needs_facts()` are produced by some registered source or derived metric | `tests/contract.rs` |
| Layering | `src/model` mentions none of `ratatui`, `crossterm`, `ureq`, `nvml_wrapper`; `src/ui` none of `ureq`, `nvml_wrapper`, `crate::flare`, `crate::gpu`; comments are ignored and a directory that does not exist yet passes; `src/flare` not `nvml_wrapper`; only `src/gpu/nvml.rs` imports it; only `app/draw.rs` imports `flare::status`; `gpu/nvml.rs` has no `.set_`, `.reset_`, `.clear_` call and no `mut Device` | `tests/layering.rs` |
| Extension | recipes B and C compile and run against the real traits | `tests/extension.rs` |
| Command line | precedence (flag, environment, default; empty and non-UTF-8 variables), parsed with an injected environment; URL normalisation (`host:port`, IPv6, prefix, trailing slash, `/v1`, `https` refused, user and password dropped); `--interval`, `--demo` and `--snapshot` bounds; `--gpu` selector classification; `--gpu` selector matching and the unmatched message; exit codes with a stopped stub listener, with `--no-gpu`, and for usage errors | `tests/cli.rs` |
| `--once` | exit 1 when no essential source answered; the report contains every `needs()` label | `tests/cli.rs` |
| Source seam | `FlareSource` takes a `Fetch` closure; fixtures and `--demo` feed it. NVML logic is tested through the pure decoders and `GpuFrame` generator only. Fault cases: a `TcpListener` fake that refuses, black-holes, truncates or answers 404 | `flare/` tests |
| NVML | Real calls need hardware: a manual checklist in the milestone commit message plus `--demo` | manual |
| Terminal restore | A shell script using util-linux `script`: run the debug binary with `--demo`, send SIGTERM and assert the output ends `ESC[?1049l` plus show-cursor, once; panic on the UI thread; panic in a source thread (no panic text between `?1049h` and `?1049l`). The crash switch is an environment variable read only under `cfg(debug_assertions)`. | `tests/pty.sh` |
| CPU | `--demo` in a pty for 30 s, CPU from `/proc/<pid>/stat`; no Python | `tests/cpu.sh` (advisory in CI) |

### 8.2 CI (`.github/workflows/ci.yml`)

- Triggers: pull requests, pushes to `main`, `v*` tags. Top-level `permissions: contents: read`, `timeout-minutes` on every job, `actions/checkout` with `persist-credentials: false`.
- Jobs:
  - `cargo fmt --check`
  - `cargo clippy --all-targets --locked -- -D warnings` (with `allow-unwrap-in-tests` in `clippy.toml`)
  - `cargo test --locked` on x86_64 and aarch64 (a native arm runner; the label `ubuntu-24.04-arm` exists in GitHub's docs, and the first M0 run confirms it for this repo)
  - `cargo build --release --locked`
  - `cargo build --no-default-features` (the no-NVML build)
  - MSRV job `cargo +1.88 check --all-targets --locked`
  - `tests/pty.sh`, and `tests/cpu.sh` as an advisory step (from M0b)
  - `cargo-deny` (advisories, licences, bans, sources; `deny.toml`): it covers the vulnerability audit and keeps copyleft crates, `chrono` and `openssl` out. It is installed with `cargo install --locked cargo-deny@0.22.3`, because `EmbarkStudios/cargo-deny-action` builds a Docker image whose base is not pinned, which `actions.lock` cannot cover [V]
  - no-Python check: `git ls-files '*.py'` must be empty; a grep warns on history words ("now", "no longer", "instead of") in `README.md`, `CONTRIBUTING.md` and `docs/`, skipping this design record (the layering rules run inside `cargo test`)
  - `zizmor` (`zizmorcore/zizmor-action`, zizmor pinned to 1.33.1) with no findings; the action defaults to `advanced-security: true`, which uploads SARIF and needs `security-events: write`, so set `advanced-security: false` to keep `contents: read` [V]. zizmor accepts tag-pinned `uses:` when `actions.lock` covers them; without the lockfile it requires hash pins [V]
  - action-lock check: `gh actions-lock --verify` (the extension pinned with `gh extension install github/gh-actions-lock --pin v0.5.1`), which fails when the lockfile is incomplete or a pin would be rejected
- Hygiene: pin every action to a release tag and lock with `gh actions-lock` (writes `.github/workflows/actions.lock`; re-run after any `uses:` change); `.github/dependabot.yml` for `cargo` and `github-actions`, weekly. Dependabot bumps change `uses:` pins but cannot regenerate the lock, so those pull requests fail the action-lock check until someone re-runs the tool; `CONTRIBUTING.md` says so. Commit `Cargo.lock`.
- Release job on `v*` tags, added in M7 only if the owner then chooses to publish binaries (decision 15): gnu targets for x86_64 and aarch64, built on the oldest practical runner for the glibc floor. Until then the install path is `cargo install --git`.
- Clippy `disallowed-methods` (in `clippy.toml`, exact paths, section 6) forbids every `Device` setter and non-GET `ureq` call, keeping the read-only promise.

---

## 9. Milestones

Each milestone is a small, reviewable commit (or a few) on `main` that ends with something to show; there are no feature branches or pull requests (decision 19). M0a to M2 already give a Flare-look tool without a GPU. The README grows with each milestone (what exists, how to run it); `HANDOVER.md` is deleted in the last one.

| # | Milestone | Demo |
|---|---|---|
| M0a | Crate (lib + thin bin), `Cargo.toml` (clap only), lints, `clippy.toml`, `cli.rs` with `tests/cli.rs`, `tests/layering.rs`, `deny.toml`, CI (fmt, clippy, test, deny, zizmor, dependabot, action lock and its check, no-Python check, MSRV), `CONTRIBUTING.md` | CI green on an empty UI |
| M0b | `app/terminal.rs` (guard, `FrameWriter`, panic hook, signal thread, input thread), header and tabs, `tests/pty.sh` | `flare-top` shows the header, quits on `q`; `kill -TERM` and a forced panic leave the terminal clean |
| M1 | `model/` (Metric, Batch, Source, runner, Series, Store, Alarm, Derived), `flare/` (scanner, `metrics.rs`, fetch, `FlareSource`), `ureq` and its `disallowed-methods` entries, ledger lines, UNREACHABLE and recovery, fixture and parser tests, **`tests/extension.rs` as the compile gate for the plug-in types** | Live numbers against a real Flare; stop it and the header turns UNREACHABLE, start it and it recovers with no spike |
| M2 | Theme (`terminal` and `flare` looks, `--theme`) and depth detection, `Glyphs` with charset detection, plot and meter widgets, `Panel`, `PanelFrame`, `plan()`, Overview 2x2 grid, compact mode, hint bar, `--demo`, `--snapshot` (text, ANSI, SVG), render and snapshot tests | `flare-top --demo` at 160x48 and 80x24 looks like Flare, no hardware needed |
| M3 | `gpu/`: `nvml-wrapper`, the `nvml` feature and the `Device` setters in `disallowed-methods`, `GpuBackend`, `GpuSource`, `GpuBand`, GPU page with plots and process table, throttle decode, `--gpu`, `--no-gpu`, NVML-absent line | Flare and GPUs together, live; run in a container without NVML to see the message |
| M4 | Server page: requests (with parked and rejected), latency (`Agg::Buckets`, `Window::quantile`), engine, KV bar, prefix and host caches, offload, engram, first-response median, Flare process; every const of the fixture | Panels appear and hide against different Flare versions: the owner's pre-`v0.7.5` build hides the latency panel and the exact KV figures, `v0.7.7` shows them all |
| M5 | `?` help with diagnostics, pause, reset, stale dimming, `↻ restarted`, alarms and tab markers, `--once` (and `--verbose`), non-TTY fallback, `NO_COLOR`, 256 and 16-colour looks | `flare-top --once \| less`; light-terminal and `NO_COLOR` runs |
| M6 | PCIe lane, `gpu/unified.rs` and unified-memory display, capability cache, many-GPU ladder, aarch64 CI | PCIe rates appear; `--demo` and unit tests show the unified-memory card. No GB10, Jetson or multi-GPU box is available (decision 17), so the README marks the unified-memory path untested on real hardware |
| M7 | `--ascii`, block plots, README with `--snapshot` SVG images and usage, `docs/ARCHITECTURE.md`, `docs/ADDING-A-PANEL.md`, release workflow; delete `HANDOVER.md` | `cargo install --git https://github.com/combor/flare-top` |

### 9.1 Done when

Carried over from the earlier spec, and checked in the last milestone (M7):
- `cargo test`, `cargo clippy` and `cargo fmt --check` pass locally and in CI, and the zizmor job is clean.
- Against a running Flare server on an NVIDIA GPU: the full-screen view shows every section; its figures move under load; `--once` prints a full report; stopping Flare shows UNREACHABLE without exiting, and starting it again recovers.
- The README replaces its "being built" line with usage documentation, and `HANDOVER.md` is deleted in the same commit.
- Each milestone commit message lists what was tested by hand (the NVML checklist: a discrete GPU, a multi-GPU box if available, NVML absent, a throttling GPU) and anything left out. `CONTRIBUTING.md` carries this list.

---

## 10. Owner decisions

The owner answered each question on 2026-12-19. The design follows these answers; where an answer differed from the recommendation, the sections named were revised to match.

| # | Question | Decision |
|---|---|---|
| 1 | Delivery: one pull request (as the earlier spec said) or stacked milestones M0a to M7? | Stacked milestones. Each is reviewable and demoable (section 9), and is committed directly to `main` (decision 19). |
| 2 | Tabs (Overview, GPU, Server) or everything on one screen? | Tabs. Overview is Flare's own look with a GPU band; detail pages avoid the 160x48 crush. |
| 3 | Header text: a ` FLARE ` chip plus `/ TOP` (Flare's own says `/ HELIOS`), or a plain title? | Plain title: `flare-top` in bold cyan, no ` FLARE ` chip, so it never looks like an NVIDIA product. The README keeps its "not affiliated with or endorsed by NVIDIA" line (sections 2.2 to 2.4, 7.3). |
| 4 | Default interval 1.0 s or Flare's own 0.5 s? | 1.0 s. A remote scrape is 50 KB or more on a two-worker server; 1 s gives a 2 s rate window of 2 to 3 samples. `--interval 0.5` works. |
| 5 | Paint the dark navy canvas by default, ignoring the terminal theme? | No. The default `terminal` look keeps the terminal's own background and foreground and uses Flare's colours for series, states and chips. Flare's painted canvas stays available as `--theme flare` (sections 2.7, 2.8, 4.4, 7.1). |
| 6 | Add a red Alert colour, the one deviation from Flare's palette? | Yes. |
| 7 | Draw to stdout, not stderr? | stdout. Flare uses stderr because stdout carries its logs; flare-top is the program's UI. |
| 8 | Restart: keep history with a gap (design) or clear it (earlier spec)? | Keep with a gap; `r` clears. |
| 9 | Pause: drop samples while sources keep polling, or freeze the view and keep sampling? | Drop samples. Least code. |
| 10 | HTTP timeout 2 s with a `slow` chip, rather than at most the interval? | 2 s with a `slow` chip, to avoid false UNREACHABLE. |
| 11 | Hide VERIFY and ACCEPTANCE for non-speculative models? | Keep them visible (flat), as Flare's own dashboard does. The rule is explicit (a zero total when `flare_speculative_draft_tokens` is present); hiding them is a one-line `visible()` change. |
| 12 | Numbers: three significant digits (`129`) or Flare's exact text (`129.0`, `18.4k`)? | Three significant digits; no jitter. |
| 13 | Wall-clock time in the header? | Yes: local `HH:MM` via `jiff` (2 packages, about +0.3 MB), as the earlier spec asked. |
| 14 | `/health` and `/v1/worker` (Parallax) in v1? | No. `flare parallax` already monitors the worker in the same look; a Parallax page is the first post-v1 plug-in and worked example. |
| 15 | Release artefacts: glibc floor, publish binaries or only `cargo install --git`? | `*-unknown-linux-gnu` only, installed with `cargo install --git`. Whether to publish binaries is decided at M7 (section 8.2). |
| 16 | Which Flare release to pin and test against? | `v0.7.7` (`7af4768`), the latest release on 2026-12-19. It only adds metrics over the studied commit (latency histograms, parked requests, admission rejections), which the Server page uses (sections 3.1, 3.2). The owner's installed build (`0.7.4.r20261214.g15547d8`, between `v0.7.4` and `v0.7.5`) hides the latency panel and the exact KV figures until Flare is updated. |
| 17 | Hardware for validation: does the owner have a GB10, a Jetson or a multi-GPU box? | None. The unified-memory path (M6) is built from NVML's documented behaviour and tested with unit tests and `--demo`; the README marks it untested on real hardware. The multi-GPU layouts are checked with `--demo` only. |
| 18 | GPU memory figure: `used` (matches `nvidia-smi` and nvtop) or `total - free` (includes driver-reserved memory)? | `used`, with `reserved` in the GPU detail. |
| 19 | Branches and pull requests, or commits straight to `main`? | Straight to `main`: no feature branches and no pull requests (owner instruction). CI runs on every push to `main`; Dependabot still opens its own pull requests. |

---

## Appendix A. References

`$FLARE` = a local clone of https://github.com/NVIDIA/hyperflare-inference at commit `a0df39b` (Apache-2.0; study only, no code is copied). Upstream: https://github.com/NVIDIA/hyperflare-inference. Release tags were read through `gh api` (`repos/NVIDIA/hyperflare-inference/contents/<path>?ref=v0.7.5`). Line references in this document are at `a0df39b` unless they say `v0.7.7`.

**Re-checked at the pinned `v0.7.7`** (`7af4768`, 2026-12-18) [V]: every quoted metric name in `metrics.rs` is a superset of `a0df39b`'s (nothing removed or renamed); the earlier spec's 59 names are present; `/metrics` still negotiates `?format=` (test `metrics_format_follows_query_then_ranked_accept_then_prometheus`); HTTP still runs on two tokio workers (`server.rs:815`); only `/health`, `/metrics` and `/v1/worker` sit outside the auth layer (`server.rs:1157-1160`); `/v1/models` still carries `root` and `flare.max_concurrency` (`models.rs:107`, `:227`); `touch_activity` is still called only from wake, idle-sleep, admission, speech and websocket paths, never from `/metrics` or `/v1/models`; the dashboard constants are unchanged (`dashboard.rs:49-58`). The owner's installed package `flare-inference-local 0.7.4.r20261214.g15547d8` was placed with `gh api repos/NVIDIA/hyperflare-inference/compare/v0.7.4...15547d8` (63 ahead) and `.../compare/15547d8...v0.7.5` (35 behind).

Earlier spec: `git -C /home/combor/src/github.com/combor/flare-top show HEAD:HANDOVER.md`.

**Flare source (paths under `$FLARE`)**

| Topic | Where |
|---|---|
| Constants, palette | `helios/src/server/dashboard.rs:49-58` |
| Start-up gating (stderr TTY, `TERM`) | `dashboard.rs:98-110`; phase lines before it, `flare-cli/src/main.rs:892`, `:975` |
| Render loop, 50 ms wake, 500 ms redraw | `dashboard.rs:136-191` |
| Navigation keys | `dashboard.rs:290-330` |
| Canvas paint | `dashboard.rs:339`, `:575` |
| Tab bar | `dashboard.rs:349-377`; tab label `dashboard/worker.rs:108-114` |
| Rates | `dashboard.rs:427-477` |
| Header | `dashboard.rs:536-565`; title from `server.rs:994-997` |
| Overview, compact switch, worker rows | `dashboard.rs:567-686`, `:585`, `:605-612` |
| Plot, y bounds, gutter labels, legend names | `dashboard.rs:694-760`, `:716-720`, `:740-756`; legend datasets `:654-655` |
| Scheduler footer, idle-bin colour | `dashboard/scheduler.rs:243-247`, `:182`, `:350` |
| Render tests at odd sizes | `dashboard.rs:1043-1098` |
| Prefill plot (in-process) | `helios/src/server/dashboard/prefill.rs` |
| Parallax decode | `helios/src/server/dashboard/worker.rs:945-1066` |
| `flare parallax` (HTTP monitor) | `flare-cli/src/parallax.rs:57-125`, `flare-cli/src/cli.rs:84-101` |
| JSON `Snapshot` | `helios/src/server/metrics.rs:101-198`, `:494-539`; `server.rs:1717-1740` |
| Format negotiation | `helios/src/server/metrics.rs:203-252` |
| HTTP workers, auth layering | `helios/src/server.rs:774`, `:1099-1102` |
| `/metrics` handler | `helios/src/server.rs:1712-1743` |
| `touch_activity` (definition, callers) | `helios/src/server.rs:418`; `:1254`, `:1424`, `:1463-1508`, `:1958`, `:1975`; `websocket.rs:316` |
| Default bind | `helios/src/server/config.rs:617` |
| `/v1/models` card, `max_concurrency` | `helios/src/server/models.rs:107`, `:227-232`, `:455-457` |
| Speculative series skipped when idle | `helios/src/server/metrics.rs:1264-1288`, `:1293` |
| Host-cache rate gauges are estimators | `helios/src/server/metrics.rs:1670-1678`; `selene/src/levels.rs:38-95`; `selene/src/store.rs:535-536` |
| `last_error` latch | `helios/src/async_transfer/worker.rs:1536`, `:1745`; `ring.rs:141-183` |
| Scheduler execution counters | `helios/src/server/metrics.rs:1184-1196` |
| KV in-use definition | `helios/src/server/metrics.rs:1795-1806` |
| Process start time (boot id) | `eos/src/process.rs:88-89` |
| NVML never shut down | `helios/src/nvml.rs:6-11` |
| Remote dashboard, PREFILL rate, `unwrap_or(0.0)`, GPU table | `flare-cli/src/orbit/dashboard.rs:602-609`, `:630-631`, `:666-730` |
| Integrated GPUs, unified memory | `flare-cli/src/orbit/gpu.rs:56-121`, `:81-93`; `helios/src/runtime_core/memory.rs:135-139` |
| Hardware monitor design | `flare/src/hardware_monitor.rs:48`, `:72-95` |
| Reset detection | `flare/src/dashboard.rs:95-101` |
| Weight bandwidth is an estimate | `docs/orbit.md:214-215` |
| Metric docs | `docs/api.md:195-275` |

**Crates and docs.** ratatui 0.30: https://ratatui.rs/highlights/v030/ and https://docs.rs/ratatui/0.30.2/ . ratatui issue on synchronized output: https://github.com/ratatui/ratatui/issues/3002 . Snapshot testing: https://ratatui.rs/recipes/testing/snapshots/ . ureq: https://docs.rs/ureq/3.6.0/ . nvml-wrapper: https://crates.io/crates/nvml-wrapper . jiff: https://crates.io/crates/jiff . NVML API: https://docs.nvidia.com/deploy/nvml-api/ (deprecations: https://docs.nvidia.com/deploy/nvml-api/deprecations.html). Synchronized output spec: https://github.com/contour-terminal/vt-extensions/blob/master/synchronized-output.md . `NO_COLOR`: https://no-color.org/ . RUSTSEC-2026-0543 (chrono): https://rustsec.org/advisories/RUSTSEC-2026-0543.html . Container toolkit capabilities: https://docs.nvidia.com/datacenter/cloud-native/container-toolkit/latest/docker-specialized.html . zizmor action: https://github.com/zizmorcore/zizmor-action .

**Reference apps (ideas only; nvtop and iatop are GPL, never copy code).** btop (https://github.com/aristocratos/btop): painted background, gradients, BSU/ESU. bottom (https://github.com/ClementTsang/bottom): ratatui plus `nvml-wrapper`, thread and channel model. nvtop (https://github.com/Syllo/nvtop): per-vendor vtable, NVML via `dlopen`. nvitop (https://github.com/XuehaiPan/nvitop): intensity colouring, size-based modes. all-smi (https://github.com/lablup/all-smi): `Option` for unavailable metrics, capability cache. infertop (https://github.com/qazi0/infertop): LLM-server metrics monitor, `--once`. llm-visuals (https://github.com/DingoOz/llm-visuals): `--demo`. gitui, yazi, trippy, bandwhich: component, coalescing and model-with-two-renderers patterns.

**Prototypes** (throwaway crates in a temporary scratch directory during the research; not kept). `ft-sketch`: a throwaway sketch crate (about 2k lines, 10 tests) that produced the numbers marked [V] and the mock-ups; it uses a closed-enum data model, so it is a source of measurements and widget shapes, not of the final types. `verify-design`: about 2,060 lines, lib + bin, with the section 6 dependencies; it compiles the core types, recipes A to D, the main loop, `FrameWriter`, `Screen`, theme, layout planner, plot, meter, a ureq fetcher, an NVML reader and a clap CLI, and passes 19 tests on 1.100.1 and 1.88.0. `constprobe`: the revised types (`Agg`, `Alarm`, `Page` as data, recipes A to C) with stand-in types, compiled on both toolchains. `jiffprobe`: local time with `jiff`.

## Appendix B. Verify early

| Item | Why it matters |
|---|---|
| Real crate builds and tests on Rust 1.88 | The scaffold passes `check` and `test` on 1.88.0; the real crate needs its own CI job |
| `ratatui`-bound types (`Cx`, `Panel::render`, `Theme` with `Look`), `GpuBackend`, `Agg::Buckets` and `Window::quantile` | The scaffold compiled earlier shapes of the first three; the later shapes were compiled only against stand-in types or not at all. M1's `tests/extension.rs` settles the first three, M4 the histogram parts |
| `ubuntu-24.04-arm` runner availability for this repo | aarch64 CI; confirm on the first M0a run |
| NVML on GB10 and Jetson: `NOT_SUPPORTED` fields, unified memory, the minimum driver for `nvmlDeviceGetMemoryInfo_v2` | Only third-party reports. The owner has no such hardware (decision 17), so this stays open after v1 and the README says so |
| Process exit while an NVML call is wedged | `process::exit` runs library atexit handlers; untested |
| `Ctrl-Z` in raw mode | Arrives as a key; behaviour unspecified |
| `jiff` in a container without `/etc/localtime` | Expected to read UTC; untested |
| HashMap lookup cost in the Prometheus scan | Estimated 25 µs per scrape; re-measure in M1 |
| Scrape size and parse time on a live `v0.7.7` | The request histograms add roughly 400 lines to the 772-line capture; re-measure size and parse time in M1 against a `v0.7.7` server, since the owner's own build predates them |
| The default `terminal` look on light themes | Flare's hues have 1.6 to 3.5:1 contrast on white; check readability in M5 and decide whether `flare-light` moves into v1 |
| Flare's `[R]` gating claims for `flare_sleeping` and `process_*`, and "no counter renamed" outside `metrics.rs` | The names in `metrics.rs` were diffed across `v0.6.0`, `v0.7.4`, `v0.7.5`, `a0df39b`, `v0.7.6` and `v0.7.7`; names emitted from other files were not |
| The eventfd leak on NVML init and shutdown | Flare reports it; not reproduced on driver 620.85.02, so `Box::leak` stays as a precaution |
| `cargo install --git` on this layout | Single package with a library and one binary; expected to work |

Settled by checks during the research: the `ESC[;m` quirk under `NO_COLOR` (confirmed, fixed by `force_color_output(true)`), `signal-hook` 0.3 against crossterm's copy (same 0.3.18), ureq proxy and timeout behaviour (as designed), exact `disallowed-methods` paths (work; wildcards do not), `cargo install --path .` (installs one binary).
