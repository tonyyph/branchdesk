// Release gate B3: a large compare arrives packed (no payloads, compact rows).
// The expanded rows must be the inline rows; the Inspector loads the full
// events of the shown row only, and drops answers for a row no longer shown.
import { afterEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import golden from "../../src-tauri/tests/golden/compare_compact.v1.json";
import type { CompareEvent, CompareResult, CompareRow } from "./contract";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));
const { expandCompactRows } = await import("./contract");
const { Inspector } = await import("../features/compare/Inspector");

const inline = golden.inline as unknown as CompareResult;
const packed = golden.compact as unknown as CompareResult;

/** What a light event keeps: everything the list, search and pins use. */
const light = (e: CompareEvent | null) => (e ? { index: e.index, source_id: e.source_id, correlation: e.correlation } : null);

afterEach(() => {
  cleanup();
  invoke.mockReset();
});

describe("compact compare rows", () => {
  it("expand to the inline rows, row by row", () => {
    expect(packed.rows).toEqual([]);
    const out = expandCompactRows(packed);
    expect(out.rows_compact).toBeUndefined();
    expect(out.rows).toHaveLength(inline.rows.length);
    out.rows.forEach((r, i) => {
      const want = inline.rows[i] as CompareRow;
      expect({ ...r, baseline: light(r.baseline), candidate: light(r.candidate) }).toEqual({
        ...want,
        baseline: light(want.baseline),
        candidate: light(want.candidate),
      });
      // nothing heavy came along
      expect(r.baseline?.payload).toBeUndefined();
      expect(r.candidate?.payload).toBeUndefined();
    });
    // the conclusion is the same
    expect(out.first_difference).toEqual(inline.first_difference);
    expect(out.verdict).toBe(inline.verdict);
    expect(out.stats).toEqual(inline.stats);
  });

  it("leave an inline compare untouched", () => {
    expect(expandCompactRows(inline)).toBe(inline);
  });
});

describe("Inspector of a packed compare", () => {
  const result = expandCompactRows(packed);
  const first = result.rows[result.first_difference?.row ?? 0] as CompareRow;
  const other = result.rows.find((r) => r.index !== first.index && r.baseline && r.candidate) as CompareRow;
  const full = (row: CompareRow) => ({
    dto_version: 1,
    row: row.index,
    baseline: inline.rows[row.index]?.baseline ?? null,
    candidate: inline.rows[row.index]?.candidate ?? null,
  });

  it("loads the shown row's events once and shows its payload", async () => {
    invoke.mockImplementation(async (cmd: string, args: { payloadsKey: string; row: number }) => {
      expect(cmd).toBe("compare_row_events");
      expect(args.payloadsKey).toBe("cmp_golden");
      return full(result.rows[args.row] as CompareRow);
    });
    render(<Inspector result={result} row={first} onClose={() => {}} />);
    expect(screen.getByRole("status").textContent).toContain("Loading the payloads");
    const pane = await screen.findByRole("region", { name: "Candidate snapshot" });
    await waitFor(() => expect(pane.textContent).toContain("silver"));
    expect(invoke).toHaveBeenCalledTimes(1);
  });

  it("drops a late answer for a row that is no longer shown", async () => {
    const pending: Record<number, (v: unknown) => void> = {};
    invoke.mockImplementation(
      (_cmd: string, args: { row: number }) =>
        new Promise((resolve) => {
          pending[args.row] = resolve;
        }),
    );
    const { rerender } = render(<Inspector result={result} row={first} onClose={() => {}} />);
    rerender(<Inspector result={result} row={other} onClose={() => {}} />);
    // the answer for the row shown before arrives last-but-not-least: ignored
    await act(async () => {
      pending[other.index]?.(full(other));
      pending[first.index]?.(full(first));
    });
    const pane = await screen.findByRole("region", { name: "Baseline snapshot" });
    const want = JSON.stringify(inline.rows[other.index]?.baseline?.payload, null, 2);
    expect(pane.textContent).toContain(want.split("\n")[1]?.trim() ?? "");
    expect(screen.queryByText(/silver/)).toBeNull();
  });

  it("says so when the compare is no longer kept, and can try again", async () => {
    invoke.mockRejectedValueOnce({ code: "stale_compare", message: "this compare is no longer kept; compare the runs again" });
    invoke.mockImplementation(async (_c: string, args: { row: number }) => full(result.rows[args.row] as CompareRow));
    render(<Inspector result={result} row={first} onClose={() => {}} />);
    expect((await screen.findByRole("alert")).textContent).toContain("no longer kept");
    act(() => screen.getByRole("button", { name: "Try again" }).click());
    await screen.findByRole("region", { name: "Candidate snapshot" });
  });
});
