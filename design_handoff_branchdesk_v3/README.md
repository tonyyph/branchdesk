# Handoff: Branchdesk macOS UI (v3)

## Overview
A redesign of the Branchdesk desktop app (Tauri 2 + React 19 + TS, repo `tonyyph/branchdesk`). It covers every view that exists on `master` up to stage 15: Welcome, No repository, Compare (split diff), Runs, Run timeline, Notes, Git, Live, HTTP, Databases, Retest, Export and Settings, plus the ⌘K action palette, the Export diagnostics dialog and the new app icon.

## About the design files
`Branchdesk v3.dc.html` is a **design reference built in HTML**. It is a clickable prototype that runs on fake data; do not ship it as is. The job is to **recreate it in the existing React code** under `src/features/*`, using the IPC contract in `src/ipc/contract.ts`, the existing components (`Splitter`, `CopyButton`, `PathText`) and the existing CSS files. Behaviour that already works in the app (IPC, redaction, autosave, capture polling, the close handshake) stays as it is. This handoff changes layout, hierarchy and styling only.

Open the file in a browser. The bar above the window switches screens, theme (Light/Dark), the palette and the diagnostics dialog. The Tweaks prop `noteScenario` shows the note save states (failure / conflict / recovered / storeOff).

## Fidelity
**High fidelity.** Colours, spacing, type sizes and copy are final. The prototype window is 1440×900 CSS px. The app's own breakpoints still apply (minimum 1024×700; drawer below 1080 px).

The prototype uses Geist / Geist Mono. The playbook says system sans + mono. Pick one: keep the system stack (fewer bytes; the hierarchy still holds), or bundle Geist locally (never from a CDN, because of the CSP).

## Recommended order of work
1. Tokens: replace the light/dark variables in `src/styles.css` with the values below. Every view uses them, so the rest follows.
2. Shell: sidebar, status bar, action palette and diagnostics (`App.tsx`, `InvestigationNav.tsx`, `features/shell/*`).
3. Compare (`features/compare/*`), the view with the most changes.
4. The remaining views, one PR each (Notes, Git, Live, HTTP, Databases, Retest/Export, Runs, Settings).
5. App icon (see Assets).

Run `pnpm check`, `pnpm test` and `pnpm smoke` after each step. The smoke layout checks (`layoutProblems`) catch overflow and cut text.

## Shell
- **Window**: sidebar 232 px (the existing Splitter still sets 176–360), main area, status bar 26 px at the bottom.
- **Sidebar** (`--panel`, 1px right border `--line`):
  - Header 52 px (traffic lights).
  - App row: icon 24 px plus "Branchdesk", 14/600.
  - "Repository" block: name 13/500, then `branch · N uncommitted` in mono 11.5 `--muted`.
  - "Investigations" header (11.5/600 `--faint`) with a "New" link.
  - Each investigation: title 13 (600 when current), with "Rename" on the current one.
  - Under the current investigation, the 9 view buttons. Each is 30 px high with 6 px radius; the selected one has `--sel` background and `--accent` text. On the right is a mono 11.5 badge: diff count in `--chg`, run count, note count, or "● N" running captures in `--add`.
  - Footer: "Actions ⌘K" and "Settings ⌘,".
- **Rename inline**: an input with a 1 px `--accent` border. Esc cancels; an empty title shows the "Enter a title." alert.
- **View header** (every view): 52 px, 0 16 px padding, 1 px bottom border, title 13/600. Toolbar controls sit on the right and are 28 px high.
- **Buttons**:
  - Primary: `--accent` background, `--on-accent` text, 600 weight, radius 6, 28–32 px high.
  - Secondary: 1 px `--line2` border on `--surface`.
  - Destructive ("Stop capture"): 1 px `--miss` border, `--miss` text.
