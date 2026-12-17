#!/usr/bin/env node
// Native smoke test (macOS). Builds the .app (debug by default), launches the
// real binary with BRANCHDESK_SMOKE=1, and waits for the WebView to report
// through IPC. A browser test is NOT a substitute for this.
//
//   pnpm smoke                  # debug build + run
//   pnpm smoke --release        # use the release bundle (run `pnpm bundle` first, or let it build)
//   pnpm smoke --skip-build     # reuse the existing bundle

import { spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { homedir, tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
const args = new Set(process.argv.slice(2));
const profile = args.has("--release") ? "release" : "debug";
const app = join(process.env.CARGO_TARGET_DIR ?? join(ROOT, "src-tauri/target"), profile, "bundle/macos/Branch Desk.app");
const bin = join(app, "Contents/MacOS/Branch Desk");

if (process.platform !== "darwin") {
  console.error("native smoke needs macOS; record this gate as pending on other hosts");
  process.exit(2);
}

if (!args.has("--skip-build")) {
  const buildArgs = ["tauri", "build", "--bundles", "app", "--features", "test-harness", ...(profile === "debug" ? ["--debug"] : [])];
  console.log(`$ pnpm ${buildArgs.join(" ")}`);
  const r = spawnSync("pnpm", buildArgs, { cwd: ROOT, stdio: "inherit" });
  if (r.status !== 0) process.exit(r.status ?? 1);
}
if (!existsSync(bin)) {
  console.error(`missing ${bin}`);
  process.exit(1);
}

if (process.env.BRANCHDESK_SHOTS_DIR) mkdirSync(process.env.BRANCHDESK_SHOTS_DIR, { recursive: true });

// Every smoke uses a fresh, throw-away store, never the user's data.
const dataDir = mkdtempSync(join(tmpdir(), "branchdesk-smoke-"));

// ---- a throw-away Git repository (path with spaces and Unicode) ----------------
// The script is the only writer; the app must only read it.
const repoParent = mkdtempSync(join(tmpdir(), "branchdesk-smoke-repo-"));
const repo = join(repoParent, "kho thử nghiệm");
mkdirSync(repo);
function git(...a) {
  const r = spawnSync("git", ["-c", "init.defaultBranch=main", "-c", "commit.gpgsign=false", ...a], {
    cwd: repo,
    encoding: "utf8",
    env: {
      ...process.env,
      GIT_CONFIG_GLOBAL: "/dev/null",
      GIT_CONFIG_NOSYSTEM: "1",
      GIT_AUTHOR_NAME: "Fixture",
      GIT_AUTHOR_EMAIL: "fixture@example.invalid",
      GIT_COMMITTER_NAME: "Fixture",
      GIT_COMMITTER_EMAIL: "fixture@example.invalid",
    },
  });
  if (r.status !== 0) throw new Error(`git ${a.join(" ")}: ${r.stderr}`);
  return r.stdout;
}
function put(rel, content) {
  mkdirSync(dirname(join(repo, rel)), { recursive: true });
  writeFileSync(join(repo, rel), content);
}
/** Content + mtime of every file, .git included. */
function digest(dir) {
  const h = createHash("sha256");
  const walk = (d) => {
    for (const name of readdirSync(d).sort()) {
      const p = join(d, name);
      const st = statSync(p);
      if (st.isDirectory()) walk(p);
      else h.update(`${p}\0${st.mtimeMs}\0`).update(readFileSync(p));
    }
  };
  walk(dir);
  return h.digest("hex");
}
git("init", "-q");
put("src/cache.ts", "export function merge(a, b) {\n  return [...a, ...b];\n}\n");
put("src/sync.ts", "export const retries = 1;\n");
put("tài liệu/ghi chú có dấu cách.md", "một\n");
put("assets/logo.bin", Buffer.from([0, 1, 2, 3, 0, 255]));
put(".env", "API_URL=https://example.invalid\n");
put("config/app.json", '{\n  "retries": 1\n}\n');
git("add", "-A");
git("commit", "-q", "-m", "Merge server rows into cache");
put("src/cache.ts", "export function merge(a, b) {\n  return dedupe([...a, ...b]);\n}\n");
put("src/sync.ts", "export const retries = 3;\n");
git("add", "src/sync.ts");
put("tài liệu/ghi chú có dấu cách.md", "một\nhai\n");
put("assets/logo.bin", Buffer.from([0, 9, 9, 9, 0, 255, 7]));
put(".env", "API_URL=https://example.invalid\nAPI_TOKEN=smoke-not-a-secret-123\n");
put("config/app.json", '{\n  "retries": 2,\n  "password": "smoke-hunter2"\n}\n');

// ---- a child process for live capture (only the smoke can ask the app to run it) ----
// It starts a grandchild and records both pids; after every launch none may be left.
const childDir = mkdtempSync(join(tmpdir(), "branchdesk-smoke-child-"));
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
    String.raw`while :; do echo "{\"operation\":\"smoke\",\"step\":\"tick\",\"correlation\":{\"request_id\":\"req_$i\"},\"payload\":{\"token\":\"x\"}}"; i=$((i+1)); sleep 0.01; done`,
    "",
  ].join("\n"),
);
// ---- fake adb: two emulators of the same model and one unauthorized phone ----
const fakeAdb = join(ROOT, "src-tauri/tests/fake-adb/adb");
const fakeAdbDir = join(childDir, "fake-adb");
mkdirSync(fakeAdbDir, { recursive: true });
writeFileSync(
  join(fakeAdbDir, "devices"),
  [
    "emulator-5554          device product:sdk_gphone64_arm64 model:sdk_gphone64_arm64 device:emu64a transport_id:1",
    "emulator-5556          device product:sdk_gphone64_arm64 model:sdk_gphone64_arm64 device:emu64a transport_id:2",
    "R58M40ABCDE            unauthorized usb:1-1 transport_id:3",
    "",
  ].join("\n"),
);
for (const [serial, state, avd, pid] of [
  ["emulator-5554", "device", "Pixel_A", "4100"],
  ["emulator-5556", "device", "Pixel_B", "5100"],
  ["R58M40ABCDE", "unauthorized", "", ""],
]) {
  writeFileSync(join(fakeAdbDir, `${serial}.state`), state);
  writeFileSync(join(fakeAdbDir, `${serial}.avd`), `${avd}\n`);
  if (pid) writeFileSync(join(fakeAdbDir, `${serial}.pid`), pid);
}
// ---- fake simctl: two simulators named alike (different runtimes) and one shut down ----
const fakeSimctl = join(ROOT, "src-tauri/tests/fake-simctl/simctl");
const fakeSimDir = join(childDir, "fake-simctl");
mkdirSync(fakeSimDir, { recursive: true });
writeFileSync(
  join(fakeSimDir, "devices.json"),
  [
    '{"devices":{',
    '"com.apple.CoreSimulator.SimRuntime.iOS-18-1":[',
    '{"udid":"B4E149F7-0000-4000-8000-000000000001","isAvailable":true,"state":"Shutdown","name":"iPad mini (A17 Pro)"}',
    "],",
    '"com.apple.CoreSimulator.SimRuntime.iOS-26-4":[',
    '{"udid":"C91BAD30-0000-4000-8000-000000000003","isAvailable":true,"state":"Booted","name":"iPad mini (A17 Pro)"},',
    '{"udid":"EB89737D-0000-4000-8000-000000000004","isAvailable":true,"state":"Booted","name":"iPhone 17 Pro"}',
    "]}}",
    "",
  ].join("\n"),
);
writeFileSync(join(fakeSimDir, "EB89737D-0000-4000-8000-000000000004.pid"), "7100");
function leftoverStreams() {
  const f = join(fakeSimDir, "stream.pids");
  if (!existsSync(f)) return { started: 0, alive: [] };
  const pids = readFileSync(f, "utf8").split(/\s+/).filter(Boolean).map(Number);
  return {
    started: pids.length,
    alive: pids.filter((p) => {
      try {
        process.kill(p, 0);
        return true;
      } catch {
        return false;
      }
    }),
  };
}

