#!/usr/bin/env node
// Deterministic generator for fixtures/foreground-duplicate-tx/v1/runs/*.jsonl.
//
//   node scripts/gen-fixtures.mjs          # (re)write the JSONL files
//   node scripts/gen-fixtures.mjs --check  # fail if checked-in files differ
//
// The JSONL files are the source of truth that tests read. This script only
// exists so that edits stay consistent (seq numbering, ingest ordering).
// Expected outputs under expected/ are written by hand and are NOT generated
// here, so they stay independent of any parsing or compare algorithm.
// All data is synthetic. No real accounts, tokens or people.

import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
const OUT = join(ROOT, "fixtures/foreground-duplicate-tx/v1/runs");

const MOBILE = { id: "mobile.android", kind: "mobile" };
const BACKEND = { id: "backend.api", kind: "backend" };

const TX_OLD = { id: "tx_0999", client_ref: "cr_41", status: "posted", amount_minor: 45000, currency: "VND", merchant: "Demo Bakery" };
const TX_PENDING = { id: "local_7f3a", client_ref: "cr_55", status: "pending", amount_minor: 125000, currency: "VND", merchant: "Demo Coffee" };
const TX_POSTED = { id: "tx_1001", client_ref: "cr_55", status: "posted", amount_minor: 125000, currency: "VND", merchant: "Demo Coffee" };

const row = (tx) => ({ key: tx.id, label: tx.merchant, amount: `${(tx.amount_minor / 1000).toFixed(3)} ₫`, status: tx.status });

function iso(baseMs, offsetMs) {
  return new Date(baseMs + offsetMs).toISOString();
}

/**
 * Build a run. `steps` is a list of
 *   { at, src, op, step, corr?, payload, skewMs?, noSourceTime?, quality? }
 * where `at` is ms after run start on the capture (ingest) clock.
 */
function buildRun(runId, startIso, sourceSkew, steps) {
  const base = Date.parse(startIso);
  const seq = new Map();
  return steps
    .slice()
    .sort((a, b) => a.at - b.at)
    .map((s) => {
      const n = (seq.get(s.src.id) ?? 0) + 1;
      seq.set(s.src.id, n);
      const ev = { schema_version: 1, run_id: runId, source: s.src, seq: n };
      if (!s.noSourceTime) {
        // source clock = ingest clock - transport latency + per-source skew
        ev.source_time = iso(base, s.at - 4 + (sourceSkew[s.src.id] ?? 0));
      }
      ev.ingest_time = iso(base, s.at);
      ev.operation = s.op;
      ev.step = s.step;
      if (s.corr) ev.correlation = s.corr;
      ev.payload = s.payload;
      if (s.quality) ev.quality = s.quality;
      return ev;
    });
}

/** Steps for the create_payment operation that precedes the bug. */
function createPayment(ids, t0) {
  const c = { operation_id: ids.payOp, request_id: ids.payReq, trace_id: ids.payTrace };
  return [
    { at: t0, src: MOBILE, op: "create_payment", step: "payment.submit", corr: { operation_id: ids.payOp },
      payload: { client_ref: "cr_55", amount_minor: 125000, currency: "VND", merchant: "Demo Coffee" } },
    { at: t0 + 12, src: MOBILE, op: "create_payment", step: "cache.insert_optimistic", corr: { operation_id: ids.payOp },
      payload: { inserted: TX_PENDING, after_count: 2, after: { transactions: [TX_PENDING, TX_OLD] } } },
    { at: t0 + 20, src: MOBILE, op: "create_payment", step: "http.request", corr: c,
      payload: { method: "POST", route: "/v1/payments", attempt: 1, headers: { authorization: "[REDACTED]" }, body: { client_ref: "cr_55", amount_minor: 125000, currency: "VND" } } },
    { at: t0 + 61, src: BACKEND, op: "create_payment", step: "http.received", corr: c,
      payload: { method: "POST", route: "/v1/payments" } },
    { at: t0 + 75, src: BACKEND, op: "create_payment", step: "db.insert", corr: c,
      payload: { table: "transactions", row: { id: "tx_1001", client_ref: "cr_55", status: "processing" } } },
    { at: t0 + 83, src: BACKEND, op: "create_payment", step: "http.response", corr: c,
      payload: { status: 202, body: { client_ref: "cr_55", status: "processing" } } },
    { at: t0 + 140, src: MOBILE, op: "create_payment", step: "http.response", corr: c,
      payload: { status: 202, duration_ms: ids.payMs, body: { client_ref: "cr_55", status: "processing" } } },
    { at: t0 + 400, src: MOBILE, op: "app_lifecycle", step: "app.background", payload: { app_state: "background" } },
  ];
}

