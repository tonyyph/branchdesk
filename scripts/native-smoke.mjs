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
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
const args = new Set(process.argv.slice(2));
const profile = args.has("--release") ? "release" : "debug";
const app = join(ROOT, "src-tauri/target", profile, "bundle/macos/Branchdesk.app");
const bin = join(app, "Contents/MacOS/branchdesk");

if (process.platform !== "darwin") {
  console.error("native smoke needs macOS; record this gate as pending on other hosts");
  process.exit(2);
}

if (!args.has("--skip-build")) {
  const buildArgs = ["tauri", "build", "--bundles", "app", ...(profile === "debug" ? ["--debug"] : [])];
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
      },
      stdio: ["ignore", "pipe", "pipe"],
    });
    let out = "";
    child.stdout.on("data", (d) => {
      out += d;
      process.stdout.write(d);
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
}
if (ok) {
  rmSync(dataDir, { recursive: true, force: true });
  rmSync(repoParent, { recursive: true, force: true });
  rmSync(childDir, { recursive: true, force: true });
} else console.log(`smoke: store kept for inspection at ${dataDir}, repo at ${repoParent}`);
console.log(`smoke: ${ok ? "PASS" : "FAIL"}`);
process.exit(ok ? 0 : 1);