function leftoverLogcats() {
  const f = join(fakeAdbDir, "logcat.pids");
  if (!existsSync(f)) return { started: 0, alive: [] };
  const pids = readFileSync(f, "utf8").split(/\s+/).filter(Boolean).map(Number);
  return {
    started: pids.length,
    alive: pids.filter((p) => {
      try {
        process.kill(p, 0);
        return true;
      } catch {
        return false;
      }
    }),
  };
}

function leftoverChildren() {
  if (!existsSync(pidsFile)) return { started: 0, alive: [] };
  const pids = readFileSync(pidsFile, "utf8").split(/\s+/).filter(Boolean).map(Number);
  const alive = pids.filter((p) => {
    try {
      process.kill(p, 0);
      return true;
    } catch {
      return false;
    }
  });
  return { started: pids.length / 2, alive };
}

/** Between launches: the user switches branch and commits (phase 1 → 2). */
function switchBranch() {
  git("stash", "-q", "-u");
  git("checkout", "-q", "-b", "fix/dedupe-merge");
  put("src/cache.ts", "export const merge = (a, b) => [...new Set([...a, ...b])];\n");
  git("commit", "-q", "-am", "Dedupe merged rows by id");
  put("src/sync.ts", "export const retries = 2;\n");
  console.log("smoke: switched the temp repo to fix/dedupe-merge with one new commit");
}
// ---- fake backend on 127.0.0.1: answers HTTP and writes a JSONL log ----
// It also plays the server side of the fake phone: for every even request id
// the app logs on emulator-5556, it logs a "handled" line with that id; odd
// ids get no backend line (to check the near-in-time path).
const backendLog = join(childDir, "api.jsonl");
writeFileSync(backendLog, JSON.stringify({ level: "info", msg: "server started" }) + "\n");
const appendLog = (o) => writeFileSync(backendLog, JSON.stringify({ ts: new Date().toISOString(), ...o }) + "\n", { flag: "a" });
const hits = { post: 0 };
const backend = createServer((req, res) => {
  let body = "";
  req.on("data", (d) => (body += d));
  req.on("end", () => {
    const rid = req.headers["x-request-id"] ?? "";
    if (req.method === "POST" && req.url === "/tx/refresh") {
      hits.post += 1;
      appendLog({ level: "info", msg: "POST /tx/refresh 200", request_id: rid, operation: "refresh_transactions", step: "backend.handle", auth: req.headers.authorization ?? null });
      res.writeHead(200, { "Content-Type": "application/json", "Set-Cookie": "sid=smoke" });
      res.end(JSON.stringify({ ok: true, access_token: "smoke-issued-token", request_id: rid }));
    } else if (req.url === "/bad-json") {
      res.writeHead(200, { "Content-Type": "application/json" });
      res.end('{"a": 1,');
    } else {
      res.writeHead(404);
      res.end("no");
    }
  });
});
await new Promise((r) => backend.listen(0, "127.0.0.1", r));
const backendUrl = `http://127.0.0.1:${backend.address().port}`;
let seenMobile = 0;
const mirror = setInterval(() => {
  const f = join(fakeAdbDir, "emulator-5556.log");
  if (!existsSync(f)) return;
  const lines = readFileSync(f, "utf8").split("\n");
  for (const line of lines.slice(seenMobile)) {
    const m = /"request_id":"(req_emulator-5556_(\d+))"/.exec(line);
    if (m && Number(m[2]) % 2 === 0) appendLog({ level: "info", msg: "handled", request_id: m[1], step: "backend.handle" });
  }
  seenMobile = Math.max(seenMobile, lines.length - 1);
}, 200);
const keychainService = `dev.branchdesk.smoke.${process.pid}`;
function keychainLeft() {
  return spawnSync("security", ["find-generic-password", "-s", keychainService], { encoding: "utf8" }).status === 0;
}

