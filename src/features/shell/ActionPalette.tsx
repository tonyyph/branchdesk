import { useLayoutEffect, useMemo, useRef, useState } from "react";
import type { ChangeEvent, KeyboardEvent } from "react";
import { ACTION_GROUPS, shortcutText, type Action } from "./commands";
import "./shell.css";

interface Props {
  actions: Action[];
  onClose(): void;
}

/** Every word typed must start a word of the label or group ("go no" → "Go to Notes"). */
export function filterActions(actions: Action[], query: string): Action[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) return actions;
  return actions.filter((a) => {
    const hay = `${a.group} ${a.label}`.toLowerCase().split(/[^a-z0-9à-ỹ]+/i);
    return words.every((w) => hay.some((h) => h.startsWith(w)));
  });
}

/** The palette's state and keys, shared by the ⌘K dialog and the top bar's command field. */
export function usePalette(actions: Action[], onClose: () => void) {
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);
  const input = useRef<HTMLInputElement>(null);
  const before = useRef<Element | null>(null);
  const shown = useMemo(() => {
    const rank = (a: Action) => ACTION_GROUPS.indexOf(a.group);
    // stable: actions keep their order inside a group
    return filterActions(actions, query)
      .map((a, i) => ({ a, i }))
      .sort((x, y) => rank(x.a) - rank(y.a) || x.i - y.i)
      .map((x) => x.a);
  }, [actions, query]);
  const index = Math.min(active, Math.max(0, shown.length - 1));
  const current = shown[index];

  // in the same commit as the box appears: nothing can type into the old focus meanwhile
  useLayoutEffect(() => {
    before.current = document.activeElement;
    input.current?.focus({ preventScroll: true });
    // opened from the menu bar, WebKit can hand focus back to the page as the
    // menu closes: take it again on the next frame if it went elsewhere
    const again = requestAnimationFrame(() => {
      if (input.current && document.activeElement !== input.current) input.current.focus({ preventScroll: true });
    });
    return () => {
      cancelAnimationFrame(again);
      // back to where the person was
      if (before.current instanceof HTMLElement && document.contains(before.current)) before.current.focus();
    };
  }, []);

  function run(a: Action | undefined) {
    if (!a || !a.enabled) return;
    onClose();
    // after the palette is gone, so focus moves where the action puts it
    window.setTimeout(() => a.run(), 0);
  }

  function onKeyDown(e: KeyboardEvent) {
    switch (e.key) {
      case "ArrowDown":
        e.preventDefault();
        setActive(Math.min(shown.length - 1, index + 1));
        break;
      case "ArrowUp":
        e.preventDefault();
        setActive(Math.max(0, index - 1));
        break;
      case "Enter":
        e.preventDefault();
        run(current);
        break;
      case "Escape":
        e.preventDefault();
        onClose();
        break;
      case "Tab":
        // the palette is modal: keep focus in the box
        e.preventDefault();
        break;
    }
  }

  const inputProps = {
    ref: input,
    role: "combobox",
    "aria-expanded": true,
    "aria-controls": "palette-list",
    "aria-autocomplete": "list" as const,
    "aria-activedescendant": current ? `palette-${current.id}` : undefined,
    "aria-label": "Find an action",
    value: query,
    onChange: (e: ChangeEvent<HTMLInputElement>) => {
      setQuery(e.target.value);
      setActive(0);
    },
    onKeyDown,
  };
  return { query, shown, index, setActive, run, inputProps };
}

/** The list of matching actions (both palette forms). */
export function PaletteList({ model, className = "" }: { model: ReturnType<typeof usePalette>; className?: string }) {
  const { query, shown, index, setActive, run } = model;
  return (
    <ul id="palette-list" className={`palette-list ${className}`} role="listbox" aria-label="Actions">
      {shown.length === 0 && (
        <li className="palette-empty muted" role="presentation">
          No action matches “{query}”.
        </li>
      )}
      {shown.map((a, i) => {
        const head = a.group !== shown[i - 1]?.group ? a.group : null;
        return (
          <li key={a.id} role="presentation">
            {head && (
              <div className="palette-group" aria-hidden="true">
                {head}
              </div>
            )}
            <div
              id={`palette-${a.id}`}
              role="option"
              aria-selected={i === index}
              aria-disabled={!a.enabled}
              className={`palette-item${i === index ? " is-active" : ""}${a.enabled ? "" : " is-disabled"}`}
              onMouseMove={() => setActive(i)}
              onClick={() => run(a)}
            >
              <span className="palette-label">{a.label}</span>
              {!a.enabled && a.disabledReason && <span className="palette-reason">{a.disabledReason}</span>}
              {a.key && <kbd className="palette-key">{shortcutText(a)}</kbd>}
            </div>
          </li>
        );
      })}
    </ul>
  );
}

/** ⌘K: type to find an action, ↑/↓ to choose, Return to run, Esc to close. The welcome window's form; the workspace opens it in the top bar's command field. */
export function ActionPalette({ actions, onClose }: Props) {
  const model = usePalette(actions, onClose);
  return (
    <div className="palette-backdrop" onMouseDown={onClose}>
      <div className="palette" role="dialog" aria-modal="true" aria-label="Actions" onMouseDown={(e) => e.stopPropagation()}>
        <input className="palette-input" placeholder="Type an action" {...model.inputProps} />
        <PaletteList model={model} />
      </div>
    </div>
  );
}
