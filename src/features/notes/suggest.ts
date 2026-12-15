import type { CompareResult, CompareRow } from "../../ipc/contract";

const MAX_VALUE = 40;

/** A value short enough to quote in a sentence; long or nested values are not quoted. */
function quote(v: unknown): string | null {
  if (v === undefined) return "absent";
  if (v === null || typeof v === "number" || typeof v === "boolean") return String(v);
  if (typeof v === "string") return v.length <= MAX_VALUE ? JSON.stringify(v) : null;
  return null;
}

const fieldName = (path: string) => path.replace(/^payload\./, "");

/**
 * The first sentence of a note on a pinned Compare row, built only from the
 * row itself (no AI): what differs, where, and in which run. Offered as a ghost
 * suggestion; nothing is written until the person presses Tab.
 */
export function suggestNote(result: CompareResult, row: CompareRow): string {
  const base = result.baseline.label;
  const cand = result.candidate.label;
  const source = row.candidate?.source_id ?? row.baseline?.source_id;
  const where = source ? `${row.step} on ${source}` : row.step;
  switch (row.status) {
    case "missing":
      return `${where} happens in ${base} but is missing from ${cand}.`;
    case "added":
      return `${where} happens only in ${cand}, not in ${base}.`;
    case "same":
      return `${where} is the same in ${base} and ${cand}.`;
    case "changed": {
      const first = row.field_diffs[0];
      if (!first) return `${where} differs between ${base} and ${cand}.`;
      const more = row.field_diffs.length - 1 + (row.field_diffs_truncated ? 1 : 0);
      const tail = more > 0 ? ` (${row.field_diffs_truncated ? "and more" : `+${more} more field${more === 1 ? "" : "s"}`})` : "";
      const b = quote(first.baseline);
      const c = quote(first.candidate);
      const what = b !== null && c !== null ? `${fieldName(first.path)} is ${c} in ${cand}, ${b} in ${base}` : `${fieldName(first.path)} differs from ${base}`;
      return `${where}: ${what}${tail}.`;
    }
  }
}
