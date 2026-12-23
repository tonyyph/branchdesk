import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import sampleGolden from "../src-tauri/tests/golden/open_sample.v1.json";
import compareGolden from "../src-tauri/tests/golden/compare_good_bad.v1.json";
import type { CompareResult } from "./ipc/contract";
import { FakeStore } from "./test/fakeStore";

// Mock the Tauri IPC boundary with the golden payloads the Rust contract tests check.
const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));
// Window close requests and menu items arrive as Tauri events; tests fire them by hand.
const closeHandlers = new Set<() => void>();
const menuHandlers = new Set<(e: { payload: string }) => void>();
vi.mock("@tauri-apps/api/event", () => ({
  listen: (name: string, h: (e: { payload: string }) => void) => {
    const set = name === "branchdesk://menu" ? menuHandlers : (closeHandlers as unknown as Set<typeof h>);
    set.add(h);
    return Promise.resolve(() => set.delete(h));
  },
}));
/** A click on a Branch Desk item of the menu bar. */
function menu(id: string) {
  act(() => {
    for (const h of menuHandlers) h({ payload: id });
  });
}

const { default: App } = await import("./App");

const VERSION = { dto_version: 1, name: "Branch Desk", version: "0.1.0", tauri_version: "2.x", event_schema_version: 1 };
const COMPARE = compareGolden as unknown as CompareResult;

type Handler = (args: Record<string, unknown>) => unknown;

let store = new FakeStore();

function routeIpc(overrides: Record<string, Handler> = {}) {
  invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
    const h = overrides[cmd];
    if (h) return h(args);
    if (cmd === "app_version") return VERSION;
    if (cmd === "open_sample") return sampleGolden;
    if (cmd === "compare_sample_runs") return compareGolden;
    const r = store.handle(cmd, args);
    if (r.handled) return r.value;
    throw new Error(`unexpected command ${cmd}`);
  });
}

beforeEach(() => {
  localStorage.clear();
  store = new FakeStore();
});
afterEach(() => {
  cleanup();
  invoke.mockReset();
  closeHandlers.clear();
  menuHandlers.clear();
  document.documentElement.removeAttribute("data-theme");
});

/** Clicks "Open sample" once the workspace has loaded (it is disabled before). */
/** The welcome window at launch: reopen the investigation that was open at the last close. */
async function continueLast() {
  const b = await waitFor(() => {
    const x = document.querySelector<HTMLButtonElement>(".launcher-item[data-last]");
    if (!x) throw new Error("no last investigation in the welcome window");
    return x;
  });
  fireEvent.click(b);
}

/** From the welcome window to the workspace: open the sample there. */
async function enterWorkspace() {
  fireEvent.click(await screen.findByRole("button", { name: "Open sample" }));
}

async function openSample() {
  const [button] = await screen.findAllByRole("button", { name: "Open sample" });
  if (!button) throw new Error("no Open sample button");
  await waitFor(() => expect((button as HTMLButtonElement).disabled).toBe(false));
  fireEvent.click(button);
}

function click(name: string | RegExp) {
  const [first] = screen.getAllByRole("button", { name });
  if (!first) throw new Error(`no button ${String(name)}`);
  fireEvent.click(first);
}

/** Timeline rows only (the run pickers' <option>s are options too). */
function rowsIn() {
  return within(screen.getByRole("listbox")).getAllByRole("option");
}

async function openSampleToCompare(overrides: Record<string, Handler> = {}) {
  routeIpc(overrides);
  render(<App />);
  await openSample();
  return screen.findByRole("listbox");
}

