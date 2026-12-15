import { useEffect, useLayoutEffect, useRef } from "react";
import { SpringLoop, clamp, spring, type Spring } from "./spring";
import "./motion.css";

// Checkbox list (after designbookmark.com/motion/checkbox-list): a box fills
// with a pop, the check draws itself, and a line runs across the text from
// left to right while it dims; the done count rolls. Springs as in check.js:
// fill 300/24, pop 520/13 (kicked to 0.7 at +5), check 160/20 after 80 ms,
// strike 140/22 after 160 ms, count 260/22.
//
// Here it shows progress the app knows (steps done), so the rows are a list,
// not toggles: ticking happens when the step is done, never by clicking.

export interface ChecklistItem {
  label: string;
  done: boolean;
}

interface Row {
  f: Spring;
  p: Spring;
  c: Spring;
  k: Spring;
  on: boolean;
}

const reducedMotion = () => typeof window.matchMedia === "function" && window.matchMedia("(prefers-reduced-motion: reduce)").matches;

export function Checklist({ title, items }: { title: string; items: ChecklistItem[] }) {
  const root = useRef<HTMLDivElement>(null);
  const engine = useRef<{ loop: SpringLoop; rows: Row[]; cnt: Spring } | null>(null);
  const doneCount = items.filter((i) => i.done).length;

  useLayoutEffect(() => {
    const el = root.current;
    if (!el) return;
    const rows: Row[] = [];
    const cnt = spring(0, 260, 22);
    const loop = new SpringLoop(() => {
      const boxes = el.querySelectorAll<HTMLElement>(".check-box");
      const paths = el.querySelectorAll<SVGPathElement>(".check-box path");
      const strikes = el.querySelectorAll<HTMLElement>(".check-strike");
      el.querySelectorAll<HTMLElement>(".check-count-col span").forEach((s) => (s.style.transform = `translateY(${(-16 * cnt.x).toFixed(2)}px)`));
      rows.forEach((r, i) => {
        const f = clamp(r.f.x, 0, 1);
        const box = boxes[i], path = paths[i], strike = strikes[i];
        if (box) {
          box.style.background = f > 0.01 ? `color-mix(in srgb, var(--add) ${(f * 100).toFixed(1)}%, var(--check-empty))` : "";
          box.style.transform = `scale(${r.p.x.toFixed(4)})`;
        }
        if (path) path.style.strokeDashoffset = (18 * (1 - clamp(r.c.x, 0, 1))).toFixed(2);
        if (strike) strike.style.width = `${(clamp(r.k.x, 0, 1) * 100).toFixed(2)}%`;
      });
    });
    loop.add(cnt);
    engine.current = { loop, rows, cnt };
    return () => {
      loop.stop();
      engine.current = null;
    };
  }, []);

  // follow the items: the first time without motion (what is already done shows done)
  const first = useRef(true);
  useEffect(() => {
    const e = engine.current;
    if (!e) return;
    const reduce = reducedMotion() || first.current;
    first.current = false;
    items.forEach((it, i) => {
      let r = e.rows[i];
      if (!r) {
        r = { f: e.loop.add(spring(0, 300, 24)), p: e.loop.add(spring(1, 520, 13)), c: e.loop.add(spring(0, 160, 20)), k: e.loop.add(spring(0, 140, 22)), on: false };
        e.rows[i] = r;
      }
      if (r.on === it.done) return;
      const row = r;
      row.on = it.done;
      row.f.t = it.done ? 1 : 0;
      if (reduce) {
        row.f.x = row.f.t;
        row.c.x = row.c.t = row.k.x = row.k.t = it.done ? 1 : 0;
        return;
      }
      row.p.x = it.done ? 0.7 : 0.85;
      row.p.v = 5;
      if (it.done) {
        e.loop.after(0.08, () => row.on && (row.c.t = 1));
        e.loop.after(0.16, () => row.on && (row.k.t = 1));
      } else {
        row.c.t = 0;
        row.k.t = 0;
      }
    });
    e.cnt.t = doneCount;
    if (reduce) e.cnt.x = doneCount;
    e.loop.wake();
  }, [items, doneCount]);

  return (
    <div ref={root} className="check">
      <div className="check-head">
        <b>{title}</b>
        <span className="check-count" aria-label={`${doneCount} of ${items.length} done`}>
          <span className="check-count-col" aria-hidden="true">
            {items.map((_, i) => (
              <span key={i}>{i}</span>
            ))}
            <span>{items.length}</span>
          </span>
          <span aria-hidden="true">of {items.length} done</span>
        </span>
      </div>
      <ol className="check-list">
        {items.map((it, i) => (
          <li key={i} className={it.done ? "is-done" : undefined}>
            <span className="check-box" aria-hidden="true">
              <svg viewBox="0 0 24 24">
                <path d="M6 12.5l4 4L18 8" style={{ strokeDasharray: 18, strokeDashoffset: 18 }} />
              </svg>
            </span>
            <span className="check-text">
              <span className="visually-hidden">{it.done ? "Done: " : "To do: "}</span>
              {it.label}
              <i className="check-strike" aria-hidden="true" />
            </span>
          </li>
        ))}
      </ol>
    </div>
  );
}
