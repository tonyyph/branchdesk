import { describe, expect, it } from "vitest";
import golden from "../../../src-tauri/tests/golden/compare_good_bad.v1.json";
import type { CompareResult } from "../../ipc/contract";
import { ALIGN_LIMIT, alignLines } from "./lineDiff";
import { laneText, splitPath } from "./format";

const base = golden as unknown as CompareResult;

describe("snapshot line alignment", () => {
  it("keeps equal lines side by side and pairs a replaced line as changed", () => {
    const out = alignLines(["{", '  "a": 1,', '  "b": 2', "}"], ["{", '  "a": 1,', '  "b": 3', "}"]);
    expect(out.map((l) => l.kind)).toEqual(["same", "same", "changed", "same"]);
    expect(out[2]?.left?.n).toBe(3);
    expect(out[2]?.right?.text).toBe('  "b": 3');
  });

  it("leaves a gap on the side without the line", () => {
    const out = alignLines(["[", "  1", "]"], ["[", "  1", "  2", "  3", "]"]);
    expect(out.map((l) => l.kind)).toEqual(["same", "same", "added", "added", "same"]);
    expect(out[2]?.left).toBeNull();
    expect(out[4]?.right?.n).toBe(5);
  });

  it("numbers every line of each side once, in order", () => {
    const row = base.rows[base.first_difference?.row ?? 0];
    const a = JSON.stringify(row?.baseline?.payload, null, 2).split("\n");
    const b = JSON.stringify(row?.candidate?.payload, null, 2).split("\n");
    const out = alignLines(a, b);
    expect(out.flatMap((l) => (l.left ? [l.left.text] : []))).toEqual(a);
    expect(out.flatMap((l) => (l.right ? [l.right.text] : []))).toEqual(b);
    expect(out.some((l) => l.kind !== "same")).toBe(true);
  });

  it("does not align very long snapshots", () => {
    const long = Array.from({ length: ALIGN_LIMIT + 1 }, (_, i) => `line ${i}`);
    const out = alignLines(long, ["x"]);
    expect(out).toHaveLength(ALIGN_LIMIT + 1);
    expect(out[1]?.kind).toBe("missing");
  });
});

describe("timeline cells", () => {
  it("splits a field path into a faint prefix and a bold leaf", () => {
    expect(splitPath("after_count")).toEqual({ prefix: "", leaf: "after_count" });
    expect(splitPath("after.transactions[len]")).toEqual({ prefix: "after.", leaf: "transactions[len]" });
    expect(splitPath("after.transactions[0].id")).toEqual({ prefix: "after.transactions[0].", leaf: "id" });
  });

  it("shows the most telling field on both sides with the rest counted", () => {
    const row = base.rows[base.first_difference?.row ?? 0];
    if (!row) throw new Error("fixture");
    expect(laneText(row)).toEqual({ baseline: "after_count: 2", candidate: "after_count: 3", more: row.field_diffs.length - 1 });
    expect(laneText({ ...row, status: "added", field_diffs: [] }).candidate).toBe("only in candidate");
  });
});
