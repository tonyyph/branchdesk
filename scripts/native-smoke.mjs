#!/usr/bin/env node
// Native smoke test (macOS). Builds the .app (debug by default), launches the
// real binary with BRANCHDESK_SMOKE=1, and waits for the WebView to report
// through IPC. A browser test is NOT a substitute for this.
//
//   pnpm smoke                  # debug build + run
//   pnpm smoke --release        # use the release bundle (run `pnpm bundle` first, or let it build)
//   pnpm smoke --skip-build     # reuse the existing bundle

import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync } from "node:fs";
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
console.log(`$ BRANCHDESK_SMOKE=1 ${bin}`);
const started = Date.now();
const child = spawn(bin, [], { env: { ...process.env, BRANCHDESK_SMOKE: "1" }, stdio: ["ignore", "pipe", "pipe"] });
let out = "";
child.stdout.on("data", (d) => {
  out += d;
  process.stdout.write(d);
});
child.stderr.on("data", (d) => process.stderr.write(d));
const killer = setTimeout(() => {
  console.error("smoke: no result after 180 s, killing app");
  child.kill("SIGKILL");
}, 180_000);

child.on("exit", (code, signal) => {
  clearTimeout(killer);
  const pass = out.includes("BRANCHDESK_SMOKE RESULT PASS") && code === 0;
  console.log(`smoke: exit=${code ?? signal} in ${((Date.now() - started) / 1000).toFixed(1)} s → ${pass ? "PASS" : "FAIL"}`);
  process.exit(pass ? 0 : 1);
});
