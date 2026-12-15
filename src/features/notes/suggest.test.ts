import { describe, expect, it } from "vitest";
import type { CompareResult, CompareRow } from "../../ipc/contract";
import { suggestNote } from "./suggest";

const result = { baseline: { label: "Good" }, candidate: { label: "Bad" } } as CompareResult;
const ev = (source_id: string) => ({ source_id }) as CompareRow["candidate"];
const row = (r: Partial<CompareRow>): CompareRow =>
  ({ step: "cache.merge", status: "changed", baseline: ev("mobile.android"), candidate: ev("mobile.android"), field_diffs: [], field_diffs_truncated: false, ...r }) as CompareRow;

describe("note suggestion from a pinned row", () => {
  it("names the first changed field with both values and counts the rest", () => {
    const r = row({ field_diffs: [{ path: "payload.after_count", baseline: 2, candidate: 3 }, { path: "payload.x", baseline: 1, candidate: 2 }] });
    expect(suggestNote(result, r)).toBe("cache.merge on mobile.android: after_count is 3 in Bad, 2 in Good (+1 more field).");
  });

  it("does not quote long or nested values", () => {
    const r = row({ field_diffs: [{ path: "payload.body", baseline: { a: 1 }, candidate: "x".repeat(80) }] });
    expect(suggestNote(result, r)).toBe("cache.merge on mobile.android: body differs from Good.");
  });

  it("says which run is missing a step, or has an extra one", () => {
    expect(suggestNote(result, row({ status: "missing", candidate: null }))).toBe("cache.merge on mobile.android happens in Good but is missing from Bad.");
    expect(suggestNote(result, row({ status: "added", baseline: null }))).toBe("cache.merge on mobile.android happens only in Bad, not in Good.");
  });
});
