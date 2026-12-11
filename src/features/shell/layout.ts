import { useCallback, useState } from "react";

const KEY = "branchdesk.layout";

export const SIDEBAR = { min: 176, max: 360, initial: 232 };
export const INSPECTOR = { min: 280, max: 560, initial: 320 };

export interface Layout {
  sidebar: number;
  /** null: automatic (320 pt, 380 pt on wide windows) until the person drags it. */
  inspector: number | null;
}

function clamp(v: unknown, r: { min: number; max: number; initial: number }): number {
  return typeof v === "number" && Number.isFinite(v) ? Math.min(r.max, Math.max(r.min, Math.round(v))) : r.initial;
}

export function readLayout(): Layout {
  try {
    const o = JSON.parse(localStorage.getItem(KEY) ?? "{}") as Record<string, unknown>;
    return { sidebar: clamp(o.sidebar, SIDEBAR), inspector: o.inspector == null ? null : clamp(o.inspector, INSPECTOR) };
  } catch {
    return { sidebar: SIDEBAR.initial, inspector: null };
  }
}

/** Pane widths, kept across launches like the theme. */
/** The inspector's width when it follows the window. */
export function autoInspector(): number {
  return typeof window !== "undefined" && window.innerWidth >= 1400 ? 380 : INSPECTOR.initial;
}

export function useLayout(): [Layout, (patch: Partial<Layout>) => void] {
  const [layout, setLayout] = useState(readLayout);
  const update = useCallback((patch: Partial<Layout>) => {
    setLayout((cur) => {
      const inspector = patch.inspector !== undefined ? patch.inspector : cur.inspector;
      const next = { sidebar: clamp(patch.sidebar ?? cur.sidebar, SIDEBAR), inspector: inspector == null ? null : clamp(inspector, INSPECTOR) };
      try {
        localStorage.setItem(KEY, JSON.stringify(next));
      } catch {
        /* storage unavailable: keep for this session */
      }
      return next;
    });
  }, []);
  return [layout, update];
}
