# Branch Desk — release readiness

Last updated 2026-12-21. **Verdict: not ready for a public release. Weighted score 8.35 / 10** (target > 9.5). Internal beta builds can be used.

- **Revision:** `release/beta-hardening` @ `9380e05` plus an uncommitted working tree. The `git diff HEAD | shasum -a 256` fingerprint is `c72ae93d56e4`, taken before the docs were added; the code is unchanged since then. Nothing is committed or pushed.
- **Machine:** Apple M1 Max (MacBookPro18,2), 64 GB, macOS 26.4 (25E246). Native arm64 Rust 1.86.0 from `scripts/arm64-env.sh` (`host: aarch64-apple-darwin`, Rosetta = 0). Node 22.14.
- **Units:** "MB" in this document means MiB (1 MB = 1,048,576 bytes), as reported by `ps`/`footprint`. The IPC sizes are in bytes.

## Gates

| # | Gate | Status | Command | Real result | Evidence |
|---|---|---|---|---|---|
| A1 | Agent chat hidden in release | **pass** | `pnpm test` (`src/AgentGate.test.tsx`, session test), `release-check` | No button, palette entry or menu action. An old session with `view:"agent"` opens Compare. The bundle has no import of it (one orphan chunk is never loaded). | `src/AgentGate.test.tsx`, `docs/perf/release-c/release-check-arm64.json` |
| A2 | Test overrides compiled out of release | **pass** | `node scripts/release-check.mjs <app>`; `override-probe --expect release` / `--expect harness` | Release: marker absent. With every `BRANCHDESK_*`/`FAKE_*` variable set, the app used the normal store and showed 0 smoke lines, 0 temp data files and 0 stub runs. Harness build (positive control): smoke lines and data-dir files present. The release check FAILS on the harness build, as it should. | `release-check-arm64.json`, `override-probe-harness.txt` |
| A3 | Secret canary + CSP/capabilities | **pass** (open items closed 2026-12-18) | `cargo test --features test-harness --test secret_canary`; `release-check` | 6 canaries: none appear in the Compare DTO, export, diagnostics or any byte of the data dir — **notes included** (secrets are hidden on save; older notes are cleaned at open) and **import copies from older builds** (rewritten scrubbed at launch, `scrub_legacy_copies`). CSP and capabilities match the reviewed strings in the built `.app`. | `src-tauri/tests/secret_canary.rs` |
| B1 | Request pairing (concurrent, reversed, retry, no id) | **pass** | `cargo test … compare::trace_tests` | 7/7 pass. 5 of them fail with the old logic restored. Ambiguous is shown when more than one pairing fits, and the UI text explains why. | `fixtures/trace-correlation/v1/`, `src-tauri/src/compare/trace_tests.rs` |
| B2 | Instants and seq per run/source/generation | **pass** | same, plus `domain::time` tests | RFC 3339 instants with offsets are compared as instants. Reconnect/replay starts a new seq segment instead of counting a regression. | `src-tauri/src/domain/{time,run}.rs` |
| B3 | Compare IPC ≥ 80 % smaller at 20k | **pass** | `cargo run --release --example compare_ipc_size`; `pnpm load --compare-render` | 16,588,656 → 1,990,829 bytes, **−88.0 %**. 20k+20k compare in the real arm64 release app: IPC p95 241 ms, click → rows drawn p95 **283 ms**. The packed rows are checked row by row against the inline rows (golden). The Inspector loads one row lazily, ignores stale answers, and offers retry after an error. | `tests/golden/compare_compact.v1.json`, `src/ipc/compareCompact.test.tsx`, `compare-render-release-*.json` |
| C1 | Native arm64 build | **pass** | `. scripts/arm64-env.sh && pnpm bundle` | `lipo` reports arm64 only. Exe sha256 `39697a0d…0efb2b`. | `release-check-arm64.json` |
| C2 | Load: 500 lines/s for 10 min | **pass** | `caffeinate -dims pnpm load --secs 600` | 300,307 received, 0 dropped. Ingest p95 107 ms (≤ 250). Select p95 37 ms (≤ 100). Burst of 20k/s: 0 dropped, 0 gaps. 30 stop/start cycles, no leftover pids. One input sample has max 101,493 ms (p99 35 ms); it looks like a stalled frame while the window was hidden and is not investigated. | `load-600s-release-2026-12-16T10-37-50.json` |
| C3 | Compare ≤ 2 s | **pass** | `bench_compare` (arm64 release) | 20k events: parse + compare + DTO = 200 ms. 40k events: 409 ms. | `bench-compare-arm64.txt` |
| C4 | Memory ≤ 350 MB (app + WebContent **physical footprint**; metric decided 2026-12-17, threshold unchanged) | **pass** | `caffeinate -dims pnpm load --skip-build --secs 600` (gate built into `scripts/load.mjs`) | Rerun 2026-12-17 on `0.1.0-beta.1` with the gate in place: footprint max **289 MB** ≤ 350 → PASS. In the same run: 300,171 received, 0 dropped; ingest p95 107 ms; select p95 37 ms; burst 0 dropped / 0 gaps; 30 stop/start cycles, no leftover pids. RSS max 537 MB (reported only). An earlier rerun that day (`load-600s-release-2026-12-17T02-22-38.json`) failed with exit 3 after 180 s because the display turned off (09:10:50 in `pmset -g log`), so the WebView stopped drawing. Its footprint stayed at 184 MB. | `load-600s-release-2026-12-17T04-25-34.json` |
| C5 | Bundle trim | **done** | `vite build` | Dropped the duplicate static Inter family and unused subsets (90 → 18 font files). Removed the unused `lottie-web`. Smoke code and Review load on demand. `dist` 2.4 → 1.3 MB; main JS 710 → 622 KB. | — |
| C6 | Pause Review polling while hidden | **decided: keep polling** (2026-12-18) | — | Pausing would merge the changes made while the app is hidden into one entry and lose history. Measured cost: `git status` ≈ 20 ms per 3 s tick. The person chose to keep it. | — |
| C7 | Split large files | **done for now** | `pnpm check`, `pnpm test`, smoke | Action list → `features/shell/appActions.ts`; top bar, sidebar and status bar → `features/shell/{TopBar,Sidebar,StatusBar}.tsx`. `App.tsx` 1,462 → 1,059 lines. `smoke.ts` (test-harness only) left as is. | — |
| D1 | macOS CI | **pass** (2026-12-19, first green run) | `.github/workflows/macos.yml` | Run 50465900515 on `e4055fd` (macos-15 arm64, macOS 15.8.3): gates — vitest 117/117, cargo 213 passed / 0 failed / 5 ignored; internal build — release check passed, override probe PASS (release). The 5 earlier runs failed: no PostgreSQL server binaries on the runner (fixed in the workflow), and in one run the Guide **Jump to it** race on a slow machine — fixed in the working tree (`clickActionWhenReady`), not yet in a pushed commit. | https://github.com/tonyyph/branchdesk/actions/runs/50465900515 |
| D2 | 5 ignored tests | **explained** | `pnpm test` | Keychain round trip (writes the login keychain), disk_full (`BRANCHDESK_DISK_GATE`), ios_device, android_device and demo_device (need real devices or simulators). None are run in this round. | — |
| D3 | Internal build | **pass** (re-made 2026-12-17) | `pnpm bundle` (arm64 env) + `ditto` + `shasum` | `0.1.0-beta.1`. **The whole bundle is now signed ad-hoc** (`signingIdentity: "-"`, hardened runtime, sealed resources). Before this, only the linker-signed executable carried a signature and `codesign --verify` failed with "code has no resources but signature indicates they must be present"; `release-check` now fails on that (`bundle signature valid`), and it catches the old zip. New zip: `src-tauri/target-arm64/internal/BranchDesk-0.1.0-beta.1-internal-7a0ce2a+wt-arm64-adhoc.zip`, sha256 `17266865…aeef0`. | `release-check-arm64.json`, `gatekeeper-internal-adhoc.txt` |
| D4 | Signing (Developer ID) | **pass** (2026-12-18) | `scripts/release-rc.sh` | RC signed with *Developer ID Application: Phan Khac Cuong (YC5GD8U2GQ)*, hardened runtime, chain Developer ID CA → Apple Root CA. `codesign --verify --deep --strict` and release-check pass before and after notarization. | `rc-notarization.txt` |
| D5 | Notarization | **pass** (RC `530191d`, 2026-12-21) | `scripts/release-rc.sh` (`notarytool submit --wait`, `stapler`, `spctl`) | Current RC: `src-tauri/target-arm64/rc/BranchDesk-0.1.0-beta.1-530191d-arm64.zip`, sha256 `58552548…05240c`, built from a clean tree (all fixes to 2026-12-19). Submission `1027f585-…` **Accepted**, notary log "Ready for distribution", no issues; ticket stapled. The first RC (`7a0ce2a+wt`, submission `bc195001-…`, 2026-12-18) is superseded. | `rc-notarization.txt` |
| D6 | Clean install | **pass on this Mac; second Mac pending** | quarantined RC zip → `stapler validate`, `spctl`, `override-probe --expect release` (empty HOME) | RC `530191d`, extracted with `ditto` and quarantined: Gatekeeper accepts it (*Notarized Developer ID*) and its first launch on an empty HOME runs (exit 0, test variables ignored). Pending: install on another Mac (`docs/human-test-checklist.md` D6). | `rc-notarization.txt` |
| D7 | VoiceOver | **automated part pass (15 screens); human pass pending** | `node scripts/ax-audit.mjs "<harness app>" --json …` | 2026-12-21, harness build of the RC tree: welcome window, Compare (sample open, then inspector on the first difference), Runs, Notes, Git, Review, Live, HTTP, Databases, Retest, Export, Guide, Settings, Notifications — each reached by pressing its button through accessibility (pressed + control names recorded per screen). **451 controls, 0 without a name.** The audit now also presses toggle buttons (`aria-pressed` reads as a checkbox) and fails when a press does not happen. It does not check what VoiceOver says, the reading order or the keyboard path (checklist D7). | `ax-audit-2026-12-21.json` |
| D8 | Guide smoke (human) | **pending** | — | The automated smoke passes the guide checks. A human pass has not been done. | `smoke-arm64-summary.txt` |
| D9 | Native smoke (arm64 harness) | **pass** (2026-12-21) | `. scripts/arm64-env.sh && pnpm smoke` | RC tree: 3 launches, `RESULT PASS` each time, 73 checks PASS, 0 FAIL. | `smoke-arm64-2026-12-18.txt` (same 73 checks) |
| D10 | Robustness on the RC tree (kill loop, disk full) | **pass** (2026-12-21) | `pnpm load --skip-build --kill-loop`, disk_full gate | RC tree: 10 × SIGKILL while writing and capturing, `integrity ok`, 11 pins / 438 notes kept, PASS; disk_full 1 passed. | `kill-loop-release-2026-12-21T16-44-24.json` |
| E | Live Capture → Compare end to end, pilot | **pending** | — | Needs A–D on an RC. No pilot data exists and none was made up. | — |

