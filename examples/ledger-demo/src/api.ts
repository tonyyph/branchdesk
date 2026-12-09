/** The demo app's backend client. Uses whatever `fetch` it is given; adds the request id the tracer hands out. */

import type { Tx } from "./merge.ts";

export interface Api {
  createPayment(body: { client_ref: string; amount_minor: number; currency: string; merchant: string }, headers: Readonly<Record<string, string>>): Promise<{ status: number; body: { client_ref: string; status: string; request_id?: string } }>;
  listTransactions(since: string, headers: Readonly<Record<string, string>>): Promise<{ status: number; body: { transactions: Tx[]; next_cursor: string; request_id?: string } }>;
}

export type FetchLike = (url: string, init: { method: string; headers: Record<string, string>; body?: string }) => Promise<{ status: number; json(): Promise<unknown> }>;

export function createApi(baseUrl: string, fetchImpl: FetchLike, runHeader?: string): Api {
  const call = async <T>(method: string, path: string, headers: Readonly<Record<string, string>>, body?: unknown): Promise<{ status: number; body: T }> => {
    const h: Record<string, string> = { Accept: "application/json", ...headers };
    if (body !== undefined) h["Content-Type"] = "application/json";
    if (runHeader) h["X-Demo-Run"] = runHeader;
    const res = await fetchImpl(`${baseUrl}${path}`, { method, headers: h, ...(body !== undefined ? { body: JSON.stringify(body) } : {}) });
    return { status: res.status, body: (await res.json()) as T };
  };
  return {
    createPayment: (body, headers) => call("POST", "/v1/payments", headers, body),
    listTransactions: (since, headers) => call("GET", `/v1/transactions?since=${encodeURIComponent(since)}`, headers),
  };
}
