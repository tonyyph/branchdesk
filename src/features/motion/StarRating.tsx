import { useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import type { KeyboardEvent } from "react";
import { SpringLoop, clamp, spring, type Spring } from "./spring";
import "./motion.css";

// Star rating (after designbookmark.com/motion/star-rating): stars fill one
// after another up to the one you point at, each popping as it lights, and
// the word under them rolls to match. Springs as in stars.js: fill 300/24,
// pop 520/13 (kicked to 0.7 at +7), word 260/22; stars light 50 ms apart.
// Saved for later use (not placed on a page yet). It is a radio group:
// ←/→ change the rating, the pointer previews it, a click sets it.

const STAR = "M12 3.2l2.6 5.5 6 .8-4.4 4.1 1.1 5.9L12 16.6l-5.3 2.9 1.1-5.9-4.4-4.1 6-.8z";
const STAGGER = 0.05;

interface Star {
  f: Spring;
  p: Spring;
  lit: boolean;
}

const reducedMotion = () => typeof window.matchMedia === "function" && window.matchMedia("(prefers-reduced-motion: reduce)").matches;

export interface StarRatingProps {
  /** The question above the stars. */
  label: string;
  /** Words for 0…5 stars: index 0 is shown before any choice. */
  words: readonly [string, string, string, string, string, string];
  value: number;
  onChange(v: number): void;
}

export function StarRating({ label, words, value, onChange }: StarRatingProps) {
  const root = useRef<HTMLDivElement>(null);
  const engine = useRef<{ loop: SpringLoop; stars: Star[]; wd: Spring } | null>(null);
  const [shown, setShown] = useState(value);
  const qId = useId();

  useLayoutEffect(() => {
    const el = root.current;
    if (!el) return;
    const wd = spring(value, 260, 22);
    const stars: Star[] = Array.from({ length: 5 }, (_, i) => {
      const on = i < value;
      return { f: spring(on ? 1 : 0, 300, 24), p: spring(1, 520, 13), lit: on };
    });
    const loop = new SpringLoop(() => {
      const svgs = el.querySelectorAll<SVGElement>(".star svg");
      const paths = el.querySelectorAll<SVGPathElement>(".star path");
      stars.forEach((s, i) => {
        const f = clamp(s.f.x, 0, 1);
        const path = paths[i], svg = svgs[i];
        if (path) path.style.fill = f > 0.01 ? `color-mix(in srgb, var(--amber) ${(f * 100).toFixed(1)}%, var(--star-empty))` : "";
        if (svg) svg.style.transform = `scale(${s.p.x.toFixed(4)})`;
      });
      const col = el.querySelector<HTMLElement>(".star-words");
      if (col) col.style.transform = `translateY(${(-20 * wd.x).toFixed(2)}px)`;
    });
    loop.add(wd);
    stars.forEach((s) => (loop.add(s.f), loop.add(s.p)));
    engine.current = { loop, stars, wd };
    loop.wake();
    return () => {
      loop.stop();
      engine.current = null;
    };
    // built once; `shown` drives it from here
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    const e = engine.current;
    if (!e) return;
    const reduce = reducedMotion();
    e.wd.t = shown;
    if (reduce) e.wd.x = shown;
    e.stars.forEach((s, i) => {
      const on = i < shown;
      if (on === s.lit) return;
      s.lit = on;
      const go = () => {
        s.f.t = s.lit ? 1 : 0;
        if (reduce) s.f.x = s.f.t;
        else if (s.lit) {
          s.p.x = 0.7;
          s.p.v = 7;
        }
      };
      if (on && !reduce) e.loop.after(i * STAGGER, go);
      else go();
    });
    e.loop.wake();
  }, [shown]);

  const onKey = (e: KeyboardEvent) => {
    const next = e.key === "ArrowRight" || e.key === "ArrowUp" ? value + 1 : e.key === "ArrowLeft" || e.key === "ArrowDown" ? value - 1 : null;
    if (next === null) return;
    e.preventDefault();
    const v = Math.max(1, Math.min(5, next));
    onChange(v);
    setShown(v);
  };

  return (
    <div ref={root} className="stars">
      <p className="stars-q" id={qId}>
        {label}
      </p>
      <div className="stars-row" role="radiogroup" aria-labelledby={qId} onPointerLeave={() => setShown(value)} onKeyDown={onKey}>
        {[1, 2, 3, 4, 5].map((n) => (
          <button
            key={n}
            type="button"
            className="star"
            role="radio"
            aria-checked={value === n}
            aria-label={`${n} star${n === 1 ? "" : "s"}: ${words[n]}`}
            tabIndex={value === n || (value === 0 && n === 1) ? 0 : -1}
            onPointerEnter={() => setShown(n)}
            onFocus={() => setShown(value || 0)}
            onClick={() => {
              onChange(n);
              setShown(n);
            }}
          >
            <svg viewBox="0 0 24 24" aria-hidden="true">
              <path d={STAR} />
            </svg>
          </button>
        ))}
      </div>
      <div className="stars-word" aria-hidden="true">
        <span className="star-words">
          {words.map((w) => (
            <b key={w}>{w}</b>
          ))}
        </span>
      </div>
    </div>
  );
}
