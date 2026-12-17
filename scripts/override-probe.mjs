#!/usr/bin/env node
// Proves which builds obey the test-harness variables (stage A2).
//
//   node scripts/override-probe.mjs <path/to/Branch Desk.app> --expect release|harness [--secs 12]
//
// Launches the app's executable once with every override pointing at harmless
// stand-ins: a stub `adb` / `simctl` / `git` that only appends its name to a
// marker file, a temp data dir, BRANCHDESK_SMOKE=1 and a short smoke timeout.
// HOME is a temp dir too, so a release build (which ignores the data-dir
// override) never touches the real Branch Desk store.
//
//   --expect harness: the build must react (smoke lines on stderr, a store in
//                     the temp data dir) — the positive control.
//   --expect release: none of it may happen: no smoke line, nothing in the
//                     temp data dir, no stub ran.
import { spawn } from "node:child_process";
import { chmodSync, existsSync, mkdtempSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";

const args = process.argv.slice(2);
const opt = (name, d) => {
  const i = args.indexOf(name);
  if (i < 0) return d;
  const v = args[i + 1];
  args.splice(i, 2);
  return v;
};
const expect = opt("--expect", "release");
const secs = Number(opt("--secs", "12"));
const app = args[0];
if (!app || !["release", "harness"].includes(expect)) {
  console.error("usage: override-probe.mjs <app> --expect release|harness");
  process.exit(2);
}

const work = mkdtempSync(path.join(tmpdir(), "bd-override-probe-"));
const marker = path.join(work, "stub-ran.txt");
const stub = path.join(work, "stub.sh");
writeFileSync(stub, `#!/bin/sh\necho "$(basename "$0") $*" >> "${marker}"\nexit 1\n`);
chmodSync(stub, 0o755);
const dataDir = path.join(work, "data");
const home = path.join(work, "home");

const exeDir = path.join(app, "Contents/MacOS");
const exe = path.join(exeDir, readdirSync(exeDir)[0]);
const env = {
  PATH: "/usr/bin:/bin",
  HOME: home,
  BRANCHDESK_SMOKE: "1",
  BRANCHDESK_SMOKE_TIMEOUT_SECS: String(secs),
  BRANCHDESK_DATA_DIR: dataDir,
  BRANCHDESK_ADB: stub,
  BRANCHDESK_SIMCTL: stub,
  BRANCHDESK_GIT: stub,
  BRANCHDESK_KEYCHAIN_SERVICE: "dev.branchdesk.override-probe",
};
console.log(`probe ${expect}: ${exe}\nwork dir ${work}`);
const child = spawn(exe, [], { env, stdio: ["ignore", "pipe", "pipe"] });
let out = "";
child.stdout.on("data", (d) => (out += d));
child.stderr.on("data", (d) => (out += d));
const exited = new Promise((r) => child.on("exit", (code, sig) => r({ code, sig })));
const timer = setTimeout(() => child.kill("SIGTERM"), secs * 1000 + 3000);
const res = await exited;
clearTimeout(timer);

const smokeLines = out.split("\n").filter((l) => l.includes("BRANCHDESK_SMOKE"));
const dataFiles = existsSync(dataDir) ? readdirSync(dataDir) : [];
// proof the app really ran: a release build writes its store in the normal place (under the temp HOME)
const normalStore = path.join(home, "Library/Application Support/dev.branchdesk.desktop/branchdesk.sqlite3");
const ranNormally = existsSync(normalStore);
const stubRuns = existsSync(marker) ? readFileSync(marker, "utf8").trim().split("\n") : [];
console.log(`store in the normal data dir: ${ranNormally}`);
console.log(`exit ${JSON.stringify(res)}; smoke lines ${smokeLines.length}; files in temp data dir ${dataFiles.length}; stub runs ${stubRuns.length}`);
for (const l of smokeLines.slice(0, 3)) console.log(`  ${l}`);
for (const l of stubRuns.slice(0, 5)) console.log(`  stub: ${l}`);

let ok;
if (expect === "release") {
  ok = ranNormally && smokeLines.length === 0 && dataFiles.length === 0 && stubRuns.length === 0;
} else {
  ok = smokeLines.length > 0 && dataFiles.length > 0;
}
console.log(ok ? `PASS (${expect})` : `FAIL (${expect})`);
process.exit(ok ? 0 : 1);
