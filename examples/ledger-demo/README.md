# Ledger demo: one bug, two runs, from the phone to the database

A tiny payments app with a real bug, made to try Branch Desk end to end. All
data is fake (Demo Bakery, Demo Coffee, `cr_55`); nothing here talks to a
real service.

**The bug.** The app adds a payment to its list at once (an optimistic row
`local_…`), sends it, goes to the background, comes back and refreshes the
list. The good merge drops the optimistic row when the server's copy (same
`client_ref`) arrives. The bad merge matches rows by `id` only, so after the
refresh the list shows **Demo Coffee twice**. The server has one transaction.

```
src/merge.ts        mergeTransactions(cache, incoming, "good" | "bad") — pure, deterministic
src/flow.ts         the scenario: pay → background → foreground → refresh → merge → render
src/api.ts          the two HTTP calls (fetch is passed in; nothing is patched)
backend/server.ts   loopback JSON API + SQLite (node:sqlite), logs v1 events with the request id
backend/seed.sql    two tables, one seed row
scripts/make-runs.ts  both runs without a phone (Node runs the same flow code)
app/                Expo app (Expo Go) that runs the same flow on a simulator/emulator
```

Events come from `packages/rn-trace` (the opt-in helper, see its README) on
the app side and from the backend itself. Each request carries
`X-Request-Id` and `X-Operation-Id`; the backend logs both and echoes the
request id in its JSON answer.

## What you need

- macOS with Branch Desk running (`pnpm dev` in the repo root, or the `.app`
  from `pnpm bundle`).
- Node **22.6 or newer** (tested with 22.14). The demo runs TypeScript
  directly with `--experimental-strip-types` and uses `node:sqlite`
  (`--experimental-sqlite`); nothing to install for paths A and C.
- Path B only: Xcode with a booted iOS Simulator, and/or Android Studio with
  an emulator; the app runs in Expo Go (installed for you by `expo start`).

Run every command below from `examples/ledger-demo/` unless it says otherwise.

## Path A — two runs in one minute, no phone

```sh
node --experimental-strip-types --experimental-sqlite --no-warnings scripts/make-runs.ts
```

Expected output (request ids differ every time):

```
good: 16 events → …/out/good.jsonl; list shows 2 rows (1× Demo Coffee); request ids req_…, req_…
bad: 16 events → …/out/bad.jsonl; list shows 3 rows (2× Demo Coffee); request ids req_…, req_…
backend database of the bad run: …/out/ledger.sqlite
```

Each file has the app's 10 events (`mobile.app`) and the backend's 6
(`backend.api`). Then, in Branch Desk:

