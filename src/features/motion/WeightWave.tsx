import { useLayoutEffect, useRef } from "react";
import "@fontsource-variable/space-grotesk/wght.css";
import { clamp, spring, step } from "./spring";
import "./motion.css";

// Weight wave (after designbookmark.com/motion/weight-wave): each letter's
// weight is a spring pulled toward a bell curve around the pointer, so a
// swell of bold rolls through the word as you move. With nobody pointing,
// the swell sweeps back and forth by itself (every 4.6 s, as in wave.js).
// Springs as in wave.js: letters 260/22, swell position 150/22.
//
// Desktop changes: the font is Space Grotesk Variable (weights 300–700, the
// project's display face); the sweep pauses while the window is in the
// background or hidden, so an idle welcome window costs nothing; the
// lightest letters keep 62 % opacity (not 42 %) so the title stays readable.
// Reduce Motion: the word stands still at its normal bold weight.

const LIGHT = 300;
const BOLD = 700;
const SPREAD = 0.13; // width of the swell, as a share of the word
const PERIOD = 4.6;
const FLOOR = 0.62;

const reducedMotion = () => typeof window.matchMedia === "function" && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
const windowAwake = () => !document.hidden && document.documentElement.dataset.window !== "inactive";

export function WeightWave({ text, className }: { text: string; className?: string }) {
  const root = useRef<HTMLSpanElement>(null);

  useLayoutEffect(() => {
    const el = root.current;
    const zone = el?.parentElement?.parentElement ?? el?.parentElement;
    if (!el || !zone || reducedMotion()) return;
    el.classList.add("is-live");
    const spans = [...el.querySelectorAll<HTMLElement>(".wave-ch")];
    const letters = spans.map((s) => ({ s, w: spring(LIGHT, 260, 22) }));
    const focus = spring(-0.2, 150, 22); // 0 = left end of the word, 1 = right end
    let hover = false;
    let t = 0;
    let raf = 0;
    let last = 0;

    const tick = (now: number) => {
      const dt = Math.min((now - last) / 1000, 1 / 30);
      last = now;
      const awake = windowAwake();
      if (!hover && awake) {
        t += dt;
        focus.t = -0.06 + 1.12 * (0.5 - 0.5 * Math.cos((t * Math.PI * 2) / PERIOD));
      }
      for (let k = 0; k < 4; k++) {
        step(focus, dt / 4);
        for (const l of letters) step(l.w, dt / 4);
      }
      // read every centre first, then write, so the word lays out once a frame
      const total = el.offsetWidth || 1;
      const centres = letters.map((l) => (l.s.offsetLeft + l.s.offsetWidth / 2) / total);
      let moving = Math.abs(focus.v) > 1e-3 || Math.abs(focus.x - focus.t) > 1e-3;
      letters.forEach((l, k) => {
        const d = ((centres[k] ?? 0) - focus.x) / SPREAD;
        l.w.t = LIGHT + (BOLD - LIGHT) * Math.exp(-d * d);
        l.s.style.fontWeight = clamp(l.w.x, LIGHT, BOLD).toFixed(1);
        l.s.style.opacity = (FLOOR + (1 - FLOOR) * clamp((l.w.x - LIGHT) / (BOLD - LIGHT), 0, 1)).toFixed(3);
        if (Math.abs(l.w.v) > 0.05 || Math.abs(l.w.x - l.w.t) > 0.5) moving = true;
      });
      // keep going while sweeping or settling; sleep when parked in the background
      raf = (!hover && awake) || moving ? requestAnimationFrame(tick) : 0;
    };
    const wake = () => {
      if (raf) return;
      last = performance.now();
      raf = requestAnimationFrame(tick);
    };
    const onMove = (e: PointerEvent) => {
      const r = el.getBoundingClientRect();
      hover = true;
      focus.t = (e.clientX - r.left) / (r.width || 1);
      wake();
    };
    const onLeave = () => {
      hover = false;
      t = 0;
      wake();
    };
    const watch = new MutationObserver(wake);
    watch.observe(document.documentElement, { attributes: true, attributeFilter: ["data-window"] });
    document.addEventListener("visibilitychange", wake);
    zone.addEventListener("pointermove", onMove);
    zone.addEventListener("pointerleave", onLeave);
    wake();
    return () => {
      cancelAnimationFrame(raf);
      watch.disconnect();
      document.removeEventListener("visibilitychange", wake);
      zone.removeEventListener("pointermove", onMove);
      zone.removeEventListener("pointerleave", onLeave);
      el.classList.remove("is-live");
      spans.forEach((s) => s.removeAttribute("style"));
    };
  }, [text]);

  return (
    <span ref={root} className={["wave", className].filter(Boolean).join(" ")}>
      <span className="visually-hidden">{text}</span>
      {[...text].map((ch, i) => (
        <span key={i} className="wave-ch" aria-hidden="true">
          {ch}
        </span>
      ))}
    </span>
  );
}