/** One refresh_transactions operation, from foreground to render. */
function refresh(ids, t0, { trigger, cacheAfter, beforeCount = 2, attempts = [{ req: ids.req, span: ids.span, ok: true, ms: ids.httpMs }], omitMerge = false, gapAt }) {
  const op = ids.op;
  const out = [
    { at: t0, src: MOBILE, op: "refresh_transactions", step: trigger === "foreground" ? "app.foreground" : "ui.pull_to_refresh",
      corr: { operation_id: op }, payload: trigger === "foreground" ? { app_state: "active", previous: "background" } : { gesture: "pull" } },
  ];
  let t = t0 + 15;
  attempts.forEach((a, i) => {
    const c = { operation_id: op, request_id: a.req, trace_id: ids.trace, span_id: a.span };
    out.push({ at: t, src: MOBILE, op: "refresh_transactions", step: "http.request", corr: c,
      payload: { method: "GET", route: "/v1/transactions", query: { since: "cursor_42" }, attempt: i + 1, headers: { authorization: "[REDACTED]" } } });
    if (!a.ok) {
      out.push({ at: t + 5000, src: MOBILE, op: "refresh_transactions", step: "http.error", corr: c,
        payload: { error: "timeout", timeout_ms: 5000, attempt: i + 1, will_retry: true } });
      t += 5250;
      return;
    }
    const bc = { ...c, parent_span_id: a.span, span_id: a.span.replace(/^s/, "b") };
    out.push({ at: t + 38, src: BACKEND, op: "refresh_transactions", step: "http.received", corr: bc,
      payload: { method: "GET", route: "/v1/transactions", query: { since: "cursor_42" } } });
    out.push({ at: t + 47, src: BACKEND, op: "refresh_transactions", step: "db.query", corr: bc,
      payload: { query: "transactions.since_cursor", params: { cursor: "cursor_42" }, row_count: 1, duration_ms: a.dbMs ?? 6 } });
    out.push({ at: t + 55, src: BACKEND, op: "refresh_transactions", step: "http.response", corr: bc,
      payload: { status: 200, body: { transactions: [TX_POSTED], next_cursor: "cursor_43" } } });
    out.push({ at: t + 15 + a.ms, src: MOBILE, op: "refresh_transactions", step: "http.response", corr: c,
      payload: { status: 200, duration_ms: a.ms, transaction_count: 1, body: { transactions: [TX_POSTED], next_cursor: "cursor_43" } } });
    t += 15 + a.ms;
  });
  if (gapAt !== undefined) {
    out.push({ at: t + 3, src: MOBILE, op: "refresh_transactions", step: "capture.gap", corr: { operation_id: op },
      payload: { reason: "logcat buffer overrun" }, quality: { gap: { reason: "source_overrun", dropped_events: 1 } } });
  }
  if (!omitMerge) {
    out.push({ at: t + 9, src: MOBILE, op: "refresh_transactions", step: "cache.merge", corr: { operation_id: op },
      payload: { before_count: beforeCount, incoming_count: 1, after_count: cacheAfter.length, after: { transactions: cacheAfter } } });
  }
  out.push({ at: t + 31, src: MOBILE, op: "refresh_transactions", step: "render.list", corr: { operation_id: op }, noSourceTime: true,
    payload: { screen: "Transactions", row_count: cacheAfter.length, rows: cacheAfter.map(row), render_ms: ids.renderMs } });
  return out;
}

const GOOD_CACHE = [TX_POSTED, TX_OLD];
const BAD_CACHE = [TX_PENDING, TX_POSTED, TX_OLD];

const runs = {};

// --- good: reconcile by client_ref, one Demo Coffee row --------------------
runs["good"] = buildRun("good", "2026-12-08T09:12:03.100Z", { "backend.api": 350 }, [
  ...createPayment({ payOp: "op_5d2a91c4", payReq: "req_0b7e4f12", payTrace: "tr_7c19a0", payMs: 121 }, 0),
  ...refresh({ op: "op_8c1e3f07", req: "req_a41f9b20", trace: "tr_2f8e61", span: "s_91aa", httpMs: 118, renderMs: 14 }, 3200,
    { trigger: "foreground", cacheAfter: GOOD_CACHE }),
]);

