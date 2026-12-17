#!/usr/bin/env node
// Stage 15 load and recovery runs on the real app (macOS). Uses a throw-away
// store (BRANCHDESK_DATA_DIR), never the user's data.
//
//   pnpm load                          # release build, 500 lines/s for 600 s, burst, 30 × stop/start
//   pnpm load --secs 7200              # soak (2 h)
//   pnpm load --kill-loop              # SIGKILL the app 10 × while it writes and captures, reopen, check
//   options: --skip-build, --debug, --no-record, --out <dir> (default docs/perf/15)
//
// While the app runs, this script samples every 10 s: RSS of the app and of
// the WebKit processes that appeared with it (WebContent, Networking, GPU),
// open file descriptors of the app, and its descendant processes.

import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
const argv = process.argv.slice(2);
const flag = (n) => argv.includes(n);
const opt = (n, d) => {
  const i = argv.indexOf(n);
  return i >= 0 && argv[i + 1] ? argv[i + 1] : d;
};
const profile = flag("--debug") ? "debug" : "release";
const secs = Number(opt("--secs", "600"));
/** Memory budget: app + WebContent physical footprint, MiB (see the summary). */
const MEMORY_BUDGET_MB = 350;
const outDir = resolve(ROOT, opt("--out", "docs/perf/15"));
const app = join(process.env.CARGO_TARGET_DIR ?? join(ROOT, "src-tauri/target"), profile, "bundle/macos/Branch Desk.app");
const bin = join(app, "Contents/MacOS/Branch Desk");

if (process.platform !== "darwin") {
  console.error("load runs need macOS");
  process.exit(2);
}
if (!flag("--skip-build")) {
  const a = ["tauri", "build", "--bundles", "app", "--features", "test-harness", ...(profile === "debug" ? ["--debug"] : [])];
  console.log(`$ pnpm ${a.join(" ")}`);
  const r = spawnSync("pnpm", a, { cwd: ROOT, stdio: "inherit" });
  if (r.status !== 0) process.exit(r.status ?? 1);
}
if (!existsSync(bin)) {
  console.error(`missing ${bin}`);
  process.exit(1);
}
mkdirSync(outDir, { recursive: true });

const sh = (cmd, args) => spawnSync(cmd, args, { encoding: "utf8" }).stdout?.trim() ?? "";
const machine = {
  model: sh("sysctl", ["-n", "hw.model"]),
  cpu: sh("sysctl", ["-n", "machdep.cpu.brand_string"]),
  mem_gb: Math.round(Number(sh("sysctl", ["-n", "hw.memsize"])) / 2 ** 30),
  macos: `${sh("sw_vers", ["-productVersion"])} (${sh("sw_vers", ["-buildVersion"])})`,
  binary: sh("file", ["-b", bin]).replace(/\s+/g, " "),
  profile,
  rosetta: sh("sysctl", ["-n", "sysctl.proc_translated"]) || "n/a (node)",
  app_version: JSON.parse(readFileSync(join(ROOT, "package.json"), "utf8")).version,
};
console.log(`load: ${JSON.stringify(machine)}`);

// ---- a service child with a grandchild (as in the smoke) -------------------
const childDir = mkdtempSync(join(tmpdir(), "branchdesk-load-child-"));
const childScript = join(childDir, "child.sh");
const pidsFile = join(childDir, "pids.txt");
writeFileSync(
  childScript,
  [
    "#!/bin/sh",
    "sleep 600 &",
    `echo "$$ $!" >> '${pidsFile}'`,
    'echo "pids $$ $!"',
    "i=0",
    String.raw`while :; do echo "{\"operation\":\"load\",\"step\":\"tick\",\"correlation\":{\"request_id\":\"req_$i\"}}"; i=$((i+1)); sleep 0.01; done`,
    "",
  ].join("\n"),
);
const alive = (p) => {
  try {
    process.kill(p, 0);
    return true;
  } catch {
    return false;
  }
};
const childPids = () =>
  existsSync(pidsFile) ? readFileSync(pidsFile, "utf8").split(/\s+/).filter(Boolean).map(Number) : [];

