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

export function applyTheme(t: ThemeSetting): void {
  const root = document.documentElement;
  if (t === "system") root.removeAttribute("data-theme");
  else root.setAttribute("data-theme", t);
}

/** Theme preference. Stored in localStorage until settings move to the app DB (stage 05). */
export function useTheme(): [ThemeSetting, (t: ThemeSetting) => void] {
  const [theme, setThemeState] = useState<ThemeSetting>(readTheme);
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
