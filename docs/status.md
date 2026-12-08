# Branchdesk · status

**Current stage: 02 done → next is 03 (Compare engine).** Last updated 2026-12-08 (day 1).
Nothing is committed yet: the repo has no commits; all files are untracked, including the lockfiles (`pnpm-lock.yaml`, `src-tauri/Cargo.lock`).

## Machine (where everything below was run)

| | |
|---|---|
| Mac | Apple M1 Max, 64 GB, macOS 26.4 (25E246) |
| Xcode | 26.4 (17E192), CLT at `/Applications/Xcode.app/Contents/Developer` |
| Rust | rustc/cargo 1.86.0 **Homebrew, x86_64 (`/usr/local`), runs under Rosetta**; no rustup; clippy 0.1.86, rustfmt 1.8.0 |
| Node | 22.14.0 (nvm, arm64), pnpm 10.18.3 |
| Tauri | crate 2.11.6, `@tauri-apps/api` 2.11.x, `@tauri-apps/cli` 2.11.5; React 19, TS 6.0 strict, Vite 8, Vitest 5, ESLint 10 |

## Blockers / decisions for Tony

1. **Built app is x86_64, not Apple Silicon.** Homebrew Rust in `/usr/local` is the Intel build. App runs (Rosetta) and all gates pass, but performance numbers taken on it would be invalid, and V1 targets arm64. Fix (not done — changes the system toolchain): install rustup (`curl https://sh.rustup.rs -sSf | sh`, then `rustup default stable`) or `/opt/homebrew/bin/brew install rust`, make sure it is first on `PATH`, then `rustc -vV` should show `host: aarch64-apple-darwin`. **Do before the 03 performance measurement.** After upgrading Rust (≥ 1.92), `tauri` can move to 2.13: bump `rust-version`, `@tauri-apps/api`, `@tauri-apps/cli` together.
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

## Not verified / known gaps

- No visual screenshot of the native window, no light/dark check by eye (stage 04 work).
- Smoke harness failure path (a FAIL check → non-zero exit) is not exercised by a test; only the PASS path ran.
- No arm64 build (blocker 1). No DMG, no signing (stage 16). No CI runner.
- `ingest_time` first/last in run metadata uses string order; correct for the single-clock UTC `Z` fixtures, not for mixed offsets.
- `seq` regressions are counted in run stats (0 in all fixtures) but not rejected by the parser.

## Next: stage 03 (Compare engine)

Start from `docs/branchdesk-playbook.md` prompt 03. Inputs ready: `Event` (domain), `load_sample()` for all 7 runs, hand-written `expected/compare/*.json` to test against. Volatile fields for the fixtures are listed in `expected/compare/good-vs-bad.json`. Resolve blocker 1 first if the 20k-event timing is to count.
