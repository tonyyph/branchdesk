import { useRef } from "react";
import type { KeyboardEvent, PointerEvent } from "react";
import "./ui.css";

interface Props {
  /** Read by VoiceOver: "Resize sidebar". */
  label: string;
  value: number;
  min: number;
  max: number;
  /** The width Return / double-click restores. */
  initial: number;
  /** `left`: the pane is left of the handle (dragging right widens it); `bottom`: below it (dragging up makes it taller). */
  pane: "left" | "right" | "bottom";
  onChange(width: number): void;
  className?: string;
}

const STEP = 16;

/** A pane edge: drag it, or focus it and use ←/→ (↑/↓ for a bottom pane; ⇧ for bigger steps), Home/End, Return to reset. */
export function Splitter({ label, value, min, max, initial, pane, onChange, className }: Props) {
  const drag = useRef<{ x: number; start: number } | null>(null);
  const vertical = pane === "bottom";
  const clamp = (v: number) => Math.round(Math.min(max, Math.max(min, v)));
  // several keys can arrive before the next render (key repeat): count from the last value sent
  const sent = useRef<{ from: number; to: number } | null>(null);
  const base = () => clamp(sent.current && sent.current.from === value ? sent.current.to : value);
  const change = (v: number) => {
    sent.current = { from: value, to: v };
    onChange(v);
  };
  const sign = pane === "left" ? 1 : -1;
  const at = (e: PointerEvent<HTMLDivElement>) => (vertical ? e.clientY : e.clientX);

  function onPointerDown(e: PointerEvent<HTMLDivElement>) {
    if (e.button !== 0) return;
    e.preventDefault();
    e.currentTarget.setPointerCapture?.(e.pointerId);
    e.currentTarget.focus();
    // lets the layout drop its own width animation while the pane follows the pointer
    e.currentTarget.dataset.dragging = "";
    drag.current = { x: at(e), start: value };
  }
  function onPointerMove(e: PointerEvent<HTMLDivElement>) {
    const d = drag.current;
    if (!d) return;
    change(clamp(d.start + sign * (at(e) - d.x)));
  }
  function onPointerUp(e: PointerEvent<HTMLDivElement>) {
    drag.current = null;
    delete e.currentTarget.dataset.dragging;
    e.currentTarget.releasePointerCapture?.(e.pointerId);
  }
  function onKeyDown(e: KeyboardEvent<HTMLDivElement>) {
    const step = e.shiftKey ? STEP * 4 : STEP;
    const by = (n: number) => {
      e.preventDefault();
      change(clamp(base() + n));
    };
    switch (vertical ? { ArrowUp: "grow", ArrowDown: "shrink" }[e.key] ?? e.key : e.key) {
      case "grow":
        return by(step);
      case "shrink":
        return by(-step);
      case "ArrowLeft":
        if (vertical) return;
        return by(-sign * step);
      case "ArrowRight":
        if (vertical) return;
        return by(sign * step);
      case "Home":
        e.preventDefault();
        return change(min);
      case "End":
        e.preventDefault();
        return change(max);
      case "Enter":
        e.preventDefault();
        return change(clamp(initial));
    }
  }

  return (
    <div
      role="separator"
      aria-orientation={vertical ? "horizontal" : "vertical"}
      aria-label={label}
      aria-valuemin={min}
      aria-valuemax={max}
      aria-valuenow={value}
      aria-valuetext={`${value} points ${vertical ? "high" : "wide"}`}
      tabIndex={0}
      title={`${label} — drag, or use ${vertical ? "↑ ↓" : "← →"} (Return resets)`}
      className={`splitter${className ? ` ${className}` : ""}`}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={onPointerUp}
      onPointerCancel={onPointerUp}
      onDoubleClick={() => change(initial)}
      onKeyDown={onKeyDown}
    />
  );
}