- **Segmented control**: `--sunken` track with 1 px `--line` border and radius 7. The selected segment has `--surface` background and a `0 0 0 1px --line2` shadow.
- **Status bar**: version text on the left; shortcut hints for the current view on the right (key in a mono chip with a 1 px `--line2` border).
- **Action palette (⌘K)**:
  - Backdrop rgba(0,0,0,.28); dialog 600 px wide, 110 px from the top, radius 12.
  - 48 px input, 15 px text.
  - Groups: Go to, File, Find, Compare, Appearance, View, Help.
  - Rows are 32 px. The shortcut sits right-aligned in mono, and disabled rows show their reason in `--faint`.
  - Filter by word start. ↑↓ move, Return runs, Esc closes. This matches `ActionPalette.tsx`, so keep its logic.
- **Diagnostics dialog**: 640 px, the exact text in a `--sunken` pre with max height 340 and scrolling. Buttons: Close, Save….

## Views
### Compare (`CompareView.tsx`, `Timeline.tsx`, `Inspector.tsx`)
Design 1b "Split diff":
1. **Toolbar**:
   - Baseline and Candidate pickers with a swap button between them.
   - Verdict as a dot plus text, e.g. "Runs differ · 2 of 16 steps".
   - Segmented "Differences | All steps" (U key).
   - Primary "Jump to first difference ⌘J".
2. **Finding strip** (`--panel`, 12 px padding):
   - Line 1: a 15/600 label in the status colour ("Runs diverge at" / "Bounded difference"), then the step in mono, the row number and the reason.
   - Line 2: a divergence bar with one 20 px cell per step and 3 px gaps. Cells are `--line2` for same, `--chg` for changed, and striped `--warn` for gaps. The selected cell gets an `--accent` ring, and clicking a cell selects its row.
   - Line 3: operation names under their cells, mono 11 `--faint`, shown only when an operation has more than one step.
3. **Git strip** (32 px; only when both runs have a Git snapshot):
   - "Git", then `branch @ head → branch @ head` in mono.
   - Then "· 1 commit only in candidate: “subject” · 1 file differs · N uncommitted paths differ".
   - "Open Git context" link on the right.
4. **Timeline**:
   - Column header 30 px: rail 30, glyph 28, Step 240, Baseline (flex), Candidate (flex), Source 130.
   - Rows are 30 px.
   - Operation group headers are 28 px on `--sunken`, showing "N steps · M changed" and a "Show N unchanged" link.
   - Unchanged steps fold into a 26 px "··· N unchanged steps  Show" row.
   - The Baseline and Candidate cells show the most important changed field as `path: value`, with "+N more".
   - Pinned rows have a 6 px `--accent` dot after the step.
   - Branch rail: one 2 px `--rail` line while the runs agree. At the first difference it forks: an 8 px `--chg` dot and a rounded `--chg` branch. After that there are two lines. A bounded range is drawn as a dashed `--warn` line.
5. **Detail pane** at the bottom, 400 px high, opened by Enter or a click:
   - Header 42 px: status, `op › step`, source, pairing confidence, segmented "Snapshots | IDs & clocks", "Pin and add note", close (×).
   - Left column (380 px, or 320 px when a note is open): changed fields. Each field shows its path (prefix in `--faint`, leaf in 600), then `baseline → candidate` on one line in mono 12. The candidate value is in `--chg`.
   - Volatile fields are listed below as "ignored as volatile · Edit".
   - Middle: snapshots side by side (two equal columns). Each column has a 34 px line-number gutter and a 14 px marker. Changed lines use `--chg-soft`, missing ones `--miss-soft`, added ones `--add-soft`, and the missing side is hatched (`--hatch`).
   - Right (300 px, only when the row is pinned): "Pinned <time>", then the note textarea with its save state (Edited / Saving… / Saved / Failed + Retry / Not saved + Keep my text / Use the saved version / Recovered text…), and "Add note".
6. Keyboard: ↑↓ move, N / ⇧N next or previous difference, U unchanged steps, ⌘J first difference, Esc closes.

