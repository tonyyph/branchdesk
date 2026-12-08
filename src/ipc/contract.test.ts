import { describe, expect, it } from "vitest";
import golden from "../../src-tauri/tests/golden/compare_good_bad.v1.json";
import type { CompareResult } from "./contract";

// The Rust contract test pins this golden file; here we check the TS mirror
// can read it. JSON imports widen literal unions, hence the runtime checks.
const r = golden as unknown as CompareResult;

describe("compare DTO v1 golden", () => {
  it("has the shape the UI relies on", () => {
    expect(r.dto_version).toBe(1);
    expect(["no_difference", "no_business_difference", "difference"]).toContain(r.verdict);
    for (const row of r.rows) {
      expect(["same", "changed", "added", "missing"]).toContain(row.status);
      expect(["unique", "inferred", "ambiguous"]).toContain(row.confidence);
      expect(r.sources[row.source]).toBeDefined();
      expect(r.operations[row.operation_pair]).toBeDefined();
      expect(row.baseline ?? row.candidate).not.toBeNull();
    }
  });

  it("points at cache.merge with both snapshots readable", () => {
    const f = r.first_difference;
    expect(f?.kind).toBe("observed");
    const row = r.rows[f?.row ?? -1];
    expect(row?.step).toBe("cache.merge");
    expect(row?.baseline?.payload).toHaveProperty("after_count", 2);
    expect(row?.candidate?.payload).toHaveProperty("after_count", 3);
    expect(r.rows[f?.last_equal_row ?? -1]?.step).toBe("http.response");
  });
});