// ---- the user's databases: a throw-away PostgreSQL cluster and an SQLite file ----
const pgBin = ["/opt/homebrew/bin", "/usr/local/bin", process.env.BRANCHDESK_PG_BIN ?? ""].find((d) => d && existsSync(join(d, "initdb")));
if (!pgBin) {
  console.error("smoke: PostgreSQL server binaries not found (Homebrew postgresql, or BRANCHDESK_PG_BIN)");
  process.exit(2);
}
const pgDir = join(childDir, "pg");
const pgPort = 20000 + Math.floor(Math.random() * 20000);
const pgReaderPassword = "reader-not-a-real-password";
const pg = (prog, args, env = {}) => {
  const r = spawnSync(join(pgBin, prog), args, { encoding: "utf8", env: { ...process.env, LC_ALL: "C", ...env } });
  if (r.status !== 0) throw new Error(`${prog} ${args.join(" ")}: ${r.stderr}`);
  return r.stdout.trim();
};
writeFileSync(join(childDir, "pgpw"), "admin-not-a-real-password\n");
pg("initdb", ["-D", join(pgDir, "data"), "-U", "bd_admin", "--pwfile", join(childDir, "pgpw"), "--auth=scram-sha-256", "-E", "UTF8", "--no-instructions"]);
pg("pg_ctl", ["-D", join(pgDir, "data"), "-l", join(pgDir, "log"), "-w", "-o", `-p ${pgPort} -k ${pgDir} -c listen_addresses=127.0.0.1`, "start"]);
const psql = (db, sql) =>
  pg("psql", ["-h", "127.0.0.1", "-p", String(pgPort), "-U", "bd_admin", "-d", db, "-v", "ON_ERROR_STOP=1", "-At", "-c", sql], { PGPASSWORD: "admin-not-a-real-password" });
