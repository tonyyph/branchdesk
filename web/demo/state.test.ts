import { describe, expect, it } from "vitest";
import { conclusion, firstDifferenceIndex, milestones } from "./fixture";
import { demoReducer, firstDifferenceId, initialState, jsonLines, visibleMilestones } from "./state";

describe("demo fixture", () => {
  it("has cache.merge as the first observed difference, after identical responses", () => {
    expect(firstDifferenceId).toBe("cache.merge");
    const response = milestones.find((m) => m.id === "history.response");
    expect(response?.changed).toBe(false);
    expect(response?.baseline.snapshot).toEqual(response?.candidate.snapshot);
    expect(milestones.slice(0, firstDifferenceIndex).every((m) => !m.changed)).toBe(true);
    expect(conclusion).toContain("after the cache merge");
  });
});

describe("demo state", () => {
  it("opens on the first difference", () => {
    expect(initialState.selected).toBe("cache.merge");
  });

  it("jumps back to the first difference", () => {
    const s = demoReducer(initialState, { type: "select", id: "screen.focus" });
    expect(s.selected).toBe("screen.focus");
    expect(demoReducer(s, { type: "jump" }).selected).toBe("cache.merge");
  });

  it("keeps a selection that is still shown when filtering, and moves a hidden one", () => {
    const onRender = demoReducer(initialState, { type: "select", id: "history.render" });
    const filtered = demoReducer(onRender, { type: "toggleDifferences" });
    expect(filtered.selected).toBe("history.render");
    expect(visibleMilestones(filtered).map((m) => m.id)).toEqual(["cache.merge", "history.render"]);

    const onFocus = demoReducer(initialState, { type: "select", id: "screen.focus" });
    expect(demoReducer(onFocus, { type: "toggleDifferences" }).selected).toBe("cache.merge");
  });

  it("does not select a row hidden by the filter", () => {
    const filtered = demoReducer(initialState, { type: "toggleDifferences" });
    expect(demoReducer(filtered, { type: "select", id: "screen.focus" })).toBe(filtered);
  });

  it("pins once per milestone, unpins and resets", () => {
    let s = demoReducer(initialState, { type: "pin" });
    s = demoReducer(s, { type: "pin" });
    expect(s.pins).toEqual(["cache.merge"]);
    s = demoReducer(demoReducer(s, { type: "select", id: "history.response" }), { type: "pin" });
    expect(s.pins).toEqual(["cache.merge", "history.response"]);
    s = demoReducer(s, { type: "unpin", id: "cache.merge" });
    expect(s.pins).toEqual(["history.response"]);
    expect(demoReducer({ ...s, differencesOnly: true }, { type: "reset" })).toEqual(initialState);
  });
});

describe("jsonLines", () => {
  it("marks only the added array item", () => {
    const lines = jsonLines({ ids: ["txn_demo_01", "txn_demo_01"] }, [["ids", 1]]);
    expect(lines.map((l) => l.text)).toEqual(["{", '"ids": [', '"txn_demo_01",', '"txn_demo_01"', "]", "}"]);
    expect(lines.filter((l) => l.added).map((l) => l.text)).toEqual(['"txn_demo_01"']);
    expect(lines[2]?.indent).toBe(2);
  });
});
