/**
 * Loopback backend for the ledger demo. No dependencies:
 *   node --experimental-strip-types --experimental-sqlite --no-warnings backend/server.ts \
 *     --port 8787 --db out/ledger.sqlite --log out/backend.jsonl --run good --reset
 *
 * - Listens on 127.0.0.1 only (the Android emulator reaches it as 10.0.2.2,
 *   the iOS Simulator as 127.0.0.1).
 * - Answers JSON with the caller's correlation id (`X-Request-Id`) in a
 *   header and in the body.
 * - POST /v1/payments is idempotent by client_ref; GET /v1/transactions
 *   settles pending payments and lists them.
 * - Writes Branch Desk event contract v1 lines (source backend.api) to --log.
 */

import { appendFileSync, existsSync, readFileSync, rmSync } from "node:fs";
import { createServer } from "node:http";
import type { IncomingMessage, Server, ServerResponse } from "node:http";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { DatabaseSync } from "node:sqlite";

export interface ServerOptions {
  port: number;
  dbPath: string;
  logPath: string;
  runId: string;
  reset: boolean;
  /** 127.0.0.1 (default): Mac, iOS Simulator, Android emulator via 10.0.2.2. 0.0.0.0: a phone on your Wi-Fi. */
  host?: string;
}

const HERE = dirname(fileURLToPath(import.meta.url));

export function openDb(path: string, reset: boolean): DatabaseSync {
  if (reset && existsSync(path)) rmSync(path);
  const fresh = !existsSync(path);
  const db = new DatabaseSync(path);
  if (fresh) db.exec(readFileSync(join(HERE, "seed.sql"), "utf8"));
  return db;
}

