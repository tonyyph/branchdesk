import type { RowAnchor } from "../../ipc/contract";

export type View = "compare" | "runs" | "notes" | "git" | "review" | "live" | "http" | "db" | "retest" | "export";

/** What is restored on the next launch. Stored per workspace by `session_save`. */
export interface SessionState {
  v: 1;
  investigation_id: string | null;
  view: View;
  pair: { baseline: string; candidate: string } | null;
  anchor: RowAnchor | null;
  inspector_open: boolean;
}

export const EMPTY_SESSION: SessionState = {
  v: 1,
  investigation_id: null,
  view: "compare",
  pair: null,
  anchor: null,
  inspector_open: false,
};

const VIEWS: View[] = ["compare", "runs", "notes", "git", "review", "live", "http", "db", "retest", "export"];

function isAnchor(a: unknown): a is RowAnchor {
  if (typeof a !== "object" || a === null) return false;
  const o = a as Record<string, unknown>;
  const idx = (v: unknown) => v === null || typeof v === "number";
  return (
    typeof o.sample_id === "string" &&
    typeof o.baseline_run_id === "string" &&
    typeof o.candidate_run_id === "string" &&
    idx(o.baseline_index) &&
    idx(o.candidate_index)
  );
}

/** Tolerant reader: anything unexpected falls back to defaults instead of failing startup. */
export function parseSession(raw: unknown): SessionState {
  if (typeof raw !== "object" || raw === null) return EMPTY_SESSION;
  const o = raw as Record<string, unknown>;
  if (o.v !== 1) return EMPTY_SESSION;
  const pair = o.pair as Record<string, unknown> | null | undefined;
  return {
    v: 1,
    investigation_id: typeof o.investigation_id === "string" ? o.investigation_id : null,
    view: VIEWS.includes(o.view as View) ? (o.view as View) : "compare",
    pair:
      pair && typeof pair.baseline === "string" && typeof pair.candidate === "string"
        ? { baseline: pair.baseline, candidate: pair.candidate }
        : null,
    anchor: isAnchor(o.anchor)
      ? { ...o.anchor, volatile_fields: Array.isArray(o.anchor.volatile_fields) ? o.anchor.volatile_fields : null }
      : null,
    inspector_open: o.inspector_open === true,
  };
}