Full gates on the working tree (2026-12-18, after readiness step 1): `pnpm check` exit 0 (clippy with and without `test-harness`). `pnpm test` exit 0: vitest **117/117**, cargo **213 passed / 0 failed / 5 ignored**. `node scripts/gen-fixtures.mjs --check`: up to date. Native smoke (arm64 harness): 3 launches, **73/73** PASS (`smoke-arm64-2026-12-18.txt`). The notarized RC was built before step 1, so a new RC is needed.

## Score (pending counts as 0 in the denominator)

| Area | Weight | Score | Why |
|---|---|---|---|
| Security and privacy | 20 | 9.5 | A1–A3 pass with no open item: old import copies are rewritten scrubbed, notes hide secrets on save, the canary covers every data file. Not covered: a secret typed into a note that has no telling key and was never used by HTTP. |
| Correctness (trace/compare) | 15 | 9.5 | B1–B3 pass; a capture gap on a paired event is noted and bounds the difference after it. |
| Release engineering | 15 | 8.5 | Current RC `530191d` (all fixes) Developer ID signed, notarized with no issues, stapled; a quarantined copy passes Gatekeeper and starts on an empty HOME; GitHub CI green (gates + internal build). Open: install on a second Mac. |
| Performance | 10 | 9.5 | Load, compare and the footprint budget pass, measured on a full run with the gate in place. |
| Reliability | 10 | 9.5 | On the RC tree: smoke 73/73, kill loop and disk full pass. |
| UX and accessibility | 10 | 7.5 | Automated audit: 15 screens, 451 controls, none unnamed; Guide jump race fixed. The human VoiceOver and Guide passes are pending. |
| Maintainability | 10 | 9.0 | Good test coverage, CI green; `App.tsx` 1,462 → 978 lines (actions, top bar, sidebar, status bar, Runs page split out); C6 decided. |
| Product validation | 10 | 2.0 | No end-to-end run on an RC and no pilot. |
| **Total** | 100 | **83.5 / 100 = 8.35** | |

