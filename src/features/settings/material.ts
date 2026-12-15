import { systemReduceTransparency } from "../../ipc/contract";

/**
 * Liquid glass or opaque surfaces, decided once at the window boundary:
 * html[data-glass=on|off]. Off when macOS Reduce Transparency is on (asked
 * from Rust: WebKit on macOS 13 has no media query for it), or when the
 * WebView answers the newer `prefers-reduced-transparency` query. Asked
 * again whenever the window comes forward, so a change in System Settings
 * shows up without a relaunch.
 */
const query = (): MediaQueryList | null =>
  typeof window.matchMedia === "function" ? window.matchMedia("(prefers-reduced-transparency: reduce)") : null;

let systemSaysReduce = false;

function apply() {
  const reduce = systemSaysReduce || !!query()?.matches;
  document.documentElement.dataset.glass = reduce ? "off" : "on";
}

function ask() {
  systemReduceTransparency()
    .then((r) => {
      systemSaysReduce = r;
      apply();
    })
    .catch(() => {
      /* web preview / tests: no native side to ask */
    });
}

export function startMaterial() {
  apply();
  ask();
  window.addEventListener("focus", ask);
  query()?.addEventListener("change", apply);
}
