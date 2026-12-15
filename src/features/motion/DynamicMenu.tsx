import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { ReactNode } from "react";
import { SpringLoop, clamp, spring, type Spring } from "./spring";
import "./motion.css";

// Dynamic menu (after designbookmark.com/motion/dynamic-menu): a small pill
// with a two-line toggle. Open, it springs into a panel, the lines turn into
// a cross and the items rise in one by one; closing drops them in reverse.
// Springs as in menu.js: width 320/26, height 240/22 (softer, so it lands
// after widening), cross 380/24, each item 260/22; items 50 ms apart after
// 80 ms opening, 30 ms apart closing.
//
// Sized for the 32 px top bar (pill 32 px, rows 32 px, panel radius = the
// popover radius). No self-opening demo loop. Esc or a click outside closes
// it and focus goes back to the pill.

export interface DynamicMenuItem {
  id: string;
  label: string;
  icon?: ReactNode;
  badge?: string | undefined;
  /** Spoken with the item, e.g. "7 runs". */
  description?: string | undefined;
  current?: boolean;
}

const PILL_H = 32;
const ROW_H = 32;
const OPEN_W = 248;
const PAD_TOP = 4;
const PAD_BOTTOM = 6;
// pill = left pad + title + gap + toggle + right pad (CSS: 12 / 6 / 20 / 6)
const pillWidth = (h: HTMLElement) => Math.ceil((h.querySelector<HTMLElement>(".dmenu-title")?.offsetWidth ?? 60) + 12 + 6 + 20 + 6);
const reducedMotion = () => typeof window.matchMedia === "function" && window.matchMedia("(prefers-reduced-motion: reduce)").matches;

export function DynamicMenu({ label, title, items, onPick }: { label: string; title: string; items: DynamicMenuItem[]; onPick(id: string): void }) {
  const box = useRef<HTMLDivElement>(null);
  const head = useRef<HTMLButtonElement>(null);
  const engine = useRef<{ loop: SpringLoop; W: Spring; H: Spring; X: Spring; rows: Spring[]; closedW: number } | null>(null);
  const [open, setOpen] = useState(false);
  const openRef = useRef(false);

  useLayoutEffect(() => {
    const el = box.current, h = head.current;
    if (!el || !h) return;
    const closedW = pillWidth(h);
    const W = spring(closedW, 320, 26), H = spring(PILL_H, 240, 22), X = spring(0, 380, 24);
    const rows: Spring[] = [];
    const loop = new SpringLoop(() => {
      el.style.width = `${W.x.toFixed(2)}px`;
      el.style.height = `${H.x.toFixed(2)}px`;
      const x = clamp(X.x, -0.1, 1.1);
      el.style.borderRadius = `${(16 - 4 * clamp(X.x, 0, 1)).toFixed(2)}px`;
      const [b1, b2] = el.querySelectorAll<HTMLElement>(".dmenu-tog i");
      // two lines 6 px apart meet in the middle and turn 45° each way
      if (b1) b1.style.transform = `translateY(${(-3 * (1 - x)).toFixed(2)}px) rotate(${(45 * x).toFixed(2)}deg)`;
      if (b2) b2.style.transform = `translateY(${(3 * (1 - x)).toFixed(2)}px) rotate(${(-45 * x).toFixed(2)}deg)`;
      el.querySelectorAll<HTMLElement>(".dmenu-list li").forEach((li, i) => {
        const s = rows[i];
        if (!s) return;
        li.style.opacity = clamp(s.x, 0, 1).toFixed(3);
        li.style.transform = `translateY(${((1 - s.x) * 12).toFixed(2)}px)`;
      });
    });
    [W, H, X].forEach((s) => loop.add(s));
    engine.current = { loop, W, H, X, rows, closedW };
    return () => {
      loop.stop();
      engine.current = null;
    };
  }, []);

  // the pill's width follows its title while closed
  useLayoutEffect(() => {
    const e = engine.current, h = head.current;
    if (!e || !h) return;
    e.closedW = pillWidth(h);
    box.current?.parentElement?.style.setProperty("--dmenu-w", `${e.closedW}px`);
    if (!openRef.current) {
      e.W.t = e.closedW;
      e.W.x = e.closedW;
      e.loop.wake();
    }
  }, [title]);

  const set = (o: boolean) => {
    const e = engine.current;
    if (!e) return;
    openRef.current = o;
    setOpen(o);
    const n = items.length;
    while (e.rows.length < n) e.rows.push(e.loop.add(spring(0, 260, 22)));
    e.W.t = o ? Math.max(OPEN_W, e.closedW) : e.closedW;
    e.H.t = o ? PILL_H + PAD_TOP + n * ROW_H + PAD_BOTTOM : PILL_H;
    e.X.t = o ? 1 : 0;
    const reduce = reducedMotion();
    e.rows.forEach((s, i) => {
      if (reduce) {
        s.t = s.x = o ? 1 : 0;
        return;
      }
      e.loop.after(o ? 0.08 + i * 0.05 : (n - 1 - i) * 0.03, () => (s.t = openRef.current ? 1 : 0));
    });
    if (reduce) [e.W, e.H, e.X].forEach((s) => (s.x = s.t));
    e.loop.wake();
  };

  useEffect(() => {
    if (!open) return;
    const onDown = (ev: PointerEvent) => {
      if (!box.current?.contains(ev.target as Node)) set(false);
    };
    const onKey = (ev: KeyboardEvent) => {
      if (ev.key !== "Escape") return;
      ev.preventDefault();
      ev.stopPropagation();
      set(false);
      head.current?.focus();
    };
    document.addEventListener("pointerdown", onDown, true);
    document.addEventListener("keydown", onKey, true);
    return () => {
      document.removeEventListener("pointerdown", onDown, true);
      document.removeEventListener("keydown", onKey, true);
    };
    // set only reads refs
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open]);

  return (
    <div className="dmenu-slot">
      <div ref={box} className={`dmenu${open ? " is-open" : ""}`}>
        <button
          ref={head}
          type="button"
          className="dmenu-head"
          aria-label={`${label}: ${title}`}
          aria-expanded={open}
          aria-controls="dmenu-list"
          onClick={() => set(!open)}
        >
          <span className="dmenu-title">{title}</span>
          <span className="dmenu-tog" aria-hidden="true">
            <i />
            <i />
          </span>
        </button>
        <ul className="dmenu-list" id="dmenu-list" aria-label={label} inert={!open}>
          {items.map((it) => (
            <li key={it.id}>
              <button
                type="button"
                aria-current={it.current ? "page" : undefined}
                aria-description={it.description}
                onClick={() => {
                  set(false);
                  head.current?.focus();
                  onPick(it.id);
                }}
              >
                {it.icon}
                <span className="dmenu-label">{it.label}</span>
                {it.badge ? (
                  <span className="dmenu-badge" aria-hidden="true">
                    {it.badge}
                  </span>
                ) : null}
              </button>
            </li>
          ))}
        </ul>
      </div>
    </div>
  );
}