## Handoff — what has to happen next

1. **Memory:** done. The metric is footprint, and a full 10-minute run with the gate passes at 289 MB.
2. **Developer ID + notarization:** done on 2026-12-18 (D4/D5 pass). Notary log fetched: no issues.
3. **Push the branch** (when you choose to) so that CI D1 runs once on GitHub.
4. **Clean-Mac install, VoiceOver, Guide smoke, pilot** by a person on the RC (D6–D8, E): follow `docs/human-test-checklist.md` and record results there.
5. **Review polling while hidden (C6):** decided 2026-12-18 — keep polling.
6. **Version:** set to `0.1.0-beta.1` (package.json, tauri.conf.json, Cargo.toml/lock). The built `Info.plist` has `CFBundleShortVersionString` = `CFBundleVersion` = `0.1.0-beta.1`. Apple documents the short version as numbers only. Before the RC, check that notarization accepts it; if it does not, use `0.1.0` with a numeric build number. The bundle id stays `dev.branchdesk.desktop`.

## Behaviour changes to know about

- `BRANCHDESK_SMOKE=1 pnpm dev` no longer works on its own. Use `pnpm tauri dev --features test-harness`.
- Imports are now stored as the parsed, scrubbed events. Free-text `token=…`-style values in payloads are redacted at import.
