# Stage 15 — hardening, load and recovery

Every item is **pass**, **fail** or **pending**, with the log or artifact behind it.
No budget was lowered. Where a number misses the playbook budget, the row says **fail**.

## Where it was measured

| | |
|---|---|
| Mac | MacBookPro18,2, Apple M1 Max, 64 GB (the playbook targets 16 GB) |
| macOS | 26.4 (25E246) |
| App | 0.1.0, **release** build, unsigned `.app` from `pnpm load` (`tauri build --bundles app`) |
| Binary | **Mach-O x86_64, runs under Rosetta** (blocker 1: Homebrew Rust is the Intel build) |

Because the binary is x86_64 under Rosetta, **no timing or memory number below is arm64 budget evidence.**
They show trends, leaks, crashes and data loss. They do not prove the budget on Apple Silicon.
Every row that depends on speed is re-run after blocker 1 is fixed.

Artifacts are in `docs/perf/15/`. Each JSON file starts with the machine block.

## Results

| # | Item | Result | Numbers | Evidence |
|---|---|---|---|---|
| 1 | Compare 20k events per run, split parse / align / serialize (Rust, release) | **pass** (x86_64) | 20,000 events/run, median of 5: parse×2 **173.5 ms**, compare (align) **60.8 ms**, DTO + JSON **62.7 ms** (16.6 MB), total **297 ms**; growth is linear 5k → 40k | `perf/15/bench_compare-release-*.txt` |
| 2 | Compare 20k drawn in the WebView (budget ≤ 2 s) | **pass** (x86_64) | IPC call (parse + compare + DTO + transfer) p50 **529 ms**, p95 589; click "Compare these runs" → rows drawn p50 **601 ms**, p95 603 (5 runs, two imported 20,000-event synthetic runs) | `perf/15/compare-render-*.json` |
| 3 | Live capture 500 lines/s × 10 min, record to disk on | **pass** (x86_64) | 300,502 received, **0 dropped**, 0 gaps; read → frame p95 **107 ms** (budget 250), p99 114, max 463; key in the filter p95 **33 ms**, select a row p95 **35 ms** (budget 100); every 10 s window p95 ≤ 110 / 33 / 41 ms; window never hidden | `perf/15/load-600s-release-2026-12-10T07-13-11.json` |
| 4 | Memory: app + WebContent ≤ 350 MB after warmup | **fail** (as written: RSS) | RSS app + WebContent **~600 MB**, flat from t ≈ 290 s to the end of the 10 min (no growth after the 50,000-line buffer filled); WebContent RSS is already **348 MB** at t = 16 s, before any load. Physical footprint (what Activity Monitor shows as Memory) app + WebContent **~206 MB**, total with GPU/Networking helpers 250–349 MB. After the 20,000/s burst: RSS 794 MB, footprint 324 MB | same file, `samples[].procs` |
| 5 | Burst 20,000 lines/s for 10 s | **pass** | 200,440 received, **0 dropped**; the UI poller got 199,421 lines with 0 gaps; poll p95 10 ms | same file, `burst` |
| 6 | 30 × start/stop of a service with a grandchild | **pass** | 30 rounds, 120 lines seen; open fds 75 → 75, descendants 0 → 0, **0 service pids alive** afterwards | same file, `stop_start` |
| 7 | 10 × kill (SIGKILL while writing notes, a pin and two recorded captures) and reopen | **pass** | 11 launches on one store: **11 pins of 11**, 643 notes, `integrity_check` ok; each launch saw every earlier pin; the service a killed run left behind (1 process each time) was ended by the next launch: **0 left** after every reopen | `perf/15/kill-loop-release-2026-12-10T07-36-55.json` |
| 8 | Normal quit by signal (SIGTERM / SIGHUP / SIGINT) stops services | **pass after fix** | before: **1** service process left running after SIGTERM; after: **0** | before `kill-loop-…-before-sigterm-fix.json`, after `kill-loop-…07-36-55.json` (round 11) |
| 9 | Disk full (real 4 MB volume) | **pass after fix** | recorder: before, it reported 8,536 lines / 4,171,890 bytes while the file held 8,288 lines / 4,050,944 bytes with a cut line; after: reported = file = **8,288 whole lines / 4,050,618 bytes**, live view continues. Store: 44 notes, then `disk_full`, earlier work kept, saves again after space is freed, integrity ok | `perf/15/disk-full-gate-*.txt`, `tests/disk_full.rs` |
| 10 | DB locked by another process | **pass** | `db_busy` after the busy timeout, saves again when released | `storage/tests.rs` `locked_database_reports_busy_and_recovers` |
| 11 | Permission revoked (store read-only; recording folder not writable) | **pass** | store: `db_read_only`, nothing changed; recorder: status Failed "could not write the recording", 0 lines, no path in the message, capture continues | `storage/tests.rs` `a_store_that_can_no_longer_be_written_says_so`; `capture/tests.rs` `a_recording_folder_without_write_permission_stops_recording_only` |
| 12 | DB lost while running (deleted, or replaced by another file) | **pass** | every later command returns `db_lost`, nothing is written to the unlinked file | `storage/tests.rs` `a_deleted_or_replaced_database_stops_all_writes` |
| 13 | Damaged DB at open | **pass** | garbage file and a damaged page: `db_corrupt`, file not changed | `storage/tests.rs` `a_damaged_file_is_reported_and_not_changed` |
| 14 | Stream disconnect | **pass** (earlier stages, re-run) | child exit + restart, partial line, reconnect; tailed file missing, truncated, rotated; adb device gone → waits then stops | `capture/tests.rs` `faults_burst_bad_bytes_long_line_partial_exit_and_reconnect`, `tail_*`; `tests/android_flow.rs`. Real phone unplug: still pending (stage 08) |
| 15 | Malformed payload (fixed seed, 3,000 inputs) | **pass** | run-file parser, live line framer, logcat / adb / simctl / git parsers, redaction: no panic, none over 5 s, framer never keeps > limit; 14,635 events + 20,677 parse errors; secrets in broken lines hidden | `tests/malformed_input.rs` |
| 16 | Migrations + backup before migration | **pass** | stores at every schema v1 … v6 are copied to `backups/store-v<n>-<ms>.sqlite3` before migrating; each backup restores and opens; no backup when already current; newest 5 kept; no backup → no migration | `storage/tests.rs` (3 tests) |
| 17 | Backup / restore **from an RC** | **pending** | there is no RC yet (stage 16). Run the same restore test with the first RC's store before the next schema change | — |
| 18 | Diagnostics export the person chooses | **pass** | Help › Export Diagnostics…: preview of the whole text, Save… through the native save panel, saved text = preview (SHA-256). Counts, states, versions, codes only. Native smoke: 46 lines, no `/Users/` path, no title; the runner found 0 smoke secrets and no home path in the saved file | `tests/diagnostics.rs`, `pnpm smoke` `diagnostics.export_from_help_menu` |
| 19 | Child processes / file handles over time | **pass** | open fds 74–76 for the whole 10 min; 0 descendants outside the service rounds | load JSON `samples[].fds`, `descendants` |
| 20 | Soak 2 h at 500 lines/s, record on (build before the hidden-window fix) | **pass with one bug found** (fixed: row 22) | 3,600,206 lines, **0 dropped**, 0 gaps; while the window was shown: every 10 s window p95 read→frame ≤ 111 ms, key ≤ 46 ms, select ≤ 85 ms. Footprint of app + its WebContent, median per half hour: 212 → 168 → 167 → 191 MB, so no growth while shown. Open fds 77 → 83 over 2 h (+6, to watch). Burst and 30 stop/starts afterwards: pass, 0 left. The Mac stopped drawing the window for 11 min (display sleep, t ≈ 1130–1790 s); lines kept arriving and 0 were lost, but footprint rose 172 → 416 MB in that time. After that, RSS stayed at 1.3–1.4 GB: pages are not given back, although the footprint went back to ~170 MB. Samples taken after other apps started WebKit processes counted those processes too; the numbers here use only Branch Desk's own processes, and the runner now fixes the process set at launch | `perf/15/load-7200s-release-2026-12-10T09-53-49.json` |
| 21 | Any number above on Apple Silicon (arm64) | **pending** | blocker 1 | — |
| 22 | Window hidden while capturing (app hidden 180 s at 500 lines/s) | **pass after fix** | before: WebContent footprint **82 → 170 MB** in 180 s and still growing (+29 MB/min); after: **103–112 MB, flat**. Cause: each list commit queued a frame callback that kept that render's 5,000-line array; hidden pages get no frames, so the callbacks piled up. Now one pending callback holds numbers only, and nothing is timed while hidden | before `perf/15/before-hidden-fix-load-360s-hidden180s-*.json`, after `perf/15/load-360s-hidden180s-release-2026-12-10T10-31-02.json`; `metrics.test.ts` |
| 23 | 2 h soak on the fixed build | **pending** | not re-run after the row 22 fix. Run it under `caffeinate` so the Mac does not sleep: `caffeinate -dims pnpm load --skip-build --secs 7200` | — |

