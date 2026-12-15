# Branchdesk · status

**Current stage: 15 done → next is 16.** Last updated 2026-12-10.
Stages 01–14 are committed (… `5823f70`, `01555d8` on `master`). Stage 15 is uncommitted in the working tree.

## Machine (where everything below was run)

| | |
|---|---|
| Mac | Apple M1 Max, 64 GB, macOS 26.4 (25E246) |
| Xcode | 26.4 (17E192), CLT at `/Applications/Xcode.app/Contents/Developer` |
| Rust | rustc/cargo 1.86.0 **Homebrew, x86_64 (`/usr/local`), runs under Rosetta**; no rustup; clippy 0.1.86, rustfmt 1.8.0 |
| Node | 22.14.0 (nvm, arm64), pnpm 10.18.3 |
| Tauri | crate 2.11.6, `@tauri-apps/api` 2.11.x, `@tauri-apps/cli` 2.11.5; React 19, TS 6.0 strict, Vite 8, Vitest 5, ESLint 10 |

## Blockers / decisions for Tony

1. **Built app is x86_64, not Apple Silicon (still open).** Homebrew Rust in `/usr/local` is the Intel build. App runs (Rosetta) and all gates pass, but performance numbers taken on it would be invalid, and V1 targets arm64. Fix (not done — changes the system toolchain): install rustup (`curl https://sh.rustup.rs -sSf | sh`, then `rustup default stable`) or `/opt/homebrew/bin/brew install rust`, make sure it is first on `PATH`, then `rustc -vV` should show `host: aarch64-apple-darwin`. The stage 03 benchmark ran under Rosetta, so its numbers are **not** budget evidence; re-run `cargo run --release --example bench_compare --manifest-path src-tauri/Cargo.toml` after the switch. After upgrading Rust (≥ 1.92), `tauri` can move to 2.13: bump `rust-version`, `@tauri-apps/api`, `@tauri-apps/cli` together.
2. **Memory budget metric (stage 15).** "RSS app + WebContent ≤ 350 MB" fails as written: ~600 MB RSS, flat after warmup (no leak). WebContent alone is 348 MB RSS before any load. Physical footprint is ~206 MB. Decide which metric the budget means, or set a new RSS number with a reason. The threshold was not changed. Details in `docs/hardening-15.md` row 4.
3. Bundle identifier `dev.branchdesk.desktop` is a placeholder (Tauri warns against ids ending in `.app`). Owner-controlled id is decided in stage 16. Icons now come from the design v3 handoff (see below).

## Commands (all run on this Mac on 2026-12-08, exit 0)

| Command | What it does | Result |
|---|---|---|
| `pnpm install` | JS deps from `pnpm-lock.yaml` | ok |
| `pnpm dev` | Vite on :1420 + `cargo run`, opens the Branchdesk window | ok — verified with `BRANCHDESK_SMOKE=1 pnpm dev` (4/4 checks, exit 0, port 1420 freed, no leftover process) |
| `pnpm check` | `tsc -b`, `eslint .`, `cargo fmt --check`, `cargo clippy --all-targets --locked -D warnings` | ok, 0 warnings |
| `pnpm test` | vitest (4) + cargo test (19 unit + 2 contract) | 25/25 pass |
| `pnpm smoke` | `tauri build --debug --bundles app`, launch real `.app` binary with `BRANCHDESK_SMOKE=1` | PASS 4/4 in 4.0 s |
| `pnpm bundle` | release `.app`, unsigned, `src-tauri/target/release/bundle/macos/Branchdesk.app` (4.4 MB, x86_64) | ok, 3 m 56 s cold |
| `pnpm smoke --release --skip-build` | same smoke on the release bundle | PASS 4/4 in 2.2 s |
| `node scripts/gen-fixtures.mjs --check` | fixture files match generator | ok, 7 files |
| `cargo run --release --example bench_compare --manifest-path src-tauri/Cargo.toml` | compare benchmark (stage 03) | see stage 03 table |
| `pnpm smoke:shots` | native smoke + window screenshots into `docs/screenshots/14/` (earlier sets removed 14 Dec; in git history); needs Homebrew PostgreSQL (`initdb`, `pg_ctl`) for its throw-away cluster, and since stage 14 **Accessibility** permission for the terminal (System Events reads the menu bar and AX tree, presses menu items) | PASS, 96 checks, 32 shots |
| `BRANCHDESK_IOS_GATE=1 BRANCHDESK_GATE_UDID=<booted udid> BRANCHDESK_GATE_SERIAL=<adb serial> cargo test --manifest-path src-tauri/Cargo.toml --test ios_device -- --ignored --nocapture` | iOS Simulator gate on a real simulator (shuts it down and boots it again) + a real Android run, compared | PASS (see stage 10) |
| `node --experimental-strip-types --experimental-sqlite --no-warnings examples/ledger-demo/scripts/make-runs.ts [out]` | ledger demo: good + bad run files and the backend DB without a phone (stage 12) | ok, 16 + 16 events |
| `BRANCHDESK_DEMO_GATE=1 BRANCHDESK_GATE_UDID=<booted udid> BRANCHDESK_DEMO_METRO=exp://127.0.0.1:8082 cargo test --manifest-path src-tauri/Cargo.toml --test demo_device -- --ignored --nocapture` | ledger demo app in Expo Go on a real simulator, captured, compared, DB queried (needs Metro: `cd examples/ledger-demo/app && npx expo start --port 8082`) | PASS (see stage 12) |
| `cargo test --manifest-path src-tauri/Cargo.toml --lib keychain_round_trip -- --ignored` | real login-Keychain round trip (own service name, item removed) | PASS |
| `BRANCHDESK_ANDROID_GATE=1 BRANCHDESK_GATE_AVD=<avd of the 2nd device> cargo test --manifest-path src-tauri/Cargo.toml --test android_device -- --ignored --nocapture` | week-3 gate on two real devices/emulators (`emulator-5554`, `emulator-5556` by default; the 2nd is closed and booted again) | PASS on 2 emulators (see stage 08) |

After stage 14 (2026-12-10): `pnpm check` exit 0; `pnpm test` exit 0 — vitest 70 (12 new: palette, menu/shortcut dedupe, ⌘F per view, ⌘J/⇧⌘E, panes by keyboard + restart + key repeat, copy ids, empty-state actions, `PathText`, `droppedFromFront`, shortcut matching, palette filter incl. Vietnamese), cargo 158 passed / 0 failed / 4 ignored (incl. `menu` unit test); `pnpm smoke` PASS; `pnpm smoke:shots` PASS (96 checks, 32 shots, 3 launches). Not clean on the first try: one `smoke:shots` run failed `http.send_once_confirm_resend_secret_hidden` on a timeout (same check as stage 12, passed on retry, no change); one hung at the first `screencapture` before any stage-14 step (as in stage 13, retry passed); one failed `shell.panes…` ("no inspector edge", see `docs/ux-review-14.md`, check made to open the inspector itself). All 32 screenshots in `docs/screenshots/14/` were looked at: only the Branchdesk window, synthetic data.

After stage 13 (2026-12-10): `pnpm check` exit 0; `pnpm test` exit 0 — vitest 58 (incl. 2 Retest/Export UI tests), cargo 157 passed / 0 failed / 4 ignored (Keychain, Android, iOS, demo device gates) incl. new `handoff_flow` and the `handoff.v1.json` IPC golden; one earlier `pnpm test` run had the old `Compare > shows loading, then a recoverable error` vitest fail once (timing, under the parallel cargo build), then 3/3 vitest runs + the full run passed, no change made there; `pnpm smoke` PASS (after 3 layout fixes), `pnpm smoke:shots` PASS (72 checks, 22 shots, 3 launches; one earlier `smoke:shots` run hung at the first `screencapture` before any stage-13 step and timed out, the retry passed). All 23 screenshots in `docs/screenshots/13/` were looked at: only the Branchdesk window, synthetic data.

After stage 12 (2026-12-10): `pnpm check` exit 0; `pnpm test` exit 0 — vitest 56 (incl. 4 rn-trace + 2 ledger demo), cargo 129 unit + all flows incl. **demo_flow (2, runs the demo with node)**, ignored: Keychain, Android gate, iOS gate, demo device gate (run separately: PASS); `pnpm smoke` PASS (48 checks in launch 1 incl. 2 demo checks; 1 earlier run failed `http.send_once…` once on a timeout, then passed in 3 runs); `smoke:shots` PASS but **its screenshots were deleted** (see stage 12).

After stage 11 (2026-12-09): `pnpm check` exit 0; `pnpm test` exit 0 — vitest 49; cargo 127 unit + 4 contract + 1 git flow + 2 capture flow + 1 android flow + 1 backend flow + 1 ios flow + 1 cross-platform compare + 1 db flow + 2 kill/reopen, plus **sql_postgres (a throw-away PostgreSQL 16.15 cluster)** and db_flow (SQLite fixture), ignored: Keychain, Android gate, iOS gate; `pnpm smoke` PASS 4 runs in a row after fixes (+ `smoke:shots` PASS twice): the user's PostgreSQL and SQLite unchanged after every run, no Branchdesk session left open, no Keychain item left.

After stage 10 (2026-12-09): `pnpm check` exit 0; `pnpm test` exit 0 — vitest 46, cargo 120 unit + 4 contract + 1 git flow + 2 capture flow + 1 android flow + 1 backend flow + 1 ios flow + 1 cross-platform compare + 2 kill/reopen, 3 ignored (Keychain, Android device gate, iOS device gate — the iOS gate run separately: PASS); `pnpm smoke` PASS 3 of 3 runs + `smoke:shots` PASS (3 launches, no child / logcat / simctl stream / Keychain item left).

After stage 09 (2026-12-09): `pnpm check` exit 0; `pnpm test` exit 0 — vitest 42, cargo 113 unit (+1 ignored Keychain test, run separately: PASS) + 4 contract + 1 git flow + 2 capture flow + 1 android flow + 1 backend flow (fake HTTP server) + 2 kill/reopen, 1 ignored (device gate); `pnpm smoke` PASS 4 of 5 runs (see stage 09: 1 unexplained failure before diagnostics were added), `smoke:shots` PASS; 3 launches, no child process / adb logcat / smoke Keychain item left, the fake backend got exactly 2 POSTs.

After stage 08 (2026-12-09): `pnpm check` exit 0; `pnpm test` exit 0 — vitest 39, cargo 102 unit + 4 contract + 1 git flow + 2 capture flow + 1 android flow (fake adb) + 2 kill/reopen, 1 ignored (device gate); device gate run separately on 2 emulators: PASS (twice); `pnpm smoke` / `smoke:shots` PASS, 3 launches (38 + 8 + 4 checks incl. 14 shots), no child process and no adb logcat left after any launch.

After stage 07 (2026-12-08): `pnpm check` exit 0; `pnpm test` exit 0 — vitest 35, cargo 94 unit (23 capture) + 4 contract + 1 git flow + 2 capture flow + 2 kill/reopen; capture unit tests re-run 3 more times, all pass; `pnpm smoke` PASS, 3 launches (24 + 6 + 4 checks), repo unchanged and **no child process left after any launch**; `pnpm smoke:shots` PASS (45 incl. 12 shots).

After stage 06 (2026-12-08): `pnpm check` exit 0; `pnpm test` 111/111 (vitest 31, cargo 73 unit + 4 contract + 1 git flow + 2 kill/reopen); `pnpm smoke` PASS, 3 launches (19 + 5 + 4 checks), the temp repo byte-for-byte unchanged after each launch; `pnpm smoke:shots` PASS (38 incl. 10 shots); fixtures up to date.

After stage 05 (2026-12-08): `pnpm check` exit 0; `pnpm test` 97/97 (vitest 29, cargo 62 unit + 4 contract + 2 kill/reopen); `pnpm smoke` PASS, 3 launches (15 + 2 + 3 checks); fixtures up to date.

After stage 04 (2026-12-08): `pnpm check` exit 0; `pnpm test` 65/65 (vitest 18, cargo 44 unit + 3 contract); `pnpm smoke` PASS 13/13.

After stage 03 (re-run 2026-12-08): `pnpm check` exit 0; `pnpm test` 53/53 (vitest 6, cargo 44 unit + 3 contract); `pnpm smoke` PASS 5/5.

Smoke checks (inside the real WKWebView, not jsdom): `ipc.app_version`, `ui.statusbar_shows_version`, `ipc.open_sample` (7 runs, good/bad 16 events, malformed reported at line 7), `ui.open_sample_click` (clicks the toolbar button, 2 run cards render).

## Stage 01 — project and Mac run path · done

- Tauri 2 + React/TS strict scaffold; one window "Branchdesk" 1280×800 (min 1024×700); CSP set; capability limited to `core:default` (no opener/fs plugins).
- IPC: `app_version` → `AppVersionDto { dto_version: 1, name, version, tauri_version, event_schema_version }`, shown in the status bar.
- `CLAUDE.md`, project scripts (`dev`, `check`, `test`, `smoke`, `bundle`), this file.
- Gates: native run ✔ (smoke, dev + debug + release). **Pending (human):** Tony opens the app by hand once and eyeballs it — no screenshot was taken; layout was only checked through DOM assertions.

## Stage 02 — event contract and fixtures · done

- Contract v1: `src-tauri/src/domain/event.rs`, documented in `fixtures/foreground-duplicate-tx/v1/README.md`. Fields: `schema_version`, `run_id`, `source{id,kind}`, `seq` (per source), optional `source_time`, `ingest_time`, `operation`, `step`, optional `correlation{operation_id,request_id,trace_id,span_id,parent_span_id}`, `payload` (sanitized object; sensitive keys must be `[REDACTED]`/null), optional `quality{gap,truncated_fields}`. Unknown fields rejected; version checked before shape.
- Parser `src-tauri/src/sources/jsonl.rs`: line limit 256 KiB without buffering the long line, error cap, event cap, errors with line / byte offset / column / kind; secret values never echoed.
- Fixtures `fixtures/foreground-duplicate-tx/v1/`: `good`, `bad` (+ variants `bad-missing-snapshot`, `good-retry`, `bad-parallel`, `bad-malformed-line`, `unsupported-version`), `manifest.json`, hand-written `expected/parse.json` and `expected/compare/*.json` (good-vs-good, good-vs-bad, good-vs-bad-missing-snapshot, good-vs-good-retry, good-vs-bad-parallel). Generator `scripts/gen-fixtures.mjs` (deterministic; `--check` for drift).
- Sample loader `src-tauri/src/sources/sample.rs` embeds the fixture files at compile time; command `open_sample(sampleId)` → `SampleDto` v1 (`src-tauri/src/commands/dto.rs`, TS mirror `src/ipc/contract.ts`).
- UI: **Open sample** (toolbar + sidebar) shows good/bad run cards (role, events per source, operations, capture window, build, device, parse health) and a variants table with parse errors/gaps.
- Contract test: `src-tauri/tests/golden/open_sample.v1.json` is asserted by the Rust test and used as the IPC mock in `src/App.test.tsx`.
- Tests that a broken expectation is caught: temporarily changed `byte_offset` 2858→2859 in `expected/parse.json`, the test failed, file restored.
- Gate "understand the fixture before wiring devices": **pending (human)** — Tony reads the fixture README and opens the sample.

