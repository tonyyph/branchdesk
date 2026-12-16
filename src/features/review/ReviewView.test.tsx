import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { FakeStore, REVIEW } from "../../test/fakeStore";
import type { Workspace } from "../../ipc/contract";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { ReviewView, progressLine, sessionState } = await import("./ReviewView");

const first = REVIEW.overview.repos[0];
if (!first) throw new Error("review golden has no repository");
const repo = first.repo;
const WS: Workspace = { id: repo.workspace_id, name: "Local workspace", root_path: repo.root, created_at: 1, opened_at: 1 };

let store = new FakeStore();
beforeEach(() => {
  store = new FakeStore();
  invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
    const r = store.handle(cmd, args);
    if (r.handled) return r.value;
    throw new Error(`unexpected command ${cmd}`);
  });
});
afterEach(() => {
  cleanup();
  invoke.mockReset();
});

describe("Change review", () => {
  it("shows the active review with its summary, files and timeline", async () => {
    render(<ReviewView workspace={WS} />);
    expect(await screen.findByRole("heading", { level: 2, name: /#1 Changes on feature\/loyalty/ })).toBeTruthy();
    expect(screen.getByText("1 good, 1 not decided. 50% good")).toBeTruthy();
    const files = screen.getByRole("region", { name: "Files" });
    expect(within(files).getByTitle("src/price.ts")).toBeTruthy();
    expect(within(files).getByTitle("src/cart/summary.tsx")).toBeTruthy();
    const timeline = screen.getByRole("complementary", { name: "Timeline" });
    // notes are in the timeline next to the recorded changes
    expect(within(timeline).getByText("Rounding matches the spec.")).toBeTruthy();
    expect(within(timeline).getByText("Note on src/price.ts")).toBeTruthy();
    expect(within(timeline).getAllByText("Edited").length).toBeGreaterThan(0);
  });

  it("marks a file Needs change and updates the progress", async () => {
    render(<ReviewView workspace={WS} />);
    const group = await screen.findByRole("group", { name: "Verdict for src/cart/summary.tsx" });
    const needs = within(group).getByRole("button", { name: "Needs change" });
    expect(needs.getAttribute("aria-pressed")).toBe("false");
    fireEvent.click(needs);
    await waitFor(() => expect(needs.getAttribute("aria-pressed")).toBe("true"));
    expect(screen.getByText("1 good, 1 needs change, 0 not decided. 50% good")).toBeTruthy();
    expect(invoke).toHaveBeenCalledWith("review_set_verdict", {
      sessionId: REVIEW.session.summary.session.id,
      path: "src/cart/summary.tsx",
      verdict: "needs_change",
    });
  });

  it("opens the diff of one timeline entry and the live diff of a file", async () => {
    render(<ReviewView workspace={WS} />);
    const timeline = await screen.findByRole("complementary", { name: "Timeline" });
    const entry = within(timeline)
      .getAllByRole("button")
      .find((b) => b.textContent?.includes("Edited") && b.textContent.includes("src/price.ts"));
    if (!entry) throw new Error("no entry for src/price.ts");
    fireEvent.click(entry);
    const pane = await screen.findByRole("region", { name: /src\/price\.ts, edited at/ });
    expect(await within(pane).findByText("@@ -1,3 +1,4 @@")).toBeTruthy();
    expect(pane.textContent).toContain("return loyalty ? t * 0.95 : t;");

    // an entry recorded without lines says so instead of showing an empty diff
    const counted = within(timeline)
      .getAllByRole("button")
      .find((b) => b.textContent?.includes("src/cart/summary.tsx"));
    if (!counted) throw new Error("no entry for summary.tsx");
    fireEvent.click(counted);
    expect(await screen.findByText(/Only the line counts are kept/)).toBeTruthy();

    fireEvent.click(within(screen.getByRole("region", { name: "Files" })).getByTitle("src/price.ts"));
    const live = await screen.findByRole("region", { name: "src/price.ts, since the last commit" });
    expect(await within(live).findByText("Live")).toBeTruthy();
  });

  it("adds a note on the open file and deletes it again", async () => {
    render(<ReviewView workspace={WS} />);
    fireEvent.click(await screen.findByTitle("src/price.ts"));
    fireEvent.click(await screen.findByRole("checkbox", { name: "On the open file" }));
    fireEvent.change(screen.getByLabelText("Note"), { target: { value: "Check the 0.95 rounding" } });
    fireEvent.click(screen.getByRole("button", { name: "Add note" }));
    expect(await screen.findByText("Check the 0.95 rounding")).toBeTruthy();
    expect(invoke).toHaveBeenCalledWith("review_note_add", {
      sessionId: REVIEW.session.summary.session.id,
      path: "src/price.ts",
      body: "Check the 0.95 rounding",
    });
    fireEvent.click(screen.getByRole("button", { name: "Delete note: Check the 0.95 rounding" }));
    await waitFor(() => expect(screen.queryByText("Check the 0.95 rounding")).toBeNull());
  });

  it("invites to add a repository when none is watched", async () => {
    store.review.overview = { dto_version: 1, repos: [] };
    render(<ReviewView workspace={{ ...WS, root_path: null }} />);
    expect(await screen.findByRole("heading", { name: "Review your changes as you make them" })).toBeTruthy();
    const [add] = screen.getAllByRole("button", { name: "Add repository…" });
    if (!add) throw new Error("no Add repository button");
    fireEvent.click(add);
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("review_repo_add", { workspaceId: WS.id }));
  });
});

describe("review labels", () => {
  it("names how a review ended", () => {
    const s = REVIEW.session.summary.session;
    expect(sessionState(s)).toBe("Active");
    expect(sessionState({ ...s, state: "parked" })).toBe("Parked in a stash");
    expect(sessionState({ ...s, state: "archived", end_reason: "committed" })).toBe("Committed");
    expect(sessionState({ ...s, state: "archived", end_reason: "stash_dropped" })).toBe("Stash dropped");
  });
  it("words the progress", () => {
    expect(progressLine({ good: 2, needs_change: 0, undecided: 1, percent_good: 66 })).toBe("2 good, 1 not decided. 66% good");
    expect(progressLine({ good: 0, needs_change: 1, undecided: 0, percent_good: 0 })).toBe(
      "0 good, 1 needs change, 0 not decided. 0% good",
    );
  });
});