// ---- process sampling ------------------------------------------------------
const webkitPids = () =>
  new Set(
    sh("pgrep", ["-f", "com.apple.WebKit"])
      .split(/\s+/)
      .filter(Boolean)
      .map(Number),
  );
function rssKb(pids) {
  if (pids.length === 0) return 0;
  const out = sh("ps", ["-o", "rss=", "-p", pids.join(",")]);
  return out.split(/\s+/).filter(Boolean).reduce((a, v) => a + Number(v), 0);
}
function descendants(pid) {
  const rows = sh("ps", ["-A", "-o", "pid=,ppid="])
    .split("\n")
    .map((l) => l.trim().split(/\s+/).map(Number));
  const out = [];
  const walk = (p) => {
    for (const [c, pp] of rows) if (pp === p) {
      out.push(c);
      walk(c);
    }
  };
  walk(pid);
  return out;
}
function fds(pid) {
  const out = sh("lsof", ["-p", String(pid), "-Fn"]);
  return out.split("\n").filter((l) => l.startsWith("f")).length || out.split("\n").filter((l) => l.startsWith("n")).length;
}
/** phys_footprint (what Activity Monitor calls Memory), MB. RSS counts shared pages too. */
function footprintMb(pid) {
  const out = sh("footprint", ["-p", String(pid)]);
  const m = /Footprint: ([\d.]+) (KB|MB|GB)/.exec(out);
  if (!m) return null;
  const v = Number(m[1]);
  return +(m[2] === "KB" ? v / 1024 : m[2] === "GB" ? v * 1024 : v).toFixed(1);
}
function procInfo(pids) {
  if (pids.length === 0) return [];
  return sh("ps", ["-o", "pid=,rss=,comm=", "-p", pids.join(",")])
    .split("\n")
    .filter(Boolean)
    .map((l) => {
      const [pid, rss, ...c] = l.trim().split(/\s+/);
      return { pid: Number(pid), name: c.join(" ").split("/").pop(), rss_mb: +(Number(rss) / 1024).toFixed(1), footprint_mb: footprintMb(Number(pid)) };
    });
}
function sample(pid, webkit, t0) {
  const wk = [...webkit].filter(alive);
  const procs = procInfo([pid, ...wk]);
  const sum = (k) => +procs.reduce((a, p) => a + (p[k] ?? 0), 0).toFixed(1);
  // the playbook budget: app + WebContent (GPU and Networking helpers listed apart)
  const budget = procs.filter((p) => p.pid === pid || p.name.includes("WebContent"));
  const bsum = (k) => +budget.reduce((a, p) => a + (p[k] ?? 0), 0).toFixed(1);
  return {
    t: Math.round((Date.now() - t0) / 1000),
    app_rss_mb: +(rssKb([pid]) / 1024).toFixed(1),
    webkit_rss_mb: +(rssKb(wk) / 1024).toFixed(1),
    total_footprint_mb: sum("footprint_mb"),
    app_webcontent_rss_mb: bsum("rss_mb"),
    app_webcontent_footprint_mb: bsum("footprint_mb"),
    procs,
    webkit_procs: wk.length,
    fds: fds(pid),
    descendants: descendants(pid).length,
  };
}

function launch(env, onLine) {
  const dataDir = env.BRANCHDESK_DATA_DIR;
  const child = spawn(bin, [], {
    env: {
      ...process.env,
      BRANCHDESK_SMOKE: "1",
      // the scenario's own length plus setup, burst and 30 stop/starts
      BRANCHDESK_SMOKE_TIMEOUT_SECS: String(secs + 300),
      BRANCHDESK_SMOKE_CHILD: childScript,
      BRANCHDESK_KEYCHAIN_SERVICE: `dev.branchdesk.load.${process.pid}`,
      ...env,
      BRANCHDESK_DATA_DIR: dataDir,
    },
    stdio: ["ignore", "pipe", "pipe"],
  });
  let pending = "";
  child.stdout.on("data", (d) => {
    pending += d;
    const lines = pending.split("\n");
    pending = lines.pop() ?? "";
    for (const l of lines) onLine(l);
  });
  child.stderr.on("data", () => {});
  return child;
}

