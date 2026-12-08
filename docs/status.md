# Branchdesk · status

**Current stage: 04 done → next is 05 (Workspace, session and notes).** Last updated 2026-12-08 (day 1).
Stages 01–02 are committed (`482bb7d` on `master`). Stages 03 and 04 are both uncommitted in the working tree (03 touched `commands/`, `compare/`, `contract.ts`, `smoke.ts`; 04 touched `src/` UI, `commands/mod.rs` smoke commands, `lib.rs`, `smoke.ts`).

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
2. Bundle identifier `dev.branchdesk.desktop` is a placeholder (Tauri warns against ids ending in `.app`). Owner-controlled id is decided in stage 16. Icons are still the Tauri defaults.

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
| `pnpm smoke:shots` | native smoke + window screenshots into `docs/screenshots/04/` | PASS 21/21 (13 checks + 8 shots) once Screen Recording was granted |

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

## Not verified / known gaps

- No arm64 build (blocker 1). No DMG, no signing (stage 16). No CI runner.
- `ingest_time` first/last in run metadata uses string order; correct for the single-clock UTC `Z` fixtures, not for mixed offsets.
- `seq` regressions are counted in run stats (0 in all fixtures) but not rejected by the parser.
- Compare: the full DTO is 16.6 MB JSON at 20k rows (whole payloads on both sides). Stage 04 should page/window rows or fetch payloads on selection before using real-size runs over IPC.
- Compare: equal-count buckets with >1 event pair by per-source order (`inferred`) without checking request context; responses that arrive out of order within one operation could mis-pair. No fixture covers it yet.
- Compare: an extra step in the candidate inside a matched operation counts as an observed difference; a missing step counts as incomplete data (bounded/unknown), by design.
- Compare is only reachable for built-in sample runs; arbitrary files/workspaces arrive in 05.

## Next: stage 05 (Workspace, session and notes)

Start from `docs/branchdesk-playbook.md` prompt 05. Hooks ready: theme setting lives in localStorage (`src/features/settings/theme.ts`) and should move to the app DB; the gate "create a note from Compare, restart, reopen the same row" needs a stable row identity — `CompareRow.index` is only stable for the same inputs and options, so persist (run ids, volatile fields, baseline/candidate event index) rather than the row index. Before that: commit 03 and 04, and decide on blocker 1 (arm64 Rust).
