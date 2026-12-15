/**
 * Makes the two demo runs without a phone: the app's code runs in Node,
 * talks to the loopback backend with real HTTP, and the mobile + backend
 * events of each run are written to out/<run>.jsonl (event contract v1),
 * ready for Branch Desk's "Import a run file…". The backend database of the
 * bad run stays in out/ledger.sqlite.
 *
 *   node --experimental-strip-types --experimental-sqlite --no-warnings scripts/make-runs.ts [out-dir]
 */

import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { createTracer } from "../../../packages/rn-trace/src/index.ts";
import { startServer } from "../backend/server.ts";
import { createApi } from "../src/api.ts";
import { ALLOWLIST, runScenario } from "../src/flow.ts";
import type { Mode } from "../src/merge.ts";

const out = resolve(process.argv[2] ?? "out");
mkdirSync(out, { recursive: true });

const summary: string[] = [];
for (const mode of ["good", "bad"] as Mode[]) {
  const backendLog = join(out, `${mode}.backend.jsonl`);
  rmSync(backendLog, { force: true });
  const dbPath = join(out, mode === "bad" ? "ledger.sqlite" : "ledger-good.sqlite");
  const srv = await startServer({ port: 0, dbPath, logPath: backendLog, runId: mode, reset: true });
  const mobile: string[] = [];
  const tracer = createTracer({ enabled: true, runId: mode, sourceId: "mobile.app", sink: (l) => mobile.push(l), allowlist: ALLOWLIST });
  const api = createApi(`http://127.0.0.1:${srv.port}`, (url, init) => fetch(url, init));
  const outcome = await runScenario(tracer, api, mode);
  await srv.close();
  const lines = [...mobile, ...readFileSync(backendLog, "utf8").split("\n").filter(Boolean)];
  // one file per run, in time order (stable for equal times: mobile first)
  const sorted = lines
    .map((l, i) => ({ l, i, t: (JSON.parse(l) as { ingest_time: string }).ingest_time }))
    .sort((a, b) => (a.t < b.t ? -1 : a.t > b.t ? 1 : a.i - b.i))
    .map((x) => x.l);
  writeFileSync(join(out, `${mode}.jsonl`), `${sorted.join("\n")}\n`);
  rmSync(backendLog, { force: true });
  const coffee = outcome.rows.filter((r) => r.label === "Demo Coffee").length;
  summary.push(`${mode}: ${sorted.length} events → ${join(out, `${mode}.jsonl`)}; list shows ${outcome.rows.length} rows (${coffee}× Demo Coffee); request ids ${outcome.requestIds.join(", ")}`);
}
rmSync(join(out, "ledger-good.sqlite"), { force: true });
console.log(summary.join("\n"));
console.log(`backend database of the bad run: ${join(out, "ledger.sqlite")}`);
