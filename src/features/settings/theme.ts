import { useCallback, useEffect, useState } from "react";
import { windowSetTheme } from "../../ipc/contract";

export type ThemeSetting = "system" | "light" | "dark";
const KEY = "branchdesk.theme";

export function readTheme(): ThemeSetting {
  try {
    const v = localStorage.getItem(KEY);
    return v === "light" || v === "dark" ? v : "system";
  } catch {
    return "system";
  }
}

const darkQuery = (): MediaQueryList | null =>
  typeof window !== "undefined" && typeof window.matchMedia === "function"
    ? window.matchMedia("(prefers-color-scheme: dark)")
    : null;

/** light or dark, after following macOS for `system` */
export function resolveAppearance(t: ThemeSetting): "light" | "dark" {
  if (t !== "system") return t;
  return darkQuery()?.matches ? "dark" : "light";
}

/** The one place appearance is decided: tokens.css reads html[data-appearance]. */
export function applyTheme(t: ThemeSetting): void {
  const root = document.documentElement;
  if (t === "system") root.removeAttribute("data-theme");
  else root.setAttribute("data-theme", t);
  root.dataset.appearance = resolveAppearance(t);
}

/** Theme preference. Stored in localStorage until settings move to the app DB (stage 05). */
export function useTheme(): [ThemeSetting, (t: ThemeSetting) => void] {
  const [theme, setThemeState] = useState<ThemeSetting>(readTheme);
  // System: follow macOS live (the media query changes when the person switches)
  useEffect(() => {
    if (theme !== "system") return;
    const q = darkQuery();
    if (!q) return;
    const on = () => applyTheme("system");
    q.addEventListener("change", on);
    return () => q.removeEventListener("change", on);
  }, [theme]);
  useEffect(() => {
    applyTheme(theme);
    // the window's native material and traffic lights follow the app's theme
    windowSetTheme(theme).catch(() => {
      /* web preview / tests: no window to tell */
    });
  }, [theme]);
  const setTheme = useCallback((t: ThemeSetting) => {
    try {
      localStorage.setItem(KEY, t);
    } catch {
      /* storage unavailable: keep for this session */
    }
    setThemeState(t);
  }, []);
  return [theme, setTheme];
}
