import { useState } from "react";
import { describe, expect, it } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { Checklist } from "./Checklist";
import { StarRating } from "./StarRating";

const WORDS = ["Pick a severity", "Cosmetic", "Minor", "Major", "Critical", "Blocker"] as const;

function Rated() {
  const [v, setV] = useState(0);
  return (
    <>
      <StarRating label="How bad is it?" words={WORDS} value={v} onChange={setV} />
      <output>{v}</output>
    </>
  );
}

describe("motion components", () => {
  it("star rating is a radio group: click sets, arrows move, names carry the word", () => {
    render(<Rated />);
    const group = screen.getByRole("radiogroup", { name: "How bad is it?" });
    fireEvent.click(screen.getByRole("radio", { name: "3 stars: Major" }));
    expect(screen.getByText("3", { selector: "output" })).toBeTruthy();
    expect(screen.getByRole("radio", { name: "3 stars: Major" }).getAttribute("aria-checked")).toBe("true");
    fireEvent.keyDown(group, { key: "ArrowRight" });
    expect(screen.getByRole("radio", { name: "4 stars: Critical" }).getAttribute("aria-checked")).toBe("true");
    fireEvent.keyDown(group, { key: "ArrowLeft" });
    fireEvent.keyDown(group, { key: "ArrowLeft" });
    fireEvent.keyDown(group, { key: "ArrowLeft" });
    fireEvent.keyDown(group, { key: "ArrowLeft" });
    expect(screen.getByText("1", { selector: "output" })).toBeTruthy();
  });

  it("checklist reads its progress, and ticks rows as steps are done", () => {
    const items = (n: number) => ["Make a playbook", "Save it", "Retest a run"].map((label, i) => ({ label, done: i < n }));
    const { rerender } = render(<Checklist title="Steps" items={items(1)} />);
    expect(screen.getByLabelText("1 of 3 done")).toBeTruthy();
    expect(screen.getByText("Done:", { exact: false }).closest("li")?.textContent).toContain("Make a playbook");
    rerender(<Checklist title="Steps" items={items(2)} />);
    expect(screen.getByLabelText("2 of 3 done")).toBeTruthy();
    expect(screen.getAllByText("To do:", { exact: false })).toHaveLength(1);
  });
});