psql("postgres", "CREATE DATABASE ledger;");
pg("psql", ["-h", "127.0.0.1", "-p", String(pgPort), "-U", "bd_admin", "-d", "ledger", "-v", "ON_ERROR_STOP=1", "-q", "-f", join(ROOT, "fixtures/foreground-duplicate-tx/v1/db/seed.postgres.sql")], {
  PGPASSWORD: "admin-not-a-real-password",
});
psql(
  "ledger",
  `CREATE ROLE branchdesk_reader LOGIN PASSWORD '${pgReaderPassword}'; GRANT USAGE ON SCHEMA public TO branchdesk_reader; GRANT SELECT ON ALL TABLES IN SCHEMA public TO branchdesk_reader;`,
);
const pgState = () => psql("ledger", "SELECT count(*) || ':' || string_agg(id || '/' || status || '/' || amount, ',' ORDER BY id) FROM transactions");
const pgBefore = pgState();
const sqliteFile = join(childDir, "ledger.sqlite");
{
  const r = spawnSync("/usr/bin/sqlite3", [sqliteFile], { input: readFileSync(join(ROOT, "fixtures/foreground-duplicate-tx/v1/db/seed.sqlite.sql"), "utf8"), encoding: "utf8" });
  if (r.status !== 0) throw new Error(`sqlite3: ${r.stderr}`);
}
const sqliteDigest = () => createHash("sha256").update(readFileSync(sqliteFile)).digest("hex");
const sqliteBefore = sqliteDigest();
console.log(`smoke: throw-away PostgreSQL on 127.0.0.1:${pgPort} (${pgBefore}); SQLite fixture ${sqliteBefore.slice(0, 12)}`);

// Stage 12: the ledger demo, generated the way its README says (headless
// runs), so the smoke imports real good/bad run files and queries the demo
// backend's database. The import button "picks" the files in queue.txt.
const demoDir = join(childDir, "ledger-demo");
{
  const r = spawnSync(
    process.execPath,
    ["--experimental-strip-types", "--experimental-sqlite", "--no-warnings", "scripts/make-runs.ts", demoDir],
    { cwd: join(ROOT, "examples/ledger-demo"), encoding: "utf8" },
  );
  if (r.status !== 0) throw new Error(`ledger demo make-runs: ${r.stderr}`);
  writeFileSync(join(demoDir, "queue.txt"), "good.jsonl\nbad.jsonl\n");
  // its own name, so it is not confused with the fixture's ledger.sqlite in the profile list
  renameSync(join(demoDir, "ledger.sqlite"), join(demoDir, "demo-backend.sqlite"));
  console.log(`smoke: ledger demo runs → ${demoDir} (${r.stdout.trim().split("\n").length} lines of summary)`);
}

// Stage 13: where "Save as Markdown…" writes in the smoke (the save panel cannot
// be driven); cancel-once stands for one closed panel.
const exportDir = join(childDir, "export");
mkdirSync(exportDir, { recursive: true });
writeFileSync(join(exportDir, "cancel-once"), "");

// Stage 14: menu bar and accessibility checks run here, outside the app,
// through System Events (needs Accessibility permission for this terminal).
// The app asks with an "AX_REQUEST <name> <arg>" progress line and polls
// smoke_ax_result(<name>). Menu items are pressed through AX (no key
// events); a real keystroke is sent only if Branch Desk itself is frontmost.
const axDir = join(childDir, "ax");
// AX tree reader (scripts/ax-tree.swift): one pass over the tree instead of
// three System Events round trips per element, which took over a minute on
// Compare once the WebView exposed its contents. Built once per smoke run;
// if it cannot be built or this shell is not trusted, System Events is used.
const axTreeBin = join(childDir, "ax-tree");
const axTreeBuilt = spawnSync("swiftc", ["-O", join(ROOT, "scripts/ax-tree.swift"), "-o", axTreeBin], { encoding: "utf8", timeout: 180_000 }).status === 0;
console.log(`smoke: AX tree reader ${axTreeBuilt ? "built" : "not built (System Events fallback)"}`);
mkdirSync(axDir, { recursive: true });