export function startServer(o: ServerOptions): Promise<{ server: Server; port: number; close(): Promise<void> }> {
  const db = openDb(o.dbPath, o.reset);
  let seq = 0;
  // operation id of the request being handled (X-Operation-Id), so backend
  // events join the app's operation instead of forming one of their own
  let opId: string | null = null;
  const log = (operation: string, step: string, requestId: string | null, payload: Record<string, unknown>) => {
    const t = new Date().toISOString();
    const ev = {
      schema_version: 1,
      run_id: o.runId,
      source: { id: "backend.api", kind: "backend" },
      seq: ++seq, // contract v1: starts at 1 per source
      source_time: t,
      ingest_time: t,
      operation,
      step,
      ...(requestId || opId ? { correlation: { ...(opId ? { operation_id: opId } : {}), ...(requestId ? { request_id: requestId } : {}) } } : {}),
      payload,
    };
    appendFileSync(o.logPath, `${JSON.stringify(ev)}\n`);
  };

  const send = (res: ServerResponse, status: number, rid: string | null, body: Record<string, unknown>) => {
    res.writeHead(status, { "Content-Type": "application/json", ...(rid ? { "X-Request-Id": rid } : {}) });
    res.end(JSON.stringify({ ...body, ...(rid ? { request_id: rid } : {}) }));
  };

  const handle = (req: IncomingMessage, res: ServerResponse, raw: string) => {
    const url = new URL(req.url ?? "/", "http://localhost");
    const rid = typeof req.headers["x-request-id"] === "string" ? req.headers["x-request-id"] : null;
    opId = typeof req.headers["x-operation-id"] === "string" ? req.headers["x-operation-id"] : null;
    const now = new Date().toISOString();
    if (req.method === "POST" && url.pathname === "/v1/payments") {
      const op = "create_payment";
      log(op, "http.received", rid, { method: "POST", route: "/v1/payments" });
      let body: { client_ref?: string; amount_minor?: number; currency?: string; merchant?: string };
      try {
        body = JSON.parse(raw) as typeof body;
      } catch {
        log(op, "http.response", rid, { status: 400 });
        return send(res, 400, rid, { error: "invalid JSON" });
      }
      if (!body.client_ref || typeof body.amount_minor !== "number") {
        log(op, "http.response", rid, { status: 422 });
        return send(res, 422, rid, { error: "client_ref and amount_minor are required" });
      }
      let row = db.prepare("SELECT id, client_ref, status FROM transactions WHERE client_ref = ?").get(body.client_ref) as
        | { id: string; client_ref: string; status: string }
        | undefined;
      if (!row) {
        const next = db.prepare("SELECT MAX(1000, COALESCE(MAX(CAST(substr(id, 4) AS INTEGER)), 0)) + 1 AS n FROM transactions").get() as { n: number };
        const id = `tx_${next.n}`;
        db.prepare("INSERT INTO transactions VALUES (?, ?, 'processing', ?, ?, ?, ?, NULL, ?)").run(
          id,
          body.client_ref,
          (body.amount_minor / 1).toFixed(2),
          body.amount_minor,
          body.currency ?? "VND",
          body.merchant ?? null,
          now,
        );
        row = { id, client_ref: body.client_ref, status: "processing" };
        log(op, "db.insert", rid, { table: "transactions", row });
      }
      if (rid) db.prepare("INSERT OR IGNORE INTO payment_requests VALUES (?, ?, ?, ?, ?, ?)").run(rid, op, "POST /v1/payments", body.client_ref, row.id, now);
      const out = { client_ref: row.client_ref, status: row.status };
      log(op, "http.response", rid, { status: 202, body: out });
      return send(res, 202, rid, out);
    }
    if (req.method === "GET" && url.pathname === "/v1/transactions") {
      const op = "refresh_transactions";
      const since = url.searchParams.get("since") ?? "";
      log(op, "http.received", rid, { method: "GET", route: "/v1/transactions", query: { since } });
      db.exec("UPDATE transactions SET status = 'posted' WHERE status = 'processing'");
      const rows = db
        .prepare("SELECT id, client_ref, status, amount_minor, currency, merchant FROM transactions WHERE client_ref IN (SELECT client_ref FROM payment_requests WHERE client_ref IS NOT NULL) ORDER BY id")
        .all() as Record<string, unknown>[];
      if (rid) db.prepare("INSERT OR IGNORE INTO payment_requests VALUES (?, ?, ?, NULL, NULL, ?)").run(rid, op, "GET /v1/transactions", now);
      log(op, "db.query", rid, { query: "transactions.since_cursor", params: { cursor: since }, row_count: rows.length });
      const out = { transactions: rows, next_cursor: "cursor_43" };
      log(op, "http.response", rid, { status: 200, body: out });
      return send(res, 200, rid, out);
    }
    send(res, 404, rid, { error: "not found" });
  };

  const server = createServer((req, res) => {
    let raw = "";
    req.on("data", (c: Buffer) => {
      raw += c.toString("utf8");
      if (raw.length > 64 * 1024) req.destroy();
    });
    req.on("end", () => {
      try {
        handle(req, res, raw);
      } catch (e) {
        send(res, 500, null, { error: e instanceof Error ? e.message : String(e) });
      }
    });
  });
  return new Promise((resolve) => {
    server.listen(o.port, o.host ?? "127.0.0.1", () => {
      const addr = server.address();
      const port = typeof addr === "object" && addr ? addr.port : o.port;
      resolve({
        server,
        port,
        close: () =>
          new Promise<void>((r) => {
            server.close(() => {
              db.close();
              r();
            });
          }),
      });
    });
  });
}

function arg(name: string, fallback: string): string {
  const i = process.argv.indexOf(`--${name}`);
  return i >= 0 && process.argv[i + 1] ? (process.argv[i + 1] as string) : fallback;
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const o: ServerOptions = {
    port: Number(arg("port", "8787")),
    dbPath: arg("db", "out/ledger.sqlite"),
    logPath: arg("log", "out/backend.jsonl"),
    runId: arg("run", "manual"),
    reset: process.argv.includes("--reset"),
    host: arg("host", "127.0.0.1"),
  };
  void startServer(o).then(({ port }) => {
    const lan = o.host === "0.0.0.0" ? `; a phone on your Wi-Fi: http://<this Mac's LAN IP>:${port}` : "";
    console.log(`ledger demo backend on http://127.0.0.1:${port} (Android emulator: http://10.0.2.2:${port}${lan}); db ${o.dbPath}; log ${o.logPath}; run ${o.runId}`);
  });
}