### Runs
Table with columns Run, Role, Device, Build, Commit, Events, State. Rows are 38 px; double-click opens the run. A 320 px detail panel shows the metadata, "Open timeline", "Use as baseline" and "Use as candidate". Problem files show a reason box: `--warn-soft` for the malformed line, `--miss-soft` for schema v2.

### Run timeline
- Two source lanes of 24 px each: dots in `--accent` (mobile) and `--src2` (backend); a capture gap is a dashed `--warn` ring.
- Columns: Time, Operation, Step, Request.
- A note above the list gives the source clock offset.
- Right panel (440 px): IDs, clocks and the payload JSON, plus "Pin evidence".

### Notes (`NotesView.tsx`, `NoteEditor.tsx`)
- Search field 320 px in the header ("Search notes and pins in this workspace") and "New note".
- Results list with the match highlighted in `--chg-soft`.
- Note cards (max width 780, radius 8): title in mono, meta, "Show row in Compare", pin summary, save state and a textarea.
- Empty state; "Notes are off" alert when the store is unavailable.

### Git (`GitView.tsx`, `GitStrip.tsx`, `DiffText.tsx`)
- Left (280 px): runs, each showing `branch @ head`, or "No Git state recorded" in `--faint`.
- Right header: branch in mono 17/600, `@ head`, badges in `--warn-soft` (Linked worktree, Detached HEAD, Repository busy…), "Record again", the subject and date, then "Recorded at run start · upstream".
- Sections Staged / Unstaged / Conflicted / Untracked:
  - File rows are 34 px: caret, status letter (M in `--chg`, ? in `--faint`), path (directory in `--faint`), `+n` in `--add`, `−n` in `--miss`, a note ("Binary file. Contents not shown.", "Withheld: sensitive file name. Path only." in `--warn`, "1 line redacted") and "Pin file".
  - Hunks are indented 60 px in a 1 px bordered box with radius 6. The header is mono on `--panel` with "Pin hunk". Lines are mono 12 / 19, with + on `--add-soft` and − on `--miss-soft`.
- No state yet: "No Git state recorded for <run>" and "Record current Git state".

### Live (`LiveView.tsx`, pickers, `CorrelationPanel.tsx`)
- **Header**: one chip per capture (26 px pill: dot `--add` running or `--faint` stopped; the selected chip has an `--accent` border on `--sel`), "New capture" (dashed), "Pause view / Follow live", "Stop capture".
- **Config panel** (`--panel`, shown when stopped or for a new capture; hidden while capturing, as in the code):
  - Source segmented Android / iOS Simulator / Backend.
  - Android: Device select, with a state note (✓ Ready, or "Unauthorized. Accept the USB debugging prompt on the device." in `--warn`); App select; Tag; the adb rule line.
  - iOS: Xcode status, Simulator, Process, Subsystem, and "iOS Simulator only. Physical iPhones are not supported."
  - Backend: Log file / Service, with file, program, arguments and folder fields.
  - "Record to disk" checkbox with its explanation, and "Start capture" (disabled for a device that is not ready).
- **Status strip** (36 px): ● "Capturing · source · generation N · ~rate". Then counters (Received, In buffer (N evicted), Dropped, Gaps, Malformed / Rotations / Partial) with numbers in mono, and "Recording · x MB of 512 MB" on the right.
- **Stream**: 24 px rows in mono 12, columns Device time 100, Level 28 (E `--miss`, W `--warn`), Tag 130, Message.
  - Gap rows are ◌ text on `--warn-soft`; source notes are › text in `--accent`.
  - Scrolling up pauses the view. A floating dark pill then says "View paused, capture continues: N new lines" with a "Follow live" button.
