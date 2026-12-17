// Synthetic sample for the website demo (no real user, app or account data).
// The same story as the sample investigation in the desktop app: one API
// response with one transaction, and a list that shows it twice.

export type Json = string | number | boolean | null | Json[] | { [k: string]: Json };

/** A JSON path such as ["ids", 1]. */
export type JsonPath = (string | number)[];

export interface Side {
  /** Short value shown in the timeline. */
  summary: string;
  /** Event order in the run and a made-up clock. */
  seq: number;
  time: string;
  source: string;
  snapshot: Json;
}

export interface Milestone {
  id: string;
  label: string;
  baseline: Side;
  candidate: Side;
  changed: boolean;
  /** Paths that exist only in the candidate snapshot (highlighted). */
  added?: JsonPath[];
  /** One sentence for the inspector. */
  note: string;
}

export const runs = {
  baseline: { name: "Baseline", detail: "good run · build 412" },
  candidate: { name: "Candidate", detail: "failing run · build 413" },
};

export const milestones: Milestone[] = [
  {
    id: "screen.focus",
    label: "screen.focus",
    baseline: { summary: "1 focus event", seq: 1, time: "09:41:02.118", source: "mobile app", snapshot: { screen: "History", reason: "foreground" } },
    candidate: { summary: "1 focus event", seq: 1, time: "09:44:17.530", source: "mobile app", snapshot: { screen: "History", reason: "foreground" } },
    changed: false,
    note: "Both runs bring the History screen to the front once.",
  },
  {
    id: "history.request",
    label: "history.request",
    baseline: { summary: "1 request", seq: 2, time: "09:41:02.141", source: "HTTP", snapshot: { method: "GET", path: "/v1/history", request_id: "req_demo_7f3a" } },
    candidate: { summary: "1 request", seq: 2, time: "09:44:17.556", source: "HTTP", snapshot: { method: "GET", path: "/v1/history", request_id: "req_demo_91c2" } },
    changed: false,
    note: "One request each. The request ids differ, as ids always do, and are not counted as a difference.",
  },
  {
    id: "history.response",
    label: "history.response",
    baseline: { summary: "200 · 1 transaction", seq: 3, time: "09:41:02.388", source: "HTTP", snapshot: { status: 200, ids: ["txn_demo_01"] } },
    candidate: { summary: "200 · 1 transaction", seq: 3, time: "09:44:17.801", source: "HTTP", snapshot: { status: 200, ids: ["txn_demo_01"] } },
    changed: false,
    note: "The API sent the same single transaction to both runs.",
  },
  {
    id: "cache.merge",
    label: "cache.merge",
    baseline: { summary: "1 transaction", seq: 4, time: "09:41:02.402", source: "mobile app", snapshot: { ids: ["txn_demo_01"] } },
    candidate: { summary: "2 transactions", seq: 4, time: "09:44:17.815", source: "mobile app", snapshot: { ids: ["txn_demo_01", "txn_demo_01"] } },
    changed: true,
    added: [["ids", 1]],
    note: "The candidate's cache holds the same transaction twice right after the merge.",
  },
  {
    id: "history.render",
    label: "history.render",
    baseline: { summary: "1 row", seq: 5, time: "09:41:02.431", source: "mobile app", snapshot: { rows: ["txn_demo_01"] } },
    candidate: { summary: "2 rows", seq: 5, time: "09:44:17.846", source: "mobile app", snapshot: { rows: ["txn_demo_01", "txn_demo_01"] } },
    changed: true,
    added: [["rows", 1]],
    note: "The list draws what the cache holds: two rows. A consequence, not the first difference.",
  },
];

/** Index of the first row whose two runs differ. */
export const firstDifferenceIndex = milestones.findIndex((m) => m.changed);

export const conclusion =
  "Both API responses contain one transaction. The first observed difference is after the cache merge.";