// ---- load run ----------------------------------------------------------------
async function loadRun() {
  const dataDir = mkdtempSync(join(tmpdir(), "branchdesk-load-"));
  const before = webkitPids();
  const t0 = Date.now();
  const samples = [];
  const windows = [];
  let result = null;
  let burst = null;
  let report = [];
  let beforeStopStart = null;
  let afterStopStart = null;
  let webkit = new Set();
  const child = launch(
    {
      BRANCHDESK_DATA_DIR: dataDir,
      BRANCHDESK_SMOKE_PHASE: "10",
      BRANCHDESK_LOAD_SECS: String(secs),
      BRANCHDESK_LOAD_RECORD: flag("--no-record") ? "0" : "1",
    },
    (l) => {
      if (l.includes("LOAD_WINDOW ")) {
        const w = JSON.parse(l.slice(l.indexOf("LOAD_WINDOW ") + 12));
        windows.push(w);
        console.log(`  t=${w.t}s ingest p95 ${w.ingest.p95} ms, key p95 ${w.input.p95} ms, select p95 ${w.select.p95} ms | ${w.counters}`);
      } else if (l.includes("LOAD_RESULT ")) {
        result = JSON.parse(l.slice(l.indexOf("LOAD_RESULT ") + 12));
        beforeStopStart = sample(child.pid, webkit, t0);
      } else if (l.includes("LOAD_BURST ")) {
        burst = JSON.parse(l.slice(l.indexOf("LOAD_BURST ") + 11));
      } else if (l.includes("LOAD_STOPSTART_DONE")) {
        setTimeout(() => {
          afterStopStart = { ...sample(child.pid, webkit, t0), service_pids_alive: childPids().filter(alive) };
        }, 1000);
      } else if (/^BRANCHDESK_SMOKE (PASS|FAIL) /.test(l)) {
        report.push(l);
        console.log(l.slice(0, 400));
      }
    },
  );
  await new Promise((r) => setTimeout(r, 5000));
  // in front once, so macOS draws it (a covered window is not drawn; the scenario records hidden time)
  spawnSync("osascript", ["-e", `tell application "System Events" to set frontmost of (first application process whose unix id is ${child.pid}) to true`]);
  for (const p of webkitPids()) if (!before.has(p)) webkit.add(p);
  const hideSecs = Number(opt("--hide-secs", "0"));
  if (hideSecs > 0) {
    // hide the app (as when the person switches away or the display sleeps), then show it again
    setTimeout(() => {
      console.log(`  hiding Branch Desk for ${hideSecs} s`);
      spawnSync("osascript", ["-e", `tell application "System Events" to set visible of (first application process whose unix id is ${child.pid}) to false`]);
      setTimeout(() => {
        console.log("  showing Branch Desk again");
        spawnSync("osascript", ["-e", `tell application "System Events" to set frontmost of (first application process whose unix id is ${child.pid}) to true`]);
      }, hideSecs * 1000);
    }, 60_000);
  }
  const timer = setInterval(() => {
    // the set is fixed after launch: WebKit processes started later belong to other apps
    const s = sample(child.pid, webkit, t0);
    samples.push(s);
    if (samples.length % 6 === 0) console.log(`  sample ${JSON.stringify(s)}`);
  }, 10_000);
  const code = await new Promise((r) => child.on("exit", (c, sig) => r(c ?? sig)));
  clearInterval(timer);
  const leftover = childPids().filter(alive);
  const steady = samples.filter((s) => s.t >= 60 && (!result || s.t <= secs + 30));
  const total = steady.map((s) => +(s.app_rss_mb + s.webkit_rss_mb).toFixed(1));
  const fp = steady.map((s) => s.total_footprint_mb);
  const span = (k) => {
    const v = steady.map((s) => s[k]).filter((x) => typeof x === "number");
    return v.length ? { first: v[0], max: Math.max(...v), last: v[v.length - 1] } : null;
  };
  // Memory budget (decided 2026-12-17): physical footprint of the app + its
  // WebContent process, max over the steady part of the run, <= 350 MB (MiB).
  // RSS is reported too but counts shared WebKit pages, so it is not the budget.
  const fpSpan = span("app_webcontent_footprint_mb");
  const memoryBudget = { metric: "app_webcontent_footprint_mb", limit_mb: MEMORY_BUDGET_MB, max_mb: fpSpan?.max ?? null, pass: fpSpan !== null && fpSpan.max <= MEMORY_BUDGET_MB };
  const summary = {
    machine,
    memory_budget: memoryBudget,
    secs,
    exit: code,
    result,
    burst,
    app_webcontent_rss_mb: span("app_webcontent_rss_mb"),
    app_webcontent_footprint_mb: fpSpan,
    footprint_total_mb: fp.length ? { first: fp[0], max: Math.max(...fp), last: fp[fp.length - 1] } : null,
    rss_total_mb: total.length ? { first: total[0], max: Math.max(...total), last: total[total.length - 1] } : null,
    app_rss_mb: steady.length ? { first: steady[0].app_rss_mb, max: Math.max(...steady.map((s) => s.app_rss_mb)), last: steady[steady.length - 1].app_rss_mb } : null,
    fds: steady.length ? { first: steady[0].fds, max: Math.max(...steady.map((s) => s.fds)), last: steady[steady.length - 1].fds } : null,
    stop_start: { before: beforeStopStart, after: afterStopStart },
    leftover_service_pids: leftover,
    report,
  };
  const stamp = new Date().toISOString().replace(/[:.]/g, "-").slice(0, 19);
  const name = `load-${secs}s${hideSecs ? `-hidden${hideSecs}s` : ""}-${profile}-${stamp}`;
  writeFileSync(join(outDir, `${name}.json`), JSON.stringify({ ...summary, windows, samples }, null, 1));
  console.log(`load: summary ${JSON.stringify(summary, null, 1)}`);
  console.log(`load: wrote ${join(outDir, `${name}.json`)}`);
  for (const p of leftover) process.kill(p, "SIGKILL");
  if (!memoryBudget.pass) console.log(`load: FAIL memory budget — app + WebContent footprint max ${memoryBudget.max_mb} MB > ${MEMORY_BUDGET_MB} MB`);
  return code === 0 && leftover.length === 0 && memoryBudget.pass;
}

