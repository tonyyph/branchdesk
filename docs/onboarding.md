# Branch Desk · getting started (draft, updated per stage)

> The complete guide for people using the app is [`user-guide.md`](user-guide.md).
> This page keeps setup details per source.

Branch Desk records a good run and a bad run of the same flow, finds where
they first differ, and keeps the evidence. Everything runs on this Mac; no
account, no server.

## What you need

| To capture | You need | If it is missing |
|---|---|---|
| Sample (built in) | nothing | — |
| Android device or emulator | Android SDK platform-tools (`adb`), USB debugging on | Live → Android says where it looked; **Choose adb…** picks the binary (apps started from Finder do not see your shell `PATH`) |
| **iOS Simulator** | **Xcode** (not only the Command Line Tools), a **booted** simulator | Live → iOS Simulator says what is missing and how to fix it; every other source keeps working |
| Backend log | a file your backend writes (JSON lines) | Live → Backend → **Add log file…** |
| Backend service | the program that runs your backend | Live → Backend → **Add service…**; it runs only while you capture |
| HTTP requests | the URL of your backend | HTTP view; secrets go to the macOS Keychain |
| Your database | PostgreSQL (a role that can only read) or an SQLite file | Databases view; the password goes to the Keychain; Branch Desk only reads |

## iOS: what is supported

- **iOS Simulator only.** Branch Desk reads a simulator's unified log with
  `xcrun simctl spawn <UDID> log stream --style ndjson` (checked against
  `log help stream` on Xcode 26.4). Physical iPhones and iPads are **not**
  supported.
- Only **booted** simulators can be captured. Branch Desk never boots, shuts
  down, installs or launches anything on a simulator: boot one in
  Simulator.app or with `xcrun simctl boot <UDID>`.
- Simulators are told apart by name, runtime and UDID (`iPad mini (A17 Pro) ·
  iOS 26.4 (C91BAD30)` vs `… · iOS 18.1 (B4E149F7)`).
- Choose a running app (its executable is what the log filter matches) or a
  process by name, optionally a subsystem. Lines are what your app logs with
  `os_log` / `Logger`; `%{private}` values stay `<private>`.
- Log a JSON message with `operation`, `step` and `correlation.request_id` to
  get events Branch Desk can correlate and compare (see
  `fixtures/foreground-duplicate-tx/v1/README.md` for the event contract).
- When the simulator shuts down the capture marks a gap and waits; when it
  boots again the capture continues. Events logged while it was down are not
  available (the unified log stream only shows new events).

## Compare a recorded iOS run with an Android run

1. Live → iOS Simulator → choose the simulator and the app → **Record to
   disk** on → Start; reproduce; Stop.
2. Live → Android device → same flow → Stop.
3. Runs → **Recorded live runs** → choose baseline and candidate → **Compare
   these runs**. The two mobile sources are paired; the same Compare screen as
   the sample shows the first difference.

## Databases: what Branch Desk does and does not do

- Reads only. PostgreSQL: use a role without write rights (a superuser is
  refused): `CREATE ROLE branchdesk_reader LOGIN PASSWORD '…'; GRANT
  pg_read_all_data TO branchdesk_reader;`. Every query runs in a read-only
  transaction with a time limit and a row limit and is rolled back. SQLite
  files are opened read only.
- Queries run only when you press Run. Parameters (`:request_id`) are sent
  separately from the SQL; you can fill them from request ids captured in the
  investigation.
- TLS is required for databases that are not on this Mac.
- Pinned rows keep the values as returned (secret columns hidden), with the
  query, its parameter values, the time and the environment.

## Try it end to end: the ledger demo

`examples/ledger-demo/README.md` walks through one bug from the phone to the
database with fake data. Fastest path (no phone, Node ≥ 22.6):

```sh
cd examples/ledger-demo
node --experimental-strip-types --experimental-sqlite --no-warnings scripts/make-runs.ts
```

Then in Branch Desk: **Runs → Import a run file…** → `out/good.jsonl`, again →
`out/bad.jsonl` → **Compare these runs** (first difference: `cache.merge`);
**Databases → Add SQLite file…** → `out/ledger.sqlite`, query by the bad
run's request id → one row. The README also covers the app on an iOS
Simulator (backend at `127.0.0.1`) or Android emulator (`10.0.2.2`), and the
file format for teams that do not use the `packages/rn-trace` helper.

## Hand a bug to QA: playbook, retest, Markdown

1. Pin what proves the bug (a compare row, database rows), then **Retest →
   New playbook from pins**. The good run's values become what a fixed build
   must show. Rewrite the QA steps in your app's words, then **Save playbook**.
2. Record or import a run of the build to check, pick it under **Retest a
   run** and press **Retest this run**. Tick **Also run the saved queries**
   to check the database too (read only). Anything missing — a step not
   logged, a field not captured, a query not run — makes the result
   *inconclusive*, never *pass*.
3. **Export**: choose the playbook (steps), a retest (expected/actual), pins
   and their fields, and open questions. The preview is the exact file.
   **Save as Markdown…** writes it where you choose; closing the panel writes
   nothing. Secrets and redacted fields appear as `[REDACTED]`. Editing notes
   later does not change a file already exported; earlier exports stay listed.

## Keyboard and menus

Every command is in the menu bar and in the action palette (**⌘K**: type a few
letters of any word, Return runs it; an action that cannot run says why).

| Keys | Does |
|---|---|
| ⌘K | Action palette |
| ⌘F | Find in the view you are in (Compare timeline, Notes, Live) |
| ⌘1 … ⌘9 | Compare, Runs, Notes, Git, Live, HTTP, Databases, Retest, Export |
| ⌘J | Jump to the first difference |
| ⌘N / ⌘O | New investigation / choose the workspace repository |
| ⇧⌘O / ⇧⌘E | Import a run file / Export as Markdown |
| ⌘= ⌘- ⌘0 | Larger / smaller / actual size |
| ⌘/ | Keyboard shortcuts |

In the Compare find field, Return goes to the next match, ⇧Return to the
previous one, Esc clears it. The sidebar and the row details can be resized
by dragging their edge, or with ← → (⇧ for bigger steps) after Tab-ing to it;
Return or a double-click resets the width. Widths and zoom are kept.

## If something goes wrong

- **Before Branch Desk upgrades its store** to a newer format, it copies the old one to
  `backups/` in its data folder. It keeps the five newest copies.
- **If the disk fills up**, nothing half-written is kept:
  - A note that could not be saved says so. Free some space, then save again.
  - A recording stops at the last whole line. The live view keeps running.
- **If the database file is deleted or replaced** while Branch Desk runs, it stops writing.
  Quit and reopen Branch Desk.
- **If Branch Desk was force-quit**, the next launch stops any program it started for a capture
  that is still running.
- **To report a problem**, use **Help › Export Diagnostics…**.
  - It shows the whole file before saving. Save it with the save panel.
  - It contains counts, versions and states only: no notes, titles, payloads, source names
    or paths in your home folder.