## RC blockers checked

- **Pin loss:** none. 11 of 11 pins after 10 kills, and 0 lost across the 30 stop/starts.
- **Secret leak:** none found in the fuzzed redaction, the diagnostics text or the smoke's saved files.
- **Reproducible crash:** none. No panic in 3,000 malformed inputs. No crash in 10 min at 500/s, the burst or the soak.
- **Three bugs found and fixed:**
  - The recorder miscounted lines and bytes after a full disk.
  - Services kept running after a SIGTERM quit.
  - The Live view grew memory while its window was hidden.

## Bottlenecks and before/after

| What | Before | After |
|---|---|---|
| Recording on a full disk | counters ahead of the file by 248 lines; last line cut | counters = file, last line whole |
| Quit by SIGTERM / logout | 1 service process left per run | 0 |
| Live view while its window is hidden | +29 MB/min WebContent footprint, without bound | flat |
| Services of a killed Branch Desk | kept running until the person found them | ended at the next launch (`capture/reaper.rs`, only if start times prove they are ours) |

Speed was not tuned. Every latency number is inside its budget even under Rosetta.
The open memory row (4) depends on how memory is counted, not on a leak:
- RSS stops growing once the buffers are full.
- WebContent's RSS is already 348 MB before any load. Its RSS is ~380 MB above its footprint: those are pages macOS does not charge to the process (shared or clean). Which pages they are was not broken down.

## Decision for Tony

Row 4 fails the budget as the playbook writes it (RSS). Two options:
1. Keep RSS. Then the budget cannot be met with a WKWebView at this size, and it needs a new number with a reason.
2. Use physical footprint, which is what macOS reports to users. It measures ~206 MB after warmup on this machine.

The threshold was not changed here.

## Not measured

- arm64 build (blocker 1), and a 16 GB Mac.
- Load while the Mac is doing other heavy work.
- An aborted run (`aborted-mac-slept-*`) stopped because the Mac slept, with a 454 s gap between samples. It was re-run under `caffeinate`.
- A real phone unplugged during capture (stage 08 device gate).

