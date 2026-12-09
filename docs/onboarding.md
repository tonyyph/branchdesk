# Branchdesk · getting started (draft, updated per stage)

Branchdesk records a good run and a bad run of the same flow, finds where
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

## iOS: what is supported

- **iOS Simulator only.** Branchdesk reads a simulator's unified log with
  `xcrun simctl spawn <UDID> log stream --style ndjson` (checked against
  `log help stream` on Xcode 26.4). Physical iPhones and iPads are **not**
  supported.
- Only **booted** simulators can be captured. Branchdesk never boots, shuts
  down, installs or launches anything on a simulator: boot one in
  Simulator.app or with `xcrun simctl boot <UDID>`.
- Simulators are told apart by name, runtime and UDID (`iPad mini (A17 Pro) ·
  iOS 26.4 (C91BAD30)` vs `… · iOS 18.1 (B4E149F7)`).
- Choose a running app (its executable is what the log filter matches) or a
  process by name, optionally a subsystem. Lines are what your app logs with
  `os_log` / `Logger`; `%{private}` values stay `<private>`.
- Log a JSON message with `operation`, `step` and `correlation.request_id` to
  get events Branchdesk can correlate and compare (see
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
