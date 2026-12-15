import { useEffect, useRef } from "react";
import { SpringLoop, clamp, spring, type Spring } from "./spring";
import "./motion.css";

// Word roll (after designbookmark.com/motion/word-roll): the last word of a
// line rolls up and out letter by letter while the next one rolls in from
// below, and its slot stretches to the new width on a spring. Turns by itself;
// click, Return or Space turns it now. Springs as in the original roll.js:
// slot width 320/30, each letter 420/26.

const WIDTH_SPRING = [320, 30] as const;
const LETTER_SPRING = [420, 26] as const;
const TURN_EVERY = 2.4; // s
const OUT_STAGGER = 0.022; // s per letter
const IN_DELAY = 0.06;
const IN_STAGGER = 0.028;

interface Letter {
  el: HTMLSpanElement;
  s: Spring; // 1 = below the slot, 0 = in place, -1 = above
}
interface Word {
  el: HTMLSpanElement;
  letters: Letter[];
  out: boolean;
}

const reducedMotion = () => typeof window.matchMedia === "function" && window.matchMedia("(prefers-reduced-motion: reduce)").matches;

export interface WordRollProps {
  lead: string;
  words: readonly string[];
  className?: string;
}

export function WordRoll({ lead, words, className }: WordRollProps) {
  const root = useRef<HTMLButtonElement>(null);
  const slot = useRef<HTMLSpanElement>(null);
  const turn = useRef<() => void>(() => undefined);

  useEffect(() => {
    const btnEl = root.current;
    const boxEl = slot.current;
    if (!btnEl || !boxEl || words.length === 0) return;
    const btn: HTMLButtonElement = btnEl;
    const box: HTMLSpanElement = boxEl;
    const reduce = reducedMotion();
    let live: Word[] = [];
    let i = 0;

    const loop = new SpringLoop(() => {
      box.style.width = `${width.x}px`;
      for (const w of live)
        for (const l of w.letters) {
          const y = l.s.x;
          l.el.style.transform = `translateY(${y * 105}%)`;
          l.el.style.opacity = String(clamp(1 - Math.abs(y) * 0.9, 0, 1));
        }
    });
    const width = loop.add(spring(0, ...WIDTH_SPRING));

    function make(word: string): Word {
      const el = document.createElement("span");
      el.className = "word-roll-word";
      const letters = [...word].map((ch) => {
        const l = document.createElement("span");
        l.className = "word-roll-ch";
        l.textContent = ch;
        el.appendChild(l);
        return { el: l, s: loop.add(spring(1, ...LETTER_SPRING)) };
      });
      box.appendChild(el);
      return { el, letters, out: false };
    }

    function show(word: string, first: boolean) {
      for (const w of live) {
        if (w.out) continue;
        w.out = true;
        if (reduce) {
          w.el.remove();
          w.letters.forEach((l) => loop.remove(l.s));
          continue;
        }
        w.letters.forEach((l, k) => loop.after(k * OUT_STAGGER, () => (l.s.t = -1)));
        loop.after(1, () => {
          w.el.remove();
          w.letters.forEach((l) => loop.remove(l.s));
        });
      }
      live = live.filter((w) => !w.out || !reduce);
      const w = make(word);
      w.letters.forEach((l, k) => {
        // Reduce Motion: the word is swapped in place, nothing slides
        if (first || reduce) l.s.x = l.s.t = 0;
        else loop.after(IN_DELAY + k * IN_STAGGER, () => (l.s.t = 0));
      });
      live.push(w);
      loop.after(1.1, () => (live = live.filter((x) => !x.out)));
      width.t = w.el.offsetWidth;
      if (first || reduce) width.x = width.t;
      btn.setAttribute("aria-label", `${lead} ${word}`);
      loop.wake();
    }

    let timer = 0;
    const schedule = () => {
      window.clearTimeout(timer);
      timer = window.setTimeout(() => {
        // a hidden window does not turn (and does not queue turns)
        if (document.hidden) schedule();
        else next();
      }, TURN_EVERY * 1000);
    };
    const next = () => {
      i = (i + 1) % words.length;
      show(words[i] as string, false);
      schedule();
    };
    turn.current = next;

    show(words[0] as string, true);
    schedule();
    // the first width was measured before the web font arrived
    let alive = true;
    void document.fonts?.ready.then(() => {
      const w = live[live.length - 1];
      if (alive && w) {
        width.t = w.el.offsetWidth;
        loop.wake();
      }
    });

    return () => {
      alive = false;
      window.clearTimeout(timer);
      loop.stop();
      box.replaceChildren();
    };
  }, [lead, words]);

  return (
    <button ref={root} type="button" className={`word-roll${className ? ` ${className}` : ""}`} aria-label={`${lead} ${words[0] ?? ""}`} onClick={() => turn.current()}>
      <span className="word-roll-lead" aria-hidden="true">
        {lead}
      </span>
      <span ref={slot} className="word-roll-slot" aria-hidden="true" />
    </button>
  );
}
