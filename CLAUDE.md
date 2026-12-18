# Branch Desk — rules for Claude sessions

1. Read `docs/branchdesk-playbook.md` (plan + prompts 01–17) and `docs/status.md` (where we are) before doing anything.
2. Work only on the current stage's prompt. Finish with: main changes, commands/tests run with real results, demo steps, pending gates, and an updated `docs/status.md`. Do not start the next stage on your own.
3. OS access (files, processes, network, DB, Keychain) lives in Rust (`src-tauri/src/{sources,storage,...}`), behind thin Tauri commands. The WebView gets no extra capabilities unless a stage needs them.
4. No secrets or unsanitized payloads in logs, errors, fixtures or IPC diagnostics. Fixtures are synthetic.
5. Never invent results. A gate not run on this Mac is `pending`, with the reason. Browser/jsdom tests are not native verification — use `pnpm smoke`.
6. Keep the user's uncommitted changes. Commit only when asked.

## Layout

- `src/` React + TS strict. `src/ipc/contract.ts` mirrors `src-tauri/src/commands/dto.rs`; `src/features/*`; `src/ui` only for primitives used in ≥2 places.
- `src-tauri/src/` `domain/` (pure), `compare/` (pure engine), `sources/` (adapters, I/O), `storage/` (SQLite: migrations append-only, one transaction per write), `commands/` (thin IPC + versioned DTOs).
- The app's DB is in the app data dir; never point tests or smoke at it (`BRANCHDESK_DATA_DIR` overrides). Schema changes = a new migration step + an upgrade test.
- Live capture through `capture/` (supervisor: tokio, bounded channels, ring buffer, recorder, process groups). Sources are an enum resolved in Rust; the WebView never names a file or program to open (native pickers in Rust; it may only edit a saved service's name/arguments). A user service runs only on Start and is never restarted automatically. UI pulls batches with `capture_poll` — no per-line events. Tests that spawn children must check the pids are gone.
- iOS Simulator only through `sources/simctl.rs` (allowlisted simctl subcommands, UDID-checked, predicates built from checked words; never boot/shutdown/install/launch). Tests and smoke use `src-tauri/tests/fake-simctl/simctl` (`BRANCHDESK_SIMCTL` + `FAKE_SIMCTL_DIR`). Platform fields stay in adapters; captures get generic `logline` items.
- User databases only through `sources/sql/` (never the internal store): PostgreSQL non-superuser role + read-only session/transaction + timeouts + row cap + ROLLBACK; SQLite `mode=ro` + `query_only`; queries run only on an explicit Run, `:name` params are always bound. Tests use a throw-away cluster (`tests/sql_postgres.rs`) and `fixtures/foreground-duplicate-tx/v1/db/`.
- HTTP only through `sources/http.rs`: one attempt per click (no retries, no redirects followed), POST/PATCH resend needs explicit confirmation, everything stored or sent over IPC is redacted (secret headers, configured fields, Keychain values). Secret values live only in the Keychain (`storage/secrets.rs`); tests use `MemorySecrets`, the smoke a throw-away `BRANCHDESK_KEYCHAIN_SERVICE` it cleans up.
- adb only through `sources/adb.rs` (allowlisted commands, always `-s <serial>`, inputs checked, nothing that changes the device). Tests and smoke use `src-tauri/tests/fake-adb/adb` (`BRANCHDESK_ADB` + `FAKE_ADB_DIR`); never write a real user app's package name into fixtures.
- RN helper `packages/rn-trace` is opt-in (default `__DEV__`), never patches globals; demo in `examples/ledger-demo` (fake data, run with `node --experimental-strip-types --experimental-sqlite`). Run files enter only through **Import a run file…** (native picker, `commands/imports.rs`, copy in `<data>/imports/`); smoke uses a queue in `BRANCHDESK_SMOKE_IMPORT_DIR`. Events need `seq` from 1. Before keeping window screenshots, look at them: other apps' windows can be captured.
- Git access only through `sources/git.rs` (allowlisted read-only subcommands, timeout, output cap, sanitized). Never add a git command that writes (checkout, stash, fetch, add, lock). Tests and smoke build their own temp repos with an isolated config.
- Change review (Review page, `features/review/`): recorder `src-tauri/src/review/` looks at every watched repo every 3 s (`commands/review.rs` thread, `review_tick` for now) through `sources/git.rs` only (`status`, `rev-parse`, `log -g refs/stash`, `cat-file blob <oid>:<path>` — never `--textconv`/`--filters`). Previous file versions live in memory only; stored entry diffs are sanitized (`domain/review.rs`: `redact_line`, sensitive names/private keys → counts only, binary/>1 MB → counts only), newest 200 per review keep lines. Pure transitions: commit/partial commit, discard, stash park/pop/drop, HEAD move. Store v8 tables `review_*`; the workspace's own repo is always watched, others only via the native picker. Tests build temp repos with an isolated git config (`review/tests.rs`).
- Guide and onboarding: `docs/user-guide.md` is the guide for people using the app; `src/features/guide/content.ts` is its short in-app form (Help › Branch Desk Guide ⇧⌘?, top bar Guide). Change both when a label or a flow changes. The Get started checklist (`guide/onboarding.ts`) ticks steps from what the app sees and keeps ticks in `localStorage` (`branchdesk.onboarding`); the welcome window has **Take the tour**.
- Playbooks/retests/exports: evaluation is pure (`domain/playbook.rs`); missing data → `inconclusive`, never `pass`; retest queries only when the person ticks them. Markdown is rendered only in Rust (`domain/report.rs`) from UI choices, scrubbed (`Scrubber`) and escaped; save writes exactly the previewed text (SHA-256 check) via the native save panel; `export_record` keeps the written text. Smoke saves into `BRANCHDESK_SMOKE_EXPORT_DIR` (`cancel-once` = closed panel). Golden: `tests/golden/export_report.v1.md` (marked secrets must not appear).
- Menu bar in `src-tauri/src/menu.rs` (app items emitted as `branchdesk://menu` with an allowlisted id). In the WebView one action list (`src/features/shell/commands.ts`, built in `App.tsx`) drives the menu, the keys and the ⌘K palette; add a shortcut there and in `menu.rs`, never as a separate key handler. ⌘F focuses `main [data-find]`; actions press `main [data-action=…]` buttons. Layout and zoom live in `localStorage` like the theme. Shared primitives in `src/ui/` (`Splitter`, `CopyButton`, `PathText`).
- Design tokens: `src/ui/tokens.css` is the only place values live (ION palette, spacing grid 0/2/4/6/8/12/16/20/24/32/40/48, radius control 6 / panel 10 / popover 12 / palette 16, type, motion press 80 / hover 100 / popover 180 / pane 220, shadows via `--ink`, materials, Maldives turquoise accent (light Lagoon / dark Reef), `--scene-*`/`--glass-*`). Components use semantic roles, never raw colours. Liquid Glass lives in `src/ui/glass.css` behind `html[data-glass=on]` (`features/settings/material.ts`; off with Reduce Transparency via `system_reduce_transparency`) over the WebGL scene `features/shell/LiquidBackdrop.tsx` (ripples only on pointer, none with Reduce Motion or an inactive window); keep tables, code and diffs on the dense main-card glass. Appearance is decided once in `features/settings/theme.ts` → `html[data-appearance]` (no `prefers-color-scheme` in CSS); `main.tsx` sets `data-window=active|inactive` for background-window selection. Every text ink stays ≥ 4.5:1: check with `python3 .claude/skills/macos-native-design/scripts/audit.py --tokens <app tokens json>`.
- Smoke menu/AX checks run outside the app: the WebView logs `AX_REQUEST <name>`, `scripts/native-smoke.mjs` answers through System Events (needs Accessibility permission), `smoke_ax_result` reads it. Press menu items through AX; send a real keystroke only after checking Branch Desk is frontmost.
- Store resilience (stage 15): before migrating an older schema the store is copied to `<data>/backups/store-v<from>-<ms>.sqlite3` (newest 5 kept; no backup → no migration); `quick_check` at open; every store command first checks the DB file is still the one opened (deleted/replaced → `db_lost`, nothing more written). Disk full / read-only / damaged map to `disk_full` / `db_read_only` / `db_corrupt`. The recorder trims its file to the last whole line after a write error.
- Child process groups are listed in `<data>/run/children.txt` (`capture/reaper.rs`); the next launch ends groups a killed run left (only if start times prove they are ours). Help › Export Diagnostics… (`commands/diagnostics.rs`) shows counts/states only and saves exactly the previewed text.
- Test overrides (`BRANCHDESK_*`, `FAKE_*`) are read only through `crate::harness` and exist only with the Cargo feature `test-harness` (off by default; `pnpm test`/`smoke`/`load` turn it on). Never read such a variable with `std::env` directly. The Agent chat page is dev-only (`features/panels/flags.ts`).
- Large compares (> 4 000 events) reach the WebView packed (`rows_compact`, no payloads); the Inspector loads a row's full events with `compare_row_events` (`commands/compare_cache.rs`, newest 3 kept).
- `fixtures/<sample>/v1/` versioned fixtures; `expected/` is hand-written, never generated by app code.

## Commands (verified on the dev Mac — see docs/status.md)

| Purpose | Command |
|---|---|
| Run app (dev, hot reload) | `pnpm dev` |
| Gates: typecheck, ESLint, rustfmt, clippy `-D warnings` | `pnpm check` |
| Tests: vitest + cargo test (unit, fixtures, IPC contract) | `pnpm test` |
| Native smoke: build `.app`, 3 launches on a temp store (`BRANCHDESK_DATA_DIR`), drive UI over IPC | `pnpm smoke` |
| Native smoke + window screenshots into `docs/screenshots/14/` (needs Screen Recording permission) | `pnpm smoke:shots` |
| Android gate on two booted devices/emulators (not in `pnpm test`) | `BRANCHDESK_ANDROID_GATE=1 BRANCHDESK_GATE_AVD=<avd> cargo test --manifest-path src-tauri/Cargo.toml --test android_device -- --ignored --nocapture` |
| Web preview with mocked IPC (dev only, not native evidence) | `pnpm web:dev`, open `/preview.html?theme=dark&open=1&jump=1` |
| Load run (release `.app`, temp store): 500 lines/s for N s + burst + 30 stop/start, RSS/footprint/fds/children every 10 s → `docs/perf/15/` | `caffeinate -dims pnpm load [--secs 600] [--skip-build] [--hide-secs N]` (a sleeping Mac stops the WebView drawing) |
| Kill loop: 10 × SIGKILL while writing, then integrity + pins/notes check | `pnpm load --skip-build --kill-loop` |
| 20k-event compare drawn in the WebView (imports two synthetic runs) | `pnpm load --compare-render` |
| Disk-full gate (4 MB `hdiutil` image, recorder + store; not in `pnpm test`) | `BRANCHDESK_DISK_GATE=1 cargo test --manifest-path src-tauri/Cargo.toml --test disk_full -- --ignored --nocapture` |
| Release `.app` (unsigned) + release check (no harness, Agent chat unreachable, CSP/capabilities as reviewed) | `pnpm bundle` |
| Native arm64 build (toolchain in `~/.branchdesk-arm64`, output `src-tauri/target-arm64`) | `. scripts/arm64-env.sh && pnpm tauri build --bundles app` |
| Accessibility audit (every control named; System Events, needs Accessibility permission; harness build, temp data dir) | `node scripts/ax-audit.mjs "<harness app>" [--json out]` |
| Prove a release `.app` ignores the test variables / a harness `.app` honours them | `node scripts/override-probe.mjs "<app>" --expect release\|harness` |
| Fixture drift check | `node scripts/gen-fixtures.mjs --check` |
| Compare benchmark (release; record machine/arch from its first line) | `cargo run --release --example bench_compare --manifest-path src-tauri/Cargo.toml` |
| Regenerate IPC golden after a deliberate DTO change | `UPDATE_GOLDEN=1 cargo test --manifest-path src-tauri/Cargo.toml --test contract` |

## Toolchain constraints

- rustc is 1.86 (Homebrew, **x86_64 under Rosetta**). `rust-version = "1.86"` + edition 2024 makes cargo pick compatible crates, which holds `tauri` at 2.11.x; keep `@tauri-apps/api` and `@tauri-apps/cli` on `~2.11` to match (the CLI refuses mismatched minors).
- Node 22.14: jsdom is pinned to 29 (jsdom 30+ needs Node ≥ 22.22).