// ---- 20k compare, drawn in the WebView ------------------------------------------
async function compareRender() {
  const runs = mkdtempSync(join(tmpdir(), "branchdesk-cmp-"));
  const gen = spawnSync("cargo", ["run", "--release", "--example", "bench_compare", "--manifest-path", join(ROOT, "src-tauri/Cargo.toml"), "--", "--write-runs", runs], { encoding: "utf8" });
  if (gen.status !== 0) throw new Error(`bench_compare --write-runs failed: ${gen.stderr.slice(-500)}`);
  console.log(`compare-render: ${gen.stdout.trim().replace(/\n/g, "; ")}`);
  writeFileSync(join(runs, "queue.txt"), "baseline.jsonl\ncandidate.jsonl\n");
  const dataDir = mkdtempSync(join(tmpdir(), "branchdesk-cmpdata-"));
  let result = null;
  const report = [];
  const child = launch({ BRANCHDESK_DATA_DIR: dataDir, BRANCHDESK_SMOKE_PHASE: "12", BRANCHDESK_SMOKE_IMPORT_DIR: runs }, (l) => {
    if (l.includes("COMPARE_RENDER ")) result = JSON.parse(l.slice(l.indexOf("COMPARE_RENDER ") + 15));
    else if (/^BRANCHDESK_SMOKE (PASS|FAIL) /.test(l)) {
      report.push(l);
      console.log(l.slice(0, 600));
    }
  });
  await new Promise((r) => setTimeout(r, 3000));
  spawnSync("osascript", ["-e", `tell application "System Events" to set frontmost of (first application process whose unix id is ${child.pid}) to true`]);
  const code = await new Promise((r) => child.on("exit", (c, sig) => r(c ?? sig)));
  const stamp = new Date().toISOString().replace(/[:.]/g, "-").slice(0, 19);
  const file = join(outDir, `compare-render-${profile}-${stamp}.json`);
  writeFileSync(file, JSON.stringify({ machine, exit: code, result, report }, null, 1));
  console.log(`compare-render: wrote ${file}`);
  rmSync(runs, { recursive: true, force: true });
  return code === 0 && result !== null;
}

