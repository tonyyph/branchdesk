import { describe, expect, it } from "vitest";
import { EMPTY_SESSION, parseSession } from "./session";

describe("parseSession", () => {
  it("falls back to defaults on anything unexpected", () => {
    expect(parseSession(null)).toEqual(EMPTY_SESSION);
    expect(parseSession({ v: 2, investigation_id: "x" })).toEqual(EMPTY_SESSION);
    expect(parseSession({ v: 1, view: "graph", pair: { baseline: 1 }, anchor: { sample_id: "s" } })).toEqual(EMPTY_SESSION);
  });

  it("sends a session saved on a page this build does not have back to Compare", () => {
    // an older dev build could leave the Agent chat (or any unknown page) as the last view
    const old = parseSession({ v: 1, investigation_id: "inv_1", view: "agent", pair: null, anchor: null });
    expect(old.view).toBe("compare");
    expect(old.investigation_id).toBe("inv_1");
  });

  it("keeps a valid session", () => {
    const s = {
      v: 1,
      investigation_id: "inv_1",
      view: "notes",
      pair: { baseline: "good", candidate: "bad" },
      anchor: {
        sample_id: "s",
        baseline_run_id: "good",
        candidate_run_id: "bad",
        volatile_fields: null,
        baseline_index: 14,
        candidate_index: null,
      },
      inspector_open: true,
    };
    expect(parseSession(s)).toEqual(s);
  });
});
