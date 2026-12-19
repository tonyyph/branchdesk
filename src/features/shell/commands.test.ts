import { afterEach, describe, expect, it, vi } from "vitest";
import { clickActionWhenReady } from "./commands";

afterEach(() => {
  document.body.innerHTML = "";
  vi.useRealTimers();
});

describe("clickActionWhenReady", () => {
  it("waits for the button to appear and be enabled, then presses it once", async () => {
    vi.useFakeTimers();
    const main = document.createElement("main");
    document.body.append(main);
    const pressed = vi.fn();
    const pending = clickActionWhenReady("jump-first-difference", 3000, 50);
    // the view is still loading: the button arrives disabled, then enabled
    vi.advanceTimersByTime(200);
    const b = document.createElement("button");
    b.dataset.action = "jump-first-difference";
    b.disabled = true;
    b.addEventListener("click", pressed);
    main.append(b);
    vi.advanceTimersByTime(200);
    expect(pressed).not.toHaveBeenCalled();
    b.disabled = false;
    vi.advanceTimersByTime(60);
    await expect(pending).resolves.toBe(true);
    expect(pressed).toHaveBeenCalledTimes(1);
  });

  it("gives up after the timeout", async () => {
    vi.useFakeTimers();
    const pending = clickActionWhenReady("missing", 300, 50);
    vi.advanceTimersByTime(400);
    await expect(pending).resolves.toBe(false);
  });
});
