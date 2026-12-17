import { afterEach, describe, expect, it } from "vitest";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { renderToString } from "react-dom/server";
import { CompareDemo } from "./CompareDemo";

afterEach(cleanup);

const rowsList = () => screen.getByRole("list", { name: "Milestones of both runs" });
const row = (label: string) => within(rowsList()).getAllByRole("button").find((b) => b.textContent?.includes(label)) as HTMLButtonElement;
const frame = () => document.querySelector(".side-inspector") as HTMLElement;

describe("CompareDemo", () => {
  it("server HTML already shows cache.merge as the first difference, with both snapshots", () => {
    const html = renderToString(<CompareDemo />);
    expect(html).toContain("First observed difference");
    expect(html).toContain("Changed · first observed difference");
    expect(html).toContain("json-added");
    expect(html).toContain("after the cache merge");
  });

  it("selecting history.response shows two identical snapshots without highlights", () => {
    render(<CompareDemo />);
    fireEvent.click(row("history.response"));
    expect(row("history.response").getAttribute("aria-current")).toBe("true");
    const side = within(frame());
    expect(side.getByText("Same in both runs")).toBeTruthy();
    expect(frame().querySelectorAll(".json-added")).toHaveLength(0);
    expect(frame().textContent).toContain('"status": 200');
  });

  it("Jump to difference selects and focuses cache.merge", async () => {
    render(<CompareDemo />);
    fireEvent.click(row("screen.focus"));
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: /Jump to difference/ }));
      await new Promise((r) => requestAnimationFrame(() => r(null)));
    });
    expect(row("cache.merge").getAttribute("aria-current")).toBe("true");
    expect(document.activeElement).toBe(row("cache.merge"));
    expect(screen.getByRole("status").textContent).toContain("first observed difference");
  });

  it("Differences only hides unchanged rows and reports its state", () => {
    render(<CompareDemo />);
    const toggle = screen.getByRole("switch", { name: /Differences only/ });
    expect(toggle.getAttribute("aria-checked")).toBe("false");
    fireEvent.click(toggle);
    expect(toggle.getAttribute("aria-checked")).toBe("true");
    const timelineRows = [...rowsList().querySelectorAll<HTMLButtonElement>("button.row")];
    expect(timelineRows.map((b) => b.querySelector("code")?.textContent)).toEqual(["cache.merge", "history.render"]);
  });

  it("pins once, unpins, and Reset restores the start", () => {
    render(<CompareDemo />);
    const pin = () => within(frame()).getByRole("button", { name: /Pin evidence|Pinned/ });
    fireEvent.click(pin());
    fireEvent.click(pin());
    const tray = screen.getByRole("region", { name: /Evidence tray/ });
    expect(within(tray).getAllByRole("listitem")).toHaveLength(1);
    expect(pin().textContent).toContain("Pinned");
    expect(screen.getByRole("status").textContent).toContain("Pinned cache.merge");
    fireEvent.click(within(tray).getByRole("button", { name: "Unpin cache.merge" }));
    expect(within(tray).queryAllByRole("listitem")).toHaveLength(0);
    fireEvent.click(pin());
    fireEvent.click(screen.getByRole("switch", { name: /Differences only/ }));
    fireEvent.click(screen.getByRole("button", { name: /Reset demo/ }));
    expect(within(tray).queryAllByRole("listitem")).toHaveLength(0);
    expect(screen.getByRole("switch", { name: /Differences only/ }).getAttribute("aria-checked")).toBe("false");
    expect(row("cache.merge").getAttribute("aria-current")).toBe("true");
  });

  it("fast arrow presses follow the selection, not a lagging focus", () => {
    render(<CompareDemo />);
    // both presses land on cache.merge's button before any frame passes
    fireEvent.keyDown(row("cache.merge"), { key: "ArrowDown" });
    fireEvent.keyDown(row("cache.merge"), { key: "ArrowUp" });
    expect(row("cache.merge").getAttribute("aria-current")).toBe("true");
    expect(document.activeElement).toBe(row("cache.merge"));
  });

  it("arrow keys move the selection and focus", () => {
    render(<CompareDemo />);
    row("cache.merge").focus();
    fireEvent.keyDown(row("cache.merge"), { key: "ArrowDown" });
    expect(row("history.render").getAttribute("aria-current")).toBe("true");
    fireEvent.keyDown(row("history.render"), { key: "Home" });
    expect(row("screen.focus").getAttribute("aria-current")).toBe("true");
  });
});
