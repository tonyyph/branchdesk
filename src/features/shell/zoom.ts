import { useCallback, useEffect, useState } from "react";
import { windowSetZoom } from "../../ipc/contract";

const KEY = "branchdesk.zoom";
export const ZOOM_STEPS = [0.75, 0.85, 1, 1.1, 1.25, 1.5, 1.75, 2];

export function readZoom(): number {
  try {
    const v = Number(localStorage.getItem(KEY));
    return ZOOM_STEPS.includes(v) ? v : 1;
  } catch {
    return 1;
  }
}

/** View → Zoom In / Out / Actual Size, kept across launches like the theme. */
export function useZoom(): { zoom: number; step(dir: -1 | 0 | 1): void } {
  const [zoom, setZoom] = useState(readZoom);
  useEffect(() => {
    windowSetZoom(zoom).catch(() => {
      /* web preview: the browser zooms by itself */
    });
  }, [zoom]);
  const step = useCallback((dir: -1 | 0 | 1) => {
    setZoom((z) => {
      const i = ZOOM_STEPS.indexOf(z);
      const next = dir === 0 ? 1 : (ZOOM_STEPS[Math.min(ZOOM_STEPS.length - 1, Math.max(0, i + dir))] ?? 1);
      try {
        localStorage.setItem(KEY, String(next));
      } catch {
        /* storage unavailable: keep for this session */
      }
      return next;
    });
  }, []);
  return { zoom, step };
}
