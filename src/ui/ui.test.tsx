import { describe, expect, it } from "vitest";
import { render } from "@testing-library/react";
import { PathText } from "./PathText";
import { droppedFromFront } from "../features/capture/LiveView";
import { filterActions } from "../features/shell/ActionPalette";
import { matches, shortcutText, type Action } from "../features/shell/commands";

describe("PathText", () => {
  it("keeps the last two parts whole and gives the full path to VoiceOver", () => {
    const p = "/private/var/folders/j6/tmp/kho thử nghiệm/ledger-demo/demo-backend.sqlite";
    const { container } = render(<PathText path={p} />);
    const el = container.querySelector(".path-text");
    expect(el?.getAttribute("aria-label")).toBe(p);
    expect(el?.querySelector(".path-tail")?.textContent).toBe("ledger-demo/demo-backend.sqlite");
    expect(el?.textContent).toBe(p);
  });
});

describe("Live keeps the line being read", () => {
  it("counts lines that left the front of the view", () => {
    const a = { seq: 1 };
    const b = { seq: 2 };
    const c = { seq: 3 };
    const d = { seq: 4 };
    expect(droppedFromFront([a, b, c], [a, b, c, d])).toBe(0);
    expect(droppedFromFront([a, b, c], [c, d])).toBe(2);
    expect(droppedFromFront([], [a])).toBe(0);
  });
});

describe("shortcuts and palette filter", () => {
  const act = (p: Partial<Action>): Action => ({ id: "x", label: "Go to Notes", group: "Go to", enabled: true, run: () => undefined, ...p });
  it("matches ⌘ and ⇧⌘ keys only", () => {
    const e = (key: string, o: Partial<KeyboardEvent> = {}) => ({ key, metaKey: true, ctrlKey: false, shiftKey: false, altKey: false, ...o });
    expect(matches(act({ key: "k" }), e("k"))).toBe(true);
    expect(matches(act({ key: "k" }), e("K", { shiftKey: true }))).toBe(false);
    expect(matches(act({ key: "e", shift: true }), e("E", { shiftKey: true }))).toBe(true);
    expect(matches(act({ key: "k" }), e("k", { metaKey: false }))).toBe(false);
    expect(matches(act({ key: "=" }), e("+"))).toBe(true);
    expect(shortcutText({ key: "e", shift: true })).toBe("⇧⌘E");
  });
  it("finds actions by word starts, Vietnamese included", () => {
    const list = [act({ id: "a", label: "Go to Notes" }), act({ id: "b", label: "Mở kho thử nghiệm", group: "File" })];
    expect(filterActions(list, "go no").map((a) => a.id)).toEqual(["a"]);
    expect(filterActions(list, "thử").map((a) => a.id)).toEqual(["b"]);
    expect(filterActions(list, "").length).toBe(2);
  });
});
