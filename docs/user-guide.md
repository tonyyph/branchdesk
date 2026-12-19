# Branch Desk user guide

Branch Desk helps you find where a bug starts. Record a run that works and a
run that fails, and Branch Desk lines them up, shows the first point where
they differ, and keeps the proof: pinned rows, notes, Git state, database
rows. It also records your code changes as you make them, so you can review
them before you commit.

Everything runs on this Mac. There is no account and no server. Branch Desk
only reads your repositories, devices and databases. It never changes them.

New here? Open **Help › Branch Desk Guide** (⇧⌘?) and follow
**Get started**. It takes about five minutes and uses built-in sample data.

## Contents

1. [Get started in five minutes](#1-get-started-in-five-minutes)
2. [The window](#2-the-window)
3. [Investigations](#3-investigations)
4. [Compare two runs](#4-compare-two-runs)
5. [Pin evidence and write notes](#5-pin-evidence-and-write-notes)
6. [Git context](#6-git-context)
7. [Review your changes](#7-review-your-changes)
8. [Capture live](#8-capture-live)
9. [Import a run file](#9-import-a-run-file)
10. [HTTP requests](#10-http-requests)
11. [Databases](#11-databases)
12. [Retest a fix and hand it to QA](#12-retest-a-fix-and-hand-it-to-qa)
13. [Keyboard](#13-keyboard)
14. [Appearance and layout](#14-appearance-and-layout)
15. [Privacy and safety](#15-privacy-and-safety)
16. [Troubleshooting](#16-troubleshooting)
17. [Words used in the app](#17-words-used-in-the-app)

---

## 1. Get started in five minutes

When you open Branch Desk, the welcome window shows:

- **New investigation**: start an empty case.
- **Open repository…**: choose your project's Git folder.
- **Open sample**: open a bug that ships with the app.
- **Take the tour**: open the workspace with the **Get started**
  checklist.

The checklist has five steps. Each step is ticked by itself when you do it,
and **Show me** takes you to the right place.

| Step | What you do | Where |
|---|---|---|
| 1. Open the sample | Open the built-in good and bad runs | Welcome window or Runs |
| 2. Pin the first difference | Press **Jump to first difference** (⌘J), then **Pin and add note** | Compare |
| 3. Link your repository | Choose your project's Git folder | ⌘O, or **Open…** in the sidebar |
| 4. Bring in a run of your own | Capture live, or import a run file | Live, or Runs › **Import a run file…** |
| 5. Review your changes | Edit a file in your repository and watch it appear | Review (⇧⌘R) |

You can hide the checklist with **Hide checklist**. To bring it back, open
**Help › Branch Desk Guide**.

## 2. The window

- **Sidebar (left)**: your repository, your investigations and the views,
  in three groups:
  - **Investigate**: Compare, Runs, Notes, Git, Review.
  - **Capture**: Live, HTTP, Databases.
  - **Report**: Retest, Export.
- **Top bar**: the action search (⌘K), **Guide**, **Settings**,
  **Notifications**, and the Light / Dark / System switch.
- **Status bar (bottom)**: the version, the last message, and the keys
  that work in the view you are in.
- **Action palette (⌘K)**: every command in the app. Type a few letters and
  press Return. If an action can't run right now, the palette says why.

Every command is also in the menu bar. Messages that went by in the status
bar are kept in **Notifications** until you quit.

## 3. Investigations

An investigation is one bug: its runs, the evidence you pinned and your
notes.

- **New**: in the sidebar, or ⌘N. Type a title and press Return.
- **Rename**: the pen next to the current investigation.
- **Switch**: click another one under **Other investigations**.

When you close the window, Branch Desk remembers the investigation, the view
and the row you were on. Next time, the welcome window opens it again in one
click.

## 4. Compare two runs

A run is a list of events from one try of a flow: app logs, HTTP calls,
backend lines, database steps. Compare puts a **baseline** (the good run)
next to a **candidate** (the bad run).

1. Open the sample, or pick two of your runs under **Runs** and press
   **Compare these runs**.
2. Press **Jump to first difference** (⌘J). The timeline scrolls to the
   first row whose values are not the same. The rows above it are the last
   ones where both runs agree.
3. Click a row to open it in the inspector on the right. **Changed fields**
   lists only what differs.

How to read the timeline:

- Rows are paired by operation and step. A row only in the candidate is
  *added*. A row only in the baseline is *missing*.
- **Hide unchanged** keeps only the rows that differ.
- ⌘F searches the timeline. Return goes to the next match, ⇧Return to the
  previous one, and Esc clears the search.
- Volatile fields (times, ids) are ignored by default so they don't hide the
  real difference.

## 5. Pin evidence and write notes

To pin something is to save it with the investigation, as it is now, so it
stays readable later even if the run or the code changes.

- In Compare, the inspector has **Pin and add note**. The note box opens
  right away. Notes save by themselves; the status says **Saved**.
- You can also pin a Git hunk, a live log line (**Pin line**) or database
  rows.
- **Notes** lists every note of the investigation. ⌘F searches the notes of
  the whole workspace.
- When a note saves, things that look like secrets are replaced by
  `[REDACTED]`: `password=…`/`token: …` values that look like a secret,
  `Bearer …` credentials, private key blocks, and Keychain values used by
  HTTP in this session. Ordinary sentences ("password: changed yesterday")
  stay as typed.

## 6. Git context

Git context records which code a run came from: the branch, HEAD, and your
uncommitted changes.

1. Link the repository (⌘O, or **Open…** in the sidebar).
2. On **Git**, press **Record current Git state** next to a run. Runs you
   capture live get it on their own.
3. Open a file to see its diff, and pin a file or a hunk with a note.

When two runs both have Git context, the Compare screen shows what changed
between them. Branch Desk never checks out, stashes, fetches or locks
anything.

## 7. Review your changes

**Review** (⇧⌘R) records each saved change in a Git repository between two
commits. Use it to check your own work, or work made by a tool, before you
commit.

- **Which repositories**: the workspace's repository is reviewed
  automatically. **Add repository…** adds others. **Stop reviewing**
  removes one you added.
- **Timeline**: every save is an entry with the time, the file and the
  lines it added and removed. Click an entry to see only that change.
- **Files**: each changed file with its folder, its counts and how many
  times it changed. Click a file to see everything it changed since the last
  commit. This view is read live from disk.
- **Verdicts**: mark each file **Good** or **Needs change**. The summary
  shows, for example, *2 good, 1 not decided. 66% good*. If a file changes
  again, its verdict goes back to not decided.
- **Notes**: write a note on the whole review, or tick **On the open file**.
  Notes appear in the timeline and stay after you commit.

What happens on Git events:

| You do | The review |
|---|---|
| Commit everything | Is kept, named after the commit message; the next one starts as #2 |
| Commit some files | Continues with the files still changed |
| Discard a file | Keeps it in the timeline, struck through |
| Stash everything | Is parked; pop the stash and it resumes; drop it and the review is kept as *Stash dropped* |
| Switch branch | Follows your changes if they came along; otherwise it is kept as *Left on another commit* |
| Edit while Branch Desk is closed | Shows one *Changed while Branch Desk was closed* entry with counts only |

The app looks for changes every few seconds; **Refresh** looks right away.
Lines that look like secrets are shown as `[REDACTED]`. For `.env` files,
private keys, binary files and files over 1 MB, Review keeps only the line
counts. Each review keeps the lines of its newest 200 changes; older entries
keep their counts.

## 8. Capture live

**Live** watches a source while you reproduce the bug.

| Source | What you need | Notes |
|---|---|---|
| Android device or emulator | `adb` (Android SDK platform-tools), USB debugging on | If Branch Desk can't find `adb`, use **Choose adb…** (apps started from Finder don't see your shell's `PATH`) |
| iOS Simulator | Xcode, and a simulator that is already booted | Simulator only, not physical iPhones. Branch Desk never boots, installs or launches anything |
| Backend log | A file your backend writes, one JSON object per line | **Add log file…** |
| Backend service | The program that runs your backend | **Add service…**. It runs only between **Start** and **Stop capture**, and is never restarted by itself |

- Turn on **Record to disk** to keep the run after you stop. Without it,
  the run is temporary.
- Lines with the same request id are linked across sources (phone, HTTP,
  backend). See **HTTP sends** and **Linked** in the correlation panel.
- ⌘F filters the lines. **Pin line** saves one with a note.

## 9. Import a run file

Runs › **Import a run file…** (⇧⌘O) brings in a JSON Lines file made by
the `packages/rn-trace` helper or by your own script. Branch Desk keeps a
copy, so moving the original later is fine. Each event needs a `seq`
starting at 1. The format is in
`fixtures/foreground-duplicate-tx/v1/README.md`.

Try it with the demo (Node 22.6 or later):

```sh
cd examples/ledger-demo
node --experimental-strip-types --experimental-sqlite --no-warnings scripts/make-runs.ts
```

Then import `out/good.jsonl` and `out/bad.jsonl` and press
**Compare these runs**.

## 10. HTTP requests

**HTTP** sends a request to your backend with a request id that Branch Desk
can link to the other sources.

- Pick **Local** or **Staging**, fill in the method, URL, headers and body,
  and send it. Each click sends one request. There are no retries and
  redirects are not followed.
- To send a POST or PATCH again, you have to confirm it.
- Secret header values are kept in the macOS Keychain, never in files.
  **Also hide these fields** hides more body fields in what is stored and
  shown.
- **Save request** keeps a request for later (**Saved requests**).

## 11. Databases

**Databases** runs read-only queries on PostgreSQL or SQLite.

- **PostgreSQL**: use a role that can only read. A superuser is refused.
  The password goes to the Keychain. TLS is required for a database that is
  not on this Mac. To create such a role:
  ```sql
  CREATE ROLE branchdesk_reader LOGIN PASSWORD '…';
  GRANT pg_read_all_data TO branchdesk_reader;
  ```
- **SQLite**: the file is opened read only.
- A query runs only when you press **Run**. It runs with a time limit and a
  **Row limit**, and is always rolled back.
- Write parameters as `:request_id`. **Use a request id…** fills one in
  from the runs of the investigation.
- Pin the rows that prove the bug. Pinned rows keep the query, its
  parameters, the time and the environment.

## 12. Retest a fix and hand it to QA

1. **Retest › New playbook from pins**: the good run's values become what a
   fixed build must show. Write the steps in your app's words, then
   **Save playbook**.
2. Record or import a run of the fixed build. Pick it under
   **Retest a run**, then press **Retest this run**. Tick the option to also
   run the saved queries if you want the database checked. Anything missing
   makes the result *inconclusive*, never *pass*.
3. **Export** (⇧⌘E): choose what goes in. The preview is exactly the file
   that will be written. **Save as Markdown…** asks where to save. Secrets
   appear as `[REDACTED]`. Earlier exports stay listed and don't change if
   you edit notes later.

## 13. Keyboard

| Keys | Does |
|---|---|
| ⌘K | Action palette |
| ⇧⌘? | Branch Desk Guide |
| ⌘/ | Keyboard shortcuts |
| ⌘F | Find in this view (Compare, Notes, Live) |
| ⌘1 … ⌘9 | Compare, Runs, Notes, Git, Live, HTTP, Databases, Retest, Export |
| ⇧⌘R | Review |
| ⌘J | Jump to the first difference |
| ⌘N / ⌘O | New investigation / open repository |
| ⇧⌘O / ⇧⌘E | Import a run file / export as Markdown |
| ⌘\ | Show or hide the sidebar |
| ⌘= ⌘− ⌘0 | Bigger / smaller / actual size |

The sidebar and the inspector can be resized by dragging their edge. With
the keyboard, Tab to the edge and use ← → (with ⇧ for bigger steps). Return
or a double-click puts the width back.

## 14. Appearance and layout

- **Light, Dark or System**: in the top bar or in **Settings**.
- **Glass**: the translucent surfaces turn solid when macOS
  **Reduce transparency** is on. The moving background stops with
  **Reduce motion**.
- **Zoom**, sidebar width and the theme are kept between launches.

## 15. Privacy and safety

- Your data stays on this Mac, in Branch Desk's data folder. Nothing is sent
  anywhere unless you send an HTTP request yourself.
- Branch Desk only reads:
  - Git: no checkout, stash, fetch, add or lock.
  - adb and simctl: nothing that changes a device.
  - Databases: read-only sessions, always rolled back.
- Passwords and secret header values are kept only in the macOS Keychain.
- Values that look like secrets are replaced with `[REDACTED]` before they
  are stored, shown or exported.
- **Help › Export Diagnostics…** shows the whole file before saving it. It
  has counts and states only: no notes, titles, payloads or home-folder
  paths.

## 16. Troubleshooting

| What you see | What to do |
|---|---|
| "Choose the repository of this workspace first" | Press ⌘O and pick the project folder |
| Android: no device | Plug it in with USB debugging on, or start an emulator; check `adb devices` in Terminal; use **Choose adb…** |
| iOS: no simulator | Boot one in Simulator.app or with `xcrun simctl boot <UDID>`. Xcode must be installed, not only the Command Line Tools |
| Review shows nothing | Save a file in the repository, then press **Refresh**. Files ignored by Git are not recorded |
| Review: "can't be read right now" | The folder was moved or deleted. What was recorded stays readable |
| A note says it could not be saved | The disk may be full. Free some space and save again |
| "The database file was replaced" | Quit and reopen Branch Desk |
| Branch Desk was force-quit while capturing | On the next launch it stops any program it started and left running |
| Something else | **Help › Export Diagnostics…** and send the file |

Before it upgrades its data to a newer format, Branch Desk copies the old
file to `backups/` in its data folder, and keeps the five newest copies.

## 17. Words used in the app

- **Baseline / candidate**: the good run and the run you are checking.
- **First difference**: the first row whose values differ between the two
  runs.
- **Pin**: a saved copy of a row, line, hunk or set of database rows, kept
  with the investigation.
- **Recorded / temporary run**: a run saved to disk, or one that is
  discarded when the app quits.
- **Request id**: an id sent with a request that links the phone, HTTP and
  backend lines of one action.
- **Review**: the changes in one repository between two commits, with
  verdicts and notes.
- **Playbook**: the steps and expected values a fixed build must match.
- **Inconclusive**: a retest with missing data. It is never counted as a
  pass.
