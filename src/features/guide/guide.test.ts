import { beforeEach, describe, expect, it } from "vitest";
import { TOPICS, searchTopics } from "./content";
import {
  ONBOARDING_KEY,
  STEPS,
  markDone,
  parseOnboarding,
  progressOf,
  resetOnboarding,
  setHidden,
  stepsSeen,
} from "./onboarding";

beforeEach(() => localStorage.clear());

describe("Get started checklist", () => {
  it("reads stored ticks tolerantly", () => {
    expect(parseOnboarding(null)).toEqual({ v: 1, done: [], hidden: false });
    expect(parseOnboarding("{not json")).toEqual({ v: 1, done: [], hidden: false });
    expect(parseOnboarding(JSON.stringify({ v: 2, done: ["sample"] })).done).toEqual([]);
    expect(parseOnboarding(JSON.stringify({ v: 1, done: ["sample", "nope", "sample", 3], hidden: true }))).toEqual({
      v: 1,
      done: ["sample"],
      hidden: true,
    });
  });

  it("ticks what the app sees; Review needs a repository", () => {
    const none = { sampleOpen: false, hasPin: false, hasRepo: false, hasOwnRun: false, reviewOpen: false };
    expect(stepsSeen(none)).toEqual([]);
    expect(stepsSeen({ ...none, sampleOpen: true, hasPin: true })).toEqual(["sample", "pin"]);
    expect(stepsSeen({ ...none, reviewOpen: true })).toEqual([]);
    expect(stepsSeen({ ...none, reviewOpen: true, hasRepo: true })).toEqual(["repo", "review"]);
  });

  it("keeps ticks in localStorage and points at the next step", () => {
    markDone(["sample"]);
    markDone(["sample", "repo"]);
    const saved = parseOnboarding(localStorage.getItem(ONBOARDING_KEY));
    expect(saved.done).toEqual(["sample", "repo"]);
    const p = progressOf(saved);
    expect(p).toMatchObject({ done: 2, total: STEPS.length });
    expect(p.next?.id).toBe("pin");
    setHidden(true);
    expect(parseOnboarding(localStorage.getItem(ONBOARDING_KEY)).hidden).toBe(true);
    resetOnboarding();
    expect(parseOnboarding(localStorage.getItem(ONBOARDING_KEY))).toEqual({ v: 1, done: [], hidden: false });
  });
});

describe("guide topics", () => {
  it("finds topics by every word, in any field", () => {
    expect(searchTopics("")).toHaveLength(TOPICS.length);
    expect(searchTopics("parked").map((t) => t.id)).toEqual(["review"]);
    expect(searchTopics("stash").map((t) => t.id)).toEqual(["git", "review"]);
    expect(searchTopics("keychain header").map((t) => t.id)).toEqual(["http"]);
    expect(searchTopics("no such words here")).toEqual([]);
  });
  it("has unique ids and something to do in each topic", () => {
    expect(new Set(TOPICS.map((t) => t.id)).size).toBe(TOPICS.length);
    for (const t of TOPICS) expect(t.steps.length).toBeGreaterThan(0);
  });
});