// --- bad: same backend answer, merge keeps the optimistic row too ----------
runs["bad"] = buildRun("bad", "2026-12-08T09:20:41.730Z", { "backend.api": -1800 }, [
  ...createPayment({ payOp: "op_e03b7d55", payReq: "req_6c2d1a88", payTrace: "tr_d40b13", payMs: 146 }, 0),
  ...refresh({ op: "op_19fd6a2e", req: "req_3e8c0d71", trace: "tr_b7a5c2", span: "s_4c07", httpMs: 162, renderMs: 19 }, 4100,
    { trigger: "foreground", cacheAfter: BAD_CACHE }),
]);

// --- bad without the cache.merge snapshot (capture gap) --------------------
runs["bad-missing-snapshot"] = buildRun("bad-missing-snapshot", "2026-12-08T09:31:10.000Z", { "backend.api": 120 }, [
  ...createPayment({ payOp: "op_77a0c3e9", payReq: "req_f19a6b04", payTrace: "tr_e2c711", payMs: 133 }, 0),
  ...refresh({ op: "op_c4e2b818", req: "req_8a5d93ef", trace: "tr_51d0aa", span: "s_e3f0", httpMs: 140, renderMs: 17 }, 2800,
    { trigger: "foreground", cacheAfter: BAD_CACHE, omitMerge: true, gapAt: true }),
]);

// --- good with a timed-out first attempt, retried under same operation -----
runs["good-retry"] = buildRun("good-retry", "2026-12-08T09:40:00.500Z", { "backend.api": 900 }, [
  ...createPayment({ payOp: "op_0f6b2d3a", payReq: "req_2b9e77c0", payTrace: "tr_09ae54", payMs: 128 }, 0),
  ...refresh({ op: "op_6a3d0e91", trace: "tr_c3f8e2", httpMs: 0, renderMs: 15 }, 3000, {
    trigger: "foreground", cacheAfter: GOOD_CACHE,
    attempts: [
      { req: "req_d7c41e02", span: "s_a001", ok: false },
      { req: "req_5f0b8a3c", span: "s_a002", ok: true, ms: 131 },
    ],
  }),
]);

// --- bad with two overlapping refresh operations (foreground + pull) -------
{
  const a = refresh({ op: "op_2c8f4b10", req: "req_9e1a7c55", trace: "tr_6b02df", span: "s_p001", httpMs: 210, renderMs: 18 }, 3500,
    { trigger: "foreground", cacheAfter: BAD_CACHE, beforeCount: 3 });
  const b = refresh({ op: "op_b5e09d73", req: "req_04c6f2b9", trace: "tr_8d4e90", span: "s_p002", httpMs: 150, renderMs: 16 }, 3540,
    { trigger: "pull_to_refresh", cacheAfter: BAD_CACHE });
  runs["bad-parallel"] = buildRun("bad-parallel", "2026-12-08T09:52:18.250Z", { "backend.api": -600 }, [
    ...createPayment({ payOp: "op_3a91e0c7", payReq: "req_c8b2105e", payTrace: "tr_a71f3b", payMs: 139 }, 0),
    ...a,
    ...b,
  ]);
}

function toJsonl(events) {
  return events.map((e) => JSON.stringify(e)).join("\n") + "\n";
}

const files = {};
for (const [name, events] of Object.entries(runs)) files[`${name}.jsonl`] = toJsonl(events);

// --- bad with one corrupted line (line 7 cut mid-object) -------------------
{
  const lines = toJsonl(runs["bad"].map((e) => ({ ...e, run_id: "bad-malformed-line" }))).split("\n");
  lines[6] = lines[6].slice(0, 57); // truncated JSON object, as after a crash mid-write
  files["bad-malformed-line.jsonl"] = lines.join("\n");
}

// --- a file written by a future producer -----------------------------------
{
  const ev = { ...runs["good"][0], run_id: "unsupported-version", schema_version: 2 };
  files["unsupported-version.jsonl"] = JSON.stringify(ev) + "\n";
}

const check = process.argv.includes("--check");
mkdirSync(OUT, { recursive: true });
let drift = 0;
for (const [name, content] of Object.entries(files)) {
  const path = join(OUT, name);
  if (check) {
    let current = "";
    try {
      current = readFileSync(path, "utf8");
    } catch {
      /* missing */
    }
    if (current !== content) {
      console.error(`fixture drift: ${name}`);
      drift++;
    }
  } else {
    writeFileSync(path, content);
    console.log(`wrote ${name} (${content.split("\n").filter(Boolean).length} lines)`);
  }
}
if (check) {
  if (drift) process.exit(1);
  console.log(`fixtures up to date (${Object.keys(files).length} files)`);
}