1. Create an investigation (or use the sample's), open **Runs**.
2. **Import a run file…** → pick `out/good.jsonl`. Again → `out/bad.jsonl`.
   Branch Desk checks every line against the event contract and keeps its own
   copy; bad lines are reported by number, never by content.
3. Baseline `Imported: good`, candidate `Imported: bad` → **Compare these
   runs**. The first difference is `cache.merge` on `mobile.app` in
   `refresh_transactions`: `payload.after_count: 2 → 3`. The backend rows are
   the same in both runs (request ids differ, and are ignored as volatile).
4. Open **Databases** → **Add SQLite file…** → `out/ledger.sqlite` (opened
   read only). New query:

   ```sql
   SELECT t.id, t.client_ref, t.status, t.amount_minor, t.merchant
   FROM payment_requests r JOIN transactions t ON t.id = r.transaction_id
   WHERE r.request_id = :request_id
   ```

   **Fill :request_id from a request id** lists the imported runs' ids. The
   bad run's POST id (the first id on its `bad:` line above) gives **one**
   row, `tx_1001 cr_55 posted 125000 Demo Coffee`: the server has one
   payment, the duplicate lives in the app's cache. Pin it to the
   investigation with a note.

That is the whole story: mobile → backend (same request id) → database →
first difference in the cache merge.

## Path B — the app on an iOS Simulator or Android emulator

### 1. Start the backend for one run

```sh
node --experimental-strip-types --experimental-sqlite --no-warnings backend/server.ts \
  --port 8787 --db out/ledger.sqlite --log out/bad.backend.jsonl --run bad --reset
```

Use `--run good --log out/good.backend.jsonl` for the good run (one backend
per run keeps the two databases and logs apart; stop it with Ctrl-C).

**Host addresses — the one thing that differs per environment:**

| Where the app runs | Backend address it must use | Why |
|---|---|---|
| iOS Simulator | `http://127.0.0.1:8787` | the simulator shares the Mac's network |
| Android emulator | `http://10.0.2.2:8787` | `10.0.2.2` is the emulator's alias for the Mac's loopback; `127.0.0.1` would be the emulator itself |
| Physical phone on Wi-Fi | `http://<Mac's LAN IP>:8787` | start the backend with `--host 0.0.0.0` and set `EXPO_PUBLIC_DEMO_BACKEND` (below); only on a network you trust |

The app picks the first two by itself (`Platform.OS`). For a phone:
`EXPO_PUBLIC_DEMO_BACKEND=http://192.168.1.20:8787 npx expo start`.

### 2. Start the app

```sh
cd app
npm install          # once, ~360 MB of node_modules (not committed)
npx expo start --port 8082
```

Press `i` (iOS Simulator) or `a` (Android emulator). The first time, Expo
installs Expo Go on the device. Port 8081 is Metro's default; use another
(`--port 8082`) if something else already uses it.

### 3. Capture with Branch Desk, then run

In Branch Desk → **Live** → **New capture**, with **Record to disk** on:

- iOS: source **iOS Simulator**, pick the booted simulator and the process
  **Expo Go**. React Native's `console.log` lines are unwrapped, so each
  event line is read as an event.
- Android: source **Android**, pick the emulator and the app
  `host.exp.exponent` (logcat tag `ReactNativeJS`).
- Backend: source **Backend log or service** → add a log file → the file you
  passed to `--log` (e.g. `out/bad.backend.jsonl`).

Then tap **Run bad** in the app (or **Run good**), or open the deep link:

```sh
xcrun simctl openurl booted "exp://127.0.0.1:8082/--/run?mode=bad"                       # iOS
adb shell am start -a android.intent.action.VIEW -d "exp://10.0.2.2:8082/--/run?mode=bad" host.exp.exponent   # Android
```

The screen shows the list (two Demo Coffee rows for `bad`) and the request
ids. Stop the captures. Do the same for `good` with a fresh backend. In
**Runs**, compare the two app recordings: first difference `cache.merge`.
Click the request id of `http.request` in Live to see the backend lines of
the same request; query `out/ledger.sqlite` by it as in path A.

The recorded device run is also checked by a test you can run yourself
(needs Metro on 8082 and Expo Go on a booted simulator):

```sh
BRANCHDESK_DEMO_GATE=1 BRANCHDESK_GATE_UDID=<udid> BRANCHDESK_DEMO_METRO=exp://127.0.0.1:8082 \
  cargo test --manifest-path ../../src-tauri/Cargo.toml --test demo_device -- --ignored --nocapture
```

## Path C — your team does not use the helper (yet)

Branch Desk only needs a text file with one JSON event per line. Write it
from anything (your own logger, a log export, a script over existing
logs) and use **Import a run file…**. One line:

```json
{"schema_version":1,"run_id":"bad","source":{"id":"mobile.app","kind":"mobile"},"seq":9,"ingest_time":"2026-12-09T16:53:28.165Z","operation":"refresh_transactions","step":"cache.merge","correlation":{"operation_id":"op_54d6","request_id":null},"payload":{"after_count":3}}
```

Rules that matter:

- `schema_version` is `1`; `seq` starts at **1** and increases per source;
  `ingest_time` is RFC 3339.
- `source.kind` is one of `mobile`, `backend`, `database`, `git`, `tool`; `source.id` names the
  source (`mobile.app`, `backend.api`, …). Several sources can share a file.
- `operation` + `correlation.operation_id` group the steps of one user
  action; `correlation.request_id` links an app request to the backend's
  lines (send it as a header and log it on the server).
- `payload` is an object. Never put secrets in it: the keys
  `authorization`, `cookie`, `set-cookie`, `password`, `access_token`,
  `refresh_token`, `api_key` and `secret` (any case, at any depth) must be
  `"[REDACTED]"` or `null`, or the line is refused.
- Up to 64 MB per file. Lines that do not parse are skipped and listed by
  line number; a file with no valid event is refused.

`out/good.jsonl` and `out/bad.jsonl` from path A are complete examples.

## Tests

From the repository root: `pnpm test` runs the helper and demo unit tests
(vitest) and `src-tauri/tests/demo_flow.rs`, which runs path A's command and
checks import → compare → request ids → database with Branch Desk's own code.
`pnpm smoke` does path A in the real app window.
