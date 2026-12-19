# flare-top design

Flare reference: `NVIDIA/hyperflare-inference` `v0.7.7`.

## 1. Overview

### 1.1 What it is

`flare-top` is a full-screen terminal monitor for one Flare LLM inference server (HTTP metrics) and the NVIDIA GPUs on the same Linux machine (NVML), on x86_64 and aarch64. Its look follows the dashboard Flare draws when `flare run` runs in the foreground: Flare's palette, pill tabs, rounded panels with the live value in the title, braille line plots and a four-line text ledger. It adds a GPU band, GPU and Server pages, a hint bar, a help overlay and explicit failure states.

It only reads: HTTP `GET` requests and NVML read calls. It never changes Flare or a GPU.

Non-goals: several hosts or a cluster; history beyond what is on screen; control of anything; Windows and macOS.

### 1.2 Principles

| Principle | Rule | Enforced by |
|---|---|---|
| Performant | Under 0.5% of one core with one GPU at the default 1 s interval. Blocks when idle, redraws only on change, one `write(2)` per steady frame. | Dirty-flag loop, bounded channel, preallocated series; frame-byte test; `tests/cpu.sh` |
| Pluggable | A panel on an existing page is one file plus one line. A source or page is one module plus one `features.push(..)` in `main`. A metric on an existing source is one `const` plus one list entry. | Open `Metric` consts, `Source` and `Panel` traits, `Page` as data; `tests/extension.rs` compiles the recipes |
| Layered | `model` knows no terminal, HTTP or NVML; `ui` knows no Flare, GPU, HTTP or NVML. Only `gpu/nvml.rs` imports `nvml_wrapper`; only `app/draw.rs` imports `flare::status`. | `tests/layering.rs` |
| Readable | One package (library plus thin binary), `std` threads, one channel, one state owner. No async, no `unsafe`, no macros for control flow. | `unsafe_code = "forbid"`, clippy |
| Honest | Unknown is `—` or a gap, never 0; estimates are marked `≈`; state is a glyph and a word as well as a colour. | Formatter and render tests |
| Read-only | No write path exists. | clippy `disallowed-methods` (every `Device` setter, every non-GET `ureq` call); a grep test on `gpu/nvml.rs` |

### 1.3 Scope

| v1 | Later |
|---|---|
| Overview, GPU and Server pages. `/metrics?format=prometheus`; `/v1/models` for the model name and slot count. NVML via `nvml-wrapper`. `--demo`, `--once`, `--snapshot` (text, ANSI, SVG). Looks: `terminal` (default), `flare`, 16-colour, mono. | A Parallax page over `/health` and `/v1/worker`. A `?format=json` source. A `flare-light` look and OSC 11 background detection. A TOML config file. An alert log. GPM, and throttle bits 0x200 and 0x400. `--once --json`. A watchdog thread. |

---

## 2. Look and feel

### 2.1 The target: Flare's built-in dashboard

Drawn by `helios/src/server/dashboard.rs` on an alternate screen on stderr.

- **Canvas.** Every cell painted `#0D121C` background, `#DDE8F2` foreground.
- **Header.** A bold dark-on-cyan ` FLARE ` chip, ` / HELIOS ` in cyan, `● RUNNING` (active requests above 0) or `● READY` in green, a muted clock (age of the dashboard thread) and a muted `model · host:port`.
- **Tabs.** A muted ` ← → `, the active tab as a cyan chip with dark bold text, the other tabs muted.
- **Overview.** A 2x2 grid of rounded panels with muted borders: PREFILL (cyan), GENERATION (green), VERIFY (purple), and ACCEPTANCE (gold) with DEPTH (cyan) in one plot. The grid splits 50/50; an odd row goes to the top, an odd column to the left. Each title is bold and carries the live value: ` GENERATION  104.0 tok/s `.
- **Plots.** A braille line, no fill, no grid; y from 0 to 1.15 times the visible peak (floor 1.0); x from −120 s to now.
- **Ledger.** Four borderless lines under the grid with uppercase labels and plain integers: line 1 bright (`ACTIVE QUEUED COMPLETE FAILED`), lines 2 to 4 muted (`PREFILL GENERATED REUSED`; `KV TOKENS … cached / … free / … total`; `HOST CACHE …`).
- **Compact mode** below 64 columns or 22 body rows: a label and value list.
- **Timing.** Samples every 500 ms, rates over a 2 s window, 120 s of history.
- **Vocabulary** of Flare's remote monitors (`flare parallax`, `flare orbit dashboard`): `CONNECTING` in cyan, `UNREACHABLE` and `RECONNECTING` in gold, a key-hint footer.

### 2.2 Differences from the target

Kept: Flare's colours for series, states, chrome and chips; the header order (title, state badge, `up` uptime, `model · host:port`); pill tabs; rounded panels with the live value in a bold title; braille lines; the y scale; `−120s … now`; the four ledger lines in Flare's order; the odd-row and odd-column rules; compact mode near 64 columns.

| Change | Reason |
|---|---|
| The terminal's own background; `--theme flare` paints Flare's navy canvas on every cell | Respects the terminal theme. Chips and badges carry their own background, so they read the same on any theme. |
| Title `flare-top` in bold cyan, no ` FLARE ` chip | Never looks like an NVIDIA product. |
| `peak 18.0k` on the top border, `−120s … now` on the bottom border; no y gutter, no axis rows | Reclaims about four rows and six columns per plot for the GPU band. |
| A two-series plot names both series in the title in their colours (`ACCEPTANCE 2.41` gold, `DEPTH 3.00` cyan); in Mono and 16 colours the second series is dashed | A legend box vanishes below about 15 rows; names in the title never rely on colour alone. |
| Header: server uptime (`flare_uptime_seconds`, `up`), local `HH:MM` at the right edge, `flare ● 12 ms · nvml ● 1 ms · every 1.0 s` | Below about 100 columns the health chip and clock drop first and `every 1.0 s` moves to the hint bar; the badge and uptime never drop. |
| Full-width GPU band between the grid and the ledger | GPUs are half of the tool's job. |
| Hint bar and `?` help | Keys are always visible. |
| Red `#F0506E` for failures | Gold means warning; failures need their own colour. |
| Bar tracks are a muted `░` (`#324050` cell backgrounds under `--theme flare`) | No backgrounds outside chips in the terminal look. |
| State is a glyph and a word as well as a colour | Green and gold are close under protanopia. |
| Unknown is `—` or a gap | Unknown acceptance or depth is never plotted as 0. |
| `WEIGHTS ≈…` in the ledger only when the server declares decode weight bytes | It is an estimate, not a hardware counter. |
| PREFILL is the rate of `flare_prefill_tokens_total` | Flare's own PREFILL curve is apportioned from an in-process GPU trace that HTTP does not expose; the counter rate is spikier. |
| Drawn to stdout | Flare uses stderr because its stdout carries server logs. |

### 2.3 Mock-up at 160x48, Overview, one GPU

`flare-top --demo=1 --snapshot 160x48`. Bar tracks are the muted `░` shown here; braille shapes are synthetic. The `WEIGHTS` item appears only when the server declares decode weight bytes.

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

Row map (0-based). Row 0 header, row 1 tabs, rows 2 to 20 top plots (19), rows 21 to 38 bottom plots (18), rows 39 to 42 GPU band (4), rows 43 and 44 ledger lines 1 and 2, rows 45 and 46 the two-line cache ledger, row 47 hint bar.

Colours. No cell has a background except the active tab chip. Row 0: `flare-top` bold cyan; `● RUNNING` green; `up …`, model, address, clock and the health chip muted (its `●` green while healthy). Row 1: `Overview` cyan chip, other tabs and `← →` muted. Borders, `peak …`, `−120s`, `now` muted; titles bold in the terminal's foreground. Lines: PREFILL cyan, GENERATION green, VERIFY purple, ACCEPTANCE gold, DEPTH cyan. GPU bars: UTIL green, MEM purple, PWR cyan, on a muted `░` track. Ledger line 1 bright, the rest muted. Hint bar: keys bright, labels muted.

### 2.4 Mock-up at 80x24, Overview, two GPUs

`flare-top --demo=2 --snapshot 80x24`; the last demo GPU is throttling. The body is 21 rows: plots shrink to 8 and 7 rows, the GPU band is one line per GPU, and the two-line cache ledger (the lowest `keep`) is dropped. The model name is ellipsized, the health chip and clock are dropped, and `every 1.0 s` moves to the hint bar.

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

### 2.5 GPU count

The `GpuBand` panel chooses its height from the GPU count. Every row of the 2 to 8 GPU band ends with one fixed 7-cell status field: the P-state (`P0`) when all is well, otherwise a severity glyph and a short reason (`▲ therm`, `✕ hw`, `✕ hot`).

