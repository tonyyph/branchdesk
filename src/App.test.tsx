import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import sampleGolden from "../src-tauri/tests/golden/open_sample.v1.json";
import compareGolden from "../src-tauri/tests/golden/compare_good_bad.v1.json";
import type { CompareResult } from "./ipc/contract";

// Mock the Tauri IPC boundary with the golden payloads the Rust contract tests check.
const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { default: App } = await import("./App");

const VERSION = { dto_version: 1, name: "Branchdesk", version: "0.1.0", tauri_version: "2.x", event_schema_version: 1 };
const COMPARE = compareGolden as unknown as CompareResult;

type Handler = (args: Record<string, unknown>) => unknown;

function routeIpc(overrides: Record<string, Handler> = {}) {
  invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
    const h = overrides[cmd];
    if (h) return h(args);
    if (cmd === "app_version") return VERSION;
    if (cmd === "open_sample") return sampleGolden;
    if (cmd === "compare_sample_runs") return compareGolden;
    throw new Error(`unexpected command ${cmd}`);
  });
}

beforeEach(() => localStorage.clear());
afterEach(() => {
  cleanup();
  invoke.mockReset();
  document.documentElement.removeAttribute("data-theme");
});

function click(name: string | RegExp) {
  const [first] = screen.getAllByRole("button", { name });
  if (!first) throw new Error(`no button ${String(name)}`);
  fireEvent.click(first);
}

/** Timeline rows only (the run pickers' <option>s are options too). */
function rowsIn() {
  return within(screen.getByRole("listbox")).getAllByRole("option");
}

async function openSampleToCompare() {
  routeIpc();
  render(<App />);
  click("Open sample");
  return screen.findByRole("listbox");
}

describe("App shell", () => {
  it("shows the backend version in the status bar", async () => {
    routeIpc();
    render(<App />);
    expect((await screen.findByTestId("app-version")).textContent).toBe(
      "Branchdesk 0.1.0, Tauri 2.x, event schema v1",
    );
  });

  it("Runs view still lists good/bad metadata and variants", async () => {
    await openSampleToCompare();
    click("Runs");
    const good = await screen.findByRole("article", { name: "Good" });
    expect(within(good).getByText("Baseline")).toBeTruthy();
    expect(within(good).getByText("backend.api (backend) 6 · mobile.android (mobile) 10")).toBeTruthy();
    const variants = screen.getByRole("table");
    expect(within(variants).getAllByRole("row")).toHaveLength(1 + 5);
    expect(within(variants).getByText(/line 7: invalid_json/)).toBeTruthy();
    click("Compare");
    expect(await screen.findByRole("listbox")).toBeTruthy();
  });

  it("theme choice applies and persists", async () => {
    routeIpc();
    render(<App />);
    fireEvent.click(screen.getByRole("radio", { name: "Dark" }));
    expect(document.documentElement.getAttribute("data-theme")).toBe("dark");
    expect(localStorage.getItem("branchdesk.theme")).toBe("dark");
    fireEvent.click(screen.getByRole("radio", { name: "System" }));
    expect(document.documentElement.hasAttribute("data-theme")).toBe(false);
  });
});

