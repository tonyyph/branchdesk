<div align="center">

<img src="src/assets/branchdesk-icon.png" alt="Branchdesk app icon" width="88" height="88" />

# Branchdesk

### From a failing run to evidence you can hand off.

Compare behavior across mobile, backend, and data in a local macOS workspace.

**macOS desktop** · **Local-first** · **Development preview**

[Quick start](#quick-start) · [Desktop workspace](#desktop-workspace) · [Demo](#try-the-ledger-demo) · [Documentation](#documentation)

</div>

![Branchdesk's updated light interface showing grouped investigation views and the cache.merge difference](docs/screenshots/premium-ui/v4/light-01-Compare.png)

<p align="center"><sub>Current desktop interface · light appearance · synthetic sample data in a web preview with mocked IPC.</sub></p>

<details>
<summary>View dark appearance</summary>

![Branchdesk comparison in dark appearance](docs/screenshots/premium-ui/v4/dark-01-Compare.png)

*Web preview with mocked IPC; native verification is tracked separately.*

</details>

> **Development preview · 0.1.0** — Branchdesk has not been released. Signed distribution and Apple Silicon release validation are pending. See [project status](docs/status.md) for verification records and open release gates.

## Why Branchdesk

A duplicate row on a phone can involve an optimistic cache update, a backend request, and a database write. Understanding the failure means following the same operation through each layer and preserving what you find.

Branchdesk brings those steps into one investigation. Record or import a working run and a failing run, inspect where their behavior diverges, check the surrounding code and data, then prepare a reproducible handoff. Investigations stay on your Mac; no Branchdesk account or hosted service is required.

## Investigation workflow

```mermaid
flowchart LR
    A["Record or import<br/>good and bad runs"] --> B["Compare<br/>operations and steps"]
    B --> C["Inspect<br/>logs, Git, and data"]
    C --> D["Retest and export<br/>a QA handoff"]
```

| Step | What Branchdesk provides |
| --- | --- |
| **Capture the behavior** | Android, iOS Simulator, and backend log capture; optional recording; JSON-lines run import. |
| **Find the divergence** | Aligned timelines, changed payload fields, missing steps, capture gaps, and a jump to the first observed difference. |
| **Build the evidence** | Request correlation, read-only Git snapshots, HTTP requests, parameterized SQL, notes, and evidence pins. |
| **Check the fix** | QA playbooks, expected-versus-actual retests, and a Markdown export with selected evidence. |

The comparison reports the **first observed difference in the available evidence**. Root-cause analysis still depends on what was captured. Missing or ambiguous evidence remains visible, and missing retest evidence yields **inconclusive** rather than a pass.

## Desktop workspace

The refreshed interface organizes each investigation around three groups:

| Group | Views | Purpose |
| --- | --- | --- |
| **Investigate** | Compare, Runs, Notes, Git | Find differences, review recordings, and preserve context. |
| **Capture** | Live, HTTP, Databases | Collect logs, send requests, and inspect data. |
| **Report** | Retest, Export | Evaluate a recorded fix and prepare the handoff. |

A repository card keeps workspace context visible. The active investigation contains its own view navigation, while other investigations remain available below it. **Search actions** opens the command palette from the sidebar.

- **Focused comparisons:** operation groups, a divergence overview, **Differences / All steps**, expandable unchanged steps, and baseline/candidate values side by side.
- **Appearance:** System, Light, and Dark modes from the sidebar footer, with translucent panes, a bundled Be Vietnam Pro font, and a dedicated app icon. Reduced-motion and reduced-transparency preferences have CSS fallbacks.
- **Reading space:** resizable sidebar and comparison inspector, persistent pane widths and zoom, and illustrated empty states.

| Shortcut | Action |
| --- | --- |
| `⌘K` | Search actions. |
| `⌘1`–`⌘9` | Switch between the nine investigation views. |
| `⌘F` | Find in the current searchable view. |
| `⌘J` | Jump to the first difference. |
| `⌘N` / `⌘O` | Create an investigation / choose a repository. |
| `⇧⌘O` / `⇧⌘E` | Import a run / export Markdown. |
| `⌘=` / `⌘-` / `⌘0` | Increase, decrease, or reset zoom. |

## Quick start

### Requirements

- **macOS 13 or newer** — the configured deployment minimum; tested environments are documented in [project status](docs/status.md).
- **Node.js 22+** and **pnpm 10.18.3** (pinned in `package.json`). The ledger demo requires Node.js **22.6+**.
- **Rust/Cargo 1.86+** with `rustfmt` and `clippy`.
- **Xcode Command Line Tools** for native compilation. Full Xcode is required for iOS Simulator capture.

### Run the desktop app

From the repository root:

```sh
pnpm install --frozen-lockfile
pnpm dev
```

This starts Vite on port `1420`, compiles the Rust backend, and opens the native Branchdesk window.

### Explore the built-in sample

1. Choose **Open sample** to load the duplicate-transaction investigation.
2. Compare **Good** with **Bad**, then choose **Jump to first difference**.
3. Inspect `refresh_transactions / cache.merge`: the cache contains **2 rows** in the good run and **3 rows** in the bad run.
4. Follow the later `render.list` difference. Switch to **All steps**, or expand unchanged steps, to inspect the backend events and the surrounding evidence.

The sample models an optimistic payment row that remains beside its server copy after the app returns to the foreground. All sample data is synthetic. The [fixture guide](fixtures/foreground-duplicate-tx/v1/README.md) explains the scenario, event contract, and retry, parallel-request, and missing-snapshot variants.

## Try the ledger demo

Generate two runs and a SQLite database without a phone or emulator:

```sh
node --experimental-strip-types --experimental-sqlite --no-warnings \
  examples/ledger-demo/scripts/make-runs.ts examples/ledger-demo/out
```

In Branchdesk:

1. Open **Runs → Import a run file…** and import `examples/ledger-demo/out/good.jsonl` and `examples/ledger-demo/out/bad.jsonl`.
2. Select them as baseline and candidate, then choose **Compare these runs**.
3. Open **Databases → Add SQLite file…** and select `examples/ledger-demo/out/ledger.sqlite` to inspect the server-side data.

The [ledger demo walkthrough](examples/ledger-demo/README.md) includes the query, an Expo app for iOS Simulator and Android emulator, and instructions for producing your own event files. The optional [React Native tracing helper](packages/rn-trace/README.md) emits compatible events without patching globals.

## Supported sources

| Source | Requirements and scope |
| --- | --- |
| Android | Android SDK Platform-Tools (`adb`), a device or emulator, and USB debugging. Use **Choose adb…** if a Finder-launched app cannot locate the binary. Emulator capture is verified; physical-device testing is pending. |
| iOS Simulator | Full Xcode and a booted simulator. Branchdesk reads unified logs; physical iPhones and iPads are not supported. |
| Backend | A JSON-lines log file or a service command you configure. Services start only when you start their capture. |
| HTTP | An endpoint you choose. Secret values are stored in the macOS Keychain. |
| PostgreSQL | A non-superuser role with read-only privileges. TLS is required for connections off this Mac. |
| SQLite | An existing database file, opened read-only. |

For comparable recordings, emit structured events with `operation` and `step`. Use `correlation.operation_id` to group a user action and `correlation.request_id` to link a request across app and backend. Random IDs and absolute timestamps are not used to align runs.

See [onboarding](docs/onboarding.md) for capture setup, database behavior, recovery, and handoff instructions.

<details>
<summary><strong>See the Markdown handoff</strong></summary>

![Branchdesk's updated Export view with evidence options and a Markdown preview](docs/screenshots/premium-ui/v4/light-09-Export.png)

*Current Export layout in a web preview with mocked IPC. This example has no pinned evidence; populated native handoff examples remain in the [stage 14 screenshots](docs/screenshots/14/export.png).*

</details>

## Data and privacy

- Investigations and recordings are stored in the application's local data directory. `BRANCHDESK_DATA_DIR` overrides this location for isolated development and test runs.
- Credentials used by HTTP and database connections live in the macOS Keychain. Logs, stored evidence, and exports apply redaction; event producers must also sanitize their payloads before import.
- Git operations are read-only. User database queries run only on an explicit **Run**, with bound parameters, time limits, and row limits.
- Markdown exports show the exact text before saving. You choose which evidence and fields to include.
- Store upgrades create local backups. **Help → Export Diagnostics…** previews a report of counts, versions, and states without investigation content.
- Capture recovery handles interrupted recordings and owned child processes left by a force-quit. A recent fix also addresses Live-view memory growth while the window is hidden; the full two-hour soak has not yet been repeated on that fix. See [hardening results](docs/hardening-15.md).

## Development

The desktop shell and integrations use **Tauri 2 and Rust**. The interface uses **React 19, TypeScript, and Vite**.

Run commands from the repository root:

| Command | Purpose |
| --- | --- |
| `pnpm dev` | Start the native desktop app with frontend hot reload. |
| `pnpm web:dev` | Start Vite for the browser preview described below. |
| `pnpm web:build` | Type-check and build the frontend. |
| `pnpm check` | Run TypeScript, ESLint, Rust formatting, and Clippy checks. |
| `pnpm test` | Run the Vitest and Rust test suites. |
| `pnpm smoke` | Build and exercise the native app using isolated test data. |
| `pnpm smoke:shots` | Run native smoke checks and capture window screenshots into `docs/screenshots/14/`. |
| `pnpm bundle` | Build an unsigned release `.app`. |
| `node scripts/gen-fixtures.mjs --check` | Check generated sample files for drift. |

The release bundle is written to `src-tauri/target/release/bundle/macos/Branchdesk.app`. Signing, notarization, and installer distribution remain release work.

Native smoke checks require macOS and a local PostgreSQL installation with `initdb` and `pg_ctl` for a temporary test cluster. Screenshot checks also require Screen Recording and Accessibility permissions. Device and fault-injection gates are documented separately in [project status](docs/status.md); browser previews and unit tests do not verify native integrations.

### Browser preview

Run `pnpm web:dev`, then open:

```text
http://localhost:1420/preview.html?store=1&theme=light&open=1&jump=1
```

Use `theme=dark` for dark appearance. `store=1` enables the in-memory test store so the investigation navigation and supported store actions can be explored. IPC uses sample responses and test doubles; device capture, Keychain access, database connections, and native dialogs require the desktop app. Preview data is not a saved desktop investigation.

### Architecture

```text
src/                      React UI, feature views, and typed IPC contracts
src-tauri/src/
  domain/                 Events, runs, playbooks, and report generation
  compare/                Run comparison engine
  capture/                Capture supervision, buffering, and recording
  sources/                Git, device logs, backend, HTTP, and SQL adapters
  storage/                Local SQLite persistence and credential handling
  commands/               Tauri commands and versioned DTOs
src-tauri/tests/           Integration tests and IPC golden files
packages/rn-trace/         Optional React Native tracing helper
examples/ledger-demo/     Synthetic end-to-end demo
fixtures/                 Versioned runs and expected comparison results
scripts/                  Native smoke, load, and fixture tooling
docs/                     Onboarding, verification records, and product plan
```

OS access and external integrations live in Rust behind Tauri commands. The React frontend uses typed IPC contracts. Comparison and retest logic are separated from I/O so they can be checked against deterministic fixtures.

## Current limitations

- Physical iOS devices and MySQL are not supported.
- Recorded-run comparisons include structured lines carrying `operation` and `step`; other lines are counted and omitted. Row pins and notes are not yet available for recorded comparisons.
- iOS log streams cannot recover events emitted while the simulator was shut down.
- Some PostgreSQL types are represented by their type name only; custom TLS certificate authorities are not yet supported.
- The refreshed interface has browser screenshot coverage. Its latest recorded native smoke runs timed out while walking the accessibility tree; remaining native layout and restart checks are pending. A full VoiceOver session by a person is also pending. See [project status](docs/status.md) for the verification record.
- Documented development builds use x86_64 Rust under Rosetta. Apple Silicon release validation and the memory-budget decision remain open. See [hardening results](docs/hardening-15.md) for measured workloads and outstanding gates.

## Documentation

| Guide | Use it to… |
| --- | --- |
| [Getting started](docs/onboarding.md) | Configure sources, learn shortcuts, and prepare a QA handoff. |
| [Ledger demo](examples/ledger-demo/README.md) | Follow a synthetic bug from the mobile app to the database. |
| [React Native tracing](packages/rn-trace/README.md) | Add opt-in instrumentation and payload allowlists. |
| [Event contract and fixtures](fixtures/foreground-duplicate-tx/v1/README.md) | Produce compatible events and understand comparison expectations. |
| [Project status](docs/status.md) | Review implementation progress, verification evidence, and blockers. |
| [Release notes](docs/release-notes.md) | Check unreleased capabilities and platform coverage. |
| [Implementation plan](docs/branchdesk-playbook.md) | Read the product goals, architecture, and acceptance criteria. |