- **Side panel** (400 px):
  - Line details: "Line N", meta grid (Device time, Read on Mac, pid / tid, Level · tag, Request id), the full text pretty-printed, Copy id / Copy time / Copy line (label turns into "Copied" for 1.2 s), "Pin line", and the primary "Find <request id> in all sources".
  - Correlation: groups Mobile / Backend / HTTP sends with item cards. When there is no shared id, a `--warn-soft` box reads "No backend line carries this id… A guess, not a match.", and the near-in-time lines have "Link by hand" (which becomes "✓ Linked by hand").

### HTTP (`HttpView.tsx`)
- Header: Environment segmented local / staging, "New request".
- Left (250 px): saved requests (POST in `--chg`, GET in `--accent`), then "Variables · env". A secret shows as "●●●● stored in Keychain"; a missing one shows "not set" in `--miss`.
- Request: method chip, URL in mono with `{{var}}`, "Send" (primary) and "Cancel" while sending, and the line "One attempt per click. Redirects are not followed. Each send gets a new id in X-Request-Id."
- Confirm-resend alert (`--warn-soft`): "This POST was sent at <time>. Sending it again may create a second payment on the server." with "Cancel" and "Send again anyway".
- Missing-variable alert (`--miss-soft`), "Not sent. …".
- Headers and Body side by side.
- Response: status chip (2xx `--add`, 3xx `--warn`, 4xx/5xx and Cancelled `--miss`/`--warn`), time, request id, "Find in captures"; then the headers and the body.
- History panel on the right (270 px).

### Databases (`DatabaseView.tsx`)
- Left (270 px): connections (name, where, "✓ Connected · password in Keychain · 0 writable tables") and saved queries.
- Main area:
  - Query name and profile.
  - SQL in a `--sunken` pre, with keywords in `--chg` and `:param` in `--accent`.
  - Parameter row: name, type, a select filled from the investigation's request ids, Run and Cancel.
  - Result bar (42 px): "1 row / No rows / Running… / Cancelled", then the metadata, then "Pin N row × M columns".
- Grid:
  - Sticky header showing name and type (mono 11 `--faint`); fixed column widths.
  - `""` in `--faint` with the tooltip "Empty text, not NULL".
  - Hidden columns are a `--warn-soft` pill reading "hidden".
  - Long values are cut at 120 characters with the length in the tooltip.

### Retest (`RetestView.tsx`)
- Header: playbook select, "New playbook from pins", "Edit playbook".
- Left: Steps for QA, Milestones, Assertions (path and expected value from Good), Saved queries.
- Right (460 px):
  - Run select; "Also run the saved queries (read only)"; "Run retest".
  - Verdict chip (Pass `--add` / Fail `--miss` / Inconclusive `--warn` on their soft backgrounds, 15/600), with a summary such as "8 of 9 checks failed".
  - Check list: ✓ / ✗ / ◌ with "expected X, got Y".
  - Retest history underneath.

### Export (`ExportView.tsx`)
- Header: "Saved <file> · sha256 …" or "Not saved yet", and the primary "Save as Markdown… ⇧⌘E".
- Left (420 px):
  - Title and Summary.
  - Sections checkboxes: Build and commit, Steps to reproduce, Expected and actual.
  - Evidence cards: a checkbox for each pin, plus field chips. Selected chips have an `--accent` border on `--accent-soft`.
  - Open questions; Earlier exports (read only).
- Right: preview on `--sunken`, mono 12 / 19, `pre-wrap`, showing exactly the text that will be saved and its size. Any edit clears the saved state, which matches `preview_outdated`.

### Settings, Welcome, No repository
- Settings is a 240 px label column next to the controls, grouped as General, Compare, Sources, Storage, Privacy.
- Welcome: a 112 px icon, the two buttons "Open sample investigation" and "Open repository… ⌘O", and the three numbered steps on the right.
- No repository: a dashed drop zone with hatching.

