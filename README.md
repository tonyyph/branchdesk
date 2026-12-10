<div align="center">

# Branchdesk

### From a failing run to evidence you can hand off.

Compare behavior across mobile, backend, and data in a local macOS workspace.

**macOS desktop** · **Local-first** · **Development preview**

[Quick start](#quick-start) · [Investigation workflow](#investigation-workflow) · [Demo](#try-the-ledger-demo) · [Documentation](#documentation)

</div>

![Branchdesk comparing a good and bad run, with the first difference highlighted at cache.merge](docs/screenshots/14/compare-1280x800.png)

<p align="center"><sub>A native comparison of two synthetic runs, with the first observed difference at <code>cache.merge</code>.</sub></p>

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
4. Follow the later `render.list` difference and inspect the backend events to understand the available evidence.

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

![Branchdesk export view with selected evidence, retest results, and the exact Markdown preview](docs/screenshots/14/export.png)

*The export view lets you choose evidence and inspect the exact Markdown before saving. Shown with synthetic data.*

</details>

## Data and privacy

- Investigations and recordings are stored in the application's local data directory. `BRANCHDESK_DATA_DIR` overrides this location for isolated development and test runs.
- Credentials used by HTTP and database connections live in the macOS Keychain. Logs, stored evidence, and exports apply redaction; event producers must also sanitize their payloads before import.
- Git operations are read-only. User database queries run only on an explicit **Run**, with bound parameters, time limits, and row limits.
- Markdown exports show the exact text before saving. You choose which evidence and fields to include.
- Store upgrades create local backups. **Help → Export Diagnostics…** previews a report of counts, versions, and states without investigation content.

## Development

The desktop shell and integrations use **Tauri 2 and Rust**. The interface uses **React 19, TypeScript, and Vite**.

Run commands from the repository root:

| Command | Purpose |
| --- | --- |
| `pnpm dev` | Start the native desktop app with frontend hot reload. |
| `pnpm web:dev` | Start Vite; `/preview.html?theme=dark&open=1&jump=1` provides a limited sample preview with mocked IPC. |
| `pnpm web:build` | Type-check and build the frontend. |
| `pnpm check` | Run TypeScript, ESLint, Rust formatting, and Clippy checks. |
| `pnpm test` | Run the Vitest and Rust test suites. |
| `pnpm smoke` | Build and exercise the native app using isolated test data. |
| `pnpm smoke:shots` | Run native smoke checks and capture window screenshots. |
| `pnpm bundle` | Build an unsigned release `.app`. |
| `node scripts/gen-fixtures.mjs --check` | Check generated sample files for drift. |

The release bundle is written to `src-tauri/target/release/bundle/macos/Branchdesk.app`. Signing, notarization, and installer distribution remain release work.

Native smoke checks require macOS and a local PostgreSQL installation with `initdb` and `pg_ctl` for a temporary test cluster. Screenshot checks also require Screen Recording and Accessibility permissions. Device and fault-injection gates are documented separately in [project status](docs/status.md); browser previews and unit tests do not verify native integrations.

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
