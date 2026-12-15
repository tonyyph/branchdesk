# Branch Desk · release notes (draft)

Not released yet. This file collects what each version supports, so the
release (stage 16) states only what was tested.

## Unreleased

### Reliability (stage 15)

- The store is backed up before a format upgrade. It reports a full disk, a read-only or
  damaged file, and a database removed while running, and it never writes to a lost file.
  Recordings end on a whole line when the disk fills.
- Programs started for captures stop on quit, including quit by signal. If Branch Desk is
  force-quit, they are ended at the next launch.
- New: **Help › Export Diagnostics…** shows the text first, then saves it. It holds counts and
  states only.
- Measured on a release build (x86_64 under Rosetta, M1 Max):

  | Check | Result |
  |---|---|
  | 500 lines/s for 10 min | p95 107 ms from read to screen, 0 lines dropped |
  | 20,000-event compare | drawn in 0.6 s |
  | 10 forced kills | no pin lost |

  The memory budget is open: see `docs/hardening-15.md`.

### Platforms

- **macOS** desktop app (Apple Silicon target; development builds so far are
  x86_64 under Rosetta — see docs/status.md, blocker 1).
- **Android**: devices and emulators through `adb` (USB debugging). Verified
  on Android emulators (API 32, 34); a physical phone has not been tested yet.
- **iOS: Simulator only.** Logs of booted simulators through `xcrun simctl`
  (Xcode required; verified with Xcode 26.4, iOS 26.4 simulator). **Physical
  iOS devices are not supported.** Branch Desk does not boot, shut down,
  install or launch apps on simulators.
- **Backend**: a JSON-lines log file (follows truncation and rotation) or a
  program you choose, run only while you capture; HTTP requests with
  variables, secrets in the macOS Keychain.

- **Databases (read only)**: PostgreSQL (tested with 16.15; non-superuser
  role required; TLS required off this Mac) and SQLite files; saved queries
  with bound parameters; typed results; pins of chosen rows.
- **Run files**: import a JSON-lines file of event-contract v1 events (any
  sources) and compare it like a recorded run. **React Native helper**
  (`packages/rn-trace`, opt-in, off in production builds) and an end-to-end
  demo with fake data (`examples/ledger-demo`, tested in Expo Go on an iOS
  Simulator and an Android emulator).
- **Retest and handoff**: playbooks (QA steps, milestones, saved-query refs,
  expected values) drafted from pins; retest a run → pass / fail /
  inconclusive (missing data is never a pass); Markdown export with a preview
  of the exact text, chosen fields, escaped Markdown and hidden secrets,
  saved through the macOS save panel and kept as written.

### Mac app

- Menu bar with shortcuts for every main command, an action palette (⌘K),
  find in the current view (⌘F), resizable panes and app zoom, kept between
  launches. Ids and times can be copied where they are shown. VoiceOver
  labels on controls (checked through the accessibility tree; a full
  VoiceOver session by a person is still to do).

### Known limits

- Unified-log events logged while a simulator was shut down cannot be
  recovered.
- Comparing recorded live runs uses lines that carry `operation` and `step`;
  other lines are counted and left out. Pins and notes on rows of a recorded
  comparison are not available yet.
- Databases: MySQL is not supported; some PostgreSQL types (arrays,
  intervals, ranges…) are shown by type name only; no custom CA for TLS yet.
- See docs/status.md for everything that is still pending.