## Stage 03 — compare engine · done

- `src-tauri/src/compare/`: `mod.rs` (engine), `diff.rs` (payload diff, volatile-aware), `volatile.rs` (paths: `a.b`, `*`, `**`), `synthetic.rs` (deterministic 20k workload), `tests.rs`.
- Rules: instances = `(operation, operation_id)` inside a run; `request_id` links attempts. Across runs: sources pair by id, else by unique kind; instances pair per name by order of appearance, cluster by cluster (overlapping same-name instances = cluster, paired by step similarity and flagged **ambiguous** with the alternatives); events pair per `(source, step)` in per-source `seq` order, or by request context + payload similarity when counts differ (a tie → ambiguous). IDs and clocks are never used to align. Default volatile: `**.duration_ms`, `**.render_ms`, `**.attempt`; configurable per call.
- Row = status `same|changed|added|missing` + confidence `unique|inferred|ambiguous` + note `extra_attempt|capture_gap|unmatched_operation|unpaired_source` + field diffs (≤ 50, previews bounded) + both events.
- First difference is tracked **per source** (no causal claim across sources): `observed`; `bounded` when a missing step or capture gap lies between the last equal row and the change; `unknown` when data is missing and nothing differs after it. Earlier losses on the same source are carried as `earlier_incomplete_rows` + caveat in the reason.
- Command `compare_sample_runs(sampleId, baselineRunId, candidateRunId, volatileFields?)` → `CompareDto` v1 (`commands/dto.rs`, TS mirror in `src/ipc/contract.ts`), with `warnings` for unparsed lines. Golden `src-tauri/tests/golden/compare_good_bad.v1.json` checked by Rust and by `src/ipc/contract.test.ts`.

Results on the sample (actual engine output, matches `expected/compare/*.json`):

| baseline → candidate | verdict | first difference |
|---|---|---|
| good → good (also bad→bad, parallel, retry vs self) | no_difference | — |
| good → bad (and swapped) | difference | observed, unique: `refresh_transactions/cache.merge` on mobile, `payload.after_count: 2 → 3` |
| good → bad-missing-snapshot | difference | **bounded**: after `http.response`, gap + missing `cache.merge`, first observed `render.list` |
| good → good-retry | no_business_difference | — (attempt 1 + `http.error` = `extra_attempt`; baseline attempt 1 ↔ candidate attempt 2) |
| good → bad-parallel | difference | observed, **ambiguous**: `cache.merge`, alternatives `op_2c8f4b10`, `op_b5e09d73`; pull-to-refresh op = `unmatched_operation` |
| good → bad-malformed-line | difference | observed: `cache.merge`, caveat: earlier mobile `http.response` lost (line 7) |

Other tests: timestamps +1 day and cross-source reordering → identical result; identical events from two sources not cross-matched; renamed source paired by kind; volatile knob hides the bug when cache fields are declared volatile, business ids stay compared; operation present in one run only; 20k vs 20k sequential bug (inferred) and bug inside an overlapping pair (ambiguous); 20k good vs good clean.

Benchmark (`bench_compare`, release, M1 Max, macOS 26.4, **x86_64 binary under Rosetta**, app 0.1.0, median of 5, workload `SyntheticSpec::benchmark` = 2 500 ops × 8 events, 1 overlapping pair per 100 ops):

| events/side | parse ×2 | compare | DTO + JSON | total | JSON size |
|---|---|---|---|---|---|
| 5 000 | 43 ms | 10 ms | 15 ms | 69 ms | 4.1 MB |
| 10 000 | 85 ms | 22 ms | 30 ms | 138 ms | 8.3 MB |
| 20 000 | 169 ms | 51 ms | 58 ms | 278 ms | 16.6 MB |
| 40 000 | 342 ms | 110 ms | 123 ms | 574 ms | 33.3 MB |

Linear growth (no whole-run matrix: similarity only inside a `(source, step)` bucket ≤ 4 096 cells or an overlap cluster ≤ 64, cluster DP only when cluster counts differ, ≤ 1 M cells, else order pairing). Budget is ≤ 2 s at 20k: met with margin, but **pending** as budget evidence until re-run on an arm64 build. Webview render time not measured (stage 04).

Gate "picks the right merge step; missing snapshot gives a bounded result": ✔ by tests above.

## Stage 04 — Compare screen · done (two human checks pending)

