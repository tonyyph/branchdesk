#!/usr/bin/env node
// Native smoke test (macOS). Builds the .app (debug by default), launches the
// real binary with BRANCHDESK_SMOKE=1, and waits for the WebView to report
// through IPC. A browser test is NOT a substitute for this.
//
//   pnpm smoke                  # debug build + run
//   pnpm smoke --release        # use the release bundle (run `pnpm bundle` first, or let it build)
//   pnpm smoke --skip-build     # reuse the existing bundle

import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, rmSync } from "node:fs";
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
// 1: fresh store, gate + note + layouts, then close the window like a user.
// 2: restart, restored row + note, type and close at once.  3: restart, check the DB.
const PHASES = [1, 2, 3];

function runPhase(phase) {
  return new Promise((resolve) => {
    console.log(`$ BRANCHDESK_SMOKE=1 BRANCHDESK_SMOKE_PHASE=${phase} BRANCHDESK_DATA_DIR=<tmp> ${bin}`);
    const started = Date.now();
    const child = spawn(bin, [], {
      env: { ...process.env, BRANCHDESK_SMOKE: "1", BRANCHDESK_SMOKE_PHASE: String(phase), BRANCHDESK_DATA_DIR: dataDir },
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
  if (!(await runPhase(phase))) {
    ok = false;
    break;
  }
}
if (ok) rmSync(dataDir, { recursive: true, force: true });
else console.log(`smoke: store kept for inspection at ${dataDir}`);
console.log(`smoke: ${ok ? "PASS" : "FAIL"}`);
process.exit(ok ? 0 : 1);
