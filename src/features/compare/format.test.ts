import { describe, expect, it } from "vitest";
import golden from "../../../src-tauri/tests/golden/compare_good_bad.v1.json";
import type { CompareResult } from "../../ipc/contract";
import { changeSummary, railStates, rowLabel } from "./format";

const base = golden as unknown as CompareResult;
const first = base.first_difference;
if (!first) throw new Error("golden has a first difference");

describe("branch rail", () => {
  it("is joined until the first difference, forks there, split after", () => {
    const f = base.first_difference?.row ?? -1;
    const rails = railStates(base);
    expect(rails.slice(0, f).every((r) => r === "joined")).toBe(true);
    expect(rails[f]).toBe("fork");
    expect(rails.slice(f + 1).every((r) => r === "split")).toBe(true);
  });

  it("is uncertain across a bounded interval", () => {
    const r: CompareResult = {
      ...base,
      first_difference: { ...first, kind: "bounded", last_equal_row: 10, row: 13, incomplete_rows: [11, 12] },
    };
    expect(railStates(r).slice(9, 15)).toEqual(["joined", "joined", "uncertain", "uncertain", "fork", "split"]);
  });

  it("stays joined when nothing differs", () => {
    expect(railStates({ ...base, first_difference: null }).every((s) => s === "joined")).toBe(true);
  });
});

describe("change summary", () => {
  it("prefers the shallowest field", () => {
    const row = base.rows[base.first_difference?.row ?? -1];
    expect(row && changeSummary(row)).toMatch(/^after_count 2 → 3, \+\d+$/);
  });
});

describe("row label", () => {
  const row = base.rows[0];
  if (!row) throw new Error("golden has rows");
  it("keeps Changed on a paired row after a capture gap, Gap otherwise", () => {
    expect(rowLabel({ ...row, status: "changed", significant: true, note: "capture_gap" }).label).toBe("Changed");
    expect(rowLabel({ ...row, status: "same", significant: false, note: "capture_gap" }).label).toBe("Gap");
    expect(rowLabel({ ...row, status: "added", significant: false, note: "capture_gap" }).label).toBe("Gap");
  });
});