## Design tokens (`src/styles.css`)
Light:
- Surfaces: `--bg #e9e8e3`, `--panel #f4f3ef`, `--surface #fbfbf9`, `--sunken #efeee9`
- Lines: `--line #dcdad3`, `--line-soft #ebe9e3`, `--line2 #c8c5bc`, `--rail #b3b0a6`
- Text: `--text #1b1c1a`, `--muted #5f615a`, `--faint #878880`
- Accent: `--accent #2f5bd3`, `--on-accent #ffffff`, `--accent-soft #e3e9fa`, `--sel #e7edfb`
- Status: `--chg #7a3fb8` / `--chg-soft #f1e8fb`, `--add #1f7a3a` / `--add-soft #e2f1e5`, `--miss #b42318` / `--miss-soft #fbe8e5`, `--warn #965300` / `--warn-soft #fbefd9`
- Other: `--src2 #0e7c86`

Dark:
- Surfaces: `--bg #0f100f`, `--panel #161715`, `--surface #1b1c1a`, `--sunken #141513`
- Lines: `--line #2c2e2a`, `--line-soft #232522`, `--line2 #3a3d37`, `--rail #53574f`
- Text: `--text #e6e7e2`, `--muted #a0a39b`, `--faint #73766e`
- Accent: `--accent #8aa9ff`, `--on-accent #0b1530`, `--accent-soft #1d2844`, `--sel #1f2639`
- Status: `--chg #c6a2f5` / `--chg-soft #2a2040`, `--add #74cf8b` / `--add-soft #16301d`, `--miss #ff8f80` / `--miss-soft #3a1d19`, `--warn #f0b45e` / `--warn-soft #33270f`
- Other: `--src2 #5cc8d0`

Hatch (missing side): `repeating-linear-gradient(135deg, transparent 0 5px, rgba(0,0,0,.05) 5px 6px)`, using rgba(255,255,255,.045) in dark.

Type: base 13 / 1.45. Mono 11–12.5. Headers 13/600; detail titles 16–17/600; empty-state titles 18–22/600; section labels 11.5–12/600 in `--faint`. No all-caps.

Spacing: 4 px grid. Padding is mostly 12, 16 or 20 px; gaps 6–12 px.

Radius: 4 for chips, 5–6 for controls, 7 for segmented tracks, 8 for cards, 12 for dialogs and the window.

Shadows: dialogs use `0 0 0 1px --line2, 0 24px 60px rgba(0,0,0,.35)`; the paused pill uses `0 6px 20px rgba(0,0,0,.25)`.

Status is always a glyph plus a word: `= Same`, `≠ Changed`, `+ Added`, `− Missing`, `↻ Retry`, `◌ Gap`, `?` ambiguous. Never colour alone.

## Assets
- `assets/branchdesk-icon.png` is the 1024 px PNG taken from the user's `Branchdesk-Studio-14ed0959.icns`, with transparent corners. `assets/branchdesk-icon-256.png` is the version used in the UI.
- To replace the default Tauri icons, run `pnpm tauri icon design_handoff_branchdesk_v3/assets/branchdesk-icon.png`. It writes `src-tauri/icons/*`, including `icon.icns`, and `tauri.conf.json` already points there. Alternatively, copy the user's `.icns` directly to `src-tauri/icons/icon.icns`.
- The UI uses no other images.

## Files
- `Branchdesk v3.dc.html`: the prototype (template and logic in one file; it needs `support.js` next to it).
- `support.js`: the runtime for the prototype file only. It is not for the app.
- `assets/`: the icons.

## Suggested prompt for Claude Code
> Read `design_handoff_branchdesk_v3/README.md` and open `Branchdesk v3.dc.html` in a browser. Start with step 1: update the light and dark tokens in `src/styles.css`. Then rework Compare as described (finding strip with divergence bar, Git strip, split timeline, bottom detail pane with pinned note column). Keep all IPC, redaction and autosave behaviour. Run `pnpm check`, `pnpm test` and `pnpm smoke` after each view.
