import { describe, expect, it } from "vitest";
import { createTracer } from "../../../packages/rn-trace/src/index.ts";
import type { Event } from "../../../packages/rn-trace/src/index.ts";
import { createApi } from "./api.ts";
import type { FetchLike } from "./api.ts";
import { ALLOWLIST, runScenario } from "./flow.ts";
import { mergeTransactions } from "./merge.ts";
import type { Tx } from "./merge.ts";

const posted: Tx = { id: "tx_1001", client_ref: "cr_55", status: "posted", amount_minor: 125000, currency: "VND", merchant: "Demo Coffee" };
const local: Tx = { ...posted, id: "local_cr_55", status: "pending" };
const bakery: Tx = { id: "tx_0999", client_ref: "cr_41", status: "posted", amount_minor: 45000, currency: "VND", merchant: "Demo Bakery" };

describe("ledger demo", () => {
  it("merge: good replaces the optimistic row, bad keeps it (deterministic)", () => {
    expect(mergeTransactions([bakery, local], [posted], "good").map((t) => t.id)).toEqual(["tx_0999", "tx_1001"]);
    expect(mergeTransactions([bakery, local], [posted], "bad").map((t) => t.id)).toEqual(["local_cr_55", "tx_0999", "tx_1001"]);
    expect(mergeTransactions([bakery, local], [posted], "bad")).toEqual(mergeTransactions([local, bakery], [posted], "bad"));
  });

  it("the scenario sends request ids and emits the story as v1 events", async () => {
    const seen: { url: string; headers: Record<string, string> }[] = [];
    const fetchImpl: FetchLike = async (url, init) => {
      seen.push({ url, headers: init.headers });
      const rid = init.headers["X-Request-Id"] ?? "";
      const body = url.includes("/v1/payments")
        ? { client_ref: "cr_55", status: "processing", request_id: rid }
        : { transactions: [posted], next_cursor: "cursor_43", request_id: rid };
      return { status: url.includes("/v1/payments") ? 202 : 200, json: async () => body };
    };
    for (const mode of ["good", "bad"] as const) {
      const lines: string[] = [];
      const tracer = createTracer({ enabled: true, runId: mode, sink: (l) => lines.push(l), allowlist: ALLOWLIST });
      const out = await runScenario(tracer, createApi("http://127.0.0.1:8787", fetchImpl), mode);
      const events = lines.map((l) => JSON.parse(l) as Event);
      expect(events.map((e) => `${e.operation}/${e.step}`)).toEqual([
        "create_payment/payment.submit",
        "create_payment/cache.insert_optimistic",
        "create_payment/http.request",
        "create_payment/http.response",
        "app_lifecycle/app.background",
        "refresh_transactions/app.foreground",
        "refresh_transactions/http.request",
        "refresh_transactions/http.response",
        "refresh_transactions/cache.merge",
        "refresh_transactions/render.list",
      ]);
      const merge = events.find((e) => e.step === "cache.merge");
      expect(merge?.payload.after_count).toBe(mode === "good" ? 2 : 3);
      expect(out.rows.filter((r) => r.label === "Demo Coffee")).toHaveLength(mode === "good" ? 1 : 2);
      // the request id in the header is the one in the events
      const sent = seen.slice(-2).map((s) => s.headers["X-Request-Id"]);
      expect(out.requestIds).toEqual(sent);
      expect(events.filter((e) => e.step === "http.request").map((e) => e.correlation?.request_id)).toEqual(sent);
      // the snapshot keeps allowlisted fields only
      expect(JSON.stringify(merge?.payload)).not.toContain("Demo Coffee");
    }
  });
});
