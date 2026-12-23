#!/usr/bin/env node
// Checks a packaged Branch Desk.app before it leaves this Mac (stage A gate).
//
//   node scripts/release-check.mjs [path/to/Branch Desk.app] [--dist dist] [--json out.json]
//
// Fails (exit 1) when:
//  - the executable carries the test-harness marker (built with --features test-harness);
//  - the web bundle can reach the Agent chat example page;
//  - the capability or CSP differs from the reviewed values below.
// Prints what it saw: architectures, bundle id, version, signature, SHA-256.
import { execFileSync, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";

const root = path.resolve(path.dirname(new URL(import.meta.url).pathname), "..");
const args = process.argv.slice(2);
const opt = (name) => {
  const i = args.indexOf(name);
  if (i < 0) return null;
  const v = args[i + 1];
  args.splice(i, 2);
  return v;
};
const jsonOut = opt("--json");
const distDir = path.resolve(opt("--dist") ?? path.join(root, "dist"));
const app = path.resolve(args[0] ?? path.join(process.env.CARGO_TARGET_DIR ?? path.join(root, "src-tauri/target"), "release/bundle/macos/Branch Desk.app"));

// Reviewed security surface (docs/release-readiness.md, A3). Change only with a review.
const REVIEWED_CSP = "default-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'";
const REVIEWED_PERMISSIONS = ["core:default", "core:window:allow-start-dragging"];
const HARNESS_MARKER = "BRANCHDESK_TEST_HARNESS_BUILD=on";

const failures = [];
const report = { app, dist: distDir, checks: [] };
const check = (name, ok, detail) => {
  report.checks.push({ name, ok, detail });
  if (!ok) failures.push(`${name}: ${detail}`);
  console.log(`${ok ? "PASS" : "FAIL"} ${name} — ${detail}`);
};
const run = (cmd, a) => {
  try {
    return execFileSync(cmd, a, { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] });
  } catch (e) {
    return `${e.stdout ?? ""}${e.stderr ?? ""}`;
  }
};

if (!existsSync(app)) {
  console.error(`no app at ${app}`);
  process.exit(2);
}
const plist = path.join(app, "Contents/Info.plist");
const plistGet = (key) => run("/usr/libexec/PlistBuddy", ["-c", `Print :${key}`, plist]).trim();
const exeName = plistGet("CFBundleExecutable");
const exe = path.join(app, "Contents/MacOS", exeName);
const bin = readFileSync(exe);

report.bundle_id = plistGet("CFBundleIdentifier");
report.version = plistGet("CFBundleShortVersionString");
report.build = plistGet("CFBundleVersion");
report.minimum_os = plistGet("LSMinimumSystemVersion");
report.archs = run("/usr/bin/lipo", ["-archs", exe]).trim();
report.exe_sha256 = createHash("sha256").update(bin).digest("hex");
// codesign -d prints to stderr
report.signature = `${spawnSync("/usr/bin/codesign", ["-dv", "--verbose=2", app], { encoding: "utf8" }).stderr ?? ""}`
  .split("\n")
  .filter((l) => /^(Signature|Authority|TeamIdentifier|Identifier|Format|Runtime)/.test(l) || /not signed/.test(l));
console.log(`app ${report.bundle_id} ${report.version} (${report.build}) min macOS ${report.minimum_os}; archs ${report.archs}`);
console.log(`exe sha256 ${report.exe_sha256}`);
console.log(`signature: ${report.signature.join(" | ") || "(none)"}`);

// The whole bundle must carry a valid signature (ad-hoc for internal builds,
// Developer ID for an RC). An executable signed only by the linker leaves the
// bundle's resources unsealed; a downloaded copy then reads as "damaged".
const verify = (() => {
  try {
    execFileSync("/usr/bin/codesign", ["--verify", "--deep", "--strict", app], { stdio: ["ignore", "pipe", "pipe"] });
    return { ok: true, out: "" };
  } catch (e) {
    return { ok: false, out: `${e.stderr ?? ""}`.trim() };
  }
})();
check("bundle signature valid", verify.ok, verify.ok ? "codesign --verify --deep --strict passed" : verify.out.split("\n").slice(-1)[0] || "codesign --verify failed");

check(
  "no test-harness build",
  !bin.includes(Buffer.from(HARNESS_MARKER)),
  bin.includes(Buffer.from(HARNESS_MARKER))
    ? "the executable was built with --features test-harness"
    : "marker absent from the executable",
);
check("bundle id unchanged", report.bundle_id === "dev.branchdesk.desktop", report.bundle_id);

// The web bundle embedded in the executable is the dist/ built by beforeBuildCommand.
if (existsSync(path.join(distDir, "index.html"))) {
  const assets = path.join(distDir, "assets");
  const files = [path.join(distDir, "index.html"), ...readdirSync(assets).map((f) => path.join(assets, f))].filter((f) =>
    /\.(js|html)$/.test(f),
  );
  const agentChunks = files.filter((f) => path.basename(f).startsWith("AgentView"));
  const reachable = files.filter((f) => {
    const t = readFileSync(f, "utf8");
    return agentChunks.some((c) => t.includes(path.basename(c))) || t.includes("open_agent") || t.includes("Agent chat");
  });
  // the page must not be in the bundle at all (App.tsx folds the flag at the import)
  check(
    "Agent chat not in the web bundle",
    reachable.length === 0 && agentChunks.length === 0,
    reachable.length > 0
      ? `referenced from ${reachable.map((f) => path.basename(f)).join(", ")}`
      : agentChunks.length > 0
        ? `chunk file(s) still emitted: ${agentChunks.map((f) => path.basename(f)).join(", ")}`
        : "no chunk, button, action or import of it",
  );
} else {
  check("Agent chat not in the web bundle", false, `no dist at ${distDir}`);
}

const conf = JSON.parse(readFileSync(path.join(root, "src-tauri/tauri.conf.json"), "utf8"));
const csp = conf.app?.security?.csp;
check("CSP as reviewed", csp === REVIEWED_CSP, csp ?? "(none)");
const capDir = path.join(root, "src-tauri/capabilities");
const perms = readdirSync(capDir)
  .filter((f) => f.endsWith(".json"))
  .flatMap((f) => JSON.parse(readFileSync(path.join(capDir, f), "utf8")).permissions ?? []);
check(
  "capabilities as reviewed",
  JSON.stringify([...perms].sort()) === JSON.stringify([...REVIEWED_PERMISSIONS].sort()),
  perms.join(", "),
);
// what the executable actually carries (the ACL is compiled in as text)
const embedded = REVIEWED_PERMISSIONS.filter((p) => bin.includes(Buffer.from(p.split(":").pop())));
check("reviewed permissions present in the executable", embedded.length === REVIEWED_PERMISSIONS.length, embedded.join(", "));

report.ok = failures.length === 0;
if (jsonOut) writeFileSync(jsonOut, JSON.stringify(report, null, 2) + "\n");
if (failures.length) {
  console.error(`release check FAILED (${failures.length})`);
  process.exit(1);
}
console.log("release check passed");