function osa(script) {
  const r = spawnSync("osascript", ["-e", script], { encoding: "utf8", timeout: 60_000 });
  if (r.status !== 0) throw new Error((r.stderr || r.error?.message || "osascript failed").trim().slice(0, 400));
  return r.stdout.trim();
}
const q = (t) => `"${t.replace(/\\/g, "\\\\").replace(/"/g, '\\"')}"`;

function axAnswer(pid, request, arg) {
  const name = request.replace(/-\d+$/, "");
  const proc = `(first application process whose unix id is ${pid})`;
  if (name === "menu") {
    const out = osa(`tell application "System Events"
  set p to ${proc}
  set out to ""
  repeat with mb in menu bar items of menu bar 1 of p
    set out to out & "BAR" & tab & (name of mb as text) & linefeed
  end repeat
  repeat with mname in {"File", "Edit", "View", "Help"}
    repeat with mi in menu items of menu 1 of menu bar item mname of menu bar 1 of p
      set c to ""
      set m to ""
      try
        set c to value of attribute "AXMenuItemCmdChar" of mi as text
      end try
      try
        set m to value of attribute "AXMenuItemCmdModifiers" of mi as text
      end try
      set out to out & mname & tab & (name of mi as text) & tab & c & tab & m & linefeed
    end repeat
  end repeat
  return out
end tell`);
    const items = out.split("\n").map((l) => l.split("\t"));
    return { ok: true, detail: `${items.length} lines`, data: items };
  }
  if (name === "click") {
    const [menu, item] = arg.split("/");
    osa(`tell application "System Events" to click menu item ${q(item)} of menu 1 of menu bar item ${q(menu)} of menu bar 1 of ${proc}`);
    return { ok: true, detail: `pressed ${arg}` };
  }
  if (name === "key") {
    // only when Branch Desk is in front: never type into another app. Another
    // Branch Desk (the person's own copy) shares the bundle id: macOS can hand
    // it the keystroke, so then nothing is typed.
    const others = osa(`tell application "System Events" to count (application processes whose bundle identifier is "dev.branchdesk.desktop" and unix id is not ${pid})`);
    if (Number(others) > 0) return { ok: false, detail: "another Branch Desk window is open (close it to run this check)" };
    const res = osa(`tell application "System Events"
  set p to ${proc}
  set frontmost of p to true
  -- frontmost is not enough: the window must also be the key window
  try
    perform action "AXRaise" of window 1 of p
    set value of attribute "AXMain" of window 1 of p to true
  end try
  delay 0.6
  if frontmost of p then
    keystroke ${q(arg)} using command down
    return "sent"
  end if
  return "not frontmost"
end tell`);
    return { ok: res === "sent", detail: res };
  }
  if (name === "tree") {
    if (axTreeBuilt) {
      const r = spawnSync(axTreeBin, [String(pid)], { encoding: "utf8", timeout: 30_000, maxBuffer: 8 << 20 });
      if (r.status === 0) {
        const rows = r.stdout.trim().split("\n").map((l) => l.split("\t"));
        return { ok: true, detail: `${rows.length} elements (AX API)`, data: rows };
      }
      console.log(`smoke: AX tree reader exit ${r.status ?? r.signal}, falling back to System Events`);
    }
    const out = osa(`tell application "System Events"
  set p to ${proc}
  set out to ""
  set els to entire contents of window 1 of p
  repeat with e in els
    set r to ""
    set d to ""
    set n to ""
    try
      set r to role of e as text
    end try
    try
      set d to description of e as text
    end try
    try
      set n to name of e as text
    end try
    set out to out & r & tab & n & tab & d & linefeed
  end repeat
  return out
end tell`);
    const rows = out.split("\n").map((l) => l.split("\t"));
    return { ok: true, detail: `${rows.length} elements`, data: rows };
  }
  return { ok: false, detail: `unknown request ${name}` };
}