describe("App shell", () => {
  it("shows the backend version in the status bar", async () => {
    routeIpc();
    render(<App />);
    await enterWorkspace();
    expect((await screen.findByTestId("app-version")).textContent).toBe(
      "Branch Desk 0.1.0 · Tauri 2.x · event schema v1",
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
    await enterWorkspace();
    fireEvent.click(await screen.findByRole("radio", { name: "Dark" }));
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
    expect(within(screen.getByRole("region", { name: "Result" })).getByText("Runs diverge at")).toBeTruthy();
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
    // Differences (the default when runs differ): unchanged steps are folded away
    expect(rowsIn()).toHaveLength(2);
    expect(screen.getByRole("button", { name: "Differences" }).getAttribute("aria-pressed")).toBe("true");
    expect(screen.getByText("7 unchanged steps")).toBeTruthy();
    click("All steps");
    const options = rowsIn();
    expect(options).toHaveLength(COMPARE.rows.length);
    const changed = options.filter((o) => o.textContent?.includes("Changed"));
    expect(changed).toHaveLength(2);
    expect(options.filter((o) => o.textContent?.includes("Same"))).toHaveLength(14);
    expect(changed[0]?.textContent).toContain("after_count: 2");
    expect(changed[0]?.textContent).toContain("after_count: 3 +8 more");
  });

  it("U folds unchanged steps, N moves to the next difference", async () => {
    const list = await openSampleToCompare();
    list.focus();
    fireEvent.keyDown(list, { key: "u" });
    expect(rowsIn()).toHaveLength(COMPARE.rows.length);
    fireEvent.keyDown(list, { key: "Home" });
    fireEvent.keyDown(list, { key: "n" });
    expect(list.getAttribute("aria-activedescendant")).toBe(`row-${COMPARE.first_difference?.row}`);
    fireEvent.keyDown(list, { key: "u" });
    expect(rowsIn()).toHaveLength(2);
    // a selected row stays on screen even when its neighbours fold
    expect(list.getAttribute("aria-activedescendant")).toBe(`row-${COMPARE.first_difference?.row}`);
  });

  it("arrow keys move, Enter opens, Escape closes and focus returns to the same row", async () => {
    const list = await openSampleToCompare();
    click("All steps");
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
    await openSample();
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
    await openSample();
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
    await openSample();
    await screen.findByRole("listbox");
    click("All steps");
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
    await openSample();
    await screen.findByRole("listbox");
    click("All steps");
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
    await openSample();
    await screen.findByRole("listbox");
    expect(rowsIn().length).toBeLessThan(100);
    click("Jump to first difference");
    expect(document.getElementById("row-19500")).not.toBeNull();
  });
});

describe("Investigations, pins and notes", () => {
  const SAVED = { timeout: 3000 };
  const status = () => screen.getByTestId("save-status").textContent;

  async function pinFirstDifference(overrides: Record<string, Handler> = {}) {
    await openSampleToCompare(overrides);
    click("Jump to first difference");
    const inspector = await screen.findByRole("complementary", { name: "Row details" });
    fireEvent.click(within(inspector).getByRole("button", { name: "Pin and add note" }));
    const box = await within(inspector).findByRole<HTMLTextAreaElement>("textbox", { name: "Note" });
    return { inspector, box };
  }

  async function restart() {
    cleanup();
    closeHandlers.clear();
    render(<App />);
    await continueLast();
  }

  it("gate: a note made in Compare survives a restart and reopens on the same row", async () => {
    const { box } = await pinFirstDifference();
    expect(document.activeElement).toBe(box);
    expect(store.evidence[0]?.title).toBe("refresh_transactions cache.merge");
    fireEvent.change(box, { target: { value: "Candidate keeps local_7f3a after merge" } });
    expect(status()).toBe("Edited");
    await waitFor(() => expect(status()).toBe("Saved"), SAVED);
    expect(store.notes[0]?.body).toBe("Candidate keeps local_7f3a after merge");
    await waitFor(() =>
      expect(store.session).toMatchObject({ view: "compare", inspector_open: true, anchor: { baseline_index: 14, candidate_index: 14 } }),
    );

    await restart(); // new App, same store; nothing else carried over
    const inspector = await screen.findByRole("complementary", { name: "Row details" });
    expect(within(inspector).getByText("cache.merge")).toBeTruthy();
    const box2 = within(inspector).getByRole<HTMLTextAreaElement>("textbox", { name: "Note" });
    expect(box2.value).toBe("Candidate keeps local_7f3a after merge");
    expect(status()).toBe("Saved");
    expect(screen.getByRole("listbox").getAttribute("aria-activedescendant")).toBe(`row-${COMPARE.first_difference?.row}`);
  });

  it("shows the note as stored when the store hides a secret on save", async () => {
    const { box } = await pinFirstDifference({
      note_save: (a) => store.handle("note_save", { ...a, body: String(a.body).replace("hunter22", "[REDACTED]") }).value,
    });
    fireEvent.change(box, { target: { value: "retry with password=hunter22" } });
    await waitFor(() => expect(status()).toBe("Saved"), SAVED);
    expect(box.value).toBe("retry with password=[REDACTED]");
    expect(store.notes[0]?.body).toBe("retry with password=[REDACTED]");
    const revision = store.notes[0]?.revision;
    fireEvent.blur(box);
    await new Promise((r) => setTimeout(r, 50));
    expect(store.notes[0]?.revision).toBe(revision); // not sent again
  });

  it("shows Saving… until the store commits, and Saved only after", async () => {
    let commit: () => void = () => {};
    const { box } = await pinFirstDifference({
      note_save: (a) =>
        new Promise((resolve) => {
          commit = () => resolve(store.handle("note_save", a).value);
        }),
    });
    fireEvent.change(box, { target: { value: "draft" } });
    await waitFor(() => expect(status()).toBe("Saving…"), SAVED);
    expect(store.notes[0]?.body).toBe("");
    await act(async () => commit());
    expect(status()).toBe("Saved");
    expect(store.notes[0]?.body).toBe("draft");
  });

  it("a failed save says so and Retry saves once the store is back", async () => {
    const { box } = await pinFirstDifference();
    store.failures.note_save = { code: "db_busy", message: "the database is busy (locked by another process)" };
    fireEvent.change(box, { target: { value: "while locked" } });
    const alert = await screen.findByRole("alert", undefined, SAVED);
    expect(alert.textContent).toContain("Not saved.");
    expect(alert.textContent).toContain("busy");
    expect(status()).toBe("Failed");
    delete store.failures.note_save;
    click("Retry");
    await waitFor(() => expect(status()).toBe("Saved"));
    expect(store.notes[0]?.body).toBe("while locked");
  });

  it("text that could not be saved is recovered on the next launch", async () => {
    const { box } = await pinFirstDifference();
    await waitFor(() => expect(store.session).toMatchObject({ inspector_open: true }));
    const noteId = store.notes[0]?.id ?? "";
    store.failures.note_save = { code: "db_failed", message: "database error: disk I/O error" };
    fireEvent.change(box, { target: { value: "unsaved thought" } });
    await screen.findByRole("alert", undefined, SAVED);
    expect(JSON.parse(localStorage.getItem(`branchdesk.draft.${noteId}`) ?? "{}")).toMatchObject({ body: "unsaved thought" });

    await restart();
    delete store.failures.note_save;
    const restored = await screen.findByRole<HTMLTextAreaElement>("textbox", { name: "Note" });
    expect(restored.value).toBe("unsaved thought");
    expect(screen.getByText(/Recovered text that had not been saved/)).toBeTruthy();
    await waitFor(() => expect(store.notes[0]?.body).toBe("unsaved thought"), SAVED);
    expect(status()).toBe("Saved");
    expect(localStorage.getItem(`branchdesk.draft.${noteId}`)).toBeNull();
  });

  it("an edit saved elsewhere is never overwritten silently", async () => {
    const { box } = await pinFirstDifference();
    fireEvent.change(box, { target: { value: "mine v1" } });
    await waitFor(() => expect(status()).toBe("Saved"), SAVED);
    store.editElsewhere(store.notes[0]?.id ?? "", "theirs");
    fireEvent.change(box, { target: { value: "mine v2" } });
    const alert = await screen.findByRole("alert", undefined, SAVED);
    expect(alert.textContent).toContain("changed elsewhere");
    expect(alert.textContent).toContain("theirs");
    expect(store.notes[0]?.body).toBe("theirs");
    click("Keep my text");
    await waitFor(() => expect(store.notes[0]?.body).toBe("mine v2"));
    expect(status()).toBe("Saved");

    store.editElsewhere(store.notes[0]?.id ?? "", "theirs again");
    fireEvent.change(box, { target: { value: "mine v3" } });
    await screen.findByRole("alert", undefined, SAVED);
    click("Use the saved version");
    expect(box.value).toBe("theirs again");
    expect(status()).toBe("Saved");
    expect(store.notes[0]?.body).toBe("theirs again");
  });

  it("closing the window saves a pending edit first, then lets it close", async () => {
    const { box } = await pinFirstDifference();
    fireEvent.change(box, { target: { value: "typed just before closing" } });
    expect(closeHandlers.size).toBe(1);
    await act(async () => {
      for (const h of closeHandlers) h();
    });
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("window_close_ready"));
    const calls = invoke.mock.calls.map((c) => c[0] as string);
    expect(calls.lastIndexOf("note_save")).toBeLessThan(calls.indexOf("window_close_ready"));
    expect(calls.lastIndexOf("session_save")).toBeLessThan(calls.indexOf("window_close_ready"));
    expect(store.notes[0]?.body).toBe("typed just before closing");
  });

  it("Notes shows the pinned snapshot, searches the workspace and opens the row", async () => {
    const { box } = await pinFirstDifference();
    fireEvent.change(box, { target: { value: "Optimistic row local_7f3a survives the merge" } });
    await waitFor(() => expect(status()).toBe("Saved"), SAVED);
    click("Notes");
    const list = await screen.findByRole("list", { name: "Notes in this investigation" });
    expect(within(list).getByText("refresh_transactions cache.merge")).toBeTruthy();
    expect(within(list).getByText(/after_count 2 → 3/)).toBeTruthy();

    fireEvent.change(screen.getByRole("searchbox", { name: /Search notes and pins/ }), { target: { value: "LOCAL_7F3A" } });
    const results = await screen.findByRole("region", { name: "Search results" });
    fireEvent.click(await within(results).findByRole("button", { name: /cache\.merge/ }));
    const inspector = await screen.findByRole("complementary", { name: "Row details" });
    expect(within(inspector).getByText("cache.merge")).toBeTruthy();
    expect(within(inspector).getByRole<HTMLTextAreaElement>("textbox", { name: "Note" }).value).toContain("local_7f3a");
  });

  it("creates, renames and validates investigations; notes work without runs", async () => {
    routeIpc();
    render(<App />);
    // the welcome window's New investigation opens the workspace on it
    fireEvent.click(await screen.findByRole("button", { name: "New investigation" }));
    const input = await screen.findByRole("textbox", { name: "Investigation title" });
    fireEvent.change(input, { target: { value: "Login loops on resume" } });
    click("Save title");
    expect(await screen.findByRole("button", { name: "Login loops on resume" })).toBeTruthy();
    expect(store.investigations[0]?.title).toBe("Login loops on resume");
    expect(await screen.findByText("No notes yet")).toBeTruthy();

    click("Rename Login loops on resume");
    fireEvent.change(screen.getByRole("textbox", { name: "Investigation title" }), { target: { value: "   " } });
    click("Save title");
    expect((await screen.findByRole("alert")).textContent).toContain("cannot be empty");
    click("Cancel");

    click("New note");
    const note = await screen.findByRole("textbox", { name: "Note" });
    fireEvent.change(note, { target: { value: "check token refresh" } });
    await waitFor(() => expect(store.notes[0]?.body).toBe("check token refresh"), SAVED);
    click("Compare");
    expect(await screen.findByText("No runs in this investigation yet")).toBeTruthy();
  });

  it("without a store the sample still works and says why notes are off", async () => {
    routeIpc({
      workspace_open: () =>
        Promise.reject({
          code: "store_unavailable",
          message: "notes and investigations are unavailable: the database was created by a newer Branch Desk",
        }),
    });
    render(<App />);
    expect((await screen.findByRole("alert")).textContent).toContain("newer Branch Desk");
    await openSample();
    await screen.findByRole("listbox");
    click("Jump to first difference");
    const inspector = await screen.findByRole("complementary", { name: "Row details" });
    expect(within(inspector).getByText(/Notes are unavailable/)).toBeTruthy();
    expect(within(inspector).queryByRole("button", { name: "Pin and add note" })).toBeNull();
  });
});

