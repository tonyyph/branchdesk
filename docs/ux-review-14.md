# Stage 14 · UX review (2026-12-10)

Walked through every view with the mouse and the keyboard. The native part ran in the real `.app` (`pnpm smoke` / `pnpm smoke:shots`): menu items are pressed through System Events (AX `click menu item`) and the AX tree is read the same way VoiceOver reads it. One real keystroke (⌘K) is sent, and only after the script checks that Branch Desk is the frontmost app, so no key can reach another app. Screenshots are in `docs/screenshots/14/`. All 32 were looked at: each shows only the Branch Desk window and synthetic data.

Order of work: fix what loses information first, colours last. No colour was changed in this stage.

## Findings and what was done

| # | Where | Finding | Loses information? | Done |
|---|---|---|---|---|
| 1 | Compare toolbar, 1024 px and zoom 125 % | The verdict "Runs differ" was cut to "Ru…" | yes, the comparison result | fixed: the verdict never shrinks, the run pickers shrink first, and the toolbar wraps (the Jump button moves to a second line). `layoutProblems` in the smoke now fails if the verdict is cut |
| 2 | Live, paused view, more than 5,000 lines | When old lines left the view (view limit), the line being read moved up by the number of dropped rows | yes, the reading position | fixed: `droppedFromFront` + the scroll offset is lowered by the dropped rows while paused (unit test) |
| 3 | Git header | A long repository path was cut at the end, so the repository folder name was hidden | yes | fixed: `PathText` cuts the start of the path and always keeps the last two parts. The full path is in the tooltip and the VoiceOver label (also used for the SQLite file in Databases) |
| 3b | Databases, SQLite connection | The same kind of path still ran past the window edge, so the file name was cut: the details grid sized its column to the longest line | yes | fixed: the grid column is `minmax(0, 1fr)`; `layoutProblems` now fails if the end of any `PathText` is outside the window (checked on the demo database shot) |
| 3c | Compare Git strip at 150 % | "Only one run has Git context" was squeezed to one word per line and "Open Git context" covered it | yes (text under a link) | fixed: the strip's diff part moves to its own line below 22em; smoke check `a11y.compare_zoom150` + overlap test in `layoutProblems` |
| 4 | Compare timeline with the inspector open | Operation ("create_pay…") and source ("android:emulator-5556 ↔ ios…") columns are cut | partly (the step stays whole; the Inspector shows everything) | tooltip with the full text on both cells; the text was already whole for VoiceOver. Column widths not changed |
| 5 | Live, selected line | Three "Copy" buttons sat together with no visible difference | no, but you could not tell which one did what | buttons now read "Copy id", "Copy time", "Copy line" (VoiceOver: "Copy request id", …) |
| 6 | Splitter, key repeat | Several arrow presses before React rendered again moved by one step only (smoke: 224 instead of 256) | no | fixed: steps count from the last value sent (vitest regression) |
| 7 | Empty states (Export, Retest, Databases, HTTP) | They described the next step without a way to take it | no | each has an action: "Go to Compare", "make a playbook from the pins" / "Record one in Live" / "import a run file", "Add an SQLite file", "Start a request" |
| 8 | Notes search placeholder at zoom 150 % | "…in this worksp" is cut | no (placeholder only) | left as is |
| 9 | Retest editor at 1280 px | Milestone/assertion inputs are narrow ("refresh_transa", "payload.aft") | no (inputs scroll; values are whole in the evaluation list) | left; to look at again with stage 15 data |
| 10 | Live lines | Long JSON lines end at the window edge | no: clicking a line shows it whole with copy buttons | left, by design |

Adapter errors are shown where the source is: the Live header names the device and says what to do ("emulator-5556 is not connected", "iPhone 17 Pro … is shutdown. Boot it in Simulator.app or run `xcrun simctl boot …`"), source messages and gaps are lines in the stream, the HTTP and database errors appear under their own form. No change was needed.

## What was checked, and how

| Check | How | Result |
|---|---|---|
| Menu bar | AX: bar items + each item's `AXMenuItemCmdChar`/`Modifiers` | PASS: File/Edit/View/Window/Help, 10 items with the expected shortcut |
| Menu items run actions | AX `click menu item`: View › Compare, Action Palette…, Notes, Edit › Find… (twice), Zoom In, Actual Size | PASS |
| Real ⌘K | System Events keystroke, Branch Desk frontmost | PASS, palette opens once (menu + WebView dedupe) |
| VoiceOver labels | AX tree of Compare with the inspector open (302 elements) | PASS: 23 buttons, all named; splitters (`AXSplitter`), find field, timeline list exposed |
| Panes | keyboard resize, measured width, restart | PASS: 208 → 256 px, layout kept after restart; the smoke puts the person's own layout back in launch 3 |
| Larger text | View › Zoom In (window zoom 110 %), plus 125 % and 150 % shots; Compare at 150 % (`a11y.compare_zoom150`) | PASS: no clipped control (`layoutProblems`) |
| Vietnamese, long title | investigation created via File › New Investigation, renamed with a long Vietnamese title, note with diacritics and ₫ | PASS at 100 % and 150 %: the title wraps, nothing cut |
| Light / dark | shots at 1024, 1280, 1440 in both themes | looked at; readable, no colour change made |
| Long paths | smoke repository is in `/private/var/folders/…/kho thử nghiệm` | PASS (Git header shot) |
| Keyboard only | vitest: ⌘K palette (filter, Return, Esc, focus returns), ⌘F per view, ⌘1–9, ⌘J, ⇧⌘E, splitters by keys, Compare find (Return / ⇧Return / Esc) | PASS (jsdom). Native: menu path + ⌘K above |
| Reduced motion | CSS review: a global `prefers-reduced-motion` rule removes transitions and animations; the splitter, Live and Notes rules too | code checked only: the smoke does not turn on the system setting (it would change the person's Mac) |
| Focus ring | every `outline: none` has a replacement (splitter accent line, ring on the selected timeline row, palette dialog) | code + shots |

## Still pending (needs a person)

- **A VoiceOver session by a person** (VO+arrows through Compare, Live and Notes; rotor headings and landmarks). The AX tree check proves names and roles, not how the reading order sounds.
- The real **Reduce Motion** and **Increase Contrast** system settings, and macOS **text size** changes (the app has its own zoom, ⌘= / ⌘- / ⌘0).
- Full keyboard-only pass of HTTP, Databases and Retest forms in the native app (covered in jsdom only).
- ⌘O with the native folder picker: the menu item and action exist, and the picker is the stage 06 Rust picker. The smoke does not open a real panel.

## Seen once, not reproduced

- In one `smoke:shots` run the `notes-vi-zoom150` shot showed Compare of the sample investigation instead of the Vietnamese notes, and in another run the inspector was closed when the pane check started (AX tree 246 elements instead of 302). The checks now verify the view before each shot and open the inspector themselves; the next two complete runs did not show it again (one more run hung at its first `screencapture` before any stage 14 step, as in stage 13). Cause not found. It may be a late response from an earlier investigation load that switches the view back; to look at in stage 15 (recovery and race tests).
