/** The cache merge the demo is about. Pure and deterministic. */

export interface Tx {
  id: string;
  client_ref: string;
  status: "pending" | "processing" | "posted";
  amount_minor: number;
  currency: string;
  merchant: string;
}

export type Mode = "good" | "bad";

/**
 * Merges the server's transactions into the cache.
 * - good: an optimistic row (`local_…`) is replaced by the server row with the same `client_ref`.
 * - bad (the bug): rows are matched by `id` only, so `local_…` stays next to the server row.
 */
export function mergeTransactions(cache: readonly Tx[], incoming: readonly Tx[], mode: Mode): Tx[] {
  const out: Tx[] = [];
  const byId = new Map(incoming.map((t) => [t.id, t]));
  const refs = new Set(incoming.map((t) => t.client_ref));
  for (const row of cache) {
    if (byId.has(row.id)) continue; // replaced by the incoming copy below
    if (mode === "good" && row.id.startsWith("local_") && refs.has(row.client_ref)) continue;
    out.push(row);
  }
  out.push(...incoming);
  return out.sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
}

/** What the list screen shows. */
export function renderRows(cache: readonly Tx[]): { key: string; label: string; amount: string; status: string }[] {
  return cache.map((t) => ({
    key: t.id,
    label: t.merchant,
    amount: `${t.amount_minor.toLocaleString("vi-VN")} ₫`,
    status: t.status,
  }));
}