function onAxRequest(pid, line) {
  const m = line.match(/AX_REQUEST (\S+)(?: (.*))?$/);
  if (!m) return;
  const [, name, arg = ""] = m;
  setTimeout(() => {
    let res;
    try {
      res = axAnswer(pid, name, arg.trim());
    } catch (e) {
      res = { ok: false, detail: String(e.message ?? e) };
    }
    writeFileSync(join(axDir, `${name}.json`), JSON.stringify(res));
  }, 10);
}

// 1: fresh store, gate + note + layouts, then close the window like a user.
// 2: restart, restored row + note, type and close at once.  3: restart, check the DB.
const PHASES = [1, 2, 3];

function runPhase(phase) {
  return new Promise((resolve) => {
    console.log(`$ BRANCHDESK_SMOKE=1 BRANCHDESK_SMOKE_PHASE=${phase} BRANCHDESK_DATA_DIR=<tmp> ${bin}`);
    const started = Date.now();
    const child = spawn(bin, [], {
      env: {
        ...process.env,
        BRANCHDESK_SMOKE: "1",
        BRANCHDESK_SMOKE_PHASE: String(phase),
        BRANCHDESK_DATA_DIR: dataDir,
        BRANCHDESK_SMOKE_REPO: repo,
        BRANCHDESK_SMOKE_CHILD: childScript,
        BRANCHDESK_ADB: fakeAdb,
        FAKE_ADB_DIR: fakeAdbDir,
        BRANCHDESK_SMOKE_BACKEND_LOG: backendLog,
        BRANCHDESK_SIMCTL: fakeSimctl,
        BRANCHDESK_SMOKE_SQLITE: sqliteFile,
        BRANCHDESK_SMOKE_PG_PORT: String(pgPort),
        BRANCHDESK_SMOKE_PG_PASSWORD: pgReaderPassword,
        FAKE_SIMCTL_DIR: fakeSimDir,
        BRANCHDESK_SMOKE_BACKEND_URL: backendUrl,
        BRANCHDESK_KEYCHAIN_SERVICE: keychainService,
        BRANCHDESK_SMOKE_IMPORT_DIR: demoDir,
        BRANCHDESK_SMOKE_EXPORT_DIR: exportDir,
        BRANCHDESK_SMOKE_AX_DIR: axDir,
        BRANCHDESK_SMOKE_DEMO_SQLITE: join(demoDir, "demo-backend.sqlite"),
      },
      stdio: ["ignore", "pipe", "pipe"],
    });
    let out = "";
    let pending = "";
    child.stdout.on("data", (d) => {
      out += d;
      process.stdout.write(d);
      pending += d;
      const lines = pending.split("\n");
      pending = lines.pop() ?? "";
      for (const l of lines) if (l.includes("AX_REQUEST ")) onAxRequest(child.pid, l);
    });
    child.stderr.on("data", (d) => process.stderr.write(d));
    const killer = setTimeout(() => {
      console.error(`smoke: phase ${phase} has no result after 180 s, killing app`);
      child.kill("SIGKILL");
    }, 180_000);
    child.on("exit", (code, signal) => {
      clearTimeout(killer);
      const pass = out.includes("BRANCHDESK_SMOKE RESULT PASS") && code === 0;
      const secs = ((Date.now() - started) / 1000).toFixed(1);
      console.log(`smoke: phase ${phase} exit=${code ?? signal} in ${secs} s → ${pass ? "PASS" : "FAIL"}`);
      resolve(pass);
    });
  });
}