// ---- kill loop ---------------------------------------------------------------
async function killLoop() {
  const dataDir = mkdtempSync(join(tmpdir(), "branchdesk-kill-"));
  const rounds = [];
  let ok = true;
  for (let round = 1; round <= 11; round++) {
    const earlier = childPids();
    const t0 = Date.now();
    let ready = null;
    let writing = false;
    const child = launch(
      { BRANCHDESK_DATA_DIR: dataDir, BRANCHDESK_SMOKE_PHASE: "11", BRANCHDESK_LOAD_ROUND: String(round) },
      (l) => {
        if (l.includes("KILL_READY ")) ready = JSON.parse(l.slice(l.indexOf("KILL_READY ") + 11));
        if (l.includes("KILL_WRITING")) writing = true;
      },
    );
    const exited = new Promise((r) => child.on("exit", (c, sig) => r(c ?? sig)));
    while (!writing && Date.now() - t0 < 60_000) await new Promise((r) => setTimeout(r, 50));
    // leftovers of earlier rounds, after this launch has started (and reaped)
    const earlierAlive = earlier.filter(alive);
    if (round === 11) {
      child.kill("SIGTERM");
      await exited;
      await new Promise((r) => setTimeout(r, 1000));
      // a normal quit must stop this round's service and its grandchild itself
      const afterQuit = childPids().filter((p) => !earlier.includes(p)).filter(alive);
      rounds.push({ round, ready, earlier_left_running: earlierAlive.length, after_quit_left_running: afterQuit.length });
      if (!ready?.ok || earlierAlive.length || afterQuit.length) ok = false;
      break;
    }
    await new Promise((r) => setTimeout(r, 300 + Math.floor(Math.random() * 1700)));
    child.kill("SIGKILL");
    const sig = await exited;
    await new Promise((r) => setTimeout(r, 300));
    const mine = childPids().filter((p) => !earlier.includes(p));
    const left = mine.filter(alive);
    const r = { round, ready, killed: sig, after_kill_left_running: left.length, earlier_left_running: earlierAlive.length, up_ms: Date.now() - t0 };
    rounds.push(r);
    console.log(`  ${JSON.stringify(r)}`);
    if (!ready || !ready.ok || earlierAlive.length) ok = false;
  }
  const integrity = sh("sqlite3", [join(dataDir, "branchdesk.sqlite3"), "PRAGMA integrity_check;"]);
  const counts = sh("sqlite3", [join(dataDir, "branchdesk.sqlite3"), "SELECT (SELECT count(*) FROM evidence) || ' pins, ' || (SELECT count(*) FROM note) || ' notes';"]);
  if (integrity !== "ok") ok = false;
  for (const p of childPids().filter(alive)) process.kill(p, "SIGKILL");
  const summary = { machine, rounds, integrity, counts, ok };
  const stamp = new Date().toISOString().replace(/[:.]/g, "-").slice(0, 19);
  writeFileSync(join(outDir, `kill-loop-${profile}-${stamp}.json`), JSON.stringify(summary, null, 1));
  console.log(`kill-loop: integrity ${integrity}; ${counts}; ${ok ? "PASS" : "FAIL"}`);
  return ok;
}

const pass = flag("--kill-loop") ? await killLoop() : flag("--compare-render") ? await compareRender() : await loadRun();
console.log(`load: ${pass ? "PASS" : "FAIL"}`);
process.exit(pass ? 0 : 1);
