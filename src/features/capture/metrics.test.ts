import { afterEach, describe, expect, it, vi } from "vitest";
import { frameAfterCommit, liveMetrics } from "./metrics";

function setVisibility(v: "visible" | "hidden") {
  Object.defineProperty(document, "visibilityState", { configurable: true, get: () => v });
  document.dispatchEvent(new Event("visibilitychange"));
}

describe("frame timing", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    setVisibility("visible");
  });

  it("keeps one pending frame for many commits, and nothing while hidden", () => {
    const frames: FrameRequestCallback[] = [];
    vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => frames.push(cb));
    liveMetrics.reset();
    setVisibility("visible");
    for (let i = 0; i < 100; i++) frameAfterCommit([Date.now()]);
    expect(frames.length).toBe(1);
    frames.shift()?.(0);
    expect(liveMetrics.latencies.length).toBe(100);

    // a frame pending when the page hides, then commits while hidden: nothing kept or timed
    frameAfterCommit([Date.now()]);
    setVisibility("hidden");
    for (let i = 0; i < 1000; i++) frameAfterCommit([Date.now()]);
    expect(frames.length).toBe(1);
    setVisibility("visible");
    frames.shift()?.(0);
    expect(liveMetrics.latencies.length).toBe(100);
  });
});
