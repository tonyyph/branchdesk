// In-app guide topics: the short form of docs/user-guide.md. Keep the two in
// step when a label or a flow changes.
import type { View } from "../session/session";

export interface Topic {
  id: string;
  title: string;
  /** One sentence shown under the title. */
  summary: string;
  steps: string[];
  /** Notes after the steps (limits, safety). */
  notes?: string[];
  /** The view the "Open" button goes to. */
  view?: View;
  keys?: string;
}

export const TOPICS: readonly Topic[] = [
  {
    id: "compare",
    title: "Compare two runs",
    summary: "Line up a good run and a bad run and find the first row where they differ.",
    steps: [
      "Open the sample, or pick two runs on Runs and press Compare these runs.",
      "Press Jump to first difference (⌘J). The rows above it are the last ones where both runs agree.",
      "Click a row: the inspector lists only the changed fields.",
      "Hide unchanged keeps only the rows that differ. ⌘F searches the timeline.",
    ],
    notes: ["Times and ids change on every run, so they are ignored by default and don't hide the real difference."],
    view: "compare",
    keys: "⌘1",
  },
  {
    id: "pin",
    title: "Pin evidence and write notes",
    summary: "Keep the row, line, hunk or database rows that prove the bug, with a note.",
    steps: [
      "In the inspector, press Pin and add note. The note box opens; it saves by itself.",
      "Pin a Git hunk, a live line (Pin line) or database rows the same way.",
      "Notes lists every note. ⌘F searches the notes of the whole workspace.",
    ],
    notes: [
      "A pin is a copy taken now: it stays readable when the run or the code changes.",
      "Passwords, tokens and private keys typed into a note are replaced by [REDACTED] when it saves.",
    ],
    view: "notes",
    keys: "⌘3",
  },
  {
    id: "git",
    title: "Git context",
    summary: "Record which code a run came from: branch, HEAD and uncommitted changes.",
    steps: [
      "Link the repository (⌘O).",
      "On Git, press Record current Git state next to a run. Live runs get it on their own.",
      "Open a file to see its diff; pin a file or a hunk with a note.",
    ],
    notes: ["Branch Desk only reads the repository: no checkout, stash, fetch or lock."],
    view: "git",
    keys: "⌘4",
  },
  {
    id: "review",
    title: "Review your changes",
    summary: "Every save between two commits, with its own diff, a verdict per file and notes.",
    steps: [
      "The workspace's repository is reviewed by itself. Add repository… adds others.",
      "Edit and save a file: an entry appears in the timeline with the lines added and removed.",
      "Click an entry for that change only, or a file for everything since the last commit.",
      "Mark each file Good or Needs change. A file that changes again goes back to not decided.",
      "Write notes on the review or on the open file. They stay after you commit.",
    ],
    notes: [
      "Commit everything: the review is kept under the commit message and #2 starts. Commit some files: it goes on with the rest.",
      "Stash: the review is parked until you pop it. Discard: the file stays in the timeline, struck through.",
      ".env files, private keys, binary files and files over 1 MB keep only their line counts.",
    ],
    view: "review",
    keys: "⇧⌘R",
  },
  {
    id: "live",
    title: "Capture live",
    summary: "Watch Android, the iOS Simulator or your backend while you reproduce the bug.",
    steps: [
      "On Live, choose a source: Android device, iOS Simulator, or Backend (Add log file… or Add service…).",
      "Turn on Record to disk to keep the run, then Start. Reproduce the bug, then Stop capture.",
      "Lines with the same request id are linked across the phone, HTTP and backend.",
    ],
    notes: [
      "Android needs adb (Choose adb… if it isn't found). iOS needs Xcode and a booted simulator.",
      "A service you add runs only between Start and Stop and is never restarted by itself.",
    ],
    view: "live",
    keys: "⌘5",
  },
  {
    id: "import",
    title: "Import a run file",
    summary: "Bring in a JSON Lines run made by the rn-trace helper or your own script.",
    steps: [
      "On Runs, press Import a run file… (⇧⌘O) and choose the file.",
      "Import a second run, choose baseline and candidate, then Compare these runs.",
    ],
    notes: ["Branch Desk keeps its own copy. Events need a seq number starting at 1."],
    view: "runs",
    keys: "⇧⌘O",
  },
  {
    id: "http",
    title: "HTTP requests",
    summary: "Send one request to your backend with a request id Branch Desk can link.",
    steps: [
      "Choose Local or Staging, fill in the method, URL, headers and body, and send it.",
      "Save request keeps it under Saved requests.",
    ],
    notes: [
      "One click sends one request: no retries, no redirects followed. Sending a POST or PATCH again asks first.",
      "Secret header values live in the macOS Keychain and show as [REDACTED].",
    ],
    view: "http",
    keys: "⌘6",
  },
  {
    id: "db",
    title: "Databases",
    summary: "Run read-only queries on PostgreSQL or SQLite and pin the rows that prove the bug.",
    steps: [
      "Add a database: a PostgreSQL role that can only read, or an SQLite file.",
      "Write the query with parameters like :request_id. Use a request id… fills one from your runs.",
      "Press Run, then pin the rows you need.",
    ],
    notes: ["Every query is read only, has a time and Row limit, and is rolled back. Passwords live in the Keychain."],
    view: "db",
    keys: "⌘7",
  },
  {
    id: "handoff",
    title: "Retest a fix and hand it to QA",
    summary: "Turn your pins into a playbook, check a fixed build against it and export Markdown.",
    steps: [
      "Retest › New playbook from pins. Write the steps in your app's words, then Save playbook.",
      "Record or import a run of the fixed build, pick it and press Retest this run.",
      "Export (⇧⌘E): choose what goes in, check the preview, then Save as Markdown….",
    ],
    notes: ["Missing data makes a retest inconclusive, never a pass. Secrets appear as [REDACTED] in exports."],
    view: "retest",
    keys: "⌘8",
  },
  {
    id: "privacy",
    title: "Privacy and safety",
    summary: "Your data stays on this Mac, and Branch Desk only reads what it connects to.",
    steps: [
      "No account and no server: nothing leaves the Mac unless you send an HTTP request yourself.",
      "Git, devices and databases are only read. Passwords and secret values stay in the Keychain.",
      "Help › Export Diagnostics… shows the whole file before saving: counts and states only.",
    ],
  },
  {
    id: "trouble",
    title: "When something goes wrong",
    summary: "Quick fixes for the problems people hit most.",
    steps: [
      "Android shows no device: start an emulator or plug in with USB debugging on, then try Choose adb….",
      "iOS shows no simulator: boot one in Simulator.app. Xcode must be installed, not only the Command Line Tools.",
      "Review shows nothing: save a file in the repository and press Refresh. Files Git ignores are not recorded.",
      "A note could not be saved: the disk may be full. Free some space and save again.",
    ],
    notes: ["Before upgrading its data, Branch Desk copies the old file to backups/ in its data folder."],
  },
];

/** Topics matching every word of the query (title, summary, steps, notes). */
export function searchTopics(query: string, topics: readonly Topic[] = TOPICS): Topic[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) return [...topics];
  return topics.filter((t) => {
    const hay = [t.title, t.summary, ...t.steps, ...(t.notes ?? [])].join(" ").toLowerCase();
    return words.every((w) => hay.includes(w));
  });
}
