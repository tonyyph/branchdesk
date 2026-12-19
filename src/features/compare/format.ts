import type { CompareResult, CompareRow, Confidence, RowNote, RowStatus } from "../../ipc/contract";

export const STATUS: Record<RowStatus, { glyph: string; label: string }> = {
  same: { glyph: "=", label: "Same" },
  changed: { glyph: "≠", label: "Changed" },
  added: { glyph: "+", label: "Added" },
  missing: { glyph: "−", label: "Missing" },
};

export const NOTE: Record<RowNote, { glyph: string; label: string; explain: string }> = {
  extra_attempt: {
    glyph: "↻",
    label: "Retry",
    explain: "An extra attempt under the same operation. Another attempt matched, so this is not counted as a difference.",
  },
  capture_gap: {
    glyph: "◌",
    label: "Gap",
    explain: "The capture lost data here. Anything between the last equal step and the next difference is uncertain.",
  },
  unmatched_operation: {
    glyph: "∅",
    label: "Unpaired",
    explain: "This whole operation has no counterpart in the other run.",
  },
  unpaired_source: {
    glyph: "∅",
    label: "No source",
    explain: "This event's source does not exist in the other run.",
  },
};

export const CONFIDENCE: Record<Confidence, string> = {
  unique: "One event on each side for this step, paired directly.",
  inferred: "Paired by the same request (method and path), else by order in its source or by the closest match.",
  ambiguous:
    "Several pairings were possible (for example parallel requests without request ids, or a repeated call). Read both sides before trusting this row.",
};

export const VERDICT: Record<CompareResult["verdict"], string> = {
  no_difference: "No difference",
  no_business_difference: "Only retries or gaps differ",
  difference: "Runs differ",
};

export function rowLabel(r: CompareRow): { glyph: string; label: string } {
  // a paired row after a capture gap keeps its status when it really changed
  if (r.note === "capture_gap" && r.status === "changed" && r.significant) return STATUS.changed;
  if (r.note && (r.note === "extra_attempt" || r.note === "capture_gap")) return NOTE[r.note];
  return STATUS[r.status];
}

export function short(v: unknown, max = 40): string {
  if (v === undefined) return "absent";
  const s = typeof v === "string" ? JSON.stringify(v) : JSON.stringify(v) ?? String(v);
  return s.length > max ? `${s.slice(0, max - 1)}…` : s;
}

/** One-line summary of what changed, shown in the timeline. */
export function changeSummary(r: CompareRow): string {
  if (r.status === "changed") {
    const depth = (p: string) => (p.match(/[.[]/g) ?? []).length;
    const d = [...r.field_diffs]
      .filter((x) => !x.path.endsWith("[len]"))
      .sort((a, b) => depth(a.path) - depth(b.path))[0];
    if (!d) return `${r.field_diffs.length} fields`;
    const more = r.field_diffs.length - 1;
    return `${d.path.replace(/^payload\./, "")} ${short(d.baseline, 14)} → ${short(d.candidate, 14)}${more > 0 ? `, +${more}` : ""}`;
  }
  if (r.status === "added") return "only in candidate";
  if (r.status === "missing") return "only in baseline";
  return "";
}

/** Where the runs agree, diverge, or are uncertain — drives the branch rail. */
export type RailState = "joined" | "uncertain" | "fork" | "split";

export function railStates(result: CompareResult): RailState[] {
  const f = result.first_difference;
  return result.rows.map((_, i) => {
    if (!f) return "joined";
    const forkAt = f.row ?? f.incomplete_rows[0] ?? Number.POSITIVE_INFINITY;
    if (f.kind === "bounded" && f.last_equal_row !== null && i > f.last_equal_row && i < forkAt) return "uncertain";
    if (f.kind === "unknown" && i >= forkAt) return "uncertain";
    if (i === forkAt) return "fork";
    return i > forkAt ? "split" : "joined";
  });
}

/** Payloads above this many characters start collapsed in the inspector. */
export const LARGE_PAYLOAD_CHARS = 20_000;
export const PREVIEW_LINES = 200;

/** "after.transactions[0].id" → prefix "after.transactions[0].", leaf "id" (leaf shown bold). */
export function splitPath(path: string): { prefix: string; leaf: string } {
  const m = /^(.*?)([^.[\]]+(?:\[[^\]]*\])*)$/.exec(path);
  if (!m) return { prefix: "", leaf: path };
  return { prefix: m[1] ?? "", leaf: m[2] ?? path };
}

/** The most telling changed field of a row: shallowest, skipping `[len]` counters. */
export function mainDiff(r: CompareRow): CompareRow["field_diffs"][number] | undefined {
  const depth = (p: string) => (p.match(/[.[]/g) ?? []).length;
  const sorted = [...r.field_diffs].sort((a, b) => depth(a.path) - depth(b.path));
  return sorted.find((x) => !x.path.endsWith("[len]")) ?? sorted[0];
}

/** Baseline / candidate cells of a timeline row: `path: value`, "+N more" on the candidate side. */
export function laneText(r: CompareRow): { baseline: string; candidate: string; more: number } {
  if (r.status === "added") return { baseline: "—", candidate: "only in candidate", more: 0 };
  if (r.status === "missing") return { baseline: "only in baseline", candidate: "—", more: 0 };
  const d = r.status === "changed" ? mainDiff(r) : undefined;
  if (!d) return { baseline: "", candidate: "", more: 0 };
  const path = d.path.replace(/^payload\./, "");
  return {
    baseline: `${path}: ${short(d.baseline, 48)}`,
    candidate: `${path}: ${short(d.candidate, 48)}`,
    more: Math.max(0, r.field_diffs.length - 1),
  };
}