describe("Compare", () => {
  it("gate: open sample, jump to cache.merge and read both snapshots in two actions", async () => {
    await openSampleToCompare(); // action 1
    expect(invoke).toHaveBeenCalledWith("compare_sample_runs", {
      sampleId: "foreground-duplicate-tx",
      baselineRunId: "good",
      candidateRunId: "bad",
      volatileFields: null,
    });
    expect(screen.getByText("First difference")).toBeTruthy();
    click("Jump to first difference"); // action 2

    const inspector = await screen.findByRole("complementary", { name: "Row details" });
    expect(within(inspector).getByText("cache.merge")).toBeTruthy();
    expect(within(inspector).getByText("First difference")).toBeTruthy();
    const base = within(inspector).getByRole("region", { name: "Baseline snapshot" });
    const cand = within(inspector).getByRole("region", { name: "Candidate snapshot" });
    expect(within(base).getByLabelText("Baseline payload").textContent).toContain('"after_count": 2');
    expect(within(cand).getByLabelText("Candidate payload").textContent).toContain('"after_count": 3');
    expect(within(cand).getByLabelText("Candidate payload").textContent).toContain("local_7f3a");
    // the selected row is the first difference and the listbox has focus
    const list = screen.getByRole("listbox");
    expect(document.activeElement).toBe(list);
    expect(list.getAttribute("aria-activedescendant")).toBe(`row-${COMPARE.first_difference?.row}`);
  });

  it("every row states its status in words, not only color", async () => {
    await openSampleToCompare();
    const options = rowsIn();
    expect(options).toHaveLength(COMPARE.rows.length);
    const changed = options.filter((o) => o.textContent?.includes("Changed"));
    expect(changed).toHaveLength(2);
    expect(options.filter((o) => o.textContent?.includes("Same"))).toHaveLength(14);
    expect(changed[0]?.textContent).toContain("after_count 2 → 3");
  });

  it("arrow keys move, Enter opens, Escape closes and focus returns to the same row", async () => {
    const list = await openSampleToCompare();
    list.focus();
    fireEvent.keyDown(list, { key: "ArrowDown" });
    fireEvent.keyDown(list, { key: "ArrowDown" });
    expect(list.getAttribute("aria-activedescendant")).toBe("row-1");
    expect(screen.queryByRole("complementary", { name: "Row details" })).toBeNull();
    fireEvent.keyDown(list, { key: "ArrowUp" });
    expect(list.getAttribute("aria-activedescendant")).toBe("row-0");
    fireEvent.keyDown(list, { key: "End" });
    fireEvent.keyDown(list, { key: "Enter" });
    expect(screen.getByRole("complementary", { name: "Row details" })).toBeTruthy();

    // move focus into the inspector, then Escape
    const close = screen.getByRole("button", { name: /Close details/ });
    close.focus();
    fireEvent.keyDown(close, { key: "Escape" });
    expect(screen.queryByRole("complementary", { name: "Row details" })).toBeNull();
    expect(document.activeElement).toBe(list);
    expect(list.getAttribute("aria-activedescendant")).toBe(`row-${COMPARE.rows.length - 1}`);
    // arrows after closing do not reopen the inspector
    fireEvent.keyDown(list, { key: "ArrowUp" });
    expect(screen.queryByRole("complementary", { name: "Row details" })).toBeNull();
  });

  it("swap and run pickers re-run the comparison", async () => {
    await openSampleToCompare();
    click("Swap baseline and candidate");
    await waitFor(() =>
      expect(invoke).toHaveBeenLastCalledWith("compare_sample_runs", expect.objectContaining({ baselineRunId: "bad", candidateRunId: "good" })),
    );
    fireEvent.change(screen.getByRole("combobox", { name: "Candidate" }), { target: { value: "good-retry" } });
    await waitFor(() =>
      expect(invoke).toHaveBeenLastCalledWith("compare_sample_runs", expect.objectContaining({ baselineRunId: "bad", candidateRunId: "good-retry" })),
    );
  });

  it("shows loading, then a recoverable error", async () => {
    let fail = true;
    let release: () => void = () => {};
    routeIpc({
      compare_sample_runs: () =>
        new Promise((resolve, reject) => {
          release = () => (fail ? reject({ code: "unknown_run", message: "run missing" }) : resolve(compareGolden));
        }),
    });
    render(<App />);
    click("Open sample");
    expect(await screen.findByRole("status")).toHaveProperty("textContent", "Aligning Good with Bad…");
    await act(async () => release());
    expect((await screen.findByRole("alert")).textContent).toContain("run missing (unknown_run)");
    fail = false;
    click("Try again");
    await act(async () => release());
    expect(await screen.findByRole("listbox")).toBeTruthy();
  });

  it("empty comparison explains what to do", async () => {
    routeIpc({ compare_sample_runs: () => ({ ...compareGolden, rows: [], first_difference: null, verdict: "no_difference" }) });
    render(<App />);
    click("Open sample");
    expect(await screen.findByText("Neither run has events to compare.")).toBeTruthy();
    expect((screen.getByRole("button", { name: "Jump to first difference" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("low confidence rows explain themselves", async () => {
    const ambiguous = structuredClone(COMPARE);
    const op = ambiguous.operations[ambiguous.rows[0]?.operation_pair ?? 0];
    if (!op || !ambiguous.rows[0]) throw new Error("fixture");
    ambiguous.rows[0].confidence = "ambiguous";
    op.confidence = "ambiguous";
    op.alternatives = ["op_a", "op_b"];
    routeIpc({ compare_sample_runs: () => ambiguous });
    render(<App />);
    click("Open sample");
    await screen.findByRole("listbox");
    const first = rowsIn()[0];
    expect(first?.textContent).toContain("ambiguous pairing");
    if (first) fireEvent.click(first);
    const inspector = screen.getByRole("complementary", { name: "Row details" });
    expect(within(inspector).getByText("Ambiguous pairing.")).toBeTruthy();
    expect(within(inspector).getByText("op_a, op_b")).toBeTruthy();
  });

  it("large payloads start collapsed and can be expanded", async () => {
    const big = structuredClone(COMPARE);
    const row = big.rows[0];
    if (!row?.baseline) throw new Error("fixture");
    row.baseline.payload = { items: Array.from({ length: 3000 }, (_, i) => ({ id: `item_${i}`, note: "x".repeat(20) })) };
    routeIpc({ compare_sample_runs: () => big });
    render(<App />);
    click("Open sample");
    await screen.findByRole("listbox");
    const first = rowsIn()[0];
    if (first) fireEvent.click(first);
    const pre = screen.getByLabelText("Baseline payload");
    expect(pre.textContent?.split("\n")).toHaveLength(200);
    expect(screen.getByText(/Large payload/)).toBeTruthy();
    click("Show full payload");
    expect(screen.getByLabelText("Baseline payload").textContent?.split("\n").length).toBeGreaterThan(10_000);
  });

  it("renders only a window of rows for large runs", async () => {
    const many = structuredClone(COMPARE);
    const template = many.rows[0];
    if (!template) throw new Error("fixture");
    many.rows = Array.from({ length: 20_000 }, (_, i) => ({ ...template, index: i }));
    if (!many.first_difference) throw new Error("fixture");
    many.first_difference = { ...many.first_difference, row: 19_500 };
    routeIpc({ compare_sample_runs: () => many });
    render(<App />);
    click("Open sample");
    await screen.findByRole("listbox");
    expect(rowsIn().length).toBeLessThan(100);
    click("Jump to first difference");
    expect(document.getElementById("row-19500")).not.toBeNull();
  });
});
