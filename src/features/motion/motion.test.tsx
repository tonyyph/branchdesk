import { useState } from "react";
import { describe, expect, it } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { Checklist } from "./Checklist";
import { StarRating } from "./StarRating";
import { DynamicMenu } from "./DynamicMenu";
import { WeightWave } from "./WeightWave";
import { TagInput } from "./TagInput";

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

  it("dynamic menu opens, picks a page, and Esc folds it back to the pill", () => {
    const picked: string[] = [];
    const items = [
      { id: "compare", label: "Compare", current: true },
      { id: "runs", label: "Runs", badge: "7", description: "7 runs" },
    ];
    render(<DynamicMenu label="Go to" title="Compare" items={items} onPick={(id) => picked.push(id)} />);
    const pill = screen.getByRole("button", { name: "Go to: Compare" });
    expect(pill.getAttribute("aria-expanded")).toBe("false");
    fireEvent.click(pill);
    expect(pill.getAttribute("aria-expanded")).toBe("true");
    fireEvent.click(screen.getByRole("button", { name: /^Runs/ }));
    expect(picked).toEqual(["runs"]);
    expect(pill.getAttribute("aria-expanded")).toBe("false");
    fireEvent.click(pill);
    fireEvent.keyDown(document, { key: "Escape" });
    expect(pill.getAttribute("aria-expanded")).toBe("false");
    expect(document.activeElement).toBe(pill);
  });

  it("weight wave reads as the plain word", () => {
    render(<h1><WeightWave text="Branch Desk" /></h1>);
    expect(screen.getByRole("heading", { name: "Branch Desk" })).toBeTruthy();
  });

  it("tag input adds on Enter and comma, skips repeats, and Backspace removes the last", () => {
    const seen: string[][] = [];
    function T() {
      const [tags, setTags] = useState<string[]>(["ssn"]);
      return <TagInput label="Hide" placeholder="" help="Enter adds" tags={tags} onChange={(t) => (setTags(t), seen.push(t))} />;
    }
    render(<T />);
    const f = screen.getByRole("textbox", { name: "Hide" });
    fireEvent.change(f, { target: { value: "token" } });
    fireEvent.keyDown(f, { key: "Enter" });
    fireEvent.change(f, { target: { value: "SSN," } });
    expect(seen.at(-1)).toEqual(["ssn", "token"]);
    fireEvent.change(f, { target: { value: "pin, otp" } });
    expect(seen.at(-1)).toEqual(["ssn", "token", "pin", "otp"]);
    fireEvent.keyDown(f, { key: "Backspace" });
    expect(seen.at(-1)).toEqual(["ssn", "token", "pin"]);
    expect(screen.getByRole("button", { name: "Remove token" })).toBeTruthy();
  });
});