let ok = true;
for (const phase of PHASES) {
  if (phase === 2) switchBranch();
  const before = digest(repo);
  if (!(await runPhase(phase))) {
    ok = false;
    break;
  }
  // the app read the repository during this launch; nothing in it may change
  if (digest(repo) !== before) {
    console.log(`smoke: phase ${phase} CHANGED the repository (files or .git) → FAIL`);
    ok = false;
    break;
  }
  console.log(`smoke: phase ${phase} left the repository byte-for-byte unchanged (.git included)`);
  // children the app started (and their grandchildren) must be gone once it quit
  await new Promise((r) => setTimeout(r, 300));
  const kids = leftoverChildren();
  if (kids.alive.length > 0) {
    console.log(`smoke: phase ${phase} left processes running: ${kids.alive.join(", ")} → FAIL`);
    for (const p of kids.alive) process.kill(p, "SIGKILL");
    ok = false;
    break;
  }
  console.log(`smoke: phase ${phase}: ${kids.started} child process(es) started so far, none left running`);
  const cats = leftoverLogcats();
  if (cats.alive.length > 0) {
    console.log(`smoke: phase ${phase} left adb logcat running: ${cats.alive.join(", ")} → FAIL`);
    for (const p of cats.alive) process.kill(p, "SIGKILL");
    ok = false;
    break;
  }
  console.log(`smoke: phase ${phase}: ${cats.started} adb logcat process(es) started so far, none left running`);
  const streams = leftoverStreams();
  if (streams.alive.length > 0) {
    console.log(`smoke: phase ${phase} left simctl log streams running: ${streams.alive.join(", ")} → FAIL`);
    for (const p of streams.alive) process.kill(p, "SIGKILL");
    ok = false;
    break;
  }
  console.log(`smoke: phase ${phase}: ${streams.started} simctl log stream(s) started so far, none left running`);
}
// stage 13: the exported file reads on its own and carries no secret
{
  const files = existsSync(exportDir) ? readdirSync(exportDir).filter((f) => f.endsWith(".md")) : [];
  const md = files.length === 1 ? readFileSync(join(exportDir, files[0]), "utf8") : "";
  const leaks = [pgReaderPassword, "smoke-not-a-real-token", "eyJSMOKE.marked.jwt", "card_tok_fake", "smoke-hunter2", "abc123secret", "not-a-real-secret"].filter((x) => x && md.includes(x));
  const sections = ["## Steps to reproduce", "## Build and commit", "## Expected and actual", "## Evidence", "## Open questions"].filter((x) => !md.includes(x));
  const cancelLeft = existsSync(join(exportDir, "cancel-once"));
  console.log(`smoke: export ${files.join(", ") || "(none)"}: ${md.length} chars, missing sections [${sections.join(", ")}], secrets found [${leaks.length}], cancel ${cancelLeft ? "NOT used" : "used"}`);
  if (files.length !== 1 || leaks.length > 0 || sections.length > 0 || cancelLeft) ok = false;
}
// stage 15: the saved diagnostics carry no secret, title or home path
{
  const f = join(exportDir, "branchdesk-diagnostics.txt");
  const txt = existsSync(f) ? readFileSync(f, "utf8") : "";
  const leaks = [pgReaderPassword, "smoke-not-a-real-token", "eyJSMOKE.marked.jwt", "card_tok_fake", "smoke-hunter2", "abc123secret", "not-a-real-secret", homedir()].filter((x) => x && txt.includes(x));
  console.log(`smoke: diagnostics ${txt ? `${txt.length} chars` : "NOT saved"}, secrets or home path found [${leaks.length}]`);
  if (!txt || leaks.length > 0) ok = false;
}
// the user's databases were only read
const pgAfter = pgState();
const pgSessions = psql("ledger", "SELECT count(*) FROM pg_stat_activity WHERE application_name = 'branchdesk'");
console.log(`smoke: PostgreSQL ${pgAfter === pgBefore ? "unchanged" : "CHANGED"} (${pgAfter}); ${pgSessions} Branch Desk session(s) left open`);
if (pgAfter !== pgBefore || pgSessions !== "0") ok = false;
const sqliteAfter = sqliteDigest();
console.log(`smoke: SQLite fixture ${sqliteAfter === sqliteBefore ? "byte-for-byte unchanged" : "CHANGED"}`);
if (sqliteAfter !== sqliteBefore) ok = false;
spawnSync(join(pgBin, "pg_ctl"), ["-D", join(pgDir, "data"), "-m", "immediate", "-w", "stop"]);
clearInterval(mirror);
backend.close();
console.log(`smoke: the fake backend got ${hits.post} POST /tx/refresh (2 expected: one send + one confirmed resend)`);
if (ok && hits.post !== 2) ok = false;
// the smoke's Keychain items were removed by the app in the last launch
if (keychainLeft()) {
  console.log(`smoke: Keychain items of ${keychainService} left behind → FAIL (removing them)`);
  while (keychainLeft()) spawnSync("security", ["delete-generic-password", "-s", keychainService]);
  ok = false;
} else console.log(`smoke: no Keychain item of ${keychainService} left`);
if (ok) {
  rmSync(dataDir, { recursive: true, force: true });
  rmSync(repoParent, { recursive: true, force: true });
  rmSync(childDir, { recursive: true, force: true });
} else console.log(`smoke: store kept for inspection at ${dataDir}, repo at ${repoParent}`);
console.log(`smoke: ${ok ? "PASS" : "FAIL"}`);
process.exit(ok ? 0 : 1);
