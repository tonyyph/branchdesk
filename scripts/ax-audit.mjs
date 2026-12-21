#!/usr/bin/env node
// Automated accessibility audit of the running app (NOT a VoiceOver pass by a
// person): launches a test-harness build on a temp data dir, reads the
// accessibility tree through System Events (needs Accessibility permission for
// the terminal) and lists controls VoiceOver would announce without a name.
// Screens: the welcome window, Compare after "Open sample" (then with the
// inspector on the first difference), and every other view and page reached
// by pressing its sidebar / top bar button.
//
//   node scripts/ax-audit.mjs "<harness .app>" [--json out.json]
import { spawnSync } from "node:child_process";
import { mkdtempSync, writeFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const args = process.argv.slice(2);
const app = args[0];
const jsonOut = args.includes("--json") ? args[args.indexOf("--json") + 1] : null;
if (!app) {
  console.error("usage: ax-audit.mjs <Branch Desk.app built with --features test-harness> [--json out.json]");
  process.exit(2);
}
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// Controls a VoiceOver user acts on; each needs a name.
const INTERACTIVE = ["AXButton", "AXCheckBox", "AXRadioButton", "AXTextField", "AXTextArea", "AXPopUpButton", "AXMenuButton", "AXLink", "AXComboBox", "AXSlider", "AXSearchField", "AXTab", "AXSwitch"];

function jxa(src) {
  const r = spawnSync("osascript", ["-l", "JavaScript", "-e", src], { encoding: "utf8", timeout: 120_000 });
  if (r.status !== 0) throw new Error(`osascript: ${r.stderr.trim()}`);
  return r.stdout.trim();
}

async function snapshot(pid) {
  // WebKit builds its accessibility tree after the first request: retry a few times
  for (let i = 0; i < 6; i++) {
    const r = readTree(pid);
    if (r.out.length > 0 || i === 5) {
      if (r.out.length === 0) console.log(`   (${r.windows} window(s), read ${r.seen} elements, no controls)`);
      return r.out;
    }
    await sleep(2000);
  }
  return [];
}

function readTree(pid) {
  return JSON.parse(
    jxa(`
      const se = Application("System Events");
      const p = se.processes.whose({ unixId: ${pid} })[0];
      const want = ${JSON.stringify(INTERACTIVE)};
      const out = [];
      const s = (f) => { try { const v = f(); return v == null ? "" : String(v); } catch (e) { return ""; } };
      // entireContents() does not enter the WebView: walk uiElements() instead
      const walk = (e, wname, depth) => {
        if (depth > 40) return;
        let kids = [];
        try { kids = e.uiElements(); } catch (x) {}
        for (const el of kids) {
          visit(el, wname);
          walk(el, wname, depth + 1);
        }
      };
      let seen = 0;
      const visit = (el, wname) => {
          seen += 1;
          const role = s(() => el.role());
          if (!want.includes(role)) return;
          out.push({
            window: wname,
            role,
            subrole: s(() => el.subrole()),
            title: s(() => el.title()),
            description: s(() => el.description()),
            help: s(() => el.help()),
            value: role === "AXTextField" || role === "AXTextArea" || role === "AXSearchField" ? "" : s(() => el.value()).slice(0, 40),
          });
      };
      const ws = p.windows();
      for (const w of ws) walk(w, s(() => w.name()), 0);
      JSON.stringify({ seen, windows: ws.length, out });
    `),
  );
}

function press(pid, name) {
  return jxa(`
    const se = Application("System Events");
    const p = se.processes.whose({ unixId: ${pid} })[0];
    let done = "not found";
    const walk = (e, depth) => {
      if (done === "pressed" || depth > 40) return;
      let kids = [];
      try { kids = e.uiElements(); } catch (x) {}
      for (const el of kids) {
        let n = ""; try { n = el.title() || el.description() || ""; } catch (x) {}
        let r = ""; try { r = el.role(); } catch (x) {}
        // toggle buttons (aria-pressed) are checkboxes to AX; names may carry a shortcut or count after the label
        const want = ${JSON.stringify(name)};
        if ((r === "AXButton" || r === "AXCheckBox") && (n === want || n.startsWith(want + " ") || n.startsWith(want + ","))) { el.actions["AXPress"].perform(); done = "pressed"; return; }
        walk(el, depth + 1);
      }
    };
    for (const w of p.windows()) walk(w, 0);
    done;
  `);
}

const named = (c) => [c.title, c.description].some((t) => t.trim().length > 0);

const data = mkdtempSync(join(tmpdir(), "bd-ax-audit-"));
const exe = join(app, "Contents/MacOS/Branch Desk");
// Launch through LaunchServices (like a person would): an executable spawned
// straight from Node shows no window to System Events.
spawnSync("open", ["-n", "-g", "--env", `BRANCHDESK_DATA_DIR=${data}`, app]);
await sleep(1500);
const pidOf = () => spawnSync("pgrep", ["-n", "-f", exe], { encoding: "utf8" }).stdout.trim();
const pid = Number(pidOf());
if (!pid) {
  console.error("the app did not start");
  process.exit(1);
}
const child = {
  pid,
  kill: (sig) => {
    try {
      process.kill(pid, sig);
    } catch {
      /* gone */
    }
  },
};
const report = { app, screens: [] };
let failed = 0;
let lastPress = null;
try {
  await sleep(6000);
  const screens = [
    ["welcome window", null],
    ["Compare (sample open)", "Open sample"],
    ["Compare (inspector on the first difference)", "Jump to first difference"],
    ...["Runs", "Notes", "Git", "Review", "Live", "HTTP", "Databases", "Retest", "Export"].map((v) => [v, v]),
    ...["Guide", "Settings", "Notifications"].map((v) => [`${v} page`, v]),
  ];
  for (const [label, before] of screens) {
    if (before) {
      const r = press(child.pid, before);
      lastPress = r;
      console.log(`press "${before}": ${r}`);
      if (r !== "pressed") failed += 1;
      await sleep(5000);
    }
    const all = await snapshot(child.pid);
    const unnamed = all.filter((c) => !named(c));
    // seeing no control at all means the tree was not read: never a pass
    const ok = all.length > 0 && unnamed.length === 0;
    failed += unnamed.length + (all.length === 0 ? 1 : 0);
    report.screens.push({ screen: label, pressed: before ? lastPress : null, controls: all.length, names: all.map((c) => `${c.role}: ${c.title || c.description}`), roles: Object.fromEntries([...new Set(all.map((c) => c.role))].map((r) => [r, all.filter((c) => c.role === r).length])), unnamed });
    console.log(`${ok ? "PASS" : "FAIL"} ${label}: ${all.length} controls, ${unnamed.length} without a name${all.length === 0 ? " (tree not read)" : ""}`);
    for (const u of unnamed.slice(0, 15)) console.log(`   ${u.role}${u.subrole ? `/${u.subrole}` : ""} value="${u.value}" help="${u.help}"`);
  }
} finally {
  child.kill("SIGTERM");
  await sleep(1500);
  try {
    process.kill(child.pid, 0);
    child.kill("SIGKILL");
  } catch {
    /* gone */
  }
  rmSync(data, { recursive: true, force: true });
}
report.unnamed_total = failed;
if (jsonOut) writeFileSync(jsonOut, JSON.stringify(report, null, 1));
console.log(failed === 0 ? "ax audit passed" : `ax audit FAILED (${failed} unnamed controls)`);
process.exit(failed === 0 ? 0 : 1);