| GPUs | Overview band | GPU page |
|---|---|---|
| none / NVML absent | One muted line: `GPU unavailable: <reason>   (--no-gpu hides this)` | Not listed |
| 1 | Card, 4 rows: UTIL, MEM, PWR bars and TEMP; a second line with SM clock, P-state, PCIe link, fan, throttle reason | Full detail |
| 2 to 4 | Box, one line per GPU (`n + 2` rows): index, UTIL bar and %, MEM bar and used/total, power, temperature, status field | `GpuList` strip, `[` `]` select, detail for the selection |
| 5 to 8 | Same box, narrower columns (UTIL %, MEM %, W, °C, status); at most 10 rows | Same |
| 9 or more | Box with one summary line: count, mean util, hottest GPU, memory used/total, throttled count (3 rows) | Paged `GpuList` with `↑` `↓`, detail for the selection |

When the planner cannot fit the band it drops it (`keep` 7); the GPUs still appear in compact mode through `summary()`. If `--gpu` matches nothing the band reads `no GPU matches --gpu 7 (available: 0, 1)`.

### 2.6 Pages

Tabs change with `←` `→` `Tab` `Shift-Tab` or `1` to `3`. A page is listed only if one of its panels is visible; Overview is always listed and shows the waiting, unreachable or wrong-server message when nothing is visible yet. A tab label carries the worst severity of its panels (`Server ▲`, `GPU ✕`).

| Page | Panels (order) | Notes |
|---|---|---|
| **Overview** | PREFILL, GENERATION, VERIFY, ACCEPTANCE/DEPTH plots; GPU band; 4 ledger lines | A plot hides only if its metrics were never seen. VERIFY and ACCEPTANCE/DEPTH stay visible (flat) on a non-speculative model (section 3.2). |
| **GPU** | `GpuList` (2 or more GPUs); four plots for the selected GPU (UTIL green, MEM purple, POWER cyan, TEMP gold); `GpuDetail` (clocks current/max, P-state, PCIe current/link-max and RX/TX, NVENC/NVDEC when non-zero, memory-controller busy, reserved memory, decoded throttle reasons); `ProcessTable` | Process table: PID, name, type (C/G), GPU, memory; sorted by GPU memory descending; names starting with `flare` highlighted cyan with `▸`. An unreadable name shows `pid N`; 0 bytes for a live process shows `—`. |
| **Server** | `Requests` (slots bar, counters, parked and rejected requests, HTTP in flight and by API, finish reasons); `Latency` (p50 and p95 over 60 s); `Engine` (busy %, step time); `KvBar` (in use, cached pinned/idle, free; device and host tiers); `PrefixCache` (hit rate plot, reused tok/s); `HostCache`; `Offload` (RAM→GPU plot, disk rates, pools, commands, decoded `last_error`); `Engram` (row-cache hit rate, fill, disk MB/s); `FlareProcess` (CPU %, RSS, open files) | Each hides when its metrics are absent. |

Keys on the GPU and Server pages go to the focused panel (section 2.10).

### 2.7 Palette

The first eight rows are Flare's colours; `#324050` is Flare's dim timeline colour, used for bar tracks under `--theme flare`. The 256-colour and 16-colour columns are explicit values, never computed by downsampling.

| Ink | RGB | 256 | 16-colour | Terminal look (default) | Used for |
|---|---|---|---|---|---|
| Canvas | `#0D121C` | 233 | not painted | not painted; ink on chips and badges | full-screen fill under `--theme flare`; ink on chips |
| Text | `#DDE8F2` | 254 | default fg | default fg | values, titles |
| Muted | `#7E92A6` | 246 | default fg + DIM (never bright-black) | as RGB/256 | borders, labels, units, clock |
| Track | `#324050` | 237 | `░` glyph | muted `░` glyph | bar tracks (cell background under `--theme flare`) |
| Cyan | `#54D6DF` | 80 | cyan | as RGB/256 | title, active tab, PREFILL, DEPTH, process highlight, `◌ CONNECTING` |
| Green | `#91DE8B` | 114 | green | as RGB/256 | `● RUNNING`, GENERATION, UTIL |
| Purple | `#BF9DF5` | 183 | magenta | as RGB/256 | VERIFY, MEM, cached KV, `◌ SLEEPING` |
| Gold | `#F4C470` | 222 | yellow | as RGB/256 | ACCEPTANCE, TEMP line, Notice |
| Alert | `#F0506E` | 204 | red | as RGB/256 | failures, hardware throttle, UNREACHABLE after 10 s |
| Raised | `#161F2E` | 234 | not painted | not painted; the overlay clears its area and draws a border | help overlay background |
| Selected | `#1A2536` | 235 | reverse video | reverse video | selected table row |

**Theme model.** `Hue` is series identity and never changes between panels: Cyan, Green, Purple, Gold. `Role` is state and chrome: Canvas, Raised, Selected, Track, Muted, Text, Accent (cyan), Ok (green), Notice (gold), Alert, Sleep (purple). A `Theme` resolves every role and hue once at start-up into a `[Style; N]` table, so drawing does no colour maths; panels never name an RGB value. Each role has a layer (foreground or background; Canvas, Raised, Selected and Track are backgrounds) and carries DIM or REVERSED only at 16 colours and in Mono. The `Look` resolves into the same table: `Terminal` turns every background role into `Color::Reset` (Selected becomes reverse video, Track a glyph) and Text into the terminal's default foreground.

Rules.
- **Colour is state, not magnitude.** Utilisation is never warm. Warm colours are for temperature, memory and KV pressure, throttling and faults. A plot line never changes colour.
- **Never colour alone.** State is a glyph plus a word: `● RUNNING`, `◌ SLEEPING`, `✕ UNREACHABLE`, `▲` notice, reverse badge for alert. Without a track colour the track is `░`, and the KV split bar uses three glyphs (`█` in use, `▒` cached, `░` free).
- **Muted is for chrome.** 6.55:1 contrast on black, 5.85:1 on Flare's navy, 3.21:1 on white; never for anything the operator must read (errors, values).
- **Badge ink** is `#0D121C` on the badge colour in both looks (10.8:1 on cyan, 11.6:1 on gold, 5.4:1 on alert); black on the colour at 16 colours.

### 2.8 Colour depth, looks, `NO_COLOR`

`detect_depth(env, flags, stdout_is_tty) -> (Depth, why)` is a pure function. First match wins.

| # | Condition | Result |
|---|---|---|
| 1 | `--color truecolor\|256\|16\|never`, then `FLARE_TOP_COLOR` | as given (`never` is Mono) |
| 2 | `NO_COLOR` non-empty | Mono |
| 3 | stdin or stdout not a TTY, `TERM=dumb`, or `TERM` empty | no TUI; print the `--once` report |
| 4 | `COLORTERM` contains `truecolor` or `24bit`, or `TERM` ends `-direct` | TrueColor |
| 5 | `TERM` contains `256color` | Xterm256 |
| 6 | anything else | Ansi16 |

`ssh` and `sudo` drop `COLORTERM`, so the help overlay and `--once --verbose` print the chosen depth and why, and name `FLARE_TOP_COLOR=truecolor` as the override.

