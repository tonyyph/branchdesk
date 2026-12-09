/**
 * The scenario the app plays: pay Demo Coffee, go to background, come back,
 * refresh. The same code runs in the Expo app and headless (Node).
 */

import type { Tracer } from "../../../packages/rn-trace/src/index.ts";
import type { Api } from "./api.ts";
import { mergeTransactions, renderRows } from "./merge.ts";
import type { Mode, Tx } from "./merge.ts";

/** Snapshot fields the app agrees to share (no amounts per row, no merchant names beyond the list). */
export const ALLOWLIST = {
  "cache.insert_optimistic": ["inserted.id", "inserted.client_ref", "inserted.status", "after_count"],
  "cache.merge": ["before_count", "incoming_count", "after_count", "after.transactions[].id", "after.transactions[].client_ref", "after.transactions[].status"],
  "render.list": ["screen", "row_count", "rows[].key", "rows[].status"],
} as const;

export const SEED_CACHE: readonly Tx[] = [
  { id: "tx_0999", client_ref: "cr_41", status: "posted", amount_minor: 45000, currency: "VND", merchant: "Demo Bakery" },
];

export interface Outcome {
  rows: ReturnType<typeof renderRows>;
  requestIds: string[];
}

export async function runScenario(tracer: Tracer, api: Api, mode: Mode, clientRef = "cr_55"): Promise<Outcome> {
  let cache: Tx[] = [...SEED_CACHE];
  const requestIds: string[] = [];

  // pay: optimistic row first, then the server
  const pay = tracer.operation("create_payment");
  pay.step("payment.submit", () => ({ client_ref: clientRef, amount_minor: 125000, currency: "VND", merchant: "Demo Coffee" }));
  const optimistic: Tx = { id: `local_${clientRef}`, client_ref: clientRef, status: "pending", amount_minor: 125000, currency: "VND", merchant: "Demo Coffee" };
  cache = [...cache, optimistic];
  pay.snapshot("cache.insert_optimistic", () => ({ inserted: optimistic, after_count: cache.length }));
  const post = pay.request({ method: "POST", route: "/v1/payments" }, () => ({ body: { client_ref: clientRef, amount_minor: 125000 } }));
  const created = await api.createPayment({ client_ref: clientRef, amount_minor: 125000, currency: "VND", merchant: "Demo Coffee" }, post.headers);
  requestIds.push(post.requestId || created.body.request_id || "");
  post.response(created.status, () => ({ body: created.body }));

  const life = tracer.operation("app_lifecycle");
  life.step("app.background", () => ({ app_state: "background" }));

  // foreground: refresh and merge
  const refresh = tracer.operation("refresh_transactions");
  refresh.step("app.foreground", () => ({ app_state: "active", previous: "background" }));
  const get = refresh.request({ method: "GET", route: "/v1/transactions" }, () => ({ query: { since: "cursor_42" } }));
  const listed = await api.listTransactions("cursor_42", get.headers);
  requestIds.push(get.requestId || listed.body.request_id || "");
  get.response(listed.status, () => ({ transaction_count: listed.body.transactions.length, body: { transactions: listed.body.transactions } }));
  const before = cache.length;
  cache = mergeTransactions(cache, listed.body.transactions, mode);
  refresh.snapshot("cache.merge", () => ({ before_count: before, incoming_count: listed.body.transactions.length, after_count: cache.length, after: { transactions: cache } }));
  const rows = renderRows(cache);
  refresh.snapshot("render.list", () => ({ screen: "Transactions", row_count: rows.length, rows }));
  return { rows, requestIds };
}
