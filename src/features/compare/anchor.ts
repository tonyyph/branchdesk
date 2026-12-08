import type { CompareResult, CompareRow, RowAnchor } from "../../ipc/contract";

/**
 * A row is identified by the compared runs, the options and the event index
 * on each side, not by its row number (which shifts when alignment changes).
 * `volatile_fields: null` means the engine defaults.
 */
export function anchorOf(result: CompareResult, row: CompareRow): RowAnchor {
  return {
    sample_id: result.sample_id,
    baseline_run_id: result.baseline.run_id,
    candidate_run_id: result.candidate.run_id,
    volatile_fields: null,
    baseline_index: row.baseline?.index ?? null,
    candidate_index: row.candidate?.index ?? null,
  };
}

export function sameAnchor(a: RowAnchor | undefined | null, b: RowAnchor | undefined | null): boolean {
  if (!a || !b) return false;
  return (
    a.sample_id === b.sample_id &&
    a.baseline_run_id === b.baseline_run_id &&
    a.candidate_run_id === b.candidate_run_id &&
    JSON.stringify(a.volatile_fields ?? null) === JSON.stringify(b.volatile_fields ?? null) &&
    a.baseline_index === b.baseline_index &&
    a.candidate_index === b.candidate_index
  );
}

/** Row number for `anchor` in `result`, or null if this comparison has no such row. */
export function findAnchoredRow(result: CompareResult, anchor: RowAnchor): number | null {
  if (anchor.baseline_run_id !== result.baseline.run_id || anchor.candidate_run_id !== result.candidate.run_id) {
    return null;
  }
  const row = result.rows.find(
    (r) => (r.baseline?.index ?? null) === anchor.baseline_index && (r.candidate?.index ?? null) === anchor.candidate_index,
  );
  return row ? row.index : null;
}