describe("Git context", () => {
  const SAVED = { timeout: 3000 };

  function runItem(label: RegExp) {
    const list = screen.getByRole("list", { name: "Runs" });
    const item = within(list)
      .getAllByRole("listitem")
      .find((li) => label.test(li.querySelector(".git-run-label")?.textContent ?? ""));
    if (!item) throw new Error(`no run ${String(label)}`);
    return item;
  }

  async function openGitView() {
    routeIpc();
    render(<App />);
    await openSample();
    await screen.findByRole("listbox");
    click("Git");
    return screen.findByRole("heading", { name: "Git context" });
  }

  it("gate: record Git state per run, pin a hunk with a note, switch branch, the old diff stays readable after restart", async () => {
    await openGitView();
    await screen.findByRole("heading", { name: "Link this workspace to its Git repository" });
    expect(screen.getByText(/It only reads the repository/)).toBeTruthy();
    click("Choose repository…");
    await screen.findByText("acme-ledger", { selector: ".repo-name" });
    expect(store.workspace.root_path).toBe("/Users/fixture/acme-ledger");

    // baseline run: main with staged and unstaged changes
    fireEvent.click(within(runItem(/^Good$/)).getByRole("button", { name: "Record current Git state" }));
    const head = await screen.findByRole("heading", { name: "main @ a43eb5e" });
    const article = head.closest("article") as HTMLElement;
    expect(within(article).getByRole("region", { name: "Staged changes" }).textContent).toContain("src/sync.ts");
    const unstaged = within(article).getByRole("region", { name: "Unstaged changes" });
    expect(unstaged.textContent).toContain("+  return dedupe([...a, ...b]);");
    fireEvent.click(within(unstaged).getByRole("button", { name: "Pin hunk" }));
    const box = await within(unstaged).findByRole<HTMLTextAreaElement>("textbox", { name: "Note on src/cache.ts hunk 1" });
    expect(document.activeElement).toBe(box);
    expect(store.evidence[0]).toMatchObject({ kind: "git_hunk", title: "src/cache.ts @@ -1,3 +1,3 @@" });
    fireEvent.change(box, { target: { value: "dedupe was uncommitted when the good run was recorded" } });
    await waitFor(() => expect(within(unstaged).getByTestId("save-status").textContent).toBe("Saved"), SAVED);

    // the user switches branch and commits; the candidate run records that
    store.nextGitState = 1;
    fireEvent.click(within(runItem(/^Bad$/)).getByRole("button", { name: "Record current Git state" }));
    await screen.findByRole("heading", { name: "fix/dedupe-merge @ 5f8fd8a" });

    // Compare shows both sides with committed and uncommitted context
    click("Compare");
    const strip = await screen.findByRole("region", { name: "Git context" });
    await waitFor(() => expect(strip.textContent).toContain("1 commit only in candidate: “Dedupe merged rows by id” · 1 file differs"));
    expect(strip.textContent).toMatch(/main @ a43eb5e\s*→\s*fix\/dedupe-merge @ 5f8fd8a/);
    expect(within(strip).getByTitle("Baseline: 1 staged, 1 unstaged")).toBeTruthy();
    expect(strip.textContent).toContain("2 uncommitted paths differ: src/cache.ts, src/sync.ts");

    // after a restart, Notes still shows the diff as it was on main
    await waitFor(() => expect(store.session).toMatchObject({ view: "compare" }));
    cleanup();
    closeHandlers.clear();
    render(<App />);
    await continueLast();
    await screen.findByRole("listbox");
    click("Notes");
    const card = (await screen.findByRole("textbox", { name: /Note on src\/cache.ts @@/ })).closest("li") as HTMLElement;
    expect(card.textContent).toContain("main @ a43eb5e, unstaged");
    expect(card.textContent).toContain("+  return dedupe([...a, ...b]);");
    expect(card.textContent).not.toContain("new Set");
    expect(within(card).getByRole<HTMLTextAreaElement>("textbox").value).toBe(
      "dedupe was uncommitted when the good run was recorded",
    );

    // and the Git view still marks the hunk as pinned on the baseline snapshot
    click("Git");
    fireEvent.click(await screen.findByRole("button", { name: /^Good main @ a43eb5e/ }));
    await screen.findByRole("heading", { name: "main @ a43eb5e" });
    expect(screen.getByText(/^Pinned /, { selector: ".pinned-line" })).toBeTruthy();
  });

  it("explains errors and runs without context, and restores the Git view", async () => {
    await openGitView();
    click("Choose repository…");
    await screen.findByText("acme-ledger", { selector: ".repo-name" });
    expect(screen.getByRole("heading", { name: "No Git context for this run" })).toBeTruthy();

    store.failures.run_capture_git = { code: "git_timeout", message: "`git status` did not finish within 10 s" };
    fireEvent.click(within(runItem(/^Good$/)).getByRole("button", { name: "Record current Git state" }));
    expect((await screen.findByRole("alert")).textContent).toContain("did not finish within 10 s");
    delete store.failures.run_capture_git;

    await waitFor(() => expect(store.session).toMatchObject({ view: "git" }));
    cleanup();
    closeHandlers.clear();
    render(<App />);
    await continueLast();
    expect(await screen.findByRole("heading", { name: "Git context" })).toBeTruthy();

    click("Compare");
    const strip = await screen.findByRole("region", { name: "Git context" }).catch(() => null);
    // no snapshots yet: a short hint instead of the two-sided strip
    expect(strip).toBeNull();
    expect(await screen.findByText("These runs have no Git context.")).toBeTruthy();
  });
});

describe("Live capture", () => {
  async function openLive() {
    routeIpc();
    render(<App />);
    await openSample();
    await screen.findByRole("listbox");
    click("Live");
    return screen.findByRole("heading", { name: "Live capture" });
  }

  const lines = () => Number(screen.getByRole("log", { name: "Captured lines" }).getAttribute("data-lines"));

  it("gate: lines arrive in batches, pausing the view keeps capturing, stop keeps the recorded run", async () => {
    const { liveMetrics } = await import("./features/capture/metrics");
    store.workspace.root_path = "/Users/fixture/acme-ledger"; // Git view lists runs once a repo is set
    await openLive();
    expect(screen.getByRole("heading", { name: "Watch a source as it runs" })).toBeTruthy();
    liveMetrics.reset();
    click("Start capture");
    expect(await screen.findByText("Capturing")).toBeTruthy();
    await waitFor(() => expect(lines()).toBeGreaterThanOrEqual(200), { timeout: 3000 });
    // one commit per poll batch, never one per line
    expect(liveMetrics.commits).toBeLessThan(liveMetrics.lines / 10);
    expect(screen.getByTestId("live-counters").textContent).toMatch(/Received \d/);
    expect(screen.getByText(/^Recording to disk:/)).toBeTruthy();

    click("Pause view");
    const before = store.captures[0]?.items.length ?? 0;
    await waitFor(() => expect(screen.getByText(/View paused, capture continues: [\d,]+ new lines/)).toBeTruthy(), {
      timeout: 3000,
    });
    expect(store.captures[0]?.items.length ?? 0).toBeGreaterThan(before);
    click("Follow live");
    expect(screen.getByRole("button", { name: "Pause view" })).toBeTruthy();

    click("Stop capture");
    expect(await screen.findByText("Stopped")).toBeTruthy();
    expect(await screen.findByText(/^Recorded [\d,]+ lines/)).toBeTruthy();
    const run = store.runs.find((r) => r.label.startsWith("Live:"));
    expect(run?.persistence).toBe("recorded");
    // the investigation now lists the run (e.g. in Git)
    click("Git");
    expect(await screen.findByText("Live: Synthetic, 500 lines/s")).toBeTruthy();
  });

  it("opening another investigation stops its captures", async () => {
    await openLive();
    click("Start capture");
    await screen.findByText("Capturing");
    click("New");
    await waitFor(() => expect(store.captures[0]?.info.state.status).toBe("stopped"));
  });

  it("says in words what is unusual: gaps, malformed lines, disk full", async () => {
    store.recordingStatus = "disk_full";
    store.linesPerPoll = 0;
    await openLive();
    click("Start capture");
    await screen.findByText("Capturing");
    const cap = store.captures[0];
    if (!cap) throw new Error("no capture");
    const golden = (await import("../src-tauri/tests/golden/capture_poll.v1.json")).default as { items: object[] };
    cap.items.push(...golden.items.map((i, k) => ({ ...(i as object), seq: k + 1, at_ms: Date.now() }) as never));
    cap.perPoll = 1; // next poll also updates the recording status
    expect(await screen.findByText(/^Disk full: the recording stopped/)).toBeTruthy();
    expect(await screen.findByText("no line end")).toBeTruthy();
    expect(screen.getByText("⚠ Gap")).toBeTruthy();
    const log = screen.getByRole("log", { name: "Captured lines" });
    expect(log.textContent).toContain("plain line with token=[REDACTED]");
    const [row] = within(log).getAllByText(/"request_id":"req_1"/);
    if (!row) throw new Error("no event row");
    fireEvent.click(row);
    expect(within(screen.getByRole("region", { name: "Selected line" })).getByText(/, request req_1/)).toBeTruthy();
  });

  it("a running capture is shown again after switching views and after a restart", async () => {
    await openLive();
    click("Start capture");
    await screen.findByText("Capturing");
    click("Notes");
    await screen.findByRole("heading", { name: "Notes" });
    click("Live");
    expect(await screen.findByText("Capturing")).toBeTruthy();
    await waitFor(() => expect(lines()).toBeGreaterThan(0), { timeout: 3000 });

    await waitFor(() => expect(store.session).toMatchObject({ view: "live" }));
    cleanup();
    closeHandlers.clear();
    render(<App />);
    await continueLast();
    expect(await screen.findByText("Capturing")).toBeTruthy();
  });
});

