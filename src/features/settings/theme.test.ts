import { afterEach, describe, expect, it, vi } from "vitest";
import { applyTheme, resolveAppearance } from "./theme";

function fakeSystem(dark: boolean) {
  const listeners = new Set<() => void>();
  const q = {
    matches: dark,
    addEventListener: (_: string, f: () => void) => listeners.add(f),
    removeEventListener: (_: string, f: () => void) => listeners.delete(f),
  };
  vi.stubGlobal("matchMedia", () => q);
  window.matchMedia = (() => q) as unknown as typeof window.matchMedia;
  return {
    set(d: boolean) {
      q.matches = d;
      listeners.forEach((f) => f());
    },
  };
}

describe("appearance is resolved once, at the window boundary", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    document.documentElement.removeAttribute("data-theme");
    delete document.documentElement.dataset.appearance;
  });

  it("an explicit theme wins over macOS", () => {
    fakeSystem(true);
    expect(resolveAppearance("light")).toBe("light");
    applyTheme("light");
    expect(document.documentElement.dataset.appearance).toBe("light");
    expect(document.documentElement.getAttribute("data-theme")).toBe("light");
  });

  it("System follows macOS and drops the explicit attribute", () => {
    fakeSystem(true);
    applyTheme("system");
    expect(document.documentElement.hasAttribute("data-theme")).toBe(false);
    expect(document.documentElement.dataset.appearance).toBe("dark");
    fakeSystem(false);
    applyTheme("system");
    expect(document.documentElement.dataset.appearance).toBe("light");
  });
});