- `src/features/compare/`: `CompareView.tsx` (toolbar: Baseline/Candidate pickers, swap, verdict, primary **Jump to first difference**; finding banner with the engine's reason, kind, ambiguity and input warnings; loading / error + Try again / empty states), `Timeline.tsx` (virtualized listbox, 32 px rows, only a window of rows in the DOM), `Inspector.tsx` (status, first-difference tag, confidence/note explanation with alternatives, changed fields shallowest-first (4 + "Show all"), baseline and candidate snapshots with compact metadata + "IDs and clocks", large payload > 20 KB collapsed to 200 lines + "Show full payload"), `format.ts`, `compare.css`.
- Branch rail in the timeline gutter: single line while the runs agree, fork at the first difference, two lines after; dashed across a bounded interval.
- Status always glyph + word: `= Same`, `≠ Changed`, `+ Added`, `− Missing`, `↻ Retry`, `◌ Gap`, plus `?` flag for ambiguous pairing.
- Keyboard: ↑/↓, PageUp/PageDown, Home/End move the selection (do not open the inspector); Enter/click opens; Escape closes and focus returns to the list with the same row active.
- Layout: sidebar 208 px, inspector 320 px (380 px ≥ 1400 px), drawer below 1080 px CSS width. Theme System/Light/Dark in the sidebar (localStorage until stage 05). Tokens light/dark in `src/styles.css`; stage 01 all-caps labels removed.
- App: **Open sample** now lands on Compare with Good vs Bad; sidebar has Compare / Runs.
- Native smoke additions (Rust commands active only with `BRANCHDESK_SMOKE=1`): `smoke_layout` (window size + WebView zoom), `smoke_capture` (`screencapture` of the window region into `$BRANCHDESK_SHOTS_DIR`). The window is kept on top during smoke.
- Smoke bug fixed: a failing smoke used to exit 0 (`AppHandle::exit(code)` loses the code on macOS); now `std::process::exit`. Verified: failing run exits 1.
- `preview.html` + `src/preview.tsx`: dev-only web preview with IPC answered from the golden files (`http://localhost:1420/preview.html?theme=dark&open=1&jump=1` while `pnpm web:dev` runs). Not part of the app build; **not native verification**.

Verified on this Mac:
- `pnpm smoke` PASS 13/13 (native WKWebView, debug `.app`): gate flow + layout matrix 1280×800, 1024×700, 1440×900 in light and dark, and 1280×800 at 125 % zoom (CSS viewport 1024×614) in both themes. Per layout: no page/timeline/inspector/finding/sidebar horizontal overflow, toolbar controls inside the toolbar, status labels not truncated, inspector close button on screen, drawer exactly when CSS width < 1080, theme attribute applied. Window inner heights are 32 px less than the requested size (title bar).
- Mutation check: widening the run pickers made all 8 layout checks FAIL ("toolbar wider than viewport; inspector close button off screen"); reverted.
- Gate measured natively: **3 actions** at 1280×800 — Open sample, Jump to first difference, one scroll in the inspector to reach the Candidate snapshot (the Baseline snapshot is on screen without scrolling). Meets "≤ 3", no margin.
- UI tests (jsdom) 18: gate path, statuses in words, keyboard + Escape focus return, swap/pickers, loading → error → retry, empty, ambiguous explanation, large payload, 20 000-row virtualization (< 100 rows in DOM, jump to row 19 500), theme persistence, rail states.

Pending:
- Native screenshots: **done** (`pnpm smoke:shots`, 8 PNGs in `docs/screenshots/04/`: 1280×800, 1024×700, 1440×900 and 1280×800 @125 % in light and dark, real WKWebView window at 2× Retina). Reviewed by eye: no clipping, drawer below 1080 CSS px. The first attempt caught a macOS Screen Recording consent dialog for the terminal over the 1280×800 shots; they were retaken clean. `smoke_capture` is now async with a 15 s timeout, so a pending consent prompt fails the shot instead of hanging the run (an earlier hang hit the 120 s app timeout).
- **Gate by Tony's hand**: open the sample, jump to `cache.merge`, read both snapshots.
- VoiceOver not tested (stage 14). Large real runs still send every payload through IPC (16.6 MB at 20k rows, see stage 03); the UI handles 20k rows, the transport does not page yet.

## Stage 05 — workspace, session and notes · done (human gate pending)

Storage (`src-tauri/src/storage/`, `rusqlite` 0.40 with bundled SQLite; 0.43 needs rustc 1.89):
- DB `branchdesk.sqlite3` in Tauri's app data dir (for this identifier: `~/Library/Application Support/dev.branchdesk.desktop/`, path not checked by hand), or `$BRANCHDESK_DATA_DIR` (smoke and tests always use a temp dir). WAL, `synchronous=FULL`, `foreign_keys=ON`, busy timeout 2 s.
- Schema via `PRAGMA user_version`, each step in one transaction with its version bump (`storage/migrations.rs`): v1 workspace / investigation / run (+ source) / evidence / note, v2 session. A DB newer than the build is refused **before anything is written** (no WAL switch either).
- Evidence = sanitized snapshot + provenance in one row, **no foreign key to run**: deleting a run (buffer) keeps the pin readable. `live_ref` is an optional hint and may dangle. `pin()` redacts sensitive keys again (`domain/sanitize.rs`), whatever the caller sent, and writes evidence + first note + investigation touch in one transaction.
- Runs are `temporary` (buffer) or `recorded`. Temporary rows are dropped at startup, since their buffer is gone; their pins stay. Live capture that creates temporary runs arrives in stage 07; today only the sample's recorded runs exist and no UI creates temporary runs.
- Notes: optimistic locking with `revision`; a stale save returns `conflict` and writes nothing. `note_save` returns only after COMMIT.
- Search: case-insensitive substring over note bodies and evidence titles across all investigations of the workspace (`LIKE` with escaped `%`/`_`; ASCII-only case folding, no FTS yet).
- Session per workspace (`session` table): open investigation, view, run pair, row anchor, inspector open.

IPC (`commands/workspace.rs`, DTO v1, golden `src-tauri/tests/golden/investigation_sample.v1.json` from a deterministic store): `workspace_open`, `investigation_create|rename|open`, `sample_investigation_open`, `pin_compare_row` (Rust recomputes the comparison and snapshots the row itself; the WebView only sends the anchor), `note_create|save|get`, `workspace_search`, `session_save`, `window_close_ready`. A store that fails to open (e.g. newer schema) does not stop the app: the sample still works and notes say why they are off.

Row identity: `RowAnchor` = sample + run pair + volatile options + event index on each side, not the row number.

Close / quit: the first close (window close or quit request) is held, the WebView gets `branchdesk://close-requested`, flushes pending note saves and the session, then calls `window_close_ready`; after 4 s the window closes anyway. Unsaved text is also mirrored to a local draft (WebView localStorage) until saved and offered back on the next open ("Recovered text…").

UI: sidebar Workspace → Investigations (New, Rename inline with validation, switch) → Compare / Runs / Notes. Inspector: **Pin and add note** → note box focused, status `Edited / Saving… / Saved / Failed` (+ Retry) / `Not saved` on conflict (Keep my text / Use the saved version). Notes view: workspace search, notes with the pinned snapshot summary read from the store, "Show row in Compare", New note (works in investigations without runs). Last session is restored on launch with no clicks.

Verified on this Mac:
- Rust store tests (17): fresh DB in WAL; v1 DB with data upgraded to v2 with data intact; newer schema refused with file bytes unchanged; reopen keeps data + session; pin redacts `Authorization` before it reaches the file; deleting / discarding a temporary run keeps evidence, snapshot and note; recorded runs survive; conflict from the same and from a second connection; lock held by another connection → `db_busy`, nothing written, retry succeeds; injected write failure (temp trigger) rolls back evidence + note together; injected failure on save keeps the last saved text; search scoping, wildcard escaping, snippet with Vietnamese text; limits.
- Kill/reopen (`tests/storage_kill.rs`): a child process saves continuously, gets SIGKILL after 27–90 acknowledged saves, 10 rounds on one file: `integrity_check` ok each time, no acknowledged revision lost, body consistent with its revision. This covers process crashes, not power loss.
- UI tests (jsdom, fake store) 9 new: gate (note from Compare → restart → same row + text), `Saving…` until commit, Failed + Retry, draft recovered after a restart with a failing store, conflict both ways, close handshake saves before `window_close_ready`, Notes search → row, investigations create/rename/validate + note without runs, store unavailable.
- **Native gate** (`pnpm smoke`, real WKWebView, 3 launches on one temp store): launch 1 pins `cache.merge` and saves a note (Edited → Saved), runs the layout matrix with the note open, closes through the real window close; launch 2 restores Compare on row 14 with the note and Saved **with no clicks**, then types and closes immediately; launch 3 reads the DB over IPC: the edit typed just before closing is saved (revision 3), search finds it.
- Mutation check: removing the flush from the close handler made launch 3 FAIL (DB had the old text; the UI fell back to the local draft); restored.
- Native screenshots `docs/screenshots/05/` (8, both themes, note open in the inspector), reviewed.

Pending / not verified:
- **Gate by Tony's hand**: `pnpm dev` → Open sample → Jump to first difference → Pin and add note → type → quit → `pnpm dev` again: same row and text.
- Quit with **Cmd+Q** goes through the same handshake in code (`RunEvent::ExitRequested`), but only the window-close path was driven natively.
- Concurrent edits are only possible from two connections (tested in Rust); the app has one window, so the conflict UI is exercised by UI tests only.
- Power-loss durability (`synchronous=FULL` is set, not tested). Disk full on the real filesystem (simulated with a trigger only).
- Theme is still in localStorage, not in the DB. Smoke and tests change the theme only temporarily, but WebView localStorage is shared with the real app on this Mac.
- With a note open, the stage 04 measure (Candidate snapshot within one scroll) gets longer: the note box sits above the snapshots.
- First launch after a rebuild took 28–85 s twice and 7 s another time; later launches take under 1 s. Probably Rosetta translating the new x86_64 binary, not investigated.

## Stage 06 — Git context · done (human gate pending)

Read-only Git adapter (`src-tauri/src/sources/git.rs`):
- git CLI with structured argv and `current_dir` = the chosen folder, never a shell. Only `rev-parse`, `status`, `diff`, `log`, `rev-list`, `--version` can run; anything else is refused before spawning (`git_refused`). Commit ids are checked to be hex before they reach argv.
- No writes to the repository: `GIT_OPTIONAL_LOCKS=0` (status), `-c diff.autoRefreshIndex=false` (**`git diff` rewrote `.git/index` without it, even with `GIT_OPTIONAL_LOCKS=0` — found by the read-only test on git 2.49**), `core.fsmonitor=false`, `--no-ext-diff --no-textconv`, no pager, `GIT_TERMINAL_PROMPT=0`, `GIT_DIR`/`GIT_WORK_TREE`/`GIT_INDEX_FILE`/… removed from the env, `LC_ALL=C`.
- Every call has a 10 s timeout (child killed) and an output cap. git is found via `$BRANCHDESK_GIT`, `PATH`, then `/opt/homebrew/bin`, `/usr/local/bin`, `/usr/bin` (Finder-launched apps get a short PATH).
- Snapshot: repo root / git dir / linked worktree; HEAD oid, short, branch or detached, unborn branch, subject, date; upstream ahead/behind; status (porcelain v2 `-z`, ≤ 500 entries); staged and unstaged diff (file list from `--numstat -z` for exact paths incl. spaces/Unicode/renames/binary, hunks from the patch). Bounds: 300 files per side, 64 KiB per file, 1 MiB raw patch per side; each limit sets a flag + a warning. Untracked files: paths only. Busy repo: `index.lock` or a merge/rebase/cherry-pick/revert/bisect in progress is reported as a warning; the lock is never touched.
- Sanitizing before storage: files with sensitive names (`.env*`, `*.pem`, `*.key`, `id_rsa*`, keystores, `credentials`, …) and diffs containing a private key keep the path only; other lines go through `sanitize::redact_line` (value after `password|secret|token|api_key|authorization|…` `=`/`:` → `[REDACTED]`). Heuristic: errs toward hiding (`tokenizer = …` is hidden too) and cannot catch a secret with no telling key.

Storage: migration **v3** `git_snapshot` (workspace, run `ON DELETE SET NULL`, captured_at, repo_root, head_oid, JSON data). A snapshot is a stored value: it stays readable after a branch switch, after its run is deleted, or when the repository is gone. `workspace.root_path` now holds the chosen repository (top level, even if a subfolder was chosen).

IPC (`commands/git.rs`, DTO v1, golden `src-tauri/tests/golden/git_context.v1.json`, machine paths normalized): `workspace_choose_repo` (native folder picker run from Rust via `tauri-plugin-dialog`; **the WebView gets no dialog permission**), `workspace_set_repo`, `run_capture_git` (git runs outside the store lock), `git_context`, `git_compare` (stored snapshots for both runs + commits/files between the two HEADs read now from the repo; uncommitted comparison from the stored snapshots), `pin_git_change` (evidence `git_hunk` / `git_file` copied from the stored snapshot, not the live repo, + note, one transaction).

UI: sidebar shows the workspace repository; new **Git** view (runs on the left with their branch @ HEAD and *Record current Git state* / *Record again*; recorded state with badges for detached HEAD, no commits yet, linked worktree, repository busy; Staged / Unstaged / Conflicted / Untracked; each file with *Pin file*, each hunk with *Pin hunk*, note editor inline once pinned; withheld/binary/redacted/truncated stated in words). Compare gets a Git strip under the toolbar: both sides' branch @ HEAD and uncommitted counts, commits only in candidate/baseline + files that differ + latest subject, uncommitted paths that differ, *Open Git context*. Notes shows git pins as recorded (branch @ HEAD, side, hunk lines). Session restores the Git view.

Why "Record current Git state" is a button: the sample runs are synthetic and were recorded long ago; recording a run's Git state at run start happens when live capture exists (stage 07), through the same `capture_for_run`.

Verified on this Mac (git 2.49.0 `/usr/local/bin/git`):
- Adapter tests on temp repos the tests create with isolated config (8): branch/HEAD/status/staged+unstaged; Unicode path with spaces; binary; `.env` withheld; password redacted, no secret anywhere in the serialized snapshot; **read-only: every file incl. `.git` (content + mtime) unchanged after capture with a stale index**; unborn branch (staged diff works with no commit); detached HEAD; linked worktree (+ subfolder resolves to top level); `index.lock` and `MERGE_HEAD` reported, lock left in place; old snapshot unchanged after branch switch + 2 commits, ahead/behind 2/0, commit subjects, changed files, uncommitted comparison; 305 files → 300 + 5 omitted, big file cut at 64 KiB, 1.2 MB patch cut and flagged; typed errors (not a repo, missing folder, refused `commit`/`checkout`, git not found, a git that hangs killed at the timeout); porcelain v2 / numstat parsers.
- Store: v2 DB with data upgraded to v3; snapshots kept after their run is deleted.
- End to end below IPC (`tests/git_flow.rs`): capture → pin hunk with note → stash, new branch, commit → capture candidate → compare (1 ahead, commit subject, files, uncommitted paths) → close and reopen the store → evidence still has main's hunk → delete the repo → stored context still readable, live part says why.
- UI tests (2 new): the whole flow incl. restart; capture timeout error shown; Git view restored; strip hint without context.
- **Native gate** (`pnpm smoke`, real WKWebView): the script makes a temp repo at `…/kho thử nghiệm` (spaces + Unicode) with staged, unstaged, binary, `.env` and a password. Launch 1: set repo, record Good on `main` (Unicode path, binary, `.env` withheld, value redacted, no secret on screen), pin the hunk + note (Saved), strip shows one side. **Between launches the script stashes, switches to `fix/dedupe-merge` and commits.** Launch 2: Notes still shows main's hunk (not the new content) and the note; record Bad on the new branch; strip shows `1 commit only in candidate, 1 file differs`, the commit subject and 6 uncommitted paths; layout checks pass. Launch 3: evidence + note read from the DB after 2 restarts. **After each launch the script hashes every file of the repo incl. `.git` (content + mtime): unchanged all 3 times.**
- Layout: the smoke layout check now also fails on any button outside the window and on main content wider than its pane. It caught the Git view being 37 px too wide (the nowrap repo path in an `auto` grid column); fixed, re-run PASS. Screenshots `docs/screenshots/06/` (8 layout + `git-view.png` + `compare-git-strip.png`), reviewed.

Pending / not verified:
- **Gate by Tony's hand** (week-2 gate): `pnpm dev` → Open sample → Git → *Choose repository…* (a real repo) → *Record current Git state* on Good → *Pin hunk* + note → switch branch in the terminal → quit → `pnpm dev` → Notes shows the old hunk; record Bad → Compare strip.
- The native **folder picker** was not driven (the smoke sets the path over IPC); its cancel path and sandbox behaviour are untested.
- Real large repositories (speed of `git status` on a big monorepo, fsmonitor off), submodules, sparse checkout, LFS pointers, network filesystems, repos with `safe.directory` ownership errors: not tested. Only git 2.49 (`/usr/local/bin`) was used; `/usr/bin/git` 2.50 was not.
- A busy repo whose `git status` waits on a lock was simulated with a hanging fake git (timeout), not with a real long-running git process.
- Redaction is heuristic (see above). Commit subjects are redacted the same way.
- The Git run list follows the store's run order, which for the sample is not the sample's order (runs share a timestamp); cosmetic.
- The strip lists the first 3 differing uncommitted paths alphabetically, so the interesting one (e.g. `src/cache.ts`) may be in the "…"; the Git view has them all.

## Stage 07 — live capture supervisor · done (week-3 gate pending: needs a device, stage 08)

Rust (`src-tauri/src/capture/`, tokio 1.54 with its own 2-worker runtime, `libc` for process groups):
- **Pipeline per capture:** source → reader task (`framer.rs`: splits bytes into lines; strips `\r`; cuts lines at 64 KiB and flags them; flags a last line without `\n` as partial; invalid UTF-8 → U+FFFD + flag) → **bounded mpsc (8192)** with `try_send` — the reader never waits; a full channel drops the newest line and counts it, and the capture task inserts a **Gap** item saying how many were dropped → capture task: sequence number, sanitizing (JSON lines: structural `redact` + operation/step/request_id; other lines `redact_line`) → **ring buffer** bounded by items (50 000) **and** bytes (32 MiB), counting evictions → recorder.
- **UI batching:** pull model. The UI calls `capture_poll(after_seq, max 2000)` every 100 ms (right away again when a batch was full), so there is no IPC message per line. `missed` tells the UI when lines left the ring before it read them (shown as a "Skipped" row).
- **Counters** (all exposed): received, accepted, dropped, stale (late lines of an old generation), gaps, invalid UTF-8, truncated, partial, bytes in, ring retained/bytes/evicted, rate (lines/s). Invariant tested: `received = accepted + dropped + stale`.
- **Generations:** each (re)start of a source gets generation n+1; lines from an older generation still in the channel are counted as stale, never shown. **Reconnect:** when the source ends (EOF, or the child exits while a grandchild still holds stdout), a Gap item says so, backoff 250 ms, restart; at most 5 restarts in a row (reset after 10 s healthy), then the capture stops with the reason. **Wake** (`Supervisor::wake`) adds a Gap ("the Mac was asleep…") and restarts every running source with a new generation.
- **Child processes:** spawned with argv (no shell), null stdin, in **their own process group**, `kill_on_drop`. Stop = SIGTERM to the group → SIGKILL after 1 s grace → reap → SIGKILL to any member left. stderr is drained continuously (sanitized, last 20 lines kept and shown). Stop waits for the task with a timeout. `stop_owner` (investigation switch), `stop_all` (app exit: `RunEvent::Exit`, and before the smoke's `process::exit`). At most 8 live captures; 16 finished ones are kept for reading.
- **Recording** (`recorder.rs`): a writer thread fed by a bounded channel; offering never blocks the capture (a slow disk → recorder drops are counted and written as a gap line later). Sequential JSON lines, `create_new`, flush every 1000 lines or 1 s, and flush + `fsync` on stop. Size limit (512 MiB default) → `limit_reached`, live continues. `ENOSPC`/`StorageFull` → `disk_full`, live continues. Open/write error → `failed`. Files: `<data dir>/captures/<run id>.jsonl`.
- **Synthetic source** (`source.rs`): v1 events at a set rate. Profile *faults* (first generation): burst of 5000 lines at once, an invalid UTF-8 line, a 300 000-byte line, a `token=` line with CRLF, steady lines, then a partial line and **exit** → reconnects as generation 2 (steady).

IPC (`commands/capture.rs`, DTO v1, golden `tests/golden/capture_poll.v1.json`): `capture_start(investigation, source, record)` creates a **temporary** run, starts the capture and records the run's Git state in the background (stage 06 adapter) when the workspace has a repository; `capture_stop` / `capture_stop_investigation` write event count + counters + recording state into the run's origin and make it **recorded** when the recording kept lines (live-only runs are dropped at the next start, as before); `capture_poll`, `capture_list`, `capture_simulate_wake`. **The WebView cannot pass a command line**: sources are an enum Rust resolves (synthetic profiles; `smoke_process` only in smoke mode, from `BRANCHDESK_SMOKE_CHILD`). New store method `update_run`.

UI (`src/features/capture/`): new **Live** view. Source picker, *Record to disk*, *Start capture* / *Stop capture*. Status line (state, source, generation, rate), counters (received, in buffer + evicted, dropped, gaps, malformed), recording line in words (size of limit, finished, limit reached, **disk full**, failed, lines not recorded), source messages (stderr). **Following, pausing the view and stopping are separate:** scrolling up or *Pause view* stops following but capture continues ("View paused, capture continues: N new lines"), *Follow live* jumps back; *Stop capture* ends the source. Windowed list (only visible rows + 20 rendered, 22 px rows; the view keeps the last 5000 lines, Rust keeps more). Gap/source rows and flags (invalid UTF-8, cut at 64 KB, no line end) in words; click a line for its full text. One state update per poll batch. Coming back to the view (or restarting the UI) reattaches to a running capture; opening another investigation stops its captures.

Verified on this Mac:
- Unit tests (23, `capture/tests.rs`, real `/bin/sh` children): framer (chunk boundaries byte by byte, CRLF, long, partial); sanitizing + request_id; ring bounds by items and bytes + missed; stale generation; **reader never blocks with a stuck consumer (990 of 1000 dropped and counted)**; steady 500/s for 2 s: 0 dropped, no seq holes; faults: burst, 1 invalid/1 cut/1 partial, no secret in any item, reconnect to generation 2; restart budget; missing binary → failed; **wake → gap + generation 2**; **child + grandchild gone after stop**; **child that ignores SIGTERM killed after grace**; child exits while grandchild holds stdout → ended, group killed; stderr drained, last 20 kept, redacted; **30 start/stop rounds, no pid left**; **24 concurrent starts/stops racing a `stop_owner` (owner switch)**: other owner unaffected, then `stop_all`, no pid left; capture limit; recording sequential + fsync (lines = items, in order, no secret); record limit → live continues; **disk full (ENOSPC writer) → `disk_full`, live continues, 0 live drops**; file cannot be created → failed; **stop with a slow recorder and no UI reader is bounded (< 6 s) and counts recorder drops**; channel of 1 → drops counted, gap shown, counter invariant.
- Below IPC (`tests/capture_flow.rs`): recorded run becomes `recorded` with the right event count and file line count; live-only run stays temporary and is discarded; unknown investigation leaves nothing behind; smoke source refused outside smoke mode.
- UI tests (4): batching (commits < lines/10), pause keeps capturing, stop → recorded run listed; investigation switch stops the capture; gap / malformed / disk full in words, detail of a line; reattach after view switch and after restart.
- **Native smoke (real `.app`, WKWebView, debug build, x86_64 under Rosetta):** launch 1: **500 lines/s for 10 s with recording: 5015 lines, 0 dropped, 97 list commits for 5016 items, read→frame latency p50 63 ms, p95 110 ms, max 119 ms** (second run: 4991 lines, 98 commits, p95 109 ms) — budget p95 ≤ 250 ms; layout checks pass during capture. Faults profile: burst + malformed lines counted, source exited, reconnected as generation 2, no secret on screen. Simulated wake → gap + generation 2. A real child process (shell script with a grandchild) stopped in 3–4 ms; another left **running while the window closes**. **After every launch the script checks every pid it started: none running.** Launch 2: the recorded live run is still there (5025 lines, `recorded`); live-only runs were dropped at startup. Screenshots `docs/screenshots/07/` (`live-steady.png`, `live-faults.png` + layout set), reviewed.

Pending / not verified:
- **Week-3 gate** ("unplug the cable, reconnect, stop cleanly") needs adb and a device: stage 08. Today's reconnect is tested with sources that exit, not with a USB unplug.
- **Real sleep/wake** is not wired to macOS notifications (`NSWorkspaceWillSleep/DidWake`); only `Supervisor::wake` / `capture_simulate_wake` is tested.
- **Orphans after a hard crash** of Branchdesk: children are in their own process group and `kill_on_drop` covers normal exits and panics, but after `kill -9` of the app they keep running. No ownership file / startup sweep yet (needs a safe id, e.g. a pid file with start time in the data dir) — to do with adb in stage 08.
- Disk full was simulated with a writer returning `ENOSPC`, not with a real full volume.
- Latency was measured in the debug build under Rosetta (blocker 1); not budget evidence for arm64 release. Rates above 500/s in the UI were not measured natively (unit test: 5000/s through Rust without drops).
- Git state at live-run start runs in the background; it is covered by stage 06 code but not asserted in the smoke for live runs.
- The Live view shows the last 5000 lines; older lines are in the Rust buffer / recording but there is no scrollback past that or search yet.

## Stage 08 — Android over adb · done (physical-device checks pending)

Adapter (`src-tauri/src/sources/adb.rs`):
- **Finding adb**, in order: `BRANCHDESK_ADB`, the binary chosen in Branchdesk (setting, migration **v4** `app_setting`), `$ANDROID_HOME` / `$ANDROID_SDK_ROOT` `/platform-tools/adb`, `~/Library/Android/sdk/platform-tools/adb`, `PATH`, `/opt/homebrew/bin`, `/usr/local/bin`. A candidate must answer `adb version`. The UI says which rule found it. **Choose adb…** is a native file picker run from Rust (the WebView never names a binary); *Find adb automatically* forgets the choice.
- **Allowlist**: only `version`, `devices -l`, `-s S get-state`, `-s S emu avd name`, `-s S shell pidof|ps -A -o USER,PID,NAME|pm list packages -3|echo $EPOCHREALTIME`, `-s S logcat -v epoch -b main,system,crash -T <time>`; everything else is refused before spawning. Every device command carries `-s <serial>`. Serial, package, tag and time are checked before they reach argv (`adb shell` hands arguments to the device shell). Timeout 10 s, output cap 1 MiB. Nothing changes the device (no install, `am`, `pm clear`). The shared adb server daemon is adb's own and is left alone.
- **Devices**: serial, state (device / offline / unauthorized / no permissions / other / not connected) with what to do in words, model, transport id, and the **AVD name** for emulators (two emulators here report the same model `sdk_gphone64_arm64`; the list says `Pixel (emulator-5554)` vs `Pixel_4_XL_API_32 (emulator-5556)`). A device that is not usable cannot be chosen; the start command re-checks and refuses it (`device_not_ready`, `device_not_found`).
- **Apps**: running app processes (from `ps`, app users only) merged with third-party packages; "All processes" or one package; optional tag filter.

Capture source (`capture/source.rs`, on the stage 07 supervisor):
- `adb logcat` is a child **owned by the capture** (own process group, stopped like any source). A filter task between logcat and the supervisor keeps lines of the app's pids (and tag), and follows the app: `ActivityManager: Start proc N:pkg`, `Got obituary`, `Zygote: Process N exited`, plus `pidof` every 2 s as a fallback. Markers in the stream: "Following pkg (pid …)", "pkg is not running; waiting for it to start", "pkg started (pid N)", "pkg restarted: pid A → B", "pkg process N ended".
- Lines keep their logcat header as `log {device_ms, pid, tid, level, tag}` (new optional field in `LiveItem`, golden unchanged); the message is what gets parsed, so JSON messages are redacted structurally and their `request_id` / operation / step are found.
- **Disconnect**: logcat ends (exit 255) → gap "The source ended (exit code 255). Reconnecting (attempt 1)." Before restarting, the supervisor asks the source whether it is there (`get-state`); while not, the capture is `reconnecting` with `waiting: "emulator-5556 is not connected."` (or offline / unauthorized), shown in words, **without using up restarts**, for up to 10 min, then it stops with the reason. When the device is back, the next generation starts logcat with `-T <last device time seen>`: lines logged while away are read, lines already shown are skipped (same ms: by content hash). Restarts of the app while away are reported from the pid lists.
- **Pin**: shift-click selects a range; *Pin line(s)* stores up to 200 lines as evidence `log_lines` (sanitized text, device time, level, tag, pid, request id) with an inline note; Notes shows them from the store. **Find request** / *Show request req_…*: lines in the buffer with that request id (`capture_find`).
- IPC (DTO v1): `android_status`, `android_choose_adb`, `android_forget_adb`, `android_apps`, `capture_start` with `{kind: "android", serial, package, tag}`, `capture_find`, `pin_capture_lines`; smoke only: `smoke_fake_adb`.

**Privacy fix (regression test added):** JSON redaction only hid the contract's exact keys (`access_token`, `password`, …), so a log line `{"payload":{"token":"…"}}` reached the live view and the recording. Found by the emulator gate. `redact()` now also hides any key containing a secret word (`token`, `csrfToken`, `X-Api-Key`, `db_password`, `Set-Cookie`, …), like the free-text redaction; it errs toward hiding (`tokens_used` is hidden). The contract's ingest check is unchanged.

**UI bug fixed (found by the native smoke):** the device picker reported the chosen app in an effect after render, so *Start capture* clicked right after choosing an app could start "all processes". It now reports the choice in the same event. Also: `capture_start` ignored Android requests (the Rust test called the inner function); it now goes through `resolve_request`, which the fake-adb test drives with the JSON the WebView sends. Source and *Record to disk* controls are hidden while capturing (they showed defaults, not the running capture's settings).

Verified on this Mac:
- Parser tests (6) on transcripts shaped like adb 36 / Android 12–14 output (made-up packages): every device state incl. `no permissions (…)` and noise lines, AVD name, version, epoch parsing, input checks (`x; reboot`, `$(id)`, `-s`…), allowlist (install / reboot / root / `emu kill` refused), `ps` + packages merge, logcat epoch lines incl. tags with spaces and invalid UTF-8, process events.
- `tests/android_flow.rs` with **`src-tauri/tests/fake-adb/adb`** (shell script, synthetic devices; controlled through files): device list + names; unauthorized / unknown serial / bad package refused before anything starts; only the chosen device's and app's lines; level/tag; secrets redacted; request search; pin 3 lines + note; app restart 5100 → 5200 followed; unplug → gap + `waiting` (+ "offline" named); replug → generation 2 and **no line shown twice although the fake replays its last 5 lines** (mutation check: with the dedupe disabled the test fails); stop → every logcat the fake ran is gone; app not running → waited for, then followed.
- UI tests (4): device list with states, unauthorized not selectable, nothing pre-chosen with two usable devices, app picker, lines with level/tag; pin a shift-selected range + find a request + Notes shows the pin; adb missing message; waiting state in words while Notes stays usable.
- **Gate on two real emulators** (adb 36.0.0 from Android Studio's SDK, AVDs `Pixel` = API 34 and `Pixel_4_XL_API_32`, both arm64, run headless `-read-only`; same model name): both listed and told apart; capture on `emulator-5556` only (tag filter and `com.android.settings` by package) — a JSON line logged on 5554 did not appear, the one on 5556 did, redacted, `request_id` found and searchable; **app restart `am force-stop` + `am start`: "com.android.settings restarted: pid 11790 → 11977"** and 151 lines from the new pid; **unplug = `adb emu kill` of 5556 mid-capture: both captures `waiting: not connected` after 1.7 s, gap recorded; while away a line was pinned with a note and the investigation reopened from the store; 5554 untouched**; emulator booted again after 4.8 s → generation 2, a new line arrived, the old one still shown once; stop → no `logcat` process left. Run twice (second run numbers above). Emulators were shut down afterwards.
- **Native smoke** (real `.app`, fake adb via `BRANCHDESK_ADB`): device list (3, unauthorized refused with its fix, two emulators of one model told apart), Pixel_B chosen, 24 lines all pid 5100 of the app, all from emulator-5556; restart marker and lines from pid 5200; pinned a line, unplugged → "Waiting: emulator-5556 is not connected." + gap, **Notes usable and showing the pin while unplugged**, replugged → generation 2, 35 request lines none repeated, stopped in 51 ms. After each of the 3 launches the script checks every logcat pid the fake ran: none left. Stage 07 numbers re-measured: 500 lines/s p95 112 ms, 0 dropped. Screenshots `docs/screenshots/08/` (`android-unplugged.png`, `android-notes-while-unplugged.png` + earlier set), reviewed.

Pending / not verified:
- **Physical phone with a USB cable**: no phone was attached to this Mac. Unplugging a real cable, the `unauthorized` prompt, `offline` and `no permissions` were seen only in transcripts and the fake adb, not on a device. Gate step to do by hand: `pnpm dev` → Live → Android device → phone → app → Start → pull the cable → "Waiting: … not connected." → plug back → generation 2, no repeated lines → Stop.
- Wireless debugging (`adb pair` / mDNS serials) accepted by the serial check but not tried.
- The native file picker for adb was not driven (the smoke uses `BRANCHDESK_ADB`); its cancel path is untested natively.
- Logcat reconnect uses the device clock; if the device clock jumps backwards between generations, lines older than the cursor are skipped. Device time and Mac read time are both shown (device time for log lines, read time for markers), so rows from a device whose clock differs from the Mac's are not in one time order.
- `pidof` polling costs one adb call every 2 s per app capture. Very chatty devices (system-wide capture) were not measured for throughput.
- Orphan sweep after a hard crash and real sleep/wake (from stage 07) are still open; an adb logcat child left by a `kill -9` of Branchdesk would keep running until the device goes away.

## Stage 09 — backend log, service, HTTP with correlation · done (gate passed against fakes; real backend pending)

Storage: migration **v5** (`backend_source`, `http_request`, `http_env`, `http_exchange`) + upgrade test (v4 data kept, settings kept). Secret variable values are **not** in SQLite: `storage/secrets.rs` stores them in the **macOS login Keychain** (generic passwords, service `dev.branchdesk.desktop`, account `<workspace>/<env>/<name>`; `BRANCHDESK_KEYCHAIN_SERVICE` overrides it for the smoke). The WebView only learns whether a secret is set.

Backend sources (`commands/backend.rs`, capture sources in `capture/source.rs`):
- **Log file tail** (`file`): a file chosen with the native picker. Follows from its end (or from the start if asked). An unfinished line (partial write) waits for its end and is never shown cut. **Truncation** (size below the read offset, e.g. copytruncate) and **rotation** (inode change at the path) are detected every 100 ms and said in words; the rotated file is read to its end before switching; a file that does not exist yet is waited for.
- **Service** (`service`): a program chosen with the native picker; name and arguments are edited in the UI, the working folder is chosen with the folder picker. It runs **only when the user presses Start**, in its own process group, stdout and stderr both in the capture (stderr marked); when it exits the capture stops and says so — **never restarted on its own**. A missing working folder is refused.
- `CaptureInfo.source_kind` (`android` / `file` / `service` / …) decides the side in correlation (mobile / backend). Several captures can run in one investigation; the Live view switches between them ("Also capturing: …") and *New capture* opens the source picker without stopping the one shown.

HTTP (`sources/http.rs`, `commands/http.rs`, view **HTTP**):
- Saved requests per workspace (method, URL, headers, body, timeout, request id header), variables per environment **local / staging** (`{{name}}`; missing ones are named and nothing is sent).
- **One attempt per click**: reqwest with `retry::never()` and no redirects followed (a 302 is shown as it is). A **POST / PATCH that was sent before is refused (`confirm_repeat`) until the user confirms** ("Send again anyway"); nothing is ever re-sent automatically. Timeout per request; **Cancel** (the exchange says the server may still have received it). Body preview up to 256 KiB (cut flagged).
- Each send gets a new correlation id in the request id header (`X-Request-Id` by default; the user's own value wins). History keeps every send (sanitized).
- **Redaction before disk and IPC**: `Authorization`, `Cookie`, `Set-Cookie`, API key headers; JSON secret keys; the workspace's **configured fields** ("Also hide these fields", stored as a setting, applied to HTTP and to captures started afterwards); URL passwords and secret-looking query parameters; and **every Keychain secret value wherever it appears** (request, response, error text, and live capture lines — the supervisor keeps known secret values in memory). Broken JSON is described (line/column), not hidden. Export does not exist yet (stage 13); the same redaction will apply there.

Correlation (`correlate_request`): for one request id, every capture of the investigation (lines whose `request_id` matches or whose text contains it) grouped as Mobile / Backend / Other, plus HTTP sends with that correlation id. **When no backend line carries the id**, the backend lines read within 2 s of the anchor line are listed under a warning ("a guess, not a match") with **Link by hand**, which pins both lines as evidence `manual_link` (basis: time, delta ms, "no shared id"). From the HTTP view, *Find in captures* opens the same panel for a send.

Two privacy bugs found and fixed this stage (regression tests added):
- A backend log line `{"auth": "Bearer <token>"}` kept the token (`auth` is not a secret key name). `redact()` now also hides any string value shaped like `Bearer|Basic|Token|Digest <value>`, and known Keychain values are hidden in every capture.
- The new credential check sliced strings by byte and **panicked on the smoke's repo path `kho thử nghiệm`** (found by the native smoke: the Git capture never answered and the UI waited). Fixed with checked slicing; Unicode regression test.

Verified on this Mac:
- Unit: HTTP templating, missing variables, header injection refused, secrets kept out of what is stored, bodies (JSON/invalid/binary/text/cut), URL redaction; tail (partial write shown once complete, truncate, rotate with the old file drained, missing file appears; ids in order, none lost or repeated); service (cwd honoured, stderr marked and redacted, exit → stopped, not restarted; missing folder refused); configured fields in JSON and `key=value` text; Keychain round trip on the real login keychain (ignored by default, run: PASS, item removed).
- **`tests/backend_flow.rs` against a fake server on 127.0.0.1** (std TcpListener; counts hits per path): two sends of the same POST → second refused until confirmed → exactly 2 hits, 2 ids, each id finds only its own backend line + its exchange; tokens absent from exchanges, from the backend capture and from the SQLite file; **timeout** 300 ms → `timeout` in < 1.5 s and 1 hit (no retry); **cancel** after 200 ms → `cancelled`; **broken JSON** → `invalid_json` with position; **401**, **500** recorded with their bodies; **302** not followed; 1 MiB body cut at 256 KiB; **rotate** (server renames its log) → capture says so and the next line arrives; missing variable named. **Gate**: fake-adb phone requests `req_emulator-5556_N`, the backend logs ids 3..6: `req_…_4` → exactly its backend line (not 3 or 5); a request the backend never logged → only near-in-time lines, linked by hand as `manual_link`.
- UI tests (3): gate through the Live view (backend + mobile captures side by side, *Find in all sources*); near-in-time link by hand; HTTP send, confirm before resending a POST, secret shown as "stored in Keychain", broken JSON described, hidden fields saved.
- **Native smoke** (real `.app`; Node fake backend on 127.0.0.1 that also logs the fake phone's even request ids; real login Keychain with a smoke-only service name): backend log capture + Android capture at once; `req_emulator-5556_120` → 1 mobile line and its 1 backend line; `req_…_119` (never logged by the backend) → near-in-time lines, linked by hand; HTTP POST sent, resend refused until confirmed, then sent: **the fake backend received exactly 2 POSTs**; each send finds its backend line; the token never appears in the UI or the backend capture; after a restart the request and variables are back and the token is still in the Keychain (value never sent to the WebView); the last launch removes the smoke's Keychain item and the script confirms with `security find-generic-password` that none is left. Screenshots `docs/screenshots/09/` (`correlation.png`, `http.png` + set), reviewed.
- Smoke reliability: 5 runs today, 4 PASS. The failing one (with screenshots) timed out waiting for the backend capture to start, before per-check diagnostics existed (`smoke_log` now prints each check as it ends, with its error); not reproduced in the 3 runs since.

Pending / not verified:
- **No real backend or real app**: the gate ran against fakes (fake adb phone + Node/Rust fake servers). "Click a real mobile request → its real backend event" needs an app that sends a request id to a backend that logs it (stage 12's demo app). Real log rotation tools (logrotate/newsyslog, copytruncate) were simulated by rename / `set_len(0)`.
- Native file / folder / program pickers for backend sources were not driven (the smoke adds its file source over a smoke-only command); a **service** source was tested in Rust tests only, not natively from the UI.
- Keychain access prompts: items written and read by the same unsigned build did not prompt; after a rebuild (new code signature) macOS may ask for access to items created by an earlier build — not observed, not tested. Signing is stage 16.
- HTTPS was not exercised (all fakes are plain HTTP on loopback); TLS uses rustls with the platform verifier. No proxy support.
- Correlation looks only at what is still in each capture's live buffer and at HTTP sends of the same investigation; recorded files are not searched yet. Near-in-time uses the Mac read time of each line, not device clocks.
- A panic inside a Tauri command leaves its IPC call unanswered (the UI waits); found while fixing the Unicode bug. Panics are bugs, but a UI timeout per command is not implemented.
- One smoke failure out of five is unexplained (see above).

## Stage 10 — iOS Simulator · done (week-4 gate: see below)

Adapter (`src-tauri/src/sources/simctl.rs`), independent of adb:
- Needs **full Xcode**: `xcode-select -p` (or `DEVELOPER_DIR`) must contain `Platforms/iPhoneSimulator.platform`; with only the Command Line Tools, or nothing selected, the status says so with the fix (install Xcode, `sudo xcode-select -s …`) and that Android, backend and the rest keep working. `BRANCHDESK_SIMCTL` points at a stand-in (tests, smoke).
- **Allowlist**: `simctl help`, `list devices --json`, `spawn <udid> launchctl list`, `appinfo <udid> <bundle>`, `spawn <udid> log stream --style ndjson --level debug [--predicate …]`. Nothing boots, shuts down, erases, installs or launches. UDIDs, bundle ids and predicate words are checked (a predicate cannot be extended: no quotes, backslashes or operators). The stream format was checked with `xcrun simctl spawn <udid> log help stream` on **Xcode 26.4 (17E192)**: `--style ndjson` exists; recorded transcripts: header line `Filtering the log data using …`, `logEvent` objects (`eventMessage`, `timestamp` with offset, `processID`, `threadID`, `messageType`, `subsystem`, `category`, `processImagePath`), shutdown → stream exits **137**, `spawn` on a shut-down device → exit **149** "device is not booted".
- **Devices by UDID**, booted first; labels carry runtime and UDID start because names repeat across runtimes (this Mac: 23 simulators, 2 share a name — `iPad mini (A17 Pro)` on iOS 26.4 and 18.1). Only booted ones can be chosen; the others say how to boot them.
- **App / process**: running apps from `launchctl list` (`UIKitApplication:<bundle>`) with their executable from `appinfo` (the name log predicates match), or any process by name, optional subsystem.
- **Platform metadata stays in the adapter**: unified-log events become generic `logline` items (device ms, pid, tid, level letter D/I/N/E/F, tag `subsystem:category`, message); image paths (which contain the user's home) are reduced to the process name. `lossEvent` → gap "the simulator's log dropped N messages"; other event types (activity, signpost…) → said once and skipped; lines in an unknown format → counted and said.
- Capture source `Simctl` on the stage 07 supervisor: pid change of the followed process → "X restarted: pid A → B"; shutdown → gap + **waiting** "… is shutdown. Boot it in Simulator.app or run `xcrun simctl boot <udid>`"; boot again → next generation, with a note that events of the down time are not available. `source_kind = "ios"`, side **mobile** in correlation (stage 09).

**Comparing recorded runs** (`commands/recorded.rs`): a recorded live run (any platform) is read back from its recording; lines with `operation` + `step` become v1 events (correlation ids, payload, device time as `source_time`), other lines are counted and left out; a gap in the capture marks the next event (`quality.gap`), so the engine treats the interval as incomplete. `compare_recorded_runs` feeds the **same engine and the same Compare screen** as the sample. UI: Runs → **Recorded live runs** → pick baseline / candidate → **Compare these runs**; the Compare toolbar switches between recorded runs; *Back to the sample comparison*. With one mobile source per side, `android:<serial>` and `ios:<udid>` pair by kind.

UI: Live → **iOS Simulator** (Xcode status or how to fix it, simulators with state and fix, process picker, subsystem, "iOS Simulator only … physical iPhones are not supported"). Level `N` shows as "Default". Docs: **`docs/onboarding.md`** (what each source needs; iOS scope) and **`docs/release-notes.md`** (draft; "iOS: Simulator only") — new this stage.

**Flaky golden fixed:** `capture_poll.v1.json` held `retained_bytes`, which depends on how many digits the real pid has (782 vs 781 between runs); the test now normalizes it like the pid.

**UI race found and fixed (regression test):** starting a capture while another one was shown could switch the view back to the old capture — a poll of the old capture answering after `setInfo(new)` but before React re-rendered. It was the unexplained smoke failure of stage 09 (it reappeared twice here with the new per-check diagnostics). The Live view now remembers synchronously which capture is shown and ignores answers about any other. The test reproduces the ordering (fails without the fix, passes with it).

Verified on this Mac:
- Unit: transcripts (device list with repeated names and an unavailable runtime, launchctl, appinfo, ndjson incl. `activityCreateEvent`, `lossEvent`, a log event without message, broken JSON, header line; timestamps with offsets checked against Python), input checks (predicate injection, `booted` refused as UDID), allowlist (`boot`, `shutdown`, `erase`, `install`, `launch`, `spawn … rm` refused), `--style ndjson` argv; recorded → events (envelope vs payload, gap on the next event only, RFC 3339 times).
- `tests/ios_flow.rs` with **`tests/fake-simctl/simctl`**: list + labels, not-booted / unknown / bad input refused, running apps with executables, Ledger followed (pid, level N, tag, request id, secrets redacted), unknown types / loss / junk line said, restart 7100 → 7200, **two simulators at once without mixing**, shutdown → exit 137 → gap + waiting while the other simulator keeps running, boot → generation 2 with no repeated lines, every stream process gone after stop.
- `tests/cross_platform_compare.rs`: recorded iOS (fake simctl, with a shutdown in the middle) and Android (fake adb) runs → one comparison: one `mobile` source pair matched by kind, each run with its own device's events only, the gap on the event after the shutdown.
- **Real simulator gate** (`tests/ios_device.rs`, Xcode 26.4, iPhone 17 Pro on iOS 26.4, plus Android emulator `Pixel` API 34): a tiny os_log process built with the iphonesimulator SDK (`tests/sim-emitter/emitter.c`) spawned in the simulator → 20 event lines (level N, tag `dev.branchdesk.emitter:events`, token redacted, device time → read 0–2 ms); second spawn → "bd-emitter restarted: pid 63405 → 63411"; **`simctl shutdown` mid-capture → waiting after 3.3 s with the gap**; `simctl boot` → generation 2 after 13.1 s, new lines arrive; recorded iOS run 38 lines → 35 events (gap on 1); Android run from the emulator (20 events via `log -t`); **both opened in one comparison**: `android:emulator-5554 ↔ ios:<udid>` paired by kind, 35 rows, first difference `payload.token` absent → `[REDACTED]` (the two emitters differ there); no `log stream` left. The simulator and emulator were shut down afterwards.
- UI tests (5): simulators with repeated names apart, shut-down one refused with the fix, process picker, capture label; missing Xcode explained while synthetic capture still works; recorded iOS + Android runs opened in Compare and back; the view-switch race.
- **Native smoke**: fake simctl with two simulators named alike and one shut down: listed and refused as expected, Ledger capture recorded, restart marker, shutdown → "Waiting … is shutdown. Boot it …", boot → generation 2; recorded Android run; Runs → Compare these runs → Android ↔ iOS in the Compare screen (26 rows, both source ids shown), layout checks pass; back to the sample. After every launch no simctl stream left. Screenshots `docs/screenshots/10/` (`ios-shutdown.png`, `compare-ios-android.png` + set), reviewed. Smoke: 4 runs, 4 PASS after the race fix.

Week-4 gate ("one request across mobile/backend; two devices do not mix sources"):
- Across mobile/backend: stage 09 (fake phone + fake backend natively; Rust test with a fake server). Not yet with a real app and a real backend (stage 12).
- Two devices do not mix: two Android emulators (stage 08, real), two iOS simulators (fake simctl, Rust test), iOS + Android in one investigation (real simulator + real emulator, recorded and compared). **Two real simulators at once were not run** (one booted in the gate).

Pending / not verified:
- Physical iOS devices: out of scope (onboarding and release notes say so).
- Xcode missing / CLT only was tested by unit test and UI (fake status), not by uninstalling Xcode. Only Xcode 26.4 was used; other Xcode versions' ndjson fields are assumed compatible.
- Real app logs with `%{private}` values show `<private>`, as Apple redacts them; not exercised (the emitter logs `%{public}`).
- Pins / notes on rows of a recorded comparison are not wired (the pin anchor is sample-based); the recorded pair is not restored with the session after a restart.
- Comparisons of recorded runs read the whole recording into memory (512 MiB limit per recording); large recordings were not measured.

## Stage 11 — parameterized SQL on the user's databases · done (gate passed on PostgreSQL and SQLite fixtures)

Separation from the internal store: external databases live in `src-tauri/src/sources/sql/` with their own connections; an SQLite profile inside Branchdesk's data directory is refused (`internal_db`). Migration **v6** (`db_profile`, `db_query`) + upgrade test. Passwords are in the **Keychain** (`<workspace>/db/<profile>`); the WebView only learns `has_password`. SQLite files come only from the native picker (renaming a profile keeps the picked path, whatever the WebView sends).

Read only, enforced at each layer:
- **PostgreSQL** (`tokio-postgres` 0.7.19): the profile's role must not be a superuser (refused with a `CREATE ROLE … GRANT pg_read_all_data` hint); `Test connection` reports server, user, database and how many tables the role could change (warning if > 0). Every run: new session with `default_transaction_read_only=on`, `BEGIN READ ONLY`, `SET LOCAL statement_timeout / lock_timeout / idle_in_transaction_session_timeout`, one prepared statement (several statements refused), row cap read from a stream, client-side timeout, **Cancel** (server-side cancel request), always `ROLLBACK`. TLS: `disable` only for this Mac (localhost / 127.0.0.1 / ::1 / socket), `verify-full` otherwise (rustls + webpki roots); `require`/`prefer` not offered.
- **SQLite**: `file:…?mode=ro` + `SQLITE_OPEN_READ_ONLY` + `PRAGMA query_only`, one statement, row cap, timeout and Cancel through a progress handler (interrupt).
- **Parameters**: saved queries use `:name` with a declared type (text, int, bigint, numeric, bool, timestamp, date, uuid). Rust rewrites them outside strings, quoted identifiers, comments, `$tag$` quotes and `::` casts into `$n::text::<type>` (PostgreSQL) or `?n` (SQLite) and binds the values; every placeholder must be declared and every declared parameter used. Values are checked against their type. **A query only runs when the user presses Run**; a parameter can be filled from the request ids of the investigation (live captures + the sample's runs).
- **Typed results**: NULL vs empty text (shown `NULL` vs `""`), int (as text, exact), float, **decimal as exact text** (PostgreSQL NUMERIC decoded from binary, incl. NaN), timestamps (with / without zone, ±infinity), date, time, UUID, JSON/JSONB, bytes (hex + length), other types named with their size. Long values: 4,096 characters kept with the full length; the grid shows the first 120 with the length. Schema browser: tables and columns (≤ 500 tables).
- **Sanitized before anything is kept**: columns named like secrets or configured in "Also hide these fields" are hidden, JSON values redacted structurally, `Bearer …` values hidden; the pin goes through the store's redaction again.
- **Pin**: chosen rows × columns of a result Branchdesk kept server-side (the WebView sends indexes, not values), with the query template, parameter values, execution time, environment and connection (no password) → evidence `db_rows` + note; Notes shows it as a small table.

Fixture (hand-written): `fixtures/foreground-duplicate-tx/v1/db/` — `seed.postgres.sql`, `seed.sqlite.sql`, README. After the runs, the backend DB holds **one** transaction `tx_1001` for `client_ref cr_55`, while the bad run's list rendered two "Demo Coffee 125.000 ₫" rows (`local_7f3a` + `tx_1001`). Edge cases: NULL vs empty note, numeric(14,2), timestamptz with ms, a 6,614-character receipt, `meta.provider.api_key`, a `card_token` column, a UUID.

Verified on this Mac (PostgreSQL 16.15 Homebrew; SQLite 3.x bundled):
- Unit: placeholder rewriting (strings, `--` and `/* */` comments, `$$`/`$tag$`, `::casts`, repeated names, undeclared / unused, `12:30`), value checks, TLS rule, NUMERIC binary decoding (incl. negative weights, NaN) and timestamps (checked against Python), redaction (NULL stays NULL, empty stays empty); SQLite on a real file: types, NULL vs empty, long preview, bound values (an injection string finds nothing), DELETE / INSERT / CREATE / `PRAGMA query_only=OFF` all refused, two statements refused, row cap, **timeout and Cancel interrupt a runaway recursive CTE**, the file unchanged, internal store / missing / non-database files refused, schema.
- **`tests/sql_postgres.rs` on a throw-away cluster** (initdb + pg_ctl in a temp dir, own port, seeded from the fixture, roles `branchdesk_reader` (SELECT) and `app_writer` (INSERT/UPDATE/DELETE)): reader connects (0 writable tables, no warning), **superuser refused**, **wrong password → auth_failed**, unknown database and a closed port → connect_failed in < 4 s; writer gets the "may change N tables" warning. **Gate: `req_6c2d1a88` → exactly 1 row `tx_1001`, amount `125000.00` (decimal), note `""` (not NULL), created_at `2026-12-08 02:00:00.125000Z`**; `cr_55` → 1 row (card_token hidden, api_key redacted, receipt previewed, UUID); `req_3e8c0d71` → 0 rows; an injection value → 0 rows. Exact decimals (20 digits + 6), NaN, infinity, bytea, inet (other), NULL vs `''`. **Writes refused for both roles** (DELETE, INSERT, CREATE, UPDATE after a `SET SESSION … READ WRITE` attempt). Row cap. **Timeout** 300 ms on `pg_sleep(5)` → `timeout` in < 2 s. **Cancel** → `cancelled` in < 2 s and the query is gone from `pg_stat_activity`. **Session closed mid-query** (`pg_terminate_backend`) → `session_closed`. Data unchanged at the end. The cluster is stopped and removed.
- `tests/db_flow.rs` (SQLite fixture, below IPC): picked file → profile, internal store refused, no path from the WebView, password only in the secret store (not in the store file), request ids from the sample's runs include `req_6c2d1a88`, gate → 1 row, pin of 1 row × 4 columns with template, values, time, environment and note; unknown result token / out-of-range row refused.
- UI tests (3): gate through the Databases view (password → "in Keychain", Test connection, fill `:request_id` from the run, Run, NULL vs `""`, decimal, long value, hidden column, pin, shown in Notes); TLS refused for a staging host and a refused write explained; SQLite only through the picker.
- **Native smoke**: the script starts a throw-away PostgreSQL (seeded, read-only role) and builds the SQLite fixture with `sqlite3`. In the app: Add PostgreSQL → password to the Keychain → Test connection as `branchdesk_reader` → saved query with `:request_id` filled from the bad run → **1 row tx_1001** (decimal, empty note, long receipt previewed, card_token hidden) → pin 1 row × 7 columns + note; a DELETE is refused by the database; the SQLite profile gives the same answer read only. After restart: profiles, query and the password in the Keychain are back (never sent to the WebView); the last launch removes the smoke's Keychain items. **After all launches the script checks: PostgreSQL rows unchanged, no `branchdesk` session open, the SQLite file byte-for-byte unchanged.** Screenshots `docs/screenshots/11/` (`db-gate.png` + set), reviewed (a long value stretched its row; fixed: the grid shows 120 characters and the length).

Smoke notes: two runs hung in the first layout check (no check reported; the next run, with per-step logs added, did not hang and 4 runs since passed). Cause not found; the step logs (`layout …: resizing / resized / settled`) stay so a recurrence shows which await stops.

Pending / not verified:
- No staging / remote PostgreSQL: TLS `verify-full` is built (rustls, webpki roots) but no TLS server was tried; certificates signed by a private CA are not trusted (no custom CA option yet).
- MySQL and other engines: not in scope. PostgreSQL types not decoded (arrays, ranges, intervals, money, inet…) are shown as "other" with their size.
- NULL as a parameter value is not offered (an empty value binds empty text).
- Pinned rows keep the 4,096-character preview of long values, not the full value.
- The hang seen twice in the smoke layout check (above).

## Stage 12 — React Native helper + end-to-end demo · done (human gate pending)

**Helper** `packages/rn-trace/` (`@branchdesk/rn-trace`, one TS file, no deps, no native module, README): `createTracer({runId, enabled?, allowlist?, hideKeys?, sink?…})` → `operation(name)` → `step`, `snapshot` (allowlisted paths such as `after.transactions[].id`; no allowlist → empty payload marked truncated), `request({method, route})` → attempt with `headers` (`X-Request-Id`, `X-Operation-Id`) + `response()` / `error()`; retries = new attempt, same operation. Payloads are functions, evaluated only when enabled; **default `enabled = __DEV__`** (production emits nothing, evaluates nothing, adds no headers). Secret-looking keys → `[REDACTED]`; oversize lines replaced by a note. `fetch` is never patched; lines go to `console.log` (logcat `ReactNativeJS`, iOS unified log).

**Demo** `examples/ledger-demo/` (fake data, README): pure `mergeTransactions(cache, incoming, good|bad)` (bad matches by id only → optimistic `local_…` row stays → Demo Coffee twice), shared scenario `src/flow.ts` (pay → background → foreground → refresh → merge → render), loopback backend `backend/server.ts` (node:sqlite, `seed.sql`, `--host` for a phone on Wi-Fi) that logs v1 events with the app's request **and operation** ids and echoes the request id; `scripts/make-runs.ts` makes `out/good.jsonl` / `out/bad.jsonl` (10 app + 6 backend events each) and the bad run's DB without a phone; Expo app `app/` (Expo SDK 58 / RN 0.88, Expo Go; Run good / Run bad buttons and a `…/--/run?mode=` deep link; host per platform: iOS `127.0.0.1`, Android emulator `10.0.2.2`, phone `EXPO_PUBLIC_DEMO_BACKEND`). `node_modules`, `.expo`, `out/` are git-ignored.

**Branchdesk changes**
- **Import a run file…** (Runs): native picker (Rust) → `parse_jsonl` with Branchdesk's limits (≤ 64 MB) → a recorded run with origin `{kind: "import", file, run_ids, events, parse_errors}` and per-source counts; Branchdesk keeps a copy in `<data>/imports/<run>.jsonl`. Bad lines are reported by number and reason only; a file with no valid event is refused (`no_events`). Imported runs are compared like recorded live runs, and their request ids are offered as SQL parameters.
- Compare: request/operation/trace/span ids inside payloads are **volatile by default** (`**.request_id` …): found when a backend echoed the random request id in its body and the comparison reported it as the first difference (regression test; golden regenerated, shape unchanged).
- iOS adapter: React Native's `console.log` prefix (`2026-… [info][tid:…] `) is unwrapped so the event line parses (seen on Xcode 26.4 + Expo Go; unit test).
- The contract requires `seq` from 1: the helper and the backend first counted from 0 — caught by `demo_flow`, fixed.

Verified on this Mac:
- vitest: helper (v1 events, correlation, retries, off in production with no evaluation, allowlist, sanitize/oversize/throwing payload), demo (merge deterministic; scenario good/bad against a fake fetch, header ids = event ids), UI import test (cancel, unreadable file, two imports preselected, compare).
- `tests/demo_flow.rs`: runs `make-runs.ts` with node, parses both files (0 errors, 10 + 6 events, every app request has its backend `http.received`), imports both, compare → **first difference `refresh_transactions / cache.merge` on `mobile.app`, `after_count: 2 → 3`**; only `cache.merge` and `render.list` change; imported request ids offered; the bad POST id on the backend DB → **1 row `tx_1001 cr_55`**. Plus import refusals (no events, bad lines by number, no content leaked).
- **iOS Simulator, real** (iPhone 17 Pro, iOS 26.4, Expo Go, `tests/demo_device.rs`, run twice, PASS after the fixes above): per run a fresh backend + Branchdesk capture of process "Expo Go" + backend log tail, deep link → 10 app events each; the POST request id finds its 3 backend lines (http.received, db.insert, http.response); compare of the two app recordings → first difference `cache.merge` (`after_count: 2 → 3`); DB by the bad request id → `tx_1001`.
- **Android emulator, real** (AVD `Pixel`, Expo Go via `10.0.2.2`): 10 `mobile.android` events in logcat `ReactNativeJS` (`seq` from 1, `after_count` 3), backend 6 lines all carrying the app's operation ids. Checked with adb/logcat directly, not through a Branchdesk capture of this app (the adb path itself is covered by stage 08's gate).
- **Native smoke**: the script runs the README's headless command, the real **Import a run file…** button imports `good.jsonl` then `bad.jsonl` (in smoke the picker reads a queue file the script wrote), Compare shows `cache.merge … after_count: 2 → 3`; in Databases a new query on the demo DB, `:request_id` filled from the imported ids: exactly one id → 1 row `tx_1001 (cr_55, Demo Coffee)`.

Pending / not verified:
- **Gate: another person follows the README and makes two runs without changing Branchdesk code** — needs someone else; only I followed it (paths A and B).
- Screenshots: `pnpm smoke:shots` passed, but another app's window was in front of the Branchdesk window and the window captures showed it (private browsing content), so `docs/screenshots/12/` was deleted. Re-run `pnpm smoke:shots` with nothing covering the window. The capture method takes the screen area of the window, not the window itself; earlier sets may deserve a look.
- Physical phones (iOS device, Android over USB/Wi-Fi with `--host 0.0.0.0`): not tried. Expo dev builds / bare RN: not tried (Expo Go only).
- The Android run of the demo app was not captured through Branchdesk's Live UI in a test (iOS was).
- `http.send_once_confirm_resend_secret_hidden` timed out once in the smoke (backend line of the send), passed in the 3 runs after; no change made in that area.
- Port 8081 was taken by another Metro on this Mac; the README uses 8082.

## Stage 15 — hardening, load, recovery · done (arm64 numbers, RC restore and memory decision pending)

Full table (pass / fail / pending, each with an artifact): **`docs/hardening-15.md`**. Artifacts are in `docs/perf/15/`. All runs used a release `.app`, which is x86_64 under Rosetta, so no number here is arm64 evidence.

**Load tooling:**
- `scripts/load.mjs` (`pnpm load`) launches the release `.app` on a temp store and drives smoke phases 10–12 in the WebView:
  - 500 lines/s for N s: read→frame latency, key/select timing, every 10 s window;
  - burst 20,000/s;
  - 30 stop/starts;
  - kill loop (`--kill-loop`);
  - 20k compare drawn in the WebView (`--compare-render`).
- Every 10 s it samples RSS and phys_footprint per process (app, WebContent, GPU, Networking), open fds and descendants.
- `BRANCHDESK_SMOKE_TIMEOUT_SECS` lets a load run outlive the smoke's 120 s limit. `smoke_param` reads only allowlisted `BRANCHDESK_LOAD_*` values.

**Store:**
- Backup before migrating an older schema: `backups/`, newest 5 kept; no backup means no migration. `restore_backup` is available.
- `quick_check` at open.
- A DB deleted or replaced while running → `db_lost`, and nothing more is written.
- New error codes: `disk_full`, `db_read_only`, `db_corrupt`.

**Recorder:** after a write error it trims the file to the last whole line, and its counters match the file.

**Processes:**
- SIGTERM / SIGHUP / SIGINT now go through the normal exit, so services stop. Before the fix, 1 service process was left per quit.
- `capture/reaper.rs`: the next launch ends the process groups a killed run left. A group is ended only if its start times prove it is ours.

**Live view while hidden:**
- Frame timing (`features/capture/metrics.ts`) keeps one pending frame callback holding numbers only. Before, it queued one per commit and each kept that render's 5,000-line array.
- Hidden pages get no frames, so before the fix memory grew ~29 MB/min while the window was hidden.
- `pnpm load --hide-secs N` reproduces it. The runner now counts only the WebKit processes present at launch.

**Help › Export Diagnostics…** (`commands/diagnostics.rs`, `DiagnosticsDialog.tsx`):
- The person sees the whole text first.
- Save uses the native panel and writes exactly the preview (SHA-256 check).
- Counts, states, versions and codes only; the home folder becomes `~`, and the text goes through the scrubber.

**Results (x86_64, release, M1 Max):**

| Check | Result |
|---|---|
| 500/s × 10 min | p95 read→frame 107 ms, key 33 ms, select 35 ms; 300,502 lines, 0 dropped — **pass** |
| Burst 20,000/s | 0 dropped — **pass** |
| 30 stop/starts | 0 left, fds 75 → 75 — **pass** |
| 10 kills | 11/11 pins, integrity ok, 0 orphans after reopen — **pass** |
| Compare 20k | parse×2 174 ms / align 61 ms / DTO + JSON 63 ms; click → rows drawn 601 ms — **pass** |
| Disk full on a real 4 MB volume | **pass** after the recorder fix |
| Lock, read-only, lost DB, damaged DB | **pass** |
| 3,000 fuzzed inputs | no panic — **pass** |
| Memory | RSS — **fail** (see blocker 2) |
| Soak 2 h | 3.6 M lines, 0 dropped; latency in budget while the window was shown; no footprint growth while shown. It found the hidden-window memory growth below |
| Window hidden 180 s | WebContent footprint +88 MB before the fix, flat after — **pass after fix** |

**Commands run:**
- `pnpm check`: ok.
- `pnpm test` (final code): vitest 78/78, cargo 170 passed, 5 ignored.
- Two transient failures, neither reproduced on re-run:
  - A vitest failure, "Compare › shows loading, then a recoverable error": 3/3 alone, then the full run passed.
  - One doctest build error `E0463 can't find crate for tauri`, right after `pnpm check`: `cargo test --doc` passed, then the full run passed.
- `pnpm smoke`: PASS, 66 checks, including `diagnostics.export_from_help_menu`.
- Disk gate: PASS.

**Pending:**
- Every speed and memory number on arm64 (blocker 1) and on a 16 GB Mac.
- Backup/restore from a real RC store (no RC yet, stage 16).
- The memory metric decision (blocker 2).
- A real phone unplugged mid-capture (stage 08).
- A killed Branchdesk's services keep running until the next launch: nothing can run at SIGKILL time.
- The 2 h soak on the fixed build has not been re-run. Run it under `caffeinate -dims` so the Mac does not sleep.
- Open fds rose 77 → 83 over the 2 h soak; to watch.

## Stage 14 — macOS polish · done (VoiceOver by a person pending)

Findings, fixes and what is still open: **`docs/ux-review-14.md`**. Information-loss fixes came first; no colour was changed.

**Menu bar** (`src-tauri/src/menu.rs`): Branchdesk / File (New Investigation ⌘N, Open Repository… ⌘O, Import a Run File… ⇧⌘O, Export as Markdown… ⇧⌘E) / Edit (standard items + Find… ⌘F) / View (Action Palette… ⌘K, the nine views ⌘1–⌘9, Jump to First Difference ⌘J, Zoom In/Out/Actual Size ⌘= ⌘- ⌘0, Full Screen) / Window / Help (Keyboard Shortcuts ⌘/). App items are sent to the WebView as `branchdesk://menu` with the item id; Rust accepts only the known ids. ⌘O is "open a workspace" in this app's terms: the repository of the local workspace, through the stage 06 native folder picker (the WebView names no path).

**One action list** (`src/features/shell/commands.ts`, built in `App.tsx`) serves the menu, the keys and the palette, so they cannot drift; a press seen both by the WebView and by the menu runs once (400 ms, only across the two sources). Actions that cannot run say why ("open an investigation first"). ⌘F focuses the find field of the view in use (`data-find`: Compare timeline — new find bar with n of m, Return / ⇧Return / Esc —, Notes, Live) or says that the view has nothing to search. **Action palette** ⌘K (`ActionPalette.tsx`): 24 real actions, word-start filter, ↑↓ Return Esc, focus trapped and given back. **Zoom** ⌘= ⌘- ⌘0 (0.75–2.0, `window_set_zoom`, kept).

**Panes**: `src/ui/Splitter.tsx` (`role=separator` with value/min/max, drag, ←/→ by 16 px, ⇧ by 64, Home/End, Return or double-click resets) for the sidebar (176–360) and the Compare row details (280–560, "automatic" until moved). Kept in `localStorage` (`branchdesk.layout`, like the theme). **Copy**: `src/ui/CopyButton.tsx` beside ids and clocks in the Compare inspector (and one for the event's ids + time as JSON) and in the Live line details ("Copy id", "Copy time", "Copy line"). **Long paths**: `src/ui/PathText.tsx` (start of the path gives way, last two parts stay, full path in tooltip + VoiceOver label) in Git and Databases. **Live** keeps the line being read in place when old lines leave the 5,000-line view while paused. **Empty states** with an action in Export, Retest, Databases, HTTP. Adapter errors were already at their source (Live header, stream lines, form errors) — no change.

Verified on this Mac (native, `pnpm smoke`, real `.app`):
- `shell.menu_bar_has_items_and_shortcuts`: read through System Events — 10 items with the expected key + modifiers (so every accelerator string parsed at launch).
- `shell.menu_items_run_actions`: menu items pressed through AX (no key events): View › Compare, Action Palette… (focus in the box), Notes, Edit › Find… (Notes search, then Compare's find), Zoom In (1280 → 1163 css px), Actual Size.
- `shell.real_keystroke_cmd_k`: one real ⌘K, sent only after the script checked that Branchdesk was frontmost — palette opened once.
- `a11y.ax_tree_compare_for_voiceover`: AX tree of Compare with the inspector open: 302 elements, 23 buttons, all named; both splitters (`AXSplitter`), the find field and the timeline list exposed.
- `shell.panes_resize_and_layout_holds` + `restart.pane_widths_restored` (launch 2): sidebar 256 px after restart. WebView storage is shared with the real app (same bundle id), so the smoke saves the person's layout first and puts it back in launch 3 (`restart.person_layout_put_back`).
- `a11y.vietnamese_long_title_zoom150`: File › New Investigation, long Vietnamese title and note (diacritics, ₫) at 100 % and 150 %: title wraps, nothing cut, still on that note. `a11y.compare_zoom150`. `layout.{compare,live,notes}-{1280x800,1024x700}` + shots.
- `layoutProblems` (used by many checks) now also fails on: cut comparison verdict, a path end outside the window, Git strip text under its link.

Pending / not verified:
- **VoiceOver used by a person** (reading order, rotor, how it sounds). The AX check proves names and roles only.
- System **Reduce Motion**, **Increase Contrast**, macOS text size: not toggled (they change the person's Mac). Reduced motion is handled in CSS (global rule) — code review only.
- Keyboard-only through the HTTP, Databases and Retest forms in the native app (jsdom tests only).
- ⌘O's folder picker itself was not opened by the smoke (same Rust picker as stage 06).
- Seen once each, not reproduced, cause unknown: a view switch back to the sample investigation between two shots, and the inspector closed between two checks (`docs/ux-review-14.md`).
- Retest editor inputs are narrow at 1280 px (values whole elsewhere); Notes search placeholder cut at 150 %.

## Stage 13 — playbooks, retest, Markdown handoff · done (QA gate pending)

**Playbook** (`domain/playbook.rs`, pure): QA steps, milestones (`operation` + `step`, optional source kind), saved-query refs (query + profile, `:param` bound to the request id of a milestone's event, expected row count) and assertions (milestone + payload path such as `payload.after.transactions[0].id` / `[len]` + expected JSON). **New playbook from pins** drafts one from the investigation's evidence: each compare-row pin → a milestone and ≤ 8 assertions with the *good run's* values; each database pin → a query ref bound to the event that sent the pinned request id (prefers `http.request`), expecting the pinned row count. Everything is editable before **Save playbook** (revision bumps on each save; validation: unique milestone names, path syntax, bound query needs a parameter, size limits).

**Retest** (`commands/playbooks.rs`): evaluates an existing run of the investigation (sample, recorded live, imported) chosen by the person and stores a **retest record** (verdict + per-check result, linked to playbook revision and run). Rules: any fail → **fail**; otherwise anything missing → **inconclusive** (milestone not in the run, field absent, field trimmed by the sanitizer, query not run, query error, no request id to bind); only all checks found and equal → **pass**. Queries run only when **Also run the saved queries (read only)** is ticked, through `sources/sql/` (read-only, bound params, timeouts) — so a run without them is never a pass.

**Markdown export** (`domain/report.rs` renderer, `commands/export.rs`): the WebView sends only choices (title, summary, build on/off, playbook for steps, retest or compare pins for expected/actual, which pins, **which fields/columns** of each, notes per pin, loose notes, open questions — prefilled from note lines ending in `?`). Rust renders: title, export time, Summary, **Build and commit** (app version + debug/release, latest Git snapshot per run the report is about, those runs' kind/events/sources), **Steps to reproduce** (numbered), **Expected and actual** table, Retest result, Evidence (compare fields table, DB query SQL + values + table, log lines, hand links), Open questions. Text is escaped for Markdown (`\ * _ [ ] < > # | ~ ! { }` and line-start `- + = 1.`), code uses a fence longer than any backtick run inside. Secrets: `redact` keys, `Bearer …`, configured redacted fields, values remembered from the Keychain this session, and columns named like secrets → `[REDACTED]`. The preview shows the exact text; **Save as Markdown…** opens the native save panel (Rust), re-renders with the preview's time and refuses (`preview_outdated`, nothing written) if the text's SHA-256 differs from the preview; closing the panel writes and records nothing. Each export keeps its exact text + hash in the DB (`export_record`, migration v7), so later note edits do not change it; earlier exports open read-only from the list.

Storage: migration **v7** (`playbook`, `retest`, `export_record`) + upgrade test v6 → v7. IPC: `playbook_draft/list/save/delete`, `retest_run`, `export_catalog/preview/save/get`; golden `tests/golden/handoff.v1.json`. UI: **Retest** and **Export** views in the investigation nav.

Verified on this Mac:
- unit: playbook paths/evaluation (good pass, bad fail "expected 2, got 3", missing snapshot inconclusive, trimmed field inconclusive, validation, draft binding); renderer **golden `tests/golden/export_report.v1.md` with five marked secrets** (JWT, password, Keychain value, API key, card) — none in the output or the golden file; escaping, fences, hidden secret columns; storage v6→v7 upgrade (secret in an expected value stored hidden, export text unchanged after a note edit, retests cascade).
- `tests/handoff_flow.rs` (sample + SQLite fixture): pins → draft (2 milestones, query bound to `create_payment / http.request`) → retests **Good + queries: pass 9/9, Good without queries: inconclusive, Bad: fail (8 fail, the query passes: the server has one row), Bad · missing snapshot: inconclusive**; export with a Bearer token in a note and a Keychain value in a loose note: neither in the text; unchosen column absent; saved file == preview; note edited → stored export unchanged, old preview refused, error carries no content.
- vitest: draft/save/retest three verdicts; export preview follows field choices, cancelled save panel writes nothing, saved text == preview, stale preview refused then refreshed.
- **Native smoke**: on the smoke investigation (compare pin + PostgreSQL pin): draft from "1 compare pin, 1 database pin"; Bad → fail (expected 2, got 3); Good without queries → inconclusive; **Good with the saved query on the throw-away PostgreSQL → pass**; Bad · missing snapshot → inconclusive; Export preview has all sections; a note with a JWT and the smoke's Keychain token pasted in → neither in the preview nor in the written file (the runner also greps the file for the PG password, card token and other smoke secrets: 0); one simulated closed panel (smoke only: `BRANCHDESK_SMOKE_EXPORT_DIR/cancel-once`) → "Not saved", then saved; note edited → the old export unchanged.

Pending / not verified:
- **Gate: QA receives one file, reads it without Branchdesk, and has enough steps to retest** — needs a QA person. The file is self-contained Markdown; its steps are as good as the playbook's steps (the drafted ones are generic "do the action that runs X until Y is logged" — the person should rewrite them in app words before exporting).
- The real macOS save panel (and its Cancel) was not driven: the smoke replaces it with a directory and a cancel marker; the cancel path in Rust is the same `None` return.
- Retest evaluates an existing run; it does not start a capture itself (record in Live or import, then retest).
- Secret values are known only for this session (Keychain values used by HTTP sends since launch); a value typed into a note that was never sent through Branchdesk and does not look like a secret is not detected.
- Retest layout at 1024 px and with zoom 125 % only seen in the 1280 px smoke shot.

## Design v3 (handoff `design_handoff_branchdesk_v3/`) · done on stacked branches, 2026-12-10

Layout, hierarchy and styling only; IPC, redaction, autosave, capture polling and the close handshake are unchanged.
One branch per step, each on the previous one: `design/01-tokens` → `02-shell` → `03-compare` → `04-notes` → `05-git` → `06-live` → `07-http` → `08-databases` → `09-retest-export` → `10-runs-settings` → `11-icon`. Not pushed yet.

Gates (run in a separate worktree on each commit; smoke with `VITE_SKIP_AX=1`, a local uncommitted patch that reports the two AX checks as NOT RUN):

| Step | `pnpm check` | `pnpm test` | `pnpm smoke` |
|---|---|---|---|
| 01 tokens | ok (with 02) | ok (with 02) | PASS (3 phases) |
| 02 shell | ok | ok (vitest 70) | PASS |
| 03 compare | ok | ok (vitest 77, cargo 22 suites) | PASS |
| 04 notes | ok | ok | PASS |
| 05 git | ok | ok | PASS |
| 06 live | ok | ok | PASS |
| 07 http · 08 databases · 09 retest/export · 10 runs/welcome · 11 icon | ok | ok | **pending**: phase 1 hangs in `layout.1280x800-light` after the window resize (no animation frame). A control run of 06, which passed an hour earlier, hung the same way, so the cause is this Mac's state at that time (display asleep or locked; a load run also logged "mac slept"), not the change. Re-run with the screen awake. |

Pending everywhere: `shell.real_keystroke_cmd_k` and `a11y.ax_tree_compare_for_voiceover` need Accessibility permission for the shell that runs the smoke; they fail the same way on `master`.

Deviations from the prototype:
- Native title bar kept (no 52 px traffic-light header). Fonts: Be Vietnam Pro bundled since the premium-ui pass (see below), never from a CDN (CSP).
- Palette labels keep "Go to X"; the Compare find bar is kept.
- Timeline rows show no per-row volatile fields (the DTO does not carry them); no diff-count badge on Compare and no Live badge in the sidebar yet.
- Differences mode is the default only when the runs differ; the status column is a glyph plus a screen-reader word.
- Very long payloads (over 1,500 lines a side) are shown as plain text without line alignment.
- Live keeps the Source select (more sources than the prototype's three); HTTP and Databases keep their editable forms.
- The prototype's Settings screen lists settings the app does not have. Only Appearance exists, and it stays in the sidebar; no Settings view was added.
- Icon: `pnpm tauri icon design_handoff_branchdesk_v3/assets/branchdesk-icon.png`; Android/iOS outputs it also wrote were removed.

## Design pass: premium UI (branch `design/premium-ui`, not committed)

- Font: Be Vietnam Pro (OFL) from `@fontsource/be-vietnam-pro`, bundled by Vite; mono stays SF Mono.
- Theme: soft mist palette, no pure white or near-black; every text ink, `--faint` included, is ≥ 4.5:1 on bg/panel/surface/sel in both themes (light muted `#4d555e`, faint `#626a74`: 4.6–5.3:1). Field rims are deliberately soft and do not meet WCAG 1.4.11 3:1.
- Sidebar: "Search actions ⌘K" on top, Repository card, the open investigation as a card holding the views in three groups (Investigate / Capture / Report) with a measured sliding indicator, "Other investigations" below, icon theme switch at the foot; fits at 176 px.
- Empty states: line illustrations (`src/ui/illustrations.tsx`) on no-runs, Notes, Git, Live, HTTP response, Database result and Retest; motion off with Reduce Motion.
- Motion: one ease-out curve; view fade-in, button press, palette blur and scale, list stagger, notices slide in.
- Glass: raised regions (toolbar, sidebar, repo/investigation cards, run and note cards, variants table, palette, dialogs, inspector) are frosted panes (translucent fill, `backdrop-filter`, light top edge, dark bottom edge, soft shadow); fields, search and switch tracks are recessed (inner shadow). A faint fixed colour field behind the window. `prefers-reduced-transparency` falls back to solid surfaces.
- Checked: `pnpm check` ok, vitest 78/78, screenshots `docs/screenshots/premium-ui/{before,after,v2,v3,v4}` (web preview with mocked IPC, not native evidence).
- Fixes after the release review: Live source select no longer clips ("Synthetic, 500 lines/s"), Live config row aligned with Start capture beside Record to disk, dark recessed fields visible (`--field-bg`/`--field-rim`), Retest aside shows a numbered 3-step guide; Retest milestone/assertion tables turn into labelled two-column cards when the column is under 760 px; the sidebar middle scrolls so the theme switch stays in view with many investigations.
- Top bar (after review): sidebar toggle + name on the left, "Search actions ⌘K" centred, the theme switch on the right (no visible "Appearance" word; the group keeps that name for VoiceOver). The sidebar hides with the button, ⌘\ or View › Toggle Sidebar (`toggle_sidebar` in `menu.rs`), slides to zero width, is `inert` while hidden, and stays hidden across launches (`localStorage` `branchdesk.sidebarHidden`). Checked: `pnpm check` ok, `pnpm test` ok (vitest 79/79, new toggle test), `pnpm smoke` pass (3 phases, 97 PASS), native screenshots `native/topbar-*.png` reviewed.
- Overlay title bar (after review): `titleBarStyle: Overlay`, `hiddenTitle`, `trafficLightPosition {18, 24}` in `tauri.conf.json`; the top bar is the title bar row (traffic lights at its left, 84 px kept free via `:root[data-titlebar=overlay]`, set in `main.tsx` only in the app on macOS, dropped in full screen). The top bar moves the window through `data-tauri-drag-region`, which needs the one new permission `core:window:allow-start-dragging` (capabilities/default.json). Native screenshots `native/topbar-*.png` reviewed. Window dragging and double-click-to-zoom on the top bar not checked by a person yet.
- Icons: Lucide (`lucide-react`, ISC, bundled; no CDN) behind the same `Icon` API in `src/ui/icons.tsx`; the empty-state illustrations stay hand drawn. The name and logo head the sidebar above the Repository card; the top bar holds the sidebar toggle and quick buttons for New investigation, Open repository, Import a run file and Export as Markdown (the same actions as the menu and ⌘K, disabled with their reason). Checked: `pnpm check` ok, vitest 79/79, `pnpm smoke` 2 full passes after one TIMEOUT run (`backend.gate_mobile_request_to_its_backend_event` failed, seen once before on this branch).
- Top bar pages (after review; the four quick buttons are gone): Settings (⌘, and Branchdesk › Settings…; theme, zoom, sidebar shown/width, shortcuts, diagnostics — the same stored settings as before), Notifications (the status-bar notices of this launch, newest first, unread badge; memory only, never written) and Agent (layout only: "Not connected", composer and Send disabled, no network call; which agent is still undecided). They stand in for the view until a view is picked; the sidebar shows no current view meanwhile. New `src/features/panels/`.
- Compare row details under the 48 px top bar: the pane now gives way instead of running under the status bar, and its splitter's value is the height the pane really has (measured from the timeline's spare room), so ↑/↓ always move it. Checked: `pnpm check` ok, vitest 80/80, `pnpm smoke` full pass (97 PASS, real ⌘K sent and passed).
- Smoke runs with someone using the Mac can fail: twice the Settings page was open mid-run with no smoke step opening it (the test window is brought to the front for the keystroke). Not reproduced on idle runs; recorded as unexplained.
- Smoke runner: the ⌘K keystroke is not sent while another Branchdesk process is open (same bundle id: macOS handed it the key, and the check failed with or without the overlay); the check then reports `NOT RUN`. On 11 Dec the person's own copy was open, so the last overlay run (97 PASS, 3 phases) has ⌘K as NOT RUN.
- Smoke tooling: `scripts/ax-tree.swift` (read-only AX walk, built by the runner with `swiftc`, retries until WebKit exposes the web area; falls back to System Events) replaces the System Events walk that hung; the `key` request raises the window (AXRaise + AXMain) before the ⌘K keystroke; the HTTP correlation check waits until the backend capture has read the send's line (it lagged one poll and failed once).
- `pnpm smoke` (native-smoke runner, debug `.app`, 11 Dec 2026): 4 of the last 5 runs passed fully (3 phases, 97 PASS lines, phase 1 ≈ 60 s); the failing run was the HTTP correlation lag fixed above, and the three runs after that fix all passed. Reviewed native screenshots in `docs/screenshots/premium-ui/native/` (others not kept unreviewed).
- Materials, second pass (11 Dec): the frosted cards over a flat colour field read as washed-out grey (nothing behind them to blur). Now the window is transparent with the native `NSVisualEffectView` "sidebar" material (`windowEffects`, `transparent`, `app.macOSPrivateApi` in `tauri.conf.json`, tauri feature `macos-private-api`); the top bar and sidebar are clear over it (`data-material=vibrancy`, set in `main.tsx` only in the app); content and its cards are opaque with a hairline + soft shadow; only floating layers (palette, dialogs, the narrow-window row details drawer) are frosted; Reduce Transparency → solid. The web preview keeps solid chrome. New command `window_set_theme` makes the native material follow the app theme.
- Welcome window (11 Dec): launch opens a fixed 760 × 480 window (`src/features/launcher/`): icon, name, version, New investigation / Open repository… / Open sample, and Recent investigations with the one open at the last close marked "Last open". Picking an investigation (or New / sample / a repository, or ⌘1–9) switches to the workspace: new command `window_set_mode` (`launcher` = fixed, not maximizable; `workspace` = resizable, min 1024 × 700, maximized; the smoke uses 1280 × 800). The saved session (view, row, pair) is applied when the last investigation is picked; closing from the welcome window keeps it. ⌘K › "Show the welcome window" goes back. Smoke: new `ui.welcome_window` (size, buttons, version, layout), `ui.workspace_after_welcome_statusbar_version`, and one click "Last open" after each restart (`restart.welcome_window_offers_last_investigation`, `restart.welcome_window_again`).
- Layout fixes (11 Dec): row details close (×) pinned to the header's top-right (it was alone on a wrapped second line at 1024 px); row details start at most half the Compare room, so the timeline keeps its rows at 1024 × 700; the splitter's Return/keys step from the height actually drawn (Return to 400 above the measured room left the first ↓ without effect — the smoke caught it); smoke-only `smoke_layout` centres the window after resizing.
- Checked 11 Dec after these: `pnpm check` 0; `pnpm test` 0 (vitest 80/80, cargo 170 passed); `pnpm smoke` (with window shots) 3 full passes in a row, 3 phases, 100 PASS. Reviewed and kept `native/welcome-dark.png`, `native/compare-1024x700-dark.png`.
- ION palette (14 Dec, from the person's brief): tokens at the top of `src/styles.css` now hold ION "Arctic Silver" (light) and "Midnight Graphite" (dark): Electric Indigo accent with hover/pressed, Digital Violet for "changed", success/warning/error/info with their soft backgrounds, Cyber Cyan for the second source, `--surface-elevated` for overlays, ION shadows and glow, gradients (primary, technology, AI) and Industrial Amber `#ffac48`. Four inks were darkened from the sheet so every text ink stays ≥ 4.5:1 on bg/panel/surface/sel: light tertiary `#66738a`→`#5e6b82`, light error `#cb304b`→`#bc2a44`, light secondary `#007e99`→`#08677d` (ION cyan 800), dark tertiary `#7d8aa3`→`#8794ac`. Use: primary buttons carry the primary gradient (glow only on hover / keyboard focus), the agent page heading carries the AI gradient, amber marks the "Last open" investigation in the welcome window and rims the app icon there. Type: Inter (text), Space Grotesk (h1/h2, wordmark), JetBrains Mono (code), all OFL via fontsource with Vietnamese subsets; Be Vietnam Pro removed. Geist Mono for numbers not added (Inter tabular figures instead); SF Pro left to native menus. Checked: `pnpm check` 0, `pnpm test` 0 (vitest 80/80, cargo 170), `pnpm smoke` PASS (3 phases, 100 PASS; the real ⌘K check NOT RUN because the person's own Branchdesk was open). Kept reviewed `native/ion-notes-vi-dark.png`, `native/ion-compare-1024x700-light.png`.
- Clean-up (14 Dec, asked by the person): removed every older screenshot set (`docs/screenshots/04`–`14`, `premium-ui/{before,after,v2,v3,v4,native}`, ~94 MB; still in git history at `5a17d26`); the two current ION shots now live in `docs/screenshots/ion/` and the README uses them. Removed the finished v3 design handoff `design_handoff_branchdesk_v3/` (the icon master stays as `src-tauri/icons/icon-source-1024.png`), the Windows Store tiles and `icon.png` from `src-tauri/icons/` (not in `bundle.icon`; Tauri takes the window icon from the first PNG listed; `cargo build` ok without them), the unused Lucide entries `command` and `new-investigation`, and the ignored build leftovers (`dist/`, `tsconfig.tsbuildinfo`, `.DS_Store`). Paths to screenshots in the stage notes above now point to removed files.
- Pending: the 1440 × 900 shot is cut at the right when the test window lands on the built-in Retina display (the WebView reports 1440 × 900 and the layout check passes; the window runs past the screen edge); not fixed. Window dragging, double-click-to-zoom and the welcome → maximized switch not yet checked by a person.
- Load with glass (`pnpm load --secs 120 --out docs/perf/premium-ui`): 500 lines/s, frame p95 107 ms, key p95 33 ms, select p95 35 ms, 0 dropped, burst 200,140 lines 0 dropped, 30 stop/starts, footprint ≈ 196 MB (stage 15: 107/33/35 ms, ≈ 206 MB). 600 s run not repeated on this branch.
- Pending (needs a person): a VoiceOver walkthrough, judging the motion by eye on the Mac. One vitest flake seen once (iOS "opens a recorded iOS run and a recorded Android run"), passed on 3 reruns.
- Design system pass (14 Dec, from the person's "Principal macOS designer" brief): every value now lives in `src/ui/tokens.css` (ION colours both appearances, spacing grid 0/2/4/6/8/12/16/20/24/32/40/48, radii control 6 / panel 10 / popover 12 / palette 16, type scale, motion press 80 / hover 100 / popover 180 / pane 220, shadows tinted through `--ink`, materials, theme swatches, Increase Contrast overrides); `styles.css` imports it and the duplicated light/dark blocks are gone. Appearance is resolved once in JS (`theme.ts` → `html[data-appearance]`, applied before first paint in `main.tsx`, follows macOS live when "System"); no `prefers-color-scheme` left in CSS (macOS 13 WebKit has no `light-dark()`). New `html[data-window=inactive]`: selection, nav indicator and primary button turn grey when the window is in the background, like AppKit. Focus ring uses `--focus`; Increase Contrast thickens it and underlines the current nav item / selected row. 109 off-grid paddings/gaps snapped to the grid; the 340 ms overshoot on the nav indicator replaced by the 220 ms pane curve. Fixes from a screen review (preview, 1024 × 700 light and 1440 × 900 dark, every view): row details drawer at < 1080 px is a solid elevated sheet (timeline text showed through the glass), Agent page scrolls instead of hiding the third suggestion under the composer, Retest "make a playbook from the pins" link flows in the sentence, Settings theme hints say Arctic Silver / Midnight Graphite, notifications badge uses accent ink (red on white was ~2.6:1 in dark), launcher hint spacing. New `theme.test.ts` (2 tests). Smoke `load.compare_20k_render` waited for `[role=option]` but the v3 timeline folds unchanged steps, so the top of a 20k compare can be group rows only: the check now re-queries the list and counts any drawn item (it had been failing since v3; the "before" release run failed on it).
- Checked 14 Dec after this pass: `pnpm check` 0; `pnpm test` 0 (vitest 82/82, cargo 170 passed); native smoke with shots PASS (3 phases, 100 PASS, real ⌘K keystroke check ran); token audit with the app's resolved values 62/62 pairs ≥ 4.5:1 (light and dark). Release `pnpm load --compare-render`: IPC p50 535 / p95 568 ms, click → rows drawn p50 615 / p95 633 ms (stage 15: 529/589 and 601/603); `pnpm load --secs 60`: 30,058 lines 0 dropped, frame p95 107 ms, key p95 33 ms, select p95 34 ms, burst 200,440 lines 0 dropped, 30 stop/starts, total footprint 245–332 MB over the run (JSON in `docs/perf/design-system/`). No before/after for this pass: the "before" render run failed on the smoke check above. Keyboard path in the web preview: welcome buttons → topbar → palette (Esc returns focus) → ⌘1–3 all reached with visible rings. Replaced `ion/ion-compare-1024x700-light.png` with a reviewed native shot.
- Pending (needs a person): VoiceOver walkthrough; Increase Contrast / Reduce Transparency / Reduce Motion toggled in System Settings and looked at; inactive-window grey selection judged by eye; 1440 × 900 shot still cut at the screen edge.
- Welcome window re-layout (14 Dec, from the person's screenshot: hints indented off the titles, uneven gaps, empty bottom): each action is one button with icon / title / hint on a shared grid (hint inside the row, named by `aria-labelledby`, described by the hint; smoke `buttonNamed` now reads `aria-labelledby`); start column 300 px, brand + actions centred as one block; actions and recent rows share 48 px rows, 32 px icons, 12 px icon gap and an 8 px inset, so every title and hint starts on one edge (measured: action text x = 68, recent text x = 365, header aligned to the row inset); all values from tokens. Checked: vitest 82/82, `pnpm check` 0, native smoke PASS (3 phases, 100 PASS); looked at the native `welcome.png` (dark, empty list) and preview shots with three recent investigations (light and dark).
- Word roll (15 Dec, asked by the person; after designbookmark.com/motion/word-roll, plain HTML/CSS/JS rebuilt in React): `src/features/motion/WordRoll.tsx` + `spring.ts` (same integration as the original motion.js: stiffness/damping springs, 4 sub-steps, dt ≤ 1/30 s; sleeps when still) + `motion.css` (tokens only). Springs kept from the original roll.js: slot width 320/30, letters 420/26; 22 / 28 ms letter stagger, turns every 2.4 s, click/Return/Space turns now, does not turn while the window is hidden, Reduce Motion swaps the word without sliding. Placed (person's choice) in the welcome window's empty recent list: "Compare runs from Android / iOS Simulator / your backend / HTTP calls / PostgreSQL / SQLite". Checked: preview drive (auto turn, click, Enter, Reduce Motion, 0 rAF when idle, no page errors, longest word inside the sheet); vitest 82/82; `pnpm check` 0; native smoke PASS (100); looked at the native `welcome.png`. Motion judged only from preview frames, not by a person on the Mac.
- Welcome window at 150 % (15 Dec, asked by the person): window 760 × 480 → 1140 × 720 (`LAUNCHER_SIZE`, `tauri.conf.json`, smoke `ui.welcome_window`); every size in `launcher.css` (column, paddings, gaps, rows, icons, radii, type, art, Word roll) is the 760 × 480 design × `--launcher-scale: 1.5`, so proportions stay the same (measured: action text x 68 → 102, recent text x 365 → 547). Traffic lights stay at their native place and size. Checked: vitest 82/82, `pnpm check` 0, native smoke PASS (100; welcome window 1140 × 720); looked at the native `welcome.png`.
- Welcome window type back to macOS sizes (15 Dec, the person set the window to 900 × 590 and found the 150 % text too large): the scale factor is gone; body 13, secondary 12, section header 12, name 28 (Space Grotesk), rolling line 19; the extra room goes to layout instead (start column 340, icon 88, action rows 56 with 36 px tiles, recent rows 52, art 200 × 140, empty text kept to 400 px). Checked: vitest 82/82, `pnpm check` 0, native smoke PASS on the second run (100; welcome 900 × 590). First run: `shell.real_keystroke_cmd_k` failed because Branchdesk was not the focused window at that moment (another app in front), unrelated to the launcher.

## Not verified / known gaps

- No arm64 build (blocker 1). No DMG, no signing (stage 16). No CI runner.
- One flaky vitest failure seen once in stage 15 (`Compare › shows loading, then a recoverable error`, under load from a parallel cargo build); not reproduced.
- `ingest_time` first/last in run metadata uses string order; correct for the single-clock UTC `Z` fixtures, not for mixed offsets.
- `seq` regressions are counted in run stats (0 in all fixtures) but not rejected by the parser.
- Compare: the full DTO is 16.6 MB JSON at 20k rows (whole payloads on both sides). Stage 04 should page/window rows or fetch payloads on selection before using real-size runs over IPC.
- Compare: equal-count buckets with >1 event pair by per-source order (`inferred`) without checking request context; responses that arrive out of order within one operation could mis-pair. No fixture covers it yet.
- Compare: an extra step in the candidate inside a matched operation counts as an observed difference; a missing step counts as incomplete data (bounded/unknown), by design.
- Compare is only reachable for built-in sample runs. Git context attaches to them by hand ("Record current Git state"). Live runs (stage 07) are not parsed into compare events yet.

## Next: stage 16

Start from `docs/branchdesk-playbook.md` prompt 16.

Carried over from 15:
- Re-run `pnpm load`, `--compare-render` and `bench_compare` on an arm64 build (blocker 1).
- Decide the memory metric (blocker 2).
- Run the backup/restore test against the first RC's store before any schema change.

Still open: VoiceOver by a person (14), the stage 13 QA gate, the stage 12 human gate, physical phones, TLS against a real remote DB, and Keychain prompts after rebuilds.