describe("Android capture", () => {
  async function openAndroid() {
    routeIpc();
    render(<App />);
    await openSample();
    await screen.findByRole("listbox");
    click("Live");
    await screen.findByRole("heading", { name: "Live capture" });
    const source = screen.getByRole("combobox", { name: "Source" });
    fireEvent.change(source, { target: { value: "android" } });
    return screen.findByRole("group", { name: "Device" });
  }

  it("gate: lists devices with their state, picks one of two with the same model, shows its app's lines", async () => {
    const devices = await openAndroid();
    expect(screen.getByText(/adb 1\.0\.41 \(36\.0\.0\)/)).toBeTruthy();
    expect(screen.getByText("(found via Android Studio default SDK)")).toBeTruthy();
    const radios = within(devices).getAllByRole("radio");
    expect(radios.map((r) => (r as HTMLInputElement).value)).toEqual(["emulator-5554", "emulator-5556", "R58M40ABCDE"]);
    // the unauthorized device cannot be chosen, and says what to do
    expect((radios[2] as HTMLInputElement).disabled).toBe(true);
    expect(within(devices).getByText(/accept the USB debugging prompt/)).toBeTruthy();
    // two usable devices: nothing is chosen for the user, Start waits
    expect((screen.getByRole("button", { name: "Start capture" }) as HTMLButtonElement).disabled).toBe(true);
    fireEvent.click(within(devices).getByLabelText(/Pixel_B \(emulator-5556\)/));
    const app = await screen.findByRole("combobox", { name: "App" });
    await waitFor(() => expect(within(app).getByRole("option", { name: "com.example.ledger (running, pid 5100)" })).toBeTruthy());
    fireEvent.change(app, { target: { value: "com.example.ledger" } });
    expect(screen.getByText("Follows the app across restarts")).toBeTruthy();

    click("Start capture");
    expect(await screen.findByText("Capturing")).toBeTruthy();
    expect(screen.getByText(/Pixel_B \(emulator-5556\) · com\.example\.ledger, generation 1/)).toBeTruthy();
    expect(store.captures[0]?.android?.serial).toBe("emulator-5556");
    const log = screen.getByRole("log", { name: "Captured lines" });
    await waitFor(() => expect(within(log).getAllByText("ReactNativeJS").length).toBeGreaterThan(0));
    expect(within(log).getAllByTitle("Info").length).toBeGreaterThan(0);
    // the picker is hidden while capturing
    expect(screen.queryByRole("group", { name: "Device" })).toBeNull();
  });

  it("pins a range of lines with a note, and finds a request", async () => {
    store.linesPerPoll = 5;
    await openAndroid();
    fireEvent.click(screen.getByLabelText(/Pixel_B \(emulator-5556\)/));
    click("Start capture");
    await screen.findByText("Capturing");
    const log = screen.getByRole("log", { name: "Captured lines" });
    await waitFor(() => expect(Number(log.getAttribute("data-lines"))).toBeGreaterThanOrEqual(5));
    click("Pause view");
    fireEvent.click(within(log).getByText(/#1$/));
    fireEvent.click(within(log).getByText(/#3$/), { shiftKey: true });
    const detail = screen.getByRole("region", { name: "Selected line" });
    expect(within(detail).getByText("3 lines selected (1–3).")).toBeTruthy();
    fireEvent.click(within(detail).getByRole("button", { name: "Pin 3 lines" }));
    expect(await within(detail).findByText(/^Pinned: 3 lines from Pixel_B/)).toBeTruthy();
    const ev = store.evidence.find((e) => e.kind === "log_lines");
    expect((ev?.snapshot as { lines: unknown[] }).lines).toHaveLength(3);

    fireEvent.click(within(log).getByText(/#2$/));
    fireEvent.click(within(screen.getByRole("region", { name: "Selected line" })).getByRole("button", { name: "Show request req_2" }));
    expect(await screen.findByText(/: 1 line in the buffer\./)).toBeTruthy();
    expect(log.getAttribute("data-lines")).toBe("1");
    click("Show all lines");
    expect(Number(log.getAttribute("data-lines"))).toBeGreaterThan(1);

    // the pin is in Notes, as captured
    click("Stop capture");
    await screen.findByText("Stopped");
    click("Notes");
    expect((await screen.findAllByText(/3 lines from Pixel_B/)).length).toBeGreaterThan(0);
    expect(screen.getAllByText(/I ReactNativeJS \(pid 5100\)/).length).toBeGreaterThan(0);
  });

  it("says when adb is missing, and what to do", async () => {
    store.android = {
      ...store.android,
      adb: null,
      devices: [],
      adb_problem: {
        code: "adb_not_found",
        message: "adb was not found (looked in /usr/local/bin/adb). Install Android platform-tools or choose the adb binary.",
      },
    };
    await openAndroidWithoutDevices();
    expect(await screen.findByText(/adb was not found/)).toBeTruthy();
    expect(screen.getByRole("button", { name: "Choose adb…" })).toBeTruthy();
    expect((screen.getByRole("button", { name: "Start capture" }) as HTMLButtonElement).disabled).toBe(true);

    async function openAndroidWithoutDevices() {
      routeIpc();
      render(<App />);
      await openSample();
      await screen.findByRole("listbox");
      click("Live");
      await screen.findByRole("heading", { name: "Live capture" });
      fireEvent.change(screen.getByRole("combobox", { name: "Source" }), { target: { value: "android" } });
    }
  });

  it("shows the wait for an unplugged device in words", async () => {
    await openAndroid();
    fireEvent.click(screen.getByLabelText(/Pixel_A \(emulator-5554\)/));
    click("Start capture");
    await screen.findByText("Capturing");
    const cap = store.captures[0];
    if (!cap) throw new Error("no capture");
    cap.perPoll = 0;
    cap.info = { ...cap.info, state: { status: "reconnecting", attempt: 1, waiting: "emulator-5554 is not connected." } };
    expect(await screen.findByText("Waiting: emulator-5554 is not connected.")).toBeTruthy();
    // the rest of the workspace stays usable meanwhile
    click("Notes");
    expect(await screen.findByRole("heading", { name: "Notes" })).toBeTruthy();
  });
});

describe("Backend and HTTP", () => {
  async function openLive() {
    routeIpc();
    render(<App />);
    await openSample();
    await screen.findByRole("listbox");
    click("Live");
    await screen.findByRole("heading", { name: "Live capture" });
  }

  function chooseSource(value: string) {
    fireEvent.change(screen.getByRole("combobox", { name: "Source" }), { target: { value } });
  }

  it("gate: a mobile request leads to its own backend line", async () => {
    store.linesPerPoll = 6;
    await openLive();
    // backend: a log file chosen with the (native) picker
    chooseSource("backend");
    click("Add log file…");
    expect(await screen.findByText("/Users/fixture/api/logs/api.jsonl")).toBeTruthy();
    click("Start capture");
    expect(await screen.findByText(/api\.jsonl, generation 1/)).toBeTruthy();
    const log = screen.getByRole("log", { name: "Captured lines" });
    await waitFor(() => expect(Number(log.getAttribute("data-lines"))).toBeGreaterThanOrEqual(6));

    // mobile: a second capture while the backend one runs
    click("New capture");
    chooseSource("android");
    fireEvent.click(await screen.findByLabelText(/Pixel_B \(emulator-5556\)/));
    click("Start capture");
    expect(await screen.findByText(/Pixel_B \(emulator-5556\) · all processes, generation 1/)).toBeTruthy();
    expect(screen.getByRole("navigation", { name: "Other captures of this investigation" }).textContent).toContain("api.jsonl (capturing)");
    await waitFor(() => expect(Number(log.getAttribute("data-lines"))).toBeGreaterThanOrEqual(6));
    click("Pause view");
    fireEvent.click(within(log).getByText(/#3$/));
    click("Find in all sources");
    const panel = await screen.findByRole("region", { name: "Request req_3 in all sources" });
    const mobile = within(panel).getByRole("region", { name: "Mobile: Pixel_B (emulator-5556) · all processes" });
    const backend = within(panel).getByRole("region", { name: "Backend: api.jsonl" });
    expect(within(mobile).getAllByRole("listitem")).toHaveLength(1);
    expect(within(backend).getAllByRole("listitem")).toHaveLength(1);
    expect(within(backend).getByText(/"request_id":"req_1"/).textContent).toContain("#3");
    expect(within(panel).queryByText(/That is a guess/)).toBeNull();
  });

  it("only offers a hand-made link when the backend line has no shared id", async () => {
    store.linesPerPoll = 4;
    await openLive();
    chooseSource("backend");
    click("Add log file…");
    await screen.findByText("/Users/fixture/api/logs/api.jsonl");
    click("Start capture");
    await screen.findByText(/api\.jsonl, generation 1/);
    const log = screen.getByRole("log", { name: "Captured lines" });
    await waitFor(() => expect(Number(log.getAttribute("data-lines"))).toBeGreaterThanOrEqual(4));
    // the backend logged without ids
    const back = store.captures[0];
    if (!back) throw new Error("no backend capture");
    back.items = back.items.map((i) => {
      const copy = { ...i, text: `backend line ${i.seq} without id` };
      delete copy.request_id;
      return copy;
    });
    click("New capture");
    chooseSource("android");
    fireEvent.click(await screen.findByLabelText(/Pixel_B \(emulator-5556\)/));
    click("Start capture");
    await screen.findByText(/Pixel_B \(emulator-5556\) · all processes, generation 1/);
    await waitFor(() => expect(Number(log.getAttribute("data-lines"))).toBeGreaterThanOrEqual(3));
    click("Pause view");
    fireEvent.click(within(log).getByText(/#2$/));
    click("Find in all sources");
    const panel = await screen.findByRole("region", { name: "Request req_2 in all sources" });
    expect(within(panel).getByText(/No backend line carries req_2\. .* That is a guess, not a match/)).toBeTruthy();
    const [linkBtn] = within(panel).getAllByRole("button", { name: "Link by hand" });
    if (!linkBtn) throw new Error("no link button");
    fireEvent.click(linkBtn);
    expect(await within(panel).findByText(/^Pinned: Linked by hand: .*no shared id/)).toBeTruthy();
    expect(store.evidence.some((e) => e.kind === "manual_link")).toBe(true);
  });

  it("sends a saved request once, asks before sending a POST again, keeps secrets out of view", async () => {
    routeIpc();
    render(<App />);
    await openSample();
    await screen.findByRole("listbox");
    click("HTTP");
    await screen.findByRole("heading", { name: "HTTP requests" });
    // variables: the secret only says it is set
    // the page loads on first use, then its variables: wait for them
    const vars = await screen.findByRole("complementary", { name: "Variables for local" });
    expect(((await within(vars).findByLabelText("Variable 2 secret value")) as HTMLInputElement).placeholder).toBe("stored in Keychain");
    expect((within(vars).getByLabelText("Variable 2 secret value") as HTMLInputElement).value).toBe("");

    fireEvent.change(screen.getByRole("combobox", { name: "Method" }), { target: { value: "POST" } });
    fireEvent.change(screen.getByRole("textbox", { name: "URL" }), { target: { value: "{{base_url}}/tx/refresh" } });
    click("Add header");
    fireEvent.change(screen.getByLabelText("Header 1 name"), { target: { value: "Authorization" } });
    fireEvent.change(screen.getByLabelText("Header 1 value"), { target: { value: "Bearer {{token}}" } });
    click("Send");
    const result = await screen.findByRole("region", { name: "Response" });
    expect(within(result).getByText("200 in 12 ms")).toBeTruthy();
    expect(within(result).getByText(/"access_token": "\[REDACTED\]"/)).toBeTruthy();
    expect(store.exchanges).toHaveLength(1);

    click("Send");
    expect(await screen.findByText(/This POST was sent before\. Sending it again may repeat its effect/)).toBeTruthy();
    expect(store.exchanges).toHaveLength(1);
    click("Don’t send");
    click("Send");
    await screen.findByText(/This POST was sent before/);
    click("Send again anyway");
    await waitFor(() => expect(store.exchanges).toHaveLength(2));
    const history = await screen.findByRole("region", { name: "Sent before" });
    expect(within(history).getAllByRole("listitem")).toHaveLength(2);
    expect(store.exchanges[0]?.correlation_id).not.toBe(store.exchanges[1]?.correlation_id);

    // a broken JSON answer is described, not hidden
    store.httpStatus = 500;
    click("Send");
    await screen.findByText(/This POST was sent before/);
    click("Send again anyway");
    expect(await screen.findByText(/The response says JSON but is not valid JSON \(line 1, column 8: ends too early\)/)).toBeTruthy();

    // hidden fields
    fireEvent.change(screen.getByRole("textbox", { name: "Also hide these fields" }), { target: { value: "ssn, card_number" } });
    click("Save hidden fields");
    expect(await screen.findByText("Hidden fields saved (2).")).toBeTruthy();
    expect(store.redactFields).toEqual(["ssn", "card_number"]);
    // chips: one per field; ✕ removes one, Enter adds one, a bad name is refused and kept in the field
    click("Remove ssn");
    const tagField = screen.getByRole("textbox", { name: "Also hide these fields" });
    fireEvent.change(tagField, { target: { value: "iban" } });
    fireEvent.keyDown(tagField, { key: "Enter" });
    fireEvent.change(tagField, { target: { value: "bad/name" } });
    fireEvent.keyDown(tagField, { key: "Enter" });
    expect(await screen.findByText(/“bad\/name” is not a field name/)).toBeTruthy();
    expect((tagField as HTMLInputElement).value).toBe("bad/name");
    click("Save hidden fields");
    await waitFor(() => expect(store.redactFields).toEqual(["card_number", "iban"]));
  });
});

describe("iOS Simulator", () => {
  async function openLiveIos() {
    routeIpc();
    render(<App />);
    await openSample();
    await screen.findByRole("listbox");
    click("Live");
    await screen.findByRole("heading", { name: "Live capture" });
    fireEvent.change(screen.getByRole("combobox", { name: "Source" }), { target: { value: "ios" } });
    return screen.findByRole("group", { name: "Simulator" });
  }

  it("lists simulators with repeated names apart, refuses ones not booted, captures one process", async () => {
    const list = await openLiveIos();
    expect(screen.getByText(/iOS Simulator only/)).toBeTruthy();
    const radios = within(list).getAllByRole("radio") as HTMLInputElement[];
    expect(radios.map((r) => r.value)).toHaveLength(3);
    expect(within(list).getByText("iPad mini (A17 Pro) · iOS 26.4 (C91BAD30)")).toBeTruthy();
    expect(within(list).getByText("iPad mini (A17 Pro) · iOS 18.1 (B4E149F7)")).toBeTruthy();
    expect(radios[2]?.disabled).toBe(true);
    expect(within(list).getByText(/xcrun simctl boot B4E149F7/)).toBeTruthy();
    expect((screen.getByRole("button", { name: "Start capture" }) as HTMLButtonElement).disabled).toBe(true);
    fireEvent.click(within(list).getByLabelText(/iPhone 17 Pro · iOS 26\.4/));
    const proc = await screen.findByRole("combobox", { name: "Process" });
    await waitFor(() => expect(within(proc).getByRole("option", { name: "Ledger (com.example.ledger, pid 7100)" })).toBeTruthy());
    fireEvent.change(proc, { target: { value: "Ledger" } });
    click("Start capture");
    expect(await screen.findByText(/iPhone 17 Pro · iOS 26\.4 \(EB89737D\) · Ledger, generation 1/)).toBeTruthy();
    const log = screen.getByRole("log", { name: "Captured lines" });
    await waitFor(() => expect(within(log).getAllByText("ReactNativeJS").length).toBeGreaterThan(0));
  });

  it("says how to fix a missing Xcode and keeps the rest usable", async () => {
    store.ios = {
      dto_version: 1,
      xcode: null,
      problem: { code: "xcode_missing", message: "Only the Command Line Tools are selected; the iOS Simulator needs Xcode. Install Xcode from the App Store…" },
      devices: [],
      hint: null,
    };
    await openLiveIos().catch(() => undefined);
    expect(await screen.findByText(/the iOS Simulator needs Xcode/)).toBeTruthy();
    expect((screen.getByRole("button", { name: "Start capture" }) as HTMLButtonElement).disabled).toBe(true);
    fireEvent.change(screen.getByRole("combobox", { name: "Source" }), { target: { value: "steady" } });
    click("Start capture");
    expect(await screen.findByText("Capturing")).toBeTruthy();
  });

  it("opens a recorded iOS run and a recorded Android run in the same Compare screen", async () => {
    store.linesPerPoll = 5;
    const list = await openLiveIos();
    fireEvent.click(within(list).getByLabelText(/iPhone 17 Pro · iOS 26\.4/));
    click("Start capture");
    await screen.findByText(/iPhone 17 Pro · iOS 26\.4 \(EB89737D\) · all processes, generation 1/);
    click("Stop capture");
    await screen.findByText("Stopped");
    fireEvent.change(screen.getByRole("combobox", { name: "Source" }), { target: { value: "android" } });
    fireEvent.click(await screen.findByLabelText(/Pixel_B \(emulator-5556\)/));
    click("Start capture");
    await screen.findByText(/Pixel_B \(emulator-5556\) · all processes, generation 1/);
    click("Stop capture");
    // the second stop records its run asynchronously; allow for a loaded machine (full suite, CI)
    await waitFor(() => expect(store.runs.filter((r) => r.persistence === "recorded" && r.origin.kind === "capture")).toHaveLength(2), {
      timeout: 5000,
    });
    click("Runs");
    const section = await screen.findByRole("region", { name: "Recorded live runs" });
    expect(within(section).getAllByText(/iOS Simulator/).length).toBeGreaterThan(0);
    expect(within(section).getAllByText(/Android/).length).toBeGreaterThan(0);
    click("Compare these runs");
    expect(await screen.findByText(/Recorded live runs\./)).toBeTruthy();
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("compare_recorded_runs", expect.objectContaining({})));
    expect(await screen.findByRole("listbox")).toBeTruthy();
    click("Back to the sample comparison");
    await waitFor(() => expect(screen.queryByText(/Recorded live runs\./)).toBeNull());
  });
});

describe("Importing run files", () => {
  it("imports two run files, compares them, and reports a file it cannot read", async () => {
    routeIpc();
    render(<App />);
    await openSample();
    await screen.findByRole("listbox");
    click("Runs");
    let section = await screen.findByRole("region", { name: "Recorded live runs" });
    store.importQueue = [null, "broken", "good", "bad"];
    fireEvent.click(within(section).getByRole("button", { name: "Import a run file…" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("import_run_file", expect.objectContaining({})));
    expect(screen.queryByRole("alert")).toBeNull(); // cancelled: nothing to say
    fireEvent.click(within(section).getByRole("button", { name: "Import a run file…" }));
    expect((await within(section).findByRole("alert")).textContent).toMatch(/no event in broken\.jsonl could be read/);
    fireEvent.click(within(section).getByRole("button", { name: "Import a run file…" }));
    expect((await within(section).findByRole("status")).textContent).toMatch(/Imported: good: 16 events from mobile\.app \(10\), backend\.api \(6\)/);
    section = screen.getByRole("region", { name: "Recorded live runs" });
    fireEvent.click(within(section).getByRole("button", { name: "Import a run file…" }));
    await waitFor(() => expect(within(section).getByRole("status").textContent).toMatch(/Imported: bad/));
    expect(within(section).getAllByRole("listitem").filter((li) => /imported file, mobile\.app \+ backend\.api · 16 events/.test(li.textContent ?? ""))).toHaveLength(2);
    expect((within(section).getByRole("combobox", { name: "Baseline" }) as HTMLSelectElement).selectedOptions[0]?.textContent).toMatch(/Imported: good/);
    expect((within(section).getByRole("combobox", { name: "Candidate" }) as HTMLSelectElement).selectedOptions[0]?.textContent).toMatch(/Imported: bad/);
    click("Compare these runs");
    expect(await screen.findByText(/Recorded live runs\./)).toBeTruthy();
    const [good, bad] = store.runs.filter((r) => r.origin.kind === "import");
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("compare_recorded_runs", { baselineRunId: good?.id, candidateRunId: bad?.id }));
  });
});

describe("Live view switching", () => {
  /** Regression (stage 10, seen as a smoke flake since stage 09): a poll of
   * the capture shown before answered after `setInfo(new capture)` but
   * before React re-rendered, so its cleanup had not run yet and it switched
   * the view back to the old capture. */
  it("a late poll of the previous capture does not switch the view back", async () => {
    let gate: (() => void) | null = null;
    let opened: Promise<void> = new Promise(() => undefined);
    let holdPolls = false;
    routeIpc({
      capture_start: async (args) => {
        const r = store.handle("capture_start", args);
        if (!r.handled) throw new Error("capture_start not handled");
        gate?.();
        return r.value;
      },
      capture_poll: async (args) => {
        const r = store.handle("capture_poll", args);
        if (!r.handled) throw new Error("capture_poll not handled");
        if (holdPolls && args.captureId === store.captures[0]?.info.id) {
          await opened;
          // answer a few microtasks after the start answered, before React commits
          for (let k = 0; k < 8; k++) await Promise.resolve();
        }
        return r.value;
      },
    });
    render(<App />);
    await openSample();
    await screen.findByRole("listbox");
    click("Live");
    await screen.findByRole("heading", { name: "Live capture" });
    click("Start capture");
    await screen.findByText(/Synthetic, 500 lines\/s, generation 1/);
    opened = new Promise<void>((res) => (gate = res));
    holdPolls = true;
    await new Promise((res) => setTimeout(res, 250)); // a poll of the first capture is now waiting
    click("New capture");
    fireEvent.change(screen.getByRole("combobox", { name: "Source" }), { target: { value: "faults" } });
    click("Start capture");
    await new Promise((res) => setTimeout(res, 400));
    expect(screen.getByText(/Synthetic with faults, generation 1/)).toBeTruthy();
    expect(screen.queryByText(/Synthetic, 500 lines\/s, generation 1/)).toBeNull();
  });
});

describe("Databases", () => {
  async function openDb() {
    routeIpc();
    render(<App />);
    await openSample();
    await screen.findByRole("listbox");
    click("Databases");
    return screen.findByRole("heading", { name: "Databases" });
  }

  it("gate: a request id from the run finds one DB record although the list showed two rows; pins it", async () => {
    await openDb();
    click("Add PostgreSQL");
    const conn = screen.getByRole("region", { name: "Connection" });
    fireEvent.change(within(conn).getByLabelText("Database"), { target: { value: "ledger" } });
    fireEvent.change(within(conn).getByLabelText("User"), { target: { value: "branchdesk_reader" } });
    fireEvent.change(within(conn).getByLabelText("Password"), { target: { value: "reader-not-a-real-password" } });
    click("Save connection");
    expect(await screen.findByText(/password in Keychain/)).toBeTruthy();
    expect(store.dbProfiles[0]?.has_password).toBe(true);
    expect(JSON.stringify(store.dbProfiles)).not.toContain("reader-not-a-real-password");
    click("Test connection");
    expect(await screen.findByText(/Connected: PostgreSQL 16\.15/)).toBeTruthy();
    expect(screen.getByText("transactions")).toBeTruthy();

    fireEvent.change(screen.getByRole("textbox", { name: "Query name" }), { target: { value: "Transaction of a request" } });
    fireEvent.change(screen.getByRole("textbox", { name: /SQL/ }), {
      target: { value: "SELECT t.* FROM payment_requests r JOIN transactions t ON t.id = r.transaction_id WHERE r.request_id = :request_id" },
    });
    fireEvent.change(screen.getByLabelText("Parameter 1 name"), { target: { value: "request_id" } });
    const fill = await screen.findByRole("combobox", { name: "Fill :request_id from a request id" });
    fireEvent.change(fill, { target: { value: "req_6c2d1a88" } });
    expect((screen.getByLabelText("Value of :request_id") as HTMLInputElement).value).toBe("req_6c2d1a88");
    expect(invoke).not.toHaveBeenCalledWith("db_run", expect.anything());
    click(/^Run on Ledger \(local\)/);
    const result = await screen.findByRole("region", { name: "Result" });
    expect(within(result).getByText("1 row")).toBeTruthy();
    expect(within(result).getByText("NULL")).toBeTruthy();
    expect(within(result).getByTitle("empty text, not NULL")).toBeTruthy();
    expect(within(result).getByText("125000.00")).toBeTruthy();
    expect(within(result).getByText(/6,614 characters, first 4,096 kept/)).toBeTruthy();
    expect(within(result).getByText("[REDACTED]")).toBeTruthy();
    fireEvent.click(within(result).getByLabelText("Row 1"));
    fireEvent.click(within(result).getByLabelText("Column receipt"));
    click("Pin 1 row × 6 columns");
    expect(await within(result).findByText(/^Pinned: 1 row × 6 columns from Transaction of a request \(local\)/)).toBeTruthy();
    const ev = store.evidence.find((e) => e.kind === "db_rows");
    expect((ev?.snapshot as { query: { params: { value: string }[] } }).query.params[0]?.value).toBe("req_6c2d1a88");
    click("Notes");
    expect(await screen.findByText(/:request_id = req_6c2d1a88/)).toBeTruthy();
  });

  it("explains failures and keeps a staging password off the wire", async () => {
    store.dbRunError = { code: "write_refused", message: "refused: queries run in a read-only transaction (cannot execute DELETE in a read-only transaction)" };
    await openDb();
    click("Add PostgreSQL");
    const conn = screen.getByRole("region", { name: "Connection" });
    fireEvent.change(within(conn).getByLabelText("Host"), { target: { value: "db.staging.example" } });
    fireEvent.change(within(conn).getByLabelText("Environment"), { target: { value: "staging" } });
    click("Save connection");
    expect(await screen.findByText(/use TLS \(verify-full\)/)).toBeTruthy();
    fireEvent.change(within(conn).getByLabelText("TLS"), { target: { value: "verify-full" } });
    click("Save connection");
    await waitFor(() => expect(store.dbProfiles).toHaveLength(1));
    fireEvent.change(screen.getByRole("textbox", { name: /SQL/ }), { target: { value: "DELETE FROM transactions WHERE client_ref = :client_ref" } });
    click(/^Run on /);
    expect(await screen.findByText(/cannot execute DELETE in a read-only transaction/)).toBeTruthy();
  });

  it("adds an SQLite file with the picker only", async () => {
    await openDb();
    click("Add SQLite file…");
    const details = await screen.findByRole("region", { name: "Connection details" });
    expect(details.textContent).toContain("/Users/fixture/data/ledger.sqlite (read only)");
    expect(within(details).getByLabelText("/Users/fixture/data/ledger.sqlite")).toBeTruthy();
  });
});

describe("Retest and Export", () => {
  async function openWithPin() {
    routeIpc();
    render(<App />);
    await openSample();
    await screen.findByRole("listbox");
    const inv = store.investigations[0];
    if (!inv) throw new Error("no investigation");
    const row = COMPARE.rows.find((r) => r.status === "changed");
    if (!row) throw new Error("no changed row");
    store.handle("pin_compare_row", {
      investigationId: inv.id,
      anchor: { sample_id: "foreground-duplicate-tx", baseline_run_id: "good", candidate_run_id: "bad", volatile_fields: null, baseline_index: row.baseline?.index ?? null, candidate_index: row.candidate?.index ?? null },
      noteBody: "Keeps local_7f3a. Authorization: Bearer eyJMARKED.jwt.sig\nDoes iOS keep it too?",
    });
    return inv.id;
  }

  it("drafts a playbook from pins, saves it, retests runs with three verdicts", async () => {
    await openWithPin();
    click("Retest");
    await screen.findByRole("heading", { name: "Retest" });
    click("New playbook from pins");
    expect(await screen.findByText(/Draft from 1 compare pin/)).toBeTruthy();
    expect(screen.getByText(/Save the playbook first/)).toBeTruthy();
    click("Save playbook");
    expect(await screen.findByText(/Saved Retest: .* \(revision 1\)/)).toBeTruthy();
    const side = screen.getByRole("complementary", { name: "Retest a run" });
    const runPick = within(side).getByRole("combobox");
    const optionFor = (kind: string) => store.runs.find((r) => (r.origin as { run_id?: string }).run_id === kind)?.id ?? "";

    fireEvent.change(runPick, { target: { value: optionFor("bad") } });
    click("Retest this run");
    const result = await screen.findByRole("region", { name: "Retest result" });
    expect(within(result).getAllByText("Fail").length).toBeGreaterThan(0);
    expect(within(result).getAllByText(/expected 2, got 3/).length).toBeGreaterThan(0);

    fireEvent.change(runPick, { target: { value: optionFor("good") } });
    click("Retest this run");
    await waitFor(() => expect(store.retests).toHaveLength(2));
    expect(store.retests[0]?.verdict).toBe("inconclusive");
    fireEvent.click(within(side).getByRole("checkbox", { name: /Also run the saved queries/ }));
    click("Retest this run");
    await waitFor(() => expect(store.retests[0]?.verdict).toBe("pass"));
    expect(invoke).toHaveBeenCalledWith("retest_run", expect.objectContaining({ runQueries: true }));
    expect(within(side).getByText("Earlier retests")).toBeTruthy();
  });

  it("previews the exact text, chooses fields, handles a cancelled save panel and keeps old exports as written", async () => {
    const invId = await openWithPin();
    const ev = store.evidence[0];
    if (!ev) throw new Error("no pin");
    const firstField = (ev.snapshot as { field_diffs: { path: string }[] }).field_diffs[0]?.path ?? "";
    click("Export");
    await screen.findByRole("heading", { name: "Export" });
    const preview = await screen.findByTestId("export-preview"); // shown once the catalog has loaded
    await waitFor(() => expect(preview.textContent).toContain("### refresh_transactions cache.merge"));
    expect(preview.textContent).toContain("- Does iOS keep it too?");
    expect(preview.textContent).not.toContain("eyJMARKED");
    expect(preview.textContent).toContain(`- ${firstField}`);

    const save = screen.getByRole("button", { name: "Save as Markdown…" }) as HTMLButtonElement;
    fireEvent.click(screen.getByRole("checkbox", { name: firstField }));
    expect(save.disabled).toBe(true);
    await waitFor(() => expect(save.disabled).toBe(false));
    expect(preview.textContent).not.toContain(`- ${firstField}\n`);

    store.saveQueue = [null];
    click("Save as Markdown…");
    expect(await screen.findByText(/Not saved: the save panel was closed/)).toBeTruthy();
    expect(store.exports).toHaveLength(0);

    click("Save as Markdown…");
    expect(await screen.findByText(/^Saved .*\.md to /)).toBeTruthy();
    expect(invoke).toHaveBeenCalledWith("export_save", expect.objectContaining({ previewed: expect.objectContaining({ sha256: expect.any(String) }) }));
    expect(store.exports).toHaveLength(1);
    const written = store.exports[0]?.markdown ?? "";
    expect(written).toBe(preview.textContent);

    // editing the note afterwards does not change what was exported
    const note = store.notes.find((n) => n.evidence_id === ev.id);
    if (!note) throw new Error("no note");
    store.editElsewhere(note.id, "Edited after the export.");
    expect(store.exports[0]?.markdown).toBe(written);
    // saving the stale preview is refused and the preview refreshes
    click("Save as Markdown…");
    expect(await screen.findByText(/changed since the preview/)).toBeTruthy();
    await waitFor(() => expect(preview.textContent).toContain("Edited after the export."));
    expect(store.exports).toHaveLength(1);
    expect(invId).toBeTruthy();
  });
});

describe("Desktop shell: menu bar, shortcuts, palette, panes", () => {
  const key = (k: string, extra: Partial<KeyboardEventInit> = {}) =>
    act(() => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: k, metaKey: true, bubbles: true, ...extra }));
    });

  it("⌘K opens the palette; typing filters, Return runs, Esc closes and gives focus back", async () => {
    await openSampleToCompare();
    const before = document.activeElement;
    key("k");
    const box = await screen.findByRole("combobox", { name: "Find an action" });
    expect(document.activeElement).toBe(box);
    const list = screen.getByRole("listbox", { name: "Actions" });
    expect(within(list).getAllByRole("option").length).toBeGreaterThanOrEqual(10);
    fireEvent.change(box, { target: { value: "go no" } });
    expect(within(list).getAllByRole("option").map((o) => o.textContent)).toEqual(["Go to Notes⌘3"]);
    fireEvent.keyDown(box, { key: "Enter" });
    expect(await screen.findByRole("heading", { name: "Notes" })).toBeTruthy();
    expect(screen.queryByRole("dialog", { name: "Actions" })).toBeNull();
    key("k");
    const again = await screen.findByRole("combobox", { name: "Find an action" });
    fireEvent.keyDown(again, { key: "Escape" });
    expect(screen.queryByRole("dialog", { name: "Actions" })).toBeNull();
    expect(before).toBeTruthy();
  });

  it("shows why an action cannot run, and does not run it", async () => {
    routeIpc();
    render(<App />);
    await screen.findAllByRole("button", { name: "Open sample" });
    menu("palette");
    const box = await screen.findByRole("combobox", { name: "Find an action" });
    fireEvent.change(box, { target: { value: "go retest" } });
    const opt = screen.getByRole("option", { name: /Go to Retest/ });
    expect(opt.getAttribute("aria-disabled")).toBe("true");
    expect(opt.textContent).toContain("open an investigation first");
    fireEvent.keyDown(box, { key: "Enter" });
    expect(screen.queryByRole("heading", { name: "Retest" })).toBeNull();
  });

  it("menu items and shortcuts reach the same action once, even when both arrive", async () => {
    await openSampleToCompare();
    key("2");
    expect(await screen.findByRole("heading", { name: "Runs in this sample" })).toBeTruthy();
    menu("view:compare");
    expect(await screen.findByRole("listbox", { name: /Aligned events/ })).toBeTruthy();
    // ⌘= arrives as a keydown and as the menu item: zoom changes once
    key("=");
    menu("zoom_in");
    const zooms = invoke.mock.calls.filter((c) => c[0] === "window_set_zoom").map((c) => (c[1] as { zoom: number }).zoom);
    expect(zooms).toEqual([1, 1.1]);
    expect(localStorage.getItem("branchdesk.zoom")).toBe("1.1");
    menu("zoom_reset");
    expect(localStorage.getItem("branchdesk.zoom")).toBe("1");
    // standard editing keys stay with the text field
    const ev = new KeyboardEvent("keydown", { key: "c", metaKey: true, cancelable: true });
    window.dispatchEvent(ev);
    expect(ev.defaultPrevented).toBe(false);
  });

  it("⌘F searches the area in use: Compare's timeline, Notes, or says there is nothing to search", async () => {
    await openSampleToCompare();
    key("f");
    const find = screen.getByRole("searchbox", { name: "Find in timeline" });
    expect(document.activeElement).toBe(find);
    fireEvent.change(find, { target: { value: "http.request" } });
    const selected = within(screen.getByRole("listbox", { name: /Aligned events/ })).getAllByRole("option", { selected: true });
    expect(selected[0]?.textContent).toContain("http.request");
    expect(screen.getByText(/^1 of \d+$/)).toBeTruthy();
    fireEvent.keyDown(find, { key: "Enter" });
    expect(screen.getByText(/^2 of \d+$/)).toBeTruthy();
    fireEvent.keyDown(find, { key: "Escape" });
    expect((find as HTMLInputElement).value).toBe("");
    menu("view:notes");
    await screen.findByRole("heading", { name: "Notes" });
    menu("find");
    expect(document.activeElement).toBe(screen.getByRole("searchbox"));
    menu("view:runs");
    await screen.findByRole("heading", { name: "Runs in this sample" });
    key("f");
    expect(screen.getByTestId("notice").textContent).toBe("Runs has nothing to search. Compare, Notes and Live do.");
  });

  it("⌘J jumps to the first difference; ⌘⇧E opens Export", async () => {
    await openSampleToCompare();
    key("j");
    expect(await screen.findByRole("complementary", { name: "Row details" })).toBeTruthy();
    key("e", { shiftKey: true });
    expect(await screen.findByRole("heading", { name: "Export" })).toBeTruthy();
  });

  it("panes resize with the keyboard and keep their width after a restart", async () => {
    await openSampleToCompare();
    const edge = screen.getByRole("separator", { name: "Resize sidebar" });
    expect(edge.getAttribute("aria-valuenow")).toBe("232");
    fireEvent.keyDown(edge, { key: "ArrowRight" });
    fireEvent.keyDown(edge, { key: "ArrowRight", shiftKey: true });
    expect(edge.getAttribute("aria-valuenow")).toBe("312");
    // key repeat: three presses before React renders again still move three steps
    act(() => {
      for (let i = 0; i < 3; i++) edge.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowLeft", bubbles: true }));
    });
    expect(edge.getAttribute("aria-valuenow")).toBe("264");
    fireEvent.keyDown(edge, { key: "End" });
    expect(edge.getAttribute("aria-valuenow")).toBe("360");
    click("Jump to first difference");
    const detailEdge = await screen.findByRole("separator", { name: "Resize row details" });
    expect(detailEdge.getAttribute("aria-orientation")).toBe("horizontal");
    fireEvent.keyDown(detailEdge, { key: "ArrowUp" }); // the pane is under its edge: ↑ makes it taller
    expect(detailEdge.getAttribute("aria-valuenow")).toBe("416");
    expect(JSON.parse(localStorage.getItem("branchdesk.layout") ?? "{}")).toEqual({ sidebar: 360, detail: 416 });
    cleanup();
    await openSampleToCompare();
    expect(screen.getByRole("separator", { name: "Resize sidebar" }).getAttribute("aria-valuenow")).toBe("360");
    const app = document.querySelector<HTMLElement>(".app");
    expect(app?.style.getPropertyValue("--sidebar-width")).toBe("360px");
    fireEvent.keyDown(screen.getByRole("separator", { name: "Resize sidebar" }), { key: "Enter" });
    expect(app?.style.getPropertyValue("--sidebar-width")).toBe("232px");
  });

  it("hides and shows the sidebar from the top bar, ⌘\\ and the menu, and keeps it after a restart", async () => {
    await openSampleToCompare();
    const sidebar = () => document.getElementById("sidebar") as HTMLElement;
    click("Hide sidebar");
    expect(document.querySelector(".app")?.getAttribute("data-sidebar")).toBe("hidden");
    expect(sidebar().hasAttribute("inert")).toBe(true);
    expect(screen.queryByRole("separator", { name: "Resize sidebar" })).toBeNull();
    expect(screen.getByRole("button", { name: "Show sidebar" }).getAttribute("aria-expanded")).toBe("false");
    cleanup();
    await openSampleToCompare();
    expect(document.querySelector(".app")?.getAttribute("data-sidebar")).toBe("hidden");
    key("\\");
    expect(document.querySelector(".app")?.getAttribute("data-sidebar")).toBe("shown");
    // past the window in which a key press and its menu echo count as one
    await act(() => new Promise((r) => setTimeout(r, 450)));
    menu("toggle_sidebar");
    await waitFor(() => expect(document.querySelector(".app")?.getAttribute("data-sidebar")).toBe("hidden"));
    click("Show sidebar");
    expect(sidebar().hasAttribute("inert")).toBe(false);
    // the theme switch sits in the top bar, named but with no visible word
    expect(screen.getByRole("group", { name: "Appearance" })).toBeTruthy();
  });

  it("opens Settings, Notifications and the agent page from the top bar", async () => {
    await openSampleToCompare();
    // Settings (also ⌘,): the theme set here is the one the app uses
    key(",");
    expect(await screen.findByRole("heading", { name: "Settings" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Settings" }).getAttribute("aria-pressed")).toBe("true");
    fireEvent.click(within(screen.getByRole("radiogroup", { name: "Theme" })).getByRole("radio", { name: /Dark/ }));
    expect(localStorage.getItem("branchdesk.theme")).toBe("dark");
    // a notice of this session shows up as unread, then in the list
    menu("view:runs");
    await screen.findByRole("heading", { name: "Runs in this sample" });
    key("f");
    const bell = await screen.findByRole("button", { name: "Notifications, 1 new" });
    fireEvent.click(bell);
    expect(await screen.findByRole("heading", { name: "Notifications" })).toBeTruthy();
    expect(within(screen.getByRole("list", { name: "Notifications, newest first" })).getByText(/Runs has nothing to search/)).toBeTruthy();
    expect(screen.getByRole("button", { name: "Notifications" })).toBeTruthy();
    click("Clear all");
    expect(screen.getByRole("heading", { name: "Nothing new" })).toBeTruthy();
    // no agent is connected: a question shows "Thinking", then the labelled example; Stop cancels
    click("Agent chat");
    expect(await screen.findByText("Not connected")).toBeTruthy();
    const ask = screen.getByRole("textbox", { name: "Message to the agent" }) as HTMLTextAreaElement;
    expect((screen.getByRole("button", { name: "Send" }) as HTMLButtonElement).disabled).toBe(true);
    fireEvent.change(ask, { target: { value: "What changed?" } });
    fireEvent.keyDown(ask, { key: "Enter" });
    expect(await screen.findByText("Thinking")).toBeTruthy();
    click("Stop");
    expect(await screen.findByText("Stopped")).toBeTruthy();
    expect(screen.queryByText("No agent answered.", { exact: false })).toBeNull();
    fireEvent.change(ask, { target: { value: "What changed?" } });
    fireEvent.keyDown(ask, { key: "Enter" });
    expect(await screen.findByText("Example ready · no agent answered", {}, { timeout: 4000 })).toBeTruthy();
    expect(screen.getByText("No agent answered.", { exact: false })).toBeTruthy();
    // picking a view leaves the page
    menu("view:compare");
    await waitFor(() => expect(screen.queryByText("Not connected")).toBeNull());
  });

  it("copies ids and times from the inspector", async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
    await openSampleToCompare();
    click("Jump to first difference");
    const inspector = await screen.findByRole("complementary", { name: "Row details" });
    for (const s of within(inspector).getAllByText("IDs and clocks")) fireEvent.click(s);
    const btn = within(inspector).getAllByRole("button", { name: /^Copy operation id$/ })[0];
    if (!btn) throw new Error("no copy button");
    fireEvent.click(btn);
    await waitFor(() => expect(writeText).toHaveBeenCalledWith("op_8c1e3f07"));
    expect(await within(inspector).findByRole("button", { name: "Copied operation id" })).toBeTruthy();
  });

  it("empty states offer the next step", async () => {
    routeIpc();
    render(<App />);
    await openSample();
    await screen.findByRole("listbox");
    menu("view:export");
    const go = await screen.findByRole("button", { name: "Go to Compare" });
    fireEvent.click(go);
    expect(await screen.findByRole("listbox", { name: /Aligned events/ })).toBeTruthy();
    menu("view:retest");
    expect(await screen.findByRole("button", { name: "make a playbook from the pins" })).toBeTruthy();
  });
});

describe("Guide and Get started", () => {
  it("Take the tour opens the checklist; opening the sample ticks step 1 and it stays ticked", async () => {
    routeIpc();
    render(<App />);
    const tour = await screen.findByRole("button", { name: "Take the tour" });
    await waitFor(() => expect((tour as HTMLButtonElement).disabled).toBe(false));
    fireEvent.click(tour);
    expect(await screen.findByRole("heading", { level: 1, name: "Guide" })).toBeTruthy();
    expect(screen.getByText("0 of 5 done")).toBeTruthy();
    // the sidebar shortcut points at the next step
    expect(screen.getByRole("button", { name: "Get started, 0 of 5 done" }).textContent).toContain("Next: Open the sample");

    fireEvent.click(screen.getByRole("button", { name: "Open sample" }));
    expect(await screen.findByRole("listbox")).toBeTruthy();
    await waitFor(() => expect(localStorage.getItem("branchdesk.onboarding")).toContain('"sample"'));
    menu("guide");
    expect(await screen.findByText("1 of 5 done")).toBeTruthy();
    expect(screen.getByRole("heading", { level: 3, name: /^Open the sample\s*\(done\)$/ })).toBeTruthy();
  });

  it("Show me on step 2 jumps to the first difference; pinning ticks it", async () => {
    routeIpc();
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Take the tour" }));
    fireEvent.click(await screen.findByRole("button", { name: "Jump to it" }));
    // the sample is opened first, then the first difference is selected
    await screen.findByRole("listbox");
    const pin = await screen.findByRole("button", { name: "Pin and add note" });
    fireEvent.click(pin);
    await waitFor(() => expect(localStorage.getItem("branchdesk.onboarding")).toContain('"pin"'));
  });

  it("Show me on step 2 still jumps when the sample's compare is slow (slow Mac / CI)", async () => {
    routeIpc({
      compare_sample_runs: () => new Promise((resolve) => setTimeout(() => resolve(compareGolden), 400)),
    });
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Take the tour" }));
    fireEvent.click(await screen.findByRole("button", { name: "Jump to it" }));
    const pin = await screen.findByRole("button", { name: "Pin and add note" }, { timeout: 3000 });
    expect(pin).toBeTruthy();
    expect(screen.getByTestId("notice").textContent).not.toContain("Open the sample first");
  });

  it("searches topics, opens a view from a topic, and the checklist can be hidden", async () => {
    routeIpc();
    render(<App />);
    await enterWorkspace();
    await screen.findByRole("listbox");
    menu("guide");
    const search = await screen.findByRole("searchbox", { name: "Search the guide" });
    fireEvent.change(search, { target: { value: "parked" } });
    expect(screen.getByText("1 topic")).toBeTruthy();
    expect(screen.queryByRole("heading", { name: "Get started" })).toBeNull();
    fireEvent.change(search, { target: { value: "" } });
    fireEvent.click(screen.getByRole("button", { name: "Hide checklist from the sidebar" }));
    expect(screen.queryByRole("button", { name: /^Get started,/ })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Show the checklist in the sidebar" }));
    expect(screen.getByRole("button", { name: /^Get started,/ })).toBeTruthy();
    // "Open Notes" from the Pin topic leaves the guide
    fireEvent.click(screen.getByText("Pin evidence and write notes"));
    fireEvent.click(screen.getByRole("button", { name: "Open Notes" }));
    await waitFor(() => expect(screen.queryByRole("heading", { level: 1, name: "Guide" })).toBeNull());
  });
});
