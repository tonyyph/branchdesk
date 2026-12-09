import { describe, expect, it } from "vitest";
import { createTracer, pick, sanitize } from "./index.ts";
import type { Event } from "./index.ts";

function collect(enabled = true, extra: Partial<Parameters<typeof createTracer>[0]> = {}) {
  const lines: string[] = [];
  let ids = 0;
  const tracer = createTracer({
    enabled,
    runId: "good",
    sink: (l) => lines.push(l),
    now: () => new Date("2026-12-08T02:00:00.000Z"),
    newId: (p) => `${p}_${++ids}`,
    allowlist: { "cache.merge": ["after_count", "after.transactions[].id", "after.transactions[].status"] },
    ...extra,
  });
  return { tracer, lines, events: () => lines.map((l) => JSON.parse(l) as Event) };
}

describe("rn-trace", () => {
  it("emits v1 events with operation, request attempts and correlation", () => {
    const { tracer, events } = collect();
    const op = tracer.operation("refresh_transactions");
    op.step("app.foreground", () => ({ app_state: "active" }));
    const first = op.request({ method: "GET", route: "/v1/transactions" });
    first.error("timeout");
    const second = op.request({ method: "GET", route: "/v1/transactions" });
    expect(second.headers).toEqual({ "X-Request-Id": "req_3", "X-Operation-Id": "op_1" });
    second.response(200, () => ({ transaction_count: 1, headers: { authorization: "Bearer x" } }));
    const ev = events();
    expect(ev.map((e) => [e.seq, e.step, e.correlation?.request_id ?? null])).toEqual([
      [1, "app.foreground", null],
      [2, "http.request", "req_2"],
      [3, "http.error", "req_2"],
      [4, "http.request", "req_3"],
      [5, "http.response", "req_3"],
    ]);
    expect(ev.every((e) => e.schema_version === 1 && e.run_id === "good" && e.source.id === "mobile.app" && e.source.kind === "mobile")).toBe(true);
    expect(ev.every((e) => e.correlation?.operation_id === "op_1")).toBe(true);
    expect(ev[3]?.payload).toEqual({ method: "GET", route: "/v1/transactions", attempt: 2 });
    expect(ev[4]?.payload).toEqual({ status: 200, transaction_count: 1, headers: { authorization: "[REDACTED]" } });
    expect(ev[0]?.ingest_time).toBe("2026-12-08T02:00:00.000Z");
  });

  it("is off in production: nothing emitted, payloads never evaluated, no headers", () => {
    const { tracer, lines } = collect(false);
    let evaluated = 0;
    const op = tracer.operation("x");
    op.step("s", () => {
      evaluated += 1;
      return {};
    });
    op.snapshot("cache.merge", () => {
      evaluated += 1;
      return {};
    });
    const r = op.request({ method: "GET", route: "/" }, () => {
      evaluated += 1;
      return {};
    });
    r.response(200, () => {
      evaluated += 1;
      return {};
    });
    expect([lines.length, evaluated, Object.keys(r.headers).length, tracer.enabled]).toEqual([0, 0, 0, false]);
    // the default follows __DEV__, which is undefined here: off
    expect(createTracer({ runId: "x", sink: () => undefined }).enabled).toBe(false);
  });

  it("snapshots keep only allowlisted fields; steps without an allowlist say so", () => {
    const { tracer, events } = collect();
    const op = tracer.operation("refresh_transactions");
    op.snapshot("cache.merge", () => ({
      after_count: 3,
      before_count: 2,
      after: { transactions: [{ id: "local_7f3a", status: "pending", merchant: "Demo Coffee", card: "4111" }, { id: "tx_1001", status: "posted" }] },
      user: { email: "ann@example.invalid" },
    }));
    op.snapshot("render.list", () => ({ rows: [1, 2] }));
    const [merge, render] = events();
    expect(merge?.payload).toEqual({ after_count: 3, after: { transactions: [{ id: "local_7f3a", status: "pending" }, { id: "tx_1001", status: "posted" }] } });
    expect(render?.payload).toEqual({});
    expect(render?.quality).toEqual({ truncated_fields: ["$"] });
  });

  it("sanitizes secrets, odd values and oversized payloads", () => {
    expect(sanitize({ password: "p", Access_Token: "t", nested: { "x-api-key": "k", ok: 1 }, n: NaN, d: new Date(0), b: 10n, u: undefined, nul: null })).toEqual({
      password: "[REDACTED]",
      Access_Token: "[REDACTED]",
      nested: { "x-api-key": "[REDACTED]", ok: 1 },
      n: "NaN",
      d: "1970-01-01T00:00:00.000Z",
      b: "10",
      u: null,
      nul: null,
    });
    expect(sanitize({ ssn: "1" }, ["SSN"])).toEqual({ ssn: "[REDACTED]" });
    expect(pick({ a: { b: 1, c: 2 }, l: [{ x: 1, y: 2 }] }, ["a.b", "l[].x", "missing.z"])).toEqual({ a: { b: 1 }, l: [{ x: 1 }] });
    const { tracer, events } = collect(true, { maxLineChars: 300 });
    tracer.operation("big").step("s", () => ({ blob: "x".repeat(1000) }));
    const [e] = events();
    expect(e?.quality).toEqual({ truncated_fields: ["$"] });
    expect(String(e?.payload.note)).toContain("left out");
    const thrown = collect();
    thrown.tracer.operation("x").step("s", () => {
      throw new Error("boom");
    });
    expect(thrown.events()[0]?.payload).toEqual({ payload_error: "boom" });
  });
});
