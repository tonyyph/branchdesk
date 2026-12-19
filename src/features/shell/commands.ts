import { useEffect, useRef } from "react";
import { onMenu } from "../../ipc/contract";

/** Palette groups, in the order they are shown. */
export const ACTION_GROUPS = ["Go to", "File", "Find", "Compare", "Appearance", "View", "Help"] as const;
export type ActionGroup = (typeof ACTION_GROUPS)[number];

/** Something a person can do from the menu bar, a shortcut or the action palette. */
export interface Action {
  /** Same id as the menu item in `src-tauri/src/menu.rs`, when it has one. */
  id: string;
  label: string;
  /** Group shown in the palette. */
  group: ActionGroup;
  /** Key with ⌘ (and ⇧ when `shift`); matches `KeyboardEvent.key`, lowercase. */
  key?: string;
  shift?: boolean;
  enabled: boolean;
  /** Why it cannot run now (shown in the palette). */
  disabledReason?: string;
  run(): void;
}

const SHOWN_KEY: Record<string, string> = { "=": "=", "-": "−", "/": "/", "\\": "\\" };

/** "⌘K", "⇧⌘E" — the way macOS menus show it. */
export function shortcutText(a: Pick<Action, "key" | "shift">): string {
  if (!a.key) return "";
  return `${a.shift ? "⇧" : ""}⌘${SHOWN_KEY[a.key] ?? a.key.toUpperCase()}`;
}

export function matches(a: Action, e: Pick<KeyboardEvent, "key" | "metaKey" | "ctrlKey" | "shiftKey" | "altKey">): boolean {
  if (!a.key || !(e.metaKey || e.ctrlKey) || e.altKey) return false;
  const key = e.key.toLowerCase();
  // ⌘= also arrives as "+" with Shift on some layouts
  const same = key === a.key || (a.key === "=" && key === "+");
  return same && !!a.shift === e.shiftKey;
}

/** One menu item can arrive twice (the WebView's keydown and the menu bar). */
const DEDUPE_MS = 400;

/**
 * Runs actions from ⌘-shortcuts typed in the WebView and from the native
 * menu bar. Standard editing keys (⌘C, ⌘V, ⌘A, ⌘Z) are left alone.
 */
export function useCommands(actions: Action[]): void {
  const current = useRef(actions);
  useEffect(() => {
    current.current = actions;
  }, [actions]);
  const last = useRef<{ id: string; at: number; from: "key" | "menu" } | null>(null);

  useEffect(() => {
    const run = (id: string, from: "key" | "menu") => {
      const a = current.current.find((x) => x.id === id);
      if (!a || !a.enabled) return;
      const now = Date.now();
      // the same press seen by the WebView and by the menu bar: run it once
      const l = last.current;
      if (l && l.id === id && l.from !== from && now - l.at < DEDUPE_MS) return;
      last.current = { id, at: now, from };
      a.run();
    };
    const onKey = (e: KeyboardEvent) => {
      const a = current.current.find((x) => matches(x, e));
      if (!a) return;
      e.preventDefault();
      run(a.id, "key");
    };
    window.addEventListener("keydown", onKey);
    let unlisten: (() => void) | undefined;
    let disposed = false;
    onMenu((id) => run(id, "menu")).then(
      (u) => {
        if (disposed) u();
        else unlisten = u;
      },
      () => {
        /* web preview: no menu bar */
      },
    );
    return () => {
      disposed = true;
      window.removeEventListener("keydown", onKey);
      unlisten?.();
    };
  }, []);
}

/** ⌘F: the search box of the area in use (marked `data-find`). */
export function focusFind(): boolean {
  const boxes = [...document.querySelectorAll<HTMLInputElement>("main [data-find]")].filter((b) => !b.disabled && b.getClientRects().length > 0);
  // in tests (no layout) every element has no rects: take the first
  const box = boxes[0] ?? document.querySelector<HTMLInputElement>("main [data-find]:not([disabled])");
  if (!box) return false;
  box.focus();
  box.select();
  return true;
}

/** Clicks a visible button marked `data-action` (the same button a mouse would use). */
export function clickAction(name: string): boolean {
  const b = document.querySelector<HTMLButtonElement>(`main [data-action="${name}"]`);
  if (!b || b.disabled) return false;
  b.click();
  return true;
}

/**
 * Presses `main [data-action=name]` as soon as it exists and is enabled, for
 * actions that need a view to finish loading first (e.g. Jump to first
 * difference right after opening the sample). Resolves false after `timeoutMs`.
 */
export function clickActionWhenReady(name: string, timeoutMs = 3000, everyMs = 50): Promise<boolean> {
  const until = Date.now() + timeoutMs;
  return new Promise((resolve) => {
    const tryClick = () => {
      if (clickAction(name)) return resolve(true);
      if (Date.now() >= until) return resolve(false);
      window.setTimeout(tryClick, everyMs);
    };
    tryClick();
  });
}