- **Looks.** `--theme terminal|flare` (or `FLARE_TOP_THEME`) picks the look; depth decides how it is drawn. `terminal` never paints the background: text and titles use the terminal's foreground; series, states, chrome and chips use Flare's colours (RGB at TrueColor, the 256 column at Xterm256, the theme's ANSI colours at Ansi16). `flare` paints Flare's navy canvas on every cell; it needs TrueColor or Xterm256 and falls back to `terminal` at Ansi16. Mono gives bold, dim and reverse only, whatever the look.
- **Light terminals.** Text is the terminal's own foreground and Muted keeps 3.21:1 on white, but Flare's hues have only 1.6 to 3.5:1 on white, so plot lines and accents are faint. `--theme flare` brings its own background; `--color 16` uses the theme's own ANSI colours.
- **Mono.** Hierarchy comes from bold, dim, reverse and glyphs. Badges are reverse video, Alert is reverse plus bold, tracks are `░`, nothing is painted.
- **crossterm quirk.** Under `NO_COLOR`, crossterm 0.29 emits an empty-parameter reset `ESC[;m` that cancels bold and reverse whenever the colour changes between adjacent cells. flare-top calls `crossterm::style::force_color_output(true)` at start-up and resolves Mono to `Color::Reset` plus modifiers itself. crossterm memoizes the `NO_COLOR` check per process, so its byte test runs a child process per case. crossterm writes ANSI-16 colours as `38;5;N`.
- **Glyphs.** Braille, `─│╭╮╰╯`, `█▏▎▍▌▋▊▉░▒`, `●◌✕▲▸←→·—−°`. No emoji, no Nerd Font. `●`, `█`, `─`, `←` are East-Asian ambiguous width. `Glyphs` carries a charset (detected from `TERM=linux` and non-UTF-8 locales, shown in the diagnostics); the ASCII table, `--ascii` and block plots are for terminals without braille, such as the Linux console.

### 2.9 Numbers and typography

- Labels are short uppercase muted words, values bright, units dim. Bold only on panel titles, the headline value, the active tab and badges.
- Rates and gauges use three significant digits, right-aligned in a 5-cell field. Round to three significant digits first, then choose the tier: 9.996 prints `10.0`, 99.96 prints `100`, 999.6 prints `1.00k`, 9996 prints `10.0k`.

| Range (after rounding) | Format | Example |
|---|---|---|
| below 0.005 | `0` | `0` |
| below 10 | 2 decimals | `1.24` |
| below 100 | 1 decimal | `12.4` |
| below 1000 | integer | `812` |
| below 10k | `x.xxk` | `1.24k` |
| below 100k | `xx.xk` | `12.4k` |
| 100k and up | `xxxk`, then `M` | `812k`, `9.81M` |

- Ledger counts are exact integers. Memory is IEC (`KiB`, `MiB`, `GiB`, switching at 1024); rates are SI (`KB/s`, `MB/s`, `GB/s`, switching at 1000; PCIe shows MB/s below 1 GB/s), always with the unit. Temperature `71°C`, power `61/70 W`, latency `420 ms` or `1.24 s`, uptime `HH:MM:SS` (hours not wrapped) or `2d 04:12` after a day.
- `—` means the metric exists but is undefined (a zero denominator, the first interval). A panel whose metric was never seen is hidden. `≈` marks an estimate.
- Ledger lines are lists of whole items ordered by importance; items that do not fit are dropped whole.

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

Mouse capture is off so text selection works. Key-release events are ignored. No keyboard-enhancement query is sent (it can block on terminals that do not answer). Dispatch order: global keys (quit, help, page, pause, reset), then `[` `]`, then the focused panel's `on_key`. The GPU page focuses the process table, or the GPU list when there are 9 or more GPUs.

**Hint bar** (last row): bright keys, muted labels, from the global keys plus the current page's `Panel::keys()`. The right side shows `every 1.0 s` when the header chip is dropped, and `skipped N lines · <last error>` only when there is something to say.

**Help overlay** (`?`): the keys; a legend (state glyphs, what each colour means, `≈`, `—`, severity rules, that PCIe RX/TX is a 20 ms sample and memory is `used`); and a diagnostics block (colour depth and why, charset, terminal size, URL and interval, NVML and driver versions, skipped-line count, last error per source). `--once --verbose` prints the diagnostics block without a terminal. Any URL in it has its user and password removed.

### 2.11 States

Header badge, in precedence order:

| State | Rule | Badge |
|---|---|---|
| CONNECTING | no Flare sample yet | `◌ CONNECTING`, cyan |
| UNREACHABLE | last Flare poll failed | `✕ UNREACHABLE 7s`, gold; Alert red after 10 s |
| SLEEPING | `flare_sleeping == 1` | `◌ SLEEPING`, purple; rate figures show `—` |
| RUNNING | `flare_active_requests > 0` | `● RUNNING`, green |
| READY | otherwise | `● READY`, green |

The sleep level (L1 or L2) is not in the Prometheus text, so `SLEEPING` carries no level.

Extra chips: `slow 1.4 s` (poll latency above the interval; not an error), `PAUSED` (reverse gold), `↻ restarted` (10 s after a restart), `✕ 1 alert` (any panel at Alert).

| Situation | Behaviour |
|---|---|
| Flare refused, reset or timed out | Badge as above. Flare panels keep their last values, dimmed; plots end with a gap. Footer: `cannot reach http://127.0.0.1:8000/metrics: connection refused. Is Flare running? Use --url or FLARE_TOP_URL.` GPU panels stay live. Retry every interval. |
| `/metrics` returns 404 or HTML, or no known metric | `http://HOST:PORT/metrics returned 404: this does not look like a Flare server.` |
| 401 on `/v1/models` | No model name and no slot total (slots fall back to active + free, marked `≈`); the header shows the address. Not an error. |
| Metric absent | Panel hidden, or `—` for a single figure. Never 0. |
| Malformed lines | Skipped and counted; the hint bar shows `skipped 3 lines`. |
| Stale | After `max(3 s, 3 x interval)` a panel's text goes muted and its top-right label reads `stale 7s`. |
| No data | After `max(10 s, 5 x interval)` figures read `—`. |
| NVML missing | One muted line in the band: `GPU unavailable: libnvidia-ml.so.1 not found (no NVIDIA driver, or a container without NVIDIA_DRIVER_CAPABILITIES=utility)   (--no-gpu hides this)`. |
| A GPU stops answering | Its fields show `—`; stale rules apply. `GPU 1 lost` when NVML reports it lost. |
| Terminal too small | Rows drop by priority, then the compact list. 1x1 and 0x0 never panic. |
| First 100 ms | Header and tabs paint at once; the body reads `waiting for first sample…`; the band reads `probing GPUs…`. |
| Idle server | Flat baseline plots and zeros. |

**Severity.** `Panel::severity(&self, cx)` is pure: Quiet, Notice (gold `▲`), Alert (red, reverse badge). Debounce state lives in the `Store`: a feature registers `Alarm { name, level, over, raise_after, hold, test }`; the `Store` evaluates each alarm once per instance of its `over` metric after every ingest and panels read `store.active(name, &instance)`. The app takes the worst severity per page for the tab markers and the header chip.

| Level | Rule | Debounce |
|---|---|---|
| Alert | UNREACHABLE over 10 s | raise 2 samples, hold 5 s |
| Alert | hardware throttle bits 0x8 slowdown, 0x40 thermal, 0x80 power brake | raise 2, hold 5 s |
| Alert | `flare_async_transfer_last_error` 9, 10 or 11 (fatal channel faults); the code is latched until Flare restarts, so it clears only when the boot id changes | raise 2, no hold |
| Alert | GPU temperature at or above its slowdown threshold | raise 2, hold 5 s |
| Alert | GPU memory at 97% or more; Δ`flare_requests_failed_total` or Δ`flare_async_transfer_rejected_cmds_total` above 0 in 60 s | none |
| Notice | software thermal 0x20; temperature within 10°C of slowdown; GPU memory or KV at 90% or more; Δ`flare_preemptions_total`, Δ`flare_requests_cancelled_total`, Δ`flare_admission_rejections_total` or Δ`flare_async_transfer_canceled_cmds_total` above 0 in 60 s; a non-zero `last_error` other than 9 to 11 (`latched since start`); queue above 0 with 0 free slots for 10 s; stale data; restart | none |
| Quiet | idle, software power cap 0x4 under load, sleeping, utilisation, hit rates, cumulative totals | n/a |

A non-zero throttle mask does not mean throttled: an idle GPU reads 0x400. Cumulative totals are never coloured, only deltas in the window; the lifetime total sits beside the figure in muted text (`since start 3`). `flare_async_transfer_last_error` only ever stores non-zero codes, so recency comes from the command counters, not from the code.

### 2.12 Panel chrome and plots

`PanelFrame` draws chrome once for every panel: rounded muted border, bold title with the live value, `peak …` top-right (or `stale 7s`), `−120s … now` on the bottom border (plots only), muted body when stale. It returns the inner `Rect`.

The plot widget is flare-top's own braille renderer, not ratatui's `Chart`:
- **Time mapping.** x is proportional to time over `[now − 120 s, now]`, not to the sample index, so a pause does not distort the axis. Each dot column is a time bucket (0.77 s at 160x48, 1.7 s at 80x24) holding the bucket's maximum, so peaks survive. Adjacent non-empty buckets are joined by a straight segment; an empty bucket or a NaN breaks the line. Pure function `plot_points(series, width_dots, now)`.
- y range `0 .. max(peak, floor) x 1.15`, `floor` 1.0 by default.
- Up to two series per plot; the title is built from the metrics' labels and units, so ` PREFILL  62.9 tok/s ` and ` ACCEPTANCE  2.41 / DEPTH 3.00 ` need no per-panel code. In Mono and 16 colours the second series is drawn on every other dot column.
- `Meter` draws eighth-block bars on the track; `SplitBar` draws KV in use / cached / free.

---

## 3. Data

### 3.1 Endpoints and transport

| Call | When | Used for | Notes |
|---|---|---|---|
| `GET /metrics?format=prometheus` | every interval | everything in section 3.2 | Always send `?format=`: without it the `Accept` header decides, and a bad value is a 400. About 50 KB and 770 lines; `v0.7.7`'s request histograms add roughly 400 lines; up to about 120 KB for wide-draft models. Unauthenticated. |
| `GET /v1/models` | first success, after any failure, and when the boot id changes | model name `data[0].root`, else `data[0].id`; `data[0].flare.max_concurrency` (exact request-slot total); `max_model_len` | Behind Flare's auth layer (only `/health`, `/metrics` and `/v1/worker` are outside it). `Authorization: Bearer` from `FLARE_TOP_API_KEY` only, sent only to `/v1/*`. A 401 means no name and no slot total, not retried until the next failure or boot-id change. Several cards are joined with ` + `. |
| `/health`, `/v1/worker`, `/metrics?format=json` | not in v1 | later plug-ins | `flare_sleeping` and `flare_async_transfer_last_error` carry the actionable states. |

**Prometheus text, not JSON.** The text carries what the JSON snapshot lacks: uptime, boot id, free and retiring slots, HTTP in-flight, offload, engram and process metrics. Deserialising the JSON into Flare's struct turns absent fields into 0. The JSON (1.6 KB) can be a separate `Source` later.

**Transport.** One keep-alive `ureq` agent per source thread, plain HTTP/1.1 (Flare serves `http1` only, no compression). Global timeout 2 s, connect timeout 750 ms, `.proxy(None)` so loopback never goes through `$http_proxy`, `http_status_as_error(false)` so flare-top classifies statuses itself, body capped at 4 MiB in a reused buffer. URL handling is in section 7.1. Default `http://127.0.0.1:8000`.

**Timeout and cadence.** Flare serves HTTP on two tokio worker threads shared with streaming, so a timeout equal to the interval would show UNREACHABLE whenever it is merely busy. Each source polls sequentially; the next poll starts at the previous start plus the interval (fixed delay, no catch-up burst). Latency above the interval shows `slow 1.4 s`; UNREACHABLE appears only on error or timeout. Retry every interval, no backoff.

**Safe to leave running.** `/metrics`, `/health` and `/v1/models` never touch Flare's activity timer, so polling never wakes a sleeping server or resets its idle-sleep timer.

**Capability by presence.** Flare has no version endpoint, build-info metric or version header; capability is detected by metric presence, and a panel hides when its metrics are missing. Release gating: async-transfer metrics from `v0.6.0`; device and host KV page gauges from `v0.7.4`; `flare_swapped_requests`, `flare_requests_finished_total`, `flare_kv_cache_usage_ratio`, `flare_request_kv_pages`, `flare_reserved_kv_pages` and `flare_speculative_draft_tokens` from `v0.7.5`; the request histograms, `flare_admission_rejections_total{reason}` and `flare_parked_requests` from `v0.7.7`.

### 3.2 Flare figures

Names are the Prometheus series; `Σ` is a sum over labels; "rate" is per second over the rate window. Each row is a `Metric` const in `flare/metrics.rs` whose id is the Prometheus name. Every figure is optional.

**Header and state**

| Figure | Series | Notes |
|---|---|---|
| State badge | `flare_active_requests`, `flare_sleeping`, source health | section 2.11 |
| Uptime | `flare_uptime_seconds` | whole seconds since the HTTP listener started |
| Boot id (not shown) | `process_start_time_seconds` | restart detection (section 3.5) |
| Model | `/v1/models` | section 3.1 |

**Overview**

| Panel figure | Series | Derivation |
|---|---|---|
| PREFILL tok/s | `flare_prefill_tokens_total` | counter rate |
| GENERATION tok/s | `flare_generated_tokens_total` | counter rate |
| VERIFY steps/s | `flare_speculative_rounds_total{batch,width}` | Σ then rate. The family is absent before the first speculative round and on a non-speculative model; the scanner reports a total of 0 when `flare_speculative_draft_tokens` (always emitted) is present and the family is not. Visible when that gauge or any rounds series has been seen. |
| ACCEPTANCE (drafts per round) | `flare_accepted_draft_tokens_total`, `flare_draft_request_rounds_total` | Δ accepted ÷ Δ rounds |
| DEPTH (drafts per step) | `flare_verification_draft_tokens_total`, `flare_verification_request_rounds_total` | Δ drafts ÷ Δ rounds |
| Ledger 1 | `flare_active_requests`, `flare_pending_requests`, `flare_free_request_slots`, `flare_requests_completed_total`, `flare_requests_failed_total`, `flare_first_response_median_seconds` | gauges; totals as exact integers; `1ST RESP 0.42 s` (60 s median) when present; the median disappears after 60 s idle |
| Ledger 2 | `flare_prefill_tokens_total`, `flare_generated_tokens_total`, `flare_cache_reused_tokens_total`; WEIGHTS | totals; weights `≈`, omitted when `flare_decode_weight_bytes` is 0 |
| Ledger 3 | `flare_cached_kv_tokens`, `flare_free_kv_tokens`, `flare_total_kv_tokens` | gauges |
| Ledger 4 | `flare_host_cache_hits_total`, `flare_host_cache_reused_tokens_total`, `flare_host_cache_memory_records`, `flare_host_cache_disk_records`, `flare_host_cache_bytes_out_total`, `flare_host_cache_bytes_in_total` | totals; bytes as GiB |

**Server page**

| Panel | Series |
|---|---|
| Requests | `flare_active_requests`, `flare_pending_requests`, `flare_free_request_slots`, `flare_parked_requests` (waiting for readmission), `flare_swapped_requests` (its KV-preempted subset), `flare_retiring_request_slots`; `flare_admission_rejections_total{reason}` (`http_slots`, `generation_capacity`, `request_queue`; read as labels, shown as the 60 s delta per reason); `flare_requests_admitted_total`, `_completed_`, `_failed_`, `_cancelled_total`; `flare_preemptions_total`; `flare_requests_finished_total{finish_reason}`; `flare_http_inflight_requests`, `flare_http_request_capacity`, `flare_http_requests_total{api}`; `flare_generated_tokens_last_minute`; `flare_first_response_median_seconds`, `_samples`. Slots bar total: `max_concurrency` from `/v1/models`, else active + free marked `≈`. |
| Latency | Histograms (`_bucket{le}`, `_sum`, `_count`): `flare_time_to_first_token_seconds` (scheduler arrival to first generated token), `flare_inter_token_latency_seconds` (one observation per committing step after the first), `flare_time_per_output_token_seconds` (decode time ÷ tokens after the first), `flare_request_e2e_seconds` (admission to completed response), `flare_request_queue_seconds`. Observed once per completed request; fixed buckets from 1 ms to 2560 s for request times and 1 ms to 2.5 s for token times. Shown as p50 and p95 over the last 60 s plus the number of requests completed in that window, titled `LATENCY  p50 / p95 · 60 s`. |
| Engine | `flare_scheduler_execution_nanoseconds_total{reason}`, `flare_scheduler_executions_total{reason}`. Busy = rate of Σ ns ÷ 1e9 as a percentage clamped to 100; step = ΔΣ ns ÷ ΔΣ executions, in ms. |
| KvBar | `flare_total_kv_tokens`, `flare_free_kv_tokens`, `flare_cached_kv_tokens`; `flare_request_kv_pages`, `flare_reserved_kv_pages`, `flare_total_kv_pages`; `flare_cached_kv_pages_pinned` (not reclaimable) and `_idle` (reclaimable); `flare_device_kv_pages`, `flare_free_device_kv_pages`, `flare_host_kv_pages`, `flare_free_host_kv_pages`, `flare_kv_page_tokens` (host tier shown when `flare_host_kv_pages` is above 0); `flare_kv_cache_usage_ratio` |
| PrefixCache | `flare_cache_lookups_total`, `flare_cache_hits_total`, `flare_cache_reused_tokens_total` |
| HostCache | throughput is the rate of `flare_host_cache_bytes_in_total` and `_bytes_out_total`; `flare_host_cache_memory_bytes`, `flare_host_cache_disk_bytes`; hit rate `flare_host_cache_hits_total` ÷ `flare_host_cache_lookups_total`; `flare_host_cache_store_failed_total`, `flare_host_cache_fetch_failed_total` (Notice on a delta). `flare_host_cache_{in,out}bound_bytes_per_second` are link-speed estimates, not throughput; if shown they are labelled `est. link speed`. |
| Offload (per `{channel,rank}`, summed) | `flare_async_transfer_bytes_host_to_dev_total` (RAM→GPU, plotted), `_bytes_disk_to_host_total`, `_bytes_disk_to_dev_total`; `flare_async_transfer_device_pool_bytes`, `_host_pool_bytes`; `flare_async_transfer_submitted_cmds_total`, `_completed_`, `_rejected_`, `_canceled_cmds_total`; `flare_async_transfer_last_error` (max) |
| Engram | `flare_engram_row_cache_hits_total`, `_misses_total`, `_bytes`, `_resident_rows`, `_capacity_rows`; `flare_engram_disk_bytes_total`; `flare_engram_gather_outcomes_total{outcome}` |
| FlareProcess | `process_cpu_seconds_total` (rate x 100 = CPU %, 100% is one core), `process_resident_memory_bytes`, `process_open_fds` |

`flare_async_transfer_last_error` codes: 0 ok, 1 invalid opcode, 2 invalid priority, 3 extent out of range, 4 completion slot out of range, 5 unaligned, 6 host range out of bounds, 7 device range out of bounds, 8 length mismatch, 9 I/O failure, 10 CUDA failure, 11 ring overrun, 12 invalid signal value. 9, 10 and 11 are fatal channel faults. The value holds the most recent non-zero code until the process restarts.

### 3.3 GPU figures

NVML is reached only through `nvml-wrapper` 0.13. Missing readings are `None`, never 0.

| Figure | `nvml-wrapper` call | Tier |
|---|---|---|
| Name, UUID, PCI bus id | `Device::name`, `uuid`, `pci_info` (not supported on integrated GPUs) | static |
| GPU utilisation % | `utilization_rates().gpu` | fast |
| Memory-controller busy % | `utilization_rates().memory` (busy time, not bandwidth; labelled `mem busy`) | fast |
| Memory used / total / reserved | `memory_info()`: `used` (what `nvidia-smi` shows), `total`, `reserved` (detail only) | fast |
| Power draw, enforced limit | `power_usage()`, `enforced_power_limit()` (mW) | fast |
| Temperature; slowdown threshold | `temperature(Gpu)`; `temperature_threshold(Slowdown)` | fast; static |
| SM and memory clock | `clock_info(SM)`, `clock_info(Memory)` | fast |
| Max clocks | `max_clock_info(..)` | static |
| P-state | `performance_state()` | fast |
| Throttle reasons | `current_throttle_reasons()` bitmask, decoded in `gpu/throttle.rs` | fast |
| PCIe link, current | `current_pcie_link_gen()`, `current_pcie_link_width()` | fast |
| PCIe link, maximum | `max_pcie_link_gen()`, `max_pcie_link_width()` (labelled `link max`) | static |
| PCIe RX/TX | `pcie_throughput(Receive\|Send)`: a 20 ms sample every 2 s, shown as `now`, never plotted | own `PcieSource` |
| NVENC/NVDEC % | `encoder_utilization()`, `decoder_utilization()` (shown when non-zero) | fast |
| Fan % | `fan_speed(0)` gated by `num_fans()` | medium, every fifth round |
| Processes | `running_compute_processes()`, `running_graphics_processes()`, `mps_running_compute_processes()`; names from `/proc/<pid>/comm` | medium, 2 s |
| Versions (diagnostics) | `sys_driver_version()`, `sys_nvml_version()` | once |
| Unified memory | `/proc/meminfo` `MemTotal`, `MemAvailable`, clamped by cgroup v2 `memory.max` and `memory.current` (`gpu/unified.rs`) | fast, integrated GPUs only |

Rules.
- **Keys.** GPUs are keyed by UUID and shown by NVML index. Handles are re-resolved by UUID on every poll. `--gpu` accepts an index, a UUID prefix or a PCI bus id.
- **Throttle decode** (raw bits): Alert 0x8 hardware slowdown, 0x40 hardware thermal, 0x80 hardware power brake; Notice 0x20 software thermal; Quiet 0x1 idle, 0x2 application clocks, 0x4 software power cap, 0x10 sync boost, 0x100 display clock. Bits 0x200 (board limit) and 0x400 (reliability) need a raw-call shim with `unsafe` and are not shown.
- **Integrated GPUs** (GB10, Tegra). A GPU is integrated only when `memory_info()` returns `NotSupported`, `total == 0` or `total == u64::MAX`; any other error means `memory unavailable: <reason>`. An integrated GPU's card is tagged `unified`, reads memory from `gpu/unified.rs` (clamped by the cgroup limit, since raw `/proc/meminfo` over-reports in a memory-limited container) and hides the PCIe row.
- **Driver floor.** `nvml-wrapper` 0.13 calls `nvmlDeviceGetMemoryInfo_v2` only; a driver without it gives `FailedToLoadSymbol`, shown as `memory unavailable`.
- **Idle PCIe link downshifts** to Gen1: show `current / link max` and never alarm on it.
- **Containers.** NVML may return host-namespace PIDs, so `/proc/<pid>/comm` fails: show `pid N`. A live process with 0 bytes shows `—`. The library is present only when `NVIDIA_DRIVER_CAPABILITIES` includes `utility`.

### 3.4 Parsing

The Prometheus scanner is hand-written, scans line by line and allocates only its result.
- Skip blank and `#` lines. Take the name up to `{` or space and look it up in a `HashMap<&str, &Metric>` built once from the source's `metrics()` slice. Unknown names are ignored.
- **Kind and aggregation come from the `Metric`**, not from `# TYPE` or the `_total` suffix (some Flare families are untyped; `flare_host_cache_slots_total` is a gauge). `Agg` is `One`, `Sum` (all label sets), `Max` (`flare_async_transfer_last_error`), `ByLabel("api")` for per-instance values, or `Buckets` for a histogram.
- **Histograms.** A `_bucket` family declared `Agg::Buckets` folds by `le` into one cumulative vector per scrape: `le` parsed as a number, `+Inf` last, the vector checked to be non-decreasing (otherwise that histogram is dropped as malformed). `_sum` and `_count` are ordinary counters.
- **`One`, `Sum` and `Max` fold in the scanner with O(1) state and no cap**, since a wide speculative model can emit more than 64 `{batch,width}` series. Only `ByLabel` stores instances, capped at 64 per metric; beyond that the panel says `+N more`.
- Label values: `\\`, `\"`, `\n` escapes and `}` inside quotes. A trailing timestamp is ignored. `NaN` and `±Inf` are unknown.
- Flare repeats some families out of group (`packed_records_total`); the scanner is name-keyed and does not rely on grouping.
- Label value sets are never hard-coded.
- Every non-comment line is matched, unknown or malformed (no parsable name or value). Counts are kept and shown as `skipped N lines`.

### 3.5 Derived figures

| Figure | Formula | Unknown when |
|---|---|---|
| Counter rate | `(total − baseline.total) / (t − baseline.t)`; baseline is the oldest sample within `W x 1.25` of the newest, `W = max(2 s, 2 x interval)` | first sample after start or a gap |
| Acceptance | `Δaccepted_draft_tokens / Δdraft_request_rounds` | `Δrounds == 0` |
| Depth | `Δverification_draft_tokens / Δverification_request_rounds` (counts zero-draft rounds, so a non-speculative stream reads 0.00) | `Δrounds == 0` |
| Weight bandwidth | `verify steps/s x flare_decode_weight_bytes / 1e9` GB/s, marked `≈` | `decode_weight_bytes == 0` or no rate |
| Prefix hit rate | `Δcache_hits / Δcache_lookups` | `Δlookups == 0` |
| Host cache hit rate | `Δhost_cache_hits / Δhost_cache_lookups` | `Δlookups == 0` |
| Engram hit rate | `Δhits / (Δhits + Δmisses)` | denominator 0 |
| KV in use | `(request_kv_pages + reserved_kv_pages) / total_kv_pages` when present, else `flare_kv_cache_usage_ratio`, else `total − cached − free` marked `≈` | `total` absent |
| Engine busy | `rate(Σ scheduler_execution_nanoseconds_total) / 1e9`, clamped to 1 | no rate |
| Step time | `ΔΣ execution ns / ΔΣ executions`, in ms | `Δexecutions == 0` |
| Failures per minute | `Δfailed x 60 / Δt` | no rate |
| Flare CPU % | `Δprocess_cpu_seconds_total / Δt x 100` | no rate |
| Host cache GB/s | rate of `flare_host_cache_bytes_in_total` and `_out_total` | no rate |
| Latency p50, p95 | `histogram_quantile` over the 60 s delta of the cumulative buckets: the first bucket whose delta count reaches `q x Δcount`, linearly interpolated between its lower bound (0 for the first bucket) and its upper bound; a quantile in the `+Inf` bucket reads as the highest finite bound. The help overlay says these are bucket estimates. | `Δcount == 0` in the window, or a bucket regressed |

An unknown derived value is `None`: the figure prints `—` and the plot leaves a gap.

**Restart.** A restart of the Flare source is any of: `process_start_time_seconds` moved forward by more than 5 s, `flare_uptime_seconds` decreased, or a raw per-instance counter went backwards. The start time follows the wall clock (boot time plus start ticks), so an NTP step or VM resume moves it while the process runs; hence the 5 s tolerance. Regression is checked on raw per-instance values, never on a `Sum`. `FlareSource` folds the first two rules into `Batch::boot_id`; the `Store` detects counter regression generically. On restart the `Store` clears that source's rate baselines, appends a NaN gap to its series, and the header shows `↻ restarted` for 10 s. History is kept; `r` clears it. Rates are never negative.

**Gaps.** A silence longer than `max(10 s, 5 x interval)` restarts the baseline, so no rate averages across the hole.

**Pause.** `Space` drops incoming samples and freezes `Store::now`; sources keep polling. On resume the `Store` appends a NaN gap and clears baselines, and staleness is measured from the resume time.

**Timestamps.** The runner stamps each sample at the midpoint of its request (`t0 + latency / 2`). Sources never read a clock, so tests inject time. The one wall-clock read is the header's local time, behind a `Clock` parameter.

**Counters are `f64`**, exact up to 2^53.

### 3.6 NVML cadence

| Tier | Period | Calls |
|---|---|---|
| Static | once, on the GPU thread | name, UUID, bus id, max clocks, power constraints, slowdown threshold, link maxima, versions; the integrated-GPU check |
| Fast | every interval | utilisation, memory, power, enforced limit, temperature, SM and memory clock, P-state, throttle mask, current link, encoder, decoder |
| Medium | 2 s | compute, graphics and MPS process lists merged by PID keeping the larger memory figure; `/proc/<pid>/comm`; `fan_speed` every fifth round |
| PCIe | own `Source` and thread, `max(2 s, interval)` | `pcie_throughput` RX and TX (about 21 ms wall per call) |

GPUs are polled one after another. The slow PCIe calls never share a thread with the fast tier.

**Session.** `nvml-wrapper` loads `libnvidia-ml.so.1` at run time, so the binary starts without a driver. One `Session` shared by both GPU sources owns the `Nvml` handle; it is leaked with `Box::leak` and `nvmlShutdown` is never called (each init/shutdown cycle can leak an eventfd, and `Drop for Nvml` unloads the library). Absence is classified as `NoLibrary`, `NoDriver` (no `/proc/driver/nvidia`), `LibraryMissingInContainer`, `InitFailed`, `NoDevices` or `Lost`, each with a one-line hint. Retry: no library or driver every 30 s; init failures 30 s doubling to 300 s; a lost GPU at 1 s, 5 s, then 30 s.

**Per-field errors.** C codes 23 to 30 arrive as `UnexpectedVariant(code)`; a symbol missing on an old driver is `FailedToLoadSymbol(String)`. Permanent and cached per field: `NotSupported | FunctionNotFound | FailedToLoadSymbol(_) | UnexpectedVariant(24 | 26)`. Retried next tick: `NotFound | Timeout | InUse | UnexpectedVariant(27)`. Anything else shows `—`, with its reason in the diagnostics, and is retried.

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

- **One owner of state.** The UI thread owns the `Store`. No locks, no `Arc` on the hot path, no async runtime. Sources send owned `Batch`es.
- **Bounded memory.** The channel holds 64 messages; sources `try_send` and drop on full. A dropped sample cannot bias a rate because every sample carries its own timestamp and exact totals. `Unavailable` (a source's last message) uses blocking `send`; input and signal threads block on `send` so keys are never lost.
- **No joins.** `event::read()` cannot be cancelled and NVML calls can hang, so exit never waits for threads.
- **Same objects everywhere.** `--once`, `--snapshot` and tests call `poll()` synchronously; `--demo` swaps the data for synthetic.

### 4.2 Source tree

One Cargo package: a library plus a thin binary, so integration tests link the modules. Layers are top-level modules, protected by a test rather than crate boundaries. The data-model module is `model`, not `core`, which would shadow the `core` crate.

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
```

### 4.3 Core types

```rust
// model/metric.rs
#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum Kind { Gauge, Counter }   // Counter series hold per-second rates; raw totals are kept beside them
#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum Agg  { One, Sum, Max, ByLabel(&'static str), Buckets }   // how a labelled Prometheus family folds; Buckets: a `_bucket{le}` family
#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum Unit { Count, Percent, Ratio, Bytes, BytesPerSec, TokensPerSec, PerSec,
                                                           Watts, Celsius, Megahertz, Seconds }

/// One `pub const` per figure. A panel names the const, never a string: a typo is a compile error.
/// Identity is `id` (the Store keys by it), not the address. A `&CONST` is promoted to `&'static`, so
/// `&[&A, &B]` can be returned from `Source::metrics()`; a reference to a `static` cannot.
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

`Buckets` metrics are the one place the `Store` keeps raw totals over time: the cumulative bucket vectors of the last 60 s (`QUANTILE_WINDOW`; about 10 KB per histogram at 1 s), under the same restart and gap rules as counters. `Window::quantile` reads them; every other `Window` method uses the rate window.

Series are `VecDeque<(Instant, f64)>`, bounded by age (120 s), not point count. NaN is a gap. The `Store` keys by `(id, Instance)`; metric ids are unique.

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

`PlotPanel::new(series, place)` takes the metrics to draw; `.for_selected_gpu()` makes it read `ui.gpu_selected` instead of `Instance::Whole`, so the four GPU-page plots use the generic panel. `needs_facts` lists the `TypeId`s of the facts a panel reads.

**Layout engine** (`ui/layout.rs::plan`, pure):
1. Take the visible panels of the page in `order`.
2. Pair consecutive `Half` panels into one row; a `Half` panel without a partner takes the full width. In compact mode every panel is `Full`.
3. A row's `keep` is the highest `keep` among its panels. While the rows do not fit, drop the row with the lowest `keep` (ties drop the lower row first). It never refuses to draw.
4. Share leftover rows equally among `Fill` rows; the odd row goes to the top. An odd width gives the extra column to the left.

| Overview panel | Width | Rows | `keep` |
|---|---|---|---|
| PREFILL | Half | Fill(7) | 8 |
| GENERATION | Half | Fill(7) | 9 |
| VERIFY | Half | Fill(7) | 5 |
| ACCEPTANCE/DEPTH | Half | Fill(7) | 5 |
| GPU band | Full | Fixed(1 to 10) | 7 |
| Ledger 1 (requests) | Full | Fixed(1) | 9 |
| Ledger 2 (totals, weights) | Full | Fixed(1) | 6 |
| Ledger 3 and 4 (KV tokens, host cache) | Full | Fixed(2) | 3 |

At 160x48 the rows are 19, 18, 4, 1, 1, 2. At 80x24 (body 21 rows, two GPUs) the cache ledger drops and the plots get 8 and 7 rows; at 80x20 the VERIFY row drops too; at 64x22 two plots remain with 13 rows each, plus the band and two ledger lines.

**Compact mode** is `width < 64 || body height < 12` (the body excludes header, tab bar and hint bar; 12 is one plot row of 7, a one-GPU card of 4 and the first ledger line). It prints the page's visible panels' `summary()` lines in descending `keep` order and ends with a hint that the window is too small for plots.

**Theme** (`ui/theme.rs`):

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

**GPU data model** (`gpu/mod.rs`). `nvml.rs` produces plain structs; `publish(&GpuFrame, &mut Batch)` turns them into metrics and facts. `GpuBackend` is the only seam between the schedule and the vendor library, and `--demo` runs the production `GpuSource` over a `DemoBackend`:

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

`GpuSource<B>` owns the cadence (section 3.6); the PCIe lane is the same type with `Tier::Pcie` and a 2 s period.

### 4.5 Main loop and output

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

`Msg` is `Source(SourceEvent) | Key(KeyEvent) | Resize(u16, u16) | Quit`. The runner is generic over `M: From<SourceEvent>`, so `model` does not know `Msg`. While paused, `update` drops `Source` messages. The UI thread does no I/O besides drawing.

**Output.** `FrameWriter` wraps stdout in a `BufWriter` of at least 64 KiB, resized to width x height x 40 bytes on a resize; it emits `CSI ? 2026 h` on the first write after a flush and `CSI ? 2026 l` just before `flush`, so a steady frame is one `write(2)` inside a synchronized update. Terminals without mode 2026 ignore it, and the single write prevents tearing there. Nothing prints while the TUI is up: clippy `print_stdout` and `print_stderr` warn everywhere except `once.rs`, `cli.rs`, `snapshot.rs` and the exit path.

### 4.6 Recipes

Each recipe is the whole change; `tests/extension.rs` compiles recipes B and C against the real traits.

**A. A new plot on a metric Flare already exposes.**

```rust
// flare/metrics.rs: the const, and one entry in the list FlareSource scans for
pub const EVICTIONS: Metric = Metric::counter("flare_snapshot_evictions_total", "EVICTIONS", Unit::PerSec);
pub const ALL: &[&Metric] = &[ /* … */ &EVICTIONS ];
// flare/mod.rs, inside feature()
Box::new(PlotPanel::new(&[(&EVICTIONS, Hue::Gold)], Place::half(Page::SERVER, 90, 3))),
```

The Prometheus name is the const's id. Add `.summed()` to the const if the series carries labels.

**B. A new source and a panel for it** (host memory).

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

**D. A derived figure**: `Derived { out: &HIT_RATE, needs: &[&HITS, &LOOKUPS], calc: |w| w.ratio(&HITS, &LOOKUPS) }` in the feature; a `PlotPanel` can plot it.

**E. A page**: `pub const CACHE: Page = Page { id: "cache", title: "Cache", order: 3 };` and panels placed on it. The tab appears, in `order`, when one of its panels is visible.

**F. An alarm**: `Alarm { name, level, over, raise_after, hold, test }` in the feature; panels read `store.active(name, &instance)`.

**G. A look**: a `Palette` constant.

Registration is an explicit `Vec<Feature>` in `main`. No dynamic plug-ins (inventory, linkme, dylibs, WASM): a plug-in crate the binary never references would silently register nothing. A later `ExecSource` reading JSON lines from a child process would implement the same `Source` trait.

### 4.7 Failure handling

| Situation | Behaviour |
|---|---|
| Flare unreachable or slow | `Err(Unreachable)`; badge and message per section 2.11; GPU panels live; retry each interval; `slow` chip when latency exceeds the interval |
| Wrong server (404, HTML, no known metric) | `Err(Malformed)`: "does not look like a Flare server" |
| Flare restart | Baselines restart, gap in plots, `↻ restarted`; history kept |
| Malformed metric lines | Skipped and counted |
| NVML missing or init fails | `GpuNotice` fact; one muted line; Flare panels live; retry per section 3.6 |
| NVML call hangs | That thread stalls and its data goes stale; exit is never blocked |
| Source panics | `catch_unwind` in the runner turns it into `Unreachable("<name> crashed: <message>")` and polling continues; a third crash within a minute becomes `Unavailable` and the source stops; other sources continue |
| Panel panics | Not caught: panels are pure functions of the `Store`, covered by render tests at many sizes; a panic takes the UI-thread path |
| UI-thread panic | The hook restores the terminal, then runs the default hook (message printed); exit code 101 |
| Panic on another thread | The hook stores the message in a `static Mutex<Option<String>>` for the hint bar and diagnostics and does not run the default hook, which would write onto the alternate screen. `ratatui::init()` is not used. |
| `q`, `Ctrl-C` | Loop ends; `Screen::drop` restores |
| SIGTERM, SIGHUP, SIGINT | Signal thread sends `Quit`; same path; exit 0 |
| SIGKILL | Cannot restore (`reset`). No mouse or keyboard-enhancement mode is ever enabled. |
| Terminal too small | Rows drop, then the compact list |
| stdin or stdout not a TTY, `TERM=dumb` | Print the `--once` report; no terminal state touched |

**Restore order**: sync mode off `ESC[?2026l`, leave the alternate screen, show cursor, SGR reset `ESC[0m`, disable raw mode. `restore(out)` runs from `Drop`, the panic hook and normal exit, guarded by an `AtomicBool` so it runs once. The `Terminal` is held in `ManuallyDrop` so ratatui's drop does not write a show-cursor after the alternate screen is left.

No watchdog thread. `panic = "unwind"`, so the runner's `catch_unwind` keeps the monitor alive when a library call panics.

---

## 5. Performance budget

Target: under 0.5% of one core at the default 1 s interval with one GPU, about 1.5% with 8 GPUs, at 160x48 truecolor.

| Item | Cost per second |
|---|---|
| Flare scrape, client side | about 0.2 ms CPU |
| Parse a 50 KB scrape | about 75 µs including lookups |
| Ingest (series push, derived) | under 5 µs for about 60 metrics |
| Draw 160x48 into a `Buffer` | about 140 µs |
| Diff and write one frame | 0.25 to 0.5 ms; about 5 KB steady |
| NVML fast and medium tiers | at most 0.75 ms per GPU |
| PCIe lane | about 0.85 ms per GPU |
| Idle UI loop | about 0 |

One GPU: about 2.4 ms per second (0.24%). Eight GPUs: about 13.6 ms per second (1.4%), polled one after another. `tests/cpu.sh` runs `--demo` in a pty for 30 s and reads `utime + stime` from `/proc/<pid>/stat`.

| Other budget | Value |
|---|---|
| Frame bytes, steady 160x48 | under 8 KB; about 1.1 KB at 80x24 |
| Syscalls per frame | one `write(2)` per steady frame |
| Key to frame | at most 50 ms (33 ms minimum frame gap plus the draw) |
| First frame | at most 50 ms; NVML init runs on its own thread |
| RSS | about 5 MB without NVML; the loaded NVML library adds about 33 MB, one thread and 11 fds |
| History | 120 s by age; under 300 KB at 1 Hz, about 2 MB at 0.2 s |
| Binary | about 2 MB stripped with NVML |
| Load on Flare | one GET per interval, 50 to 120 KB, one connection |

How it is met: the UI blocks in `recv_timeout` and never spins; it redraws only after data, a key or a resize (33 ms floor; the 1 s tick advances only the clock and staleness); one write per frame from a pre-sized buffer, with ratatui's cell diff; preallocated series and a parser that allocates only its result; an own plot widget without `Chart`'s chrome; no I/O on the UI thread; unsupported NVML fields never retried; styles resolved once.

---

## 6. Dependencies

```toml
[package]
name = "flare-top"
edition = "2024"
rust-version = "1.88"            # ratatui 0.30's MSRV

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

`clippy.toml`: `allow-unwrap-in-tests = true`, and `disallowed-methods` with one exact path per entry (wildcards are not supported): the 26 `Device` `&mut self` setters, `ureq::Agent::{post,put,delete,patch,run}` and `ureq::{post,put,delete,patch}`. Entries are added with the crate they name, since a path outside the dependency graph only warns.

| Crate | Version | Features | Role |
|---|---|---|---|
| ratatui | 0.30 (MSRV 1.88) | `crossterm`, `layout-cache`, `underline-color`; defaults off | Terminal UI. Use `ratatui::crossterm`, no direct `crossterm` dependency. ratatui calls stay in `ui/`, `app/` and the `*/panels.rs` files. |
| ureq | 3.6 | none | Blocking plain-HTTP client (no TLS, no compression). |
| nvml-wrapper | 0.13 | defaults | Loads `libnvidia-ml.so.1` at run time; confined to `gpu/nvml.rs`. |
| clap | 4.6 | as listed | Command line. No `env` feature: `cli.rs` resolves `FLARE_TOP_*` through a lookup function so tests pass their own environment. |
| serde_json | 1 | none | `/v1/models`, read through `Value`. |
| signal-hook | 0.3 | `iterator` | One signal thread; the version crossterm 0.29 already uses. |
| jiff | 1.1 | `std`, `tz-system`, `tzdb-zoneinfo` | The header's local `HH:MM`. |
| insta | 1.49 | | Text snapshots of rendered frames (dev only). |

Not used: tokio or any async runtime; thiserror, anyhow, log, tracing (nothing may write while the TUI is up); chrono (unmaintained); `prometheus-parse` and `openmetrics-parser`; toml; proptest; colour-detection crates; ratatui's `Chart`, `Gauge`, `Sparkline` and `init()`; DCGM and `nvidia-smi`; dynamic plug-in systems.

Release binaries target `*-unknown-linux-gnu`: a static musl binary cannot `dlopen` `libnvidia-ml.so.1`.

---

## 7. Command line

### 7.1 Flags and environment

```
flare-top [--url URL] [--interval SECONDS] [--gpu INDEX|UUID|BUSID]... [--no-gpu]
          [--color auto|truecolor|256|16|never] [--theme terminal|flare]
          [--once [--verbose]] [--demo[=GPUS|gb10]] [--snapshot WxH [--out FILE]]
```

| Flag | Meaning |
|---|---|
| `--url` | Flare base URL. Default `http://127.0.0.1:8000`. Accepts `host:port`, a bracketed IPv6 host, a path prefix, a trailing `/` and `/v1`; a missing port means 80. `https://` is refused with a port-forward hint. A user and password are dropped, never displayed or sent. |
| `--interval` | Seconds between samples, decimals allowed. Default 1.0; 0.2 to 3600, otherwise a usage error naming the limit. `--help` notes that values under 0.5 load Flare's two HTTP workers. |
| `--gpu` | Repeatable; limits GPU panels to these GPUs. Digits only are an NVML index; `[domain:]bus:device.function` in hex is a PCI bus id (shown as `00000000:65:00.0`); other letters, digits and `-` are a UUID prefix. Default all. An unmatched selector shows a muted line listing the available GPUs. Conflicts with `--no-gpu`. |
| `--no-gpu` | Skip NVML; the GPU page is not listed. |
| `--color` | Section 2.8. `16` uses the theme's own 16 ANSI colours; `never` is Mono. |
| `--theme` | Section 2.8. `terminal` (default) or `flare`. |
| `--once` | Poll every source twice, one interval apart, print one plain-text report of every figure, exit. Exit 1 if no essential source (Flare, GPU) produced a sample; with `--no-gpu`, if Flare failed. `--verbose` appends the diagnostics block. |
| `--demo[=GPUS\|gb10]` | Synthetic Flare and GPUs (default 2, at most 64; the value needs `=`; with 2 or more the last one throttles), deterministic; works with the TUI, `--once` and `--snapshot`. `gb10` is one integrated GPU with unified memory (system RAM, no PCIe link), for the unified-memory card. |
| `--snapshot WxH` | Render one frame (live or `--demo`) at that size and exit; each side 1 to 1000; conflicts with `--once`. Plain text on stdout, or `--out FILE` whose extension picks `.txt`, `.ans` (ANSI colour) or `.svg` (a small writer over the ratatui `Buffer`). |
| `--version`, `--help` | |

Environment: `FLARE_TOP_URL`, `FLARE_TOP_COLOR`, `FLARE_TOP_THEME` (each overridden by its flag), `FLARE_TOP_API_KEY` (never a flag), `NO_COLOR`, `COLORTERM`, `TERM`. Precedence: flag, environment, default. An empty variable counts as unset; an invalid or non-UTF-8 `FLARE_TOP_*` value is a usage error naming the variable, unless the flag is given. The TUI needs stdin and stdout to be TTYs; otherwise the `--once` report is printed. The crash switch for the terminal-restore test is an environment variable read only in debug builds.

Exit codes: 0 normal; 1 `--once` read nothing essential, or a runtime error; 2 usage error; 101 panic on the UI thread.

No config file in v1. A later TOML file at `$XDG_CONFIG_HOME/flare-top/config.toml` could hold a panel enable and order list, `[[plot]]` entries for unmapped metrics, and a look override.

### 7.2 `--once` output

The compact rendering of the same panels: each panel's `summary()` lines under its page heading, one line per figure. No colour or escapes, UTF-8, `—` for unknown, `≈` spelled `(estimate)`. A source that cannot be read is one line with the reason (`GPU unavailable: libnvidia-ml.so.1 not found …`). Abridged sample:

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

---

## 8. Testing and CI

### 8.1 Tests

All pass without a GPU or a Flare server.

| Layer | What | Where |
|---|---|---|
| Parser | comments, `HELP`/`TYPE`, escaped labels, `}` inside quotes, `NaN`/`+Inf`, timestamps, histograms, untyped families, non-contiguous groups, empty input, no trailing newline, 200 `{batch,width}` series summed; truncation at every byte offset and seeded byte mutations: no panic, `matched + unknown + malformed == non-comment lines` | `flare/prom.rs` |
| Metric list | ids unique; every const in `flare::metrics::ALL` appears in the fixture | `tests/fixtures/metrics.txt` (hand-written) |
| Series and rates | window and slack, jitter, restart (boot id with 5 s tolerance and ±2 s jitter, uptime, counter regression, a sum that loses a label), gap rule, 120 s bound, NaN gaps, never negative | `model/` |
| Alarms | raise after N samples, hold before clear, per-instance state, latched `last_error` clears only on a boot-id change | `model/alarm.rs` |
| Derived | zero denominators, zero `decode_weight_bytes`, VERIFY from `flare_speculative_draft_tokens` alone, engine busy, step time, histogram quantile (inside a bucket, first bucket, `+Inf` bucket, empty window, regression, non-monotonic vector) | unit |
| Theme | `detect_depth` table; `--theme` and `FLARE_TOP_THEME` precedence; resolved `Style` per role, depth and look | unit |
| Throttle | bit decode and severity | unit |
| Formatting | number, unit and duration tables with a case on each side of every rounding boundary | `model/fmt.rs` |
| Plot | `plot_points`: bucket maximum, gap breaking, sparse samples, pause | `ui/widgets/plot.rs` |
| Layout | `plan()` drop order, pairing, a lone `Half` panel, odd-row and odd-column rules, compact switch, the 80x24, 80x20 and 64x22 outcomes | unit |
| Render | `Buffer` at 160x48, 120x35, 80x24, 80x20, 64x22, 63x21, 64x12, 40x12, 10x3, 1x1, 0x0 with 0, 1 and 8 GPUs: no panic, no `NaN` or `inf`, key labels present, panels hide when metrics are absent, a throttling GPU shows its status field and tab marker, backgrounds per look | `tests/render.rs` |
| App | a `Terminal<TestBackend>` drives the real `App` (keys, pause, page change, resize) | `tests/render.rs` |
| Snapshots | `insta` text snapshots of `--demo` at 160x48 and 80x24, one SVG golden, fg/bg assertions on chosen cells | `tests/snapshots/` |
| Frame bytes | one `write(2)` per steady frame inside `2026h`/`2026l`; under 8 KB at 160x48; under Mono and `NO_COLOR` no `ESC[;m` (child process per case) | `tests/render.rs` |
| Contract | every registered panel's `needs()` and `needs_facts()` are produced by a registered source or derived metric | `tests/contract.rs` |
| Layering | the rules of section 1.2 by reading the source, comments ignored | `tests/layering.rs` |
| Extension | recipes B and C compile and run against the real traits | `tests/extension.rs` |
| Command line | precedence with an injected environment (empty and non-UTF-8 values), URL normalisation, value bounds, `--gpu` classification, exit codes by running the binary | `tests/cli.rs` |
| `--once` | exit 1 when no essential source answered; the report contains every `needs()` label | `tests/cli.rs` |
| Source seam | `FlareSource` takes a `Fetch` closure; a `TcpListener` fake refuses, black-holes, truncates or answers 404. NVML logic through the pure decoders and the `GpuFrame` generator. | `flare/` |
| Terminal restore | util-linux `script`: SIGTERM, a UI-thread panic and a source-thread panic each leave the output ending in `ESC[?1049l` plus show-cursor, once | `tests/pty.sh` |
| CPU | `--demo` in a pty for 30 s | `tests/cpu.sh` |

Real NVML calls need hardware: a discrete GPU, a multi-GPU box, NVML absent, a throttling GPU (or `--demo`).

### 8.2 CI (`.github/workflows/ci.yml`)

Triggers: pull requests, pushes to `main`, `v*` tags. Top-level `permissions: contents: read`; `timeout-minutes` on every job; `actions/checkout` with `persist-credentials: false`.

| Job | Runs |
|---|---|
| Format | `cargo fmt --check` |
| Clippy | `cargo clippy --all-targets --locked -- -D warnings` |
| Test | `cargo test --locked` on `ubuntu-24.04` and `ubuntu-24.04-arm` |
| Build | `cargo build --release --locked`; `cargo build --no-default-features --locked` |
| Minimum Rust | `cargo +1.88 check --all-targets --locked` |
| Dependencies | `cargo install --locked cargo-deny@0.22.3`, then `cargo deny --locked check` against `deny.toml` (advisories, permissive licences only, `chrono` and `openssl` banned, crates.io only) |
| Repository rules | no `*.py` files; a warning for history words in Markdown files other than this one |
| Workflow audit | `zizmorcore/zizmor-action` with zizmor 1.33.1, `advanced-security: false`, no findings |
| Action lock | `gh actions-lock --verify` (extension `github/gh-actions-lock` v0.5.1) |
| Terminal restore, CPU | `tests/pty.sh`; `tests/cpu.sh` advisory |

Actions are referenced by release tag and pinned to commits in `.github/workflows/actions.lock` by `gh actions-lock`. Dependabot updates `cargo` and `github-actions` weekly with a 7-day cooldown; an action bump needs `gh actions-lock` re-run on its branch. `Cargo.lock` is committed. A release job for gnu binaries on x86_64 and aarch64 is optional.

---

## 9. Build order

| # | Contents | Shows |
|---|---|---|
| M0a | Crate (lib + thin bin), lints, `clippy.toml`, `cli.rs`, `deny.toml`, CI, Dependabot, `tests/cli.rs`, `tests/layering.rs` | CI green |
| M0b | `app/terminal.rs` (guard, `FrameWriter`, panic hook, signal and input threads), header and tabs, `tests/pty.sh` | Header shows; `q`, SIGTERM and a forced panic leave the terminal clean |
| M1 | `model/` (Metric, Batch, Source, runner, Series, Store, Alarm, Derived); `flare/` (scanner, `metrics.rs`, fetch, `FlareSource`); `ureq` and its `disallowed-methods`; ledger lines; UNREACHABLE and recovery; fixture and parser tests; `tests/extension.rs` | Live numbers; stopping Flare shows UNREACHABLE, restarting recovers with no spike |
| M2 | Theme and looks, depth detection, `Glyphs`, plot and meter widgets, `Panel`, `PanelFrame`, `plan()`, Overview grid, compact mode, hint bar, `--demo`, `--snapshot`, render and snapshot tests | `--demo` at 160x48 and 80x24 |
| M3 | `gpu/`: `nvml-wrapper`, the `nvml` feature and the `Device` setters in `disallowed-methods`; `GpuBackend`, `GpuSource`, `GpuBand`, GPU page with plots and process table, throttle decode, `--gpu`, `--no-gpu`, NVML-absent line | Flare and GPUs together; the message without NVML |
| M4 | Server page: requests, latency (`Agg::Buckets`, `Window::quantile`), engine, KV bar, prefix and host caches, offload, engram, first-response median, Flare process | Panels appear and hide across Flare versions |
| M5 | `?` help and diagnostics, pause, reset, stale dimming, `↻ restarted`, alarms and tab markers, `--once` and `--verbose`, non-TTY fallback, `NO_COLOR`, 256 and 16-colour rendering | `flare-top --once \| less`; light-terminal and `NO_COLOR` runs |
| M6 | PCIe lane, `gpu/unified.rs` and unified-memory display, capability cache, many-GPU layouts | PCIe rates; the unified-memory card in `--demo` |
| M7 | `--ascii`, block plots, optional release job | `cargo install --git https://github.com/combor/flare-top` |

Done when: `cargo test`, `cargo clippy` and `cargo fmt --check` pass and the zizmor job is clean; against a running Flare on an NVIDIA GPU the full-screen view shows every section, its figures move under load, `--once` prints a full report, and stopping Flare shows UNREACHABLE without exiting while starting it again recovers.

---

## 10. Flare references

Paths in `NVIDIA/hyperflare-inference` at `v0.7.7`.

| Topic | Path |
|---|---|
| Built-in dashboard: palette, timing, layout, plots | `helios/src/server/dashboard.rs` |
| Metrics exposition, format negotiation, histograms and buckets | `helios/src/server/metrics.rs` |
| HTTP workers, routes and auth layer, activity timer | `helios/src/server.rs` |
| `/v1/models` card | `helios/src/server/models.rs` |
| Default listen address | `helios/src/server/config.rs` |
| `async_transfer` error codes | `helios/src/async_transfer/ring.rs` |
| Flare's own NVML use | `helios/src/nvml.rs` |
| `flare parallax`, `flare orbit dashboard` | `flare-cli/src/parallax.rs`, `flare-cli/src/orbit/dashboard.rs` |
