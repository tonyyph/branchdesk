import { useCallback, useState } from "react";

const KEY = "branchdesk.layout";

/** "1" while the sidebar is hidden (⌘\); kept apart from the pane sizes. */
export const SIDEBAR_HIDDEN_KEY = "branchdesk.sidebarHidden";

export const SIDEBAR = { min: 176, max: 360, initial: 232 };
/** Height of the Compare row details pane under the timeline. */
export const DETAIL = { min: 200, max: 640, initial: 400 };

export interface Layout {
  sidebar: number;
  /** null: the default height until the person drags it. */
  detail: number | null;
}

function clamp(v: unknown, r: { min: number; max: number; initial: number }): number {
  return typeof v === "number" && Number.isFinite(v) ? Math.min(r.max, Math.max(r.min, Math.round(v))) : r.initial;
}

export function readLayout(): Layout {
  try {
    const o = JSON.parse(localStorage.getItem(KEY) ?? "{}") as Record<string, unknown>;
    return { sidebar: clamp(o.sidebar, SIDEBAR), detail: o.detail == null ? null : clamp(o.detail, DETAIL) };
  } catch {
    return { sidebar: SIDEBAR.initial, detail: null };
  }
}

/** Pane sizes, kept across launches like the theme. */
export function useLayout(): [Layout, (patch: Partial<Layout>) => void] {
  const [layout, setLayout] = useState(readLayout);
  const update = useCallback((patch: Partial<Layout>) => {
    setLayout((cur) => {
      const detail = patch.detail !== undefined ? patch.detail : cur.detail;
      const next = { sidebar: clamp(patch.sidebar ?? cur.sidebar, SIDEBAR), detail: detail == null ? null : clamp(detail, DETAIL) };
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
