import { useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import type { TextareaHTMLAttributes } from "react";
import { SpringLoop, clamp, spring, type Spring } from "../motion/spring";

// Ghost suggestion (after designbookmark.com/motion/ghost-suggestion): the
// rest of a sentence waits in a dim colour after what is typed, with a Tab key
// beside it. Tab accepts: each suggested letter turns bright with a small hop,
// left to right. Esc dismisses it. Springs as in the original ghost.js: the
// Tab key 520/24 (kicked down at −9 to leave), each letter's fade 300/30 and
// hop 520/16 (kicked at −70 px/s); letters appear 8 ms apart and light 16 ms
// apart. The suggestion is drawn on a layer over the textarea that copies its
// box, so the textarea stays a plain textarea (selection, undo, VoiceOver).

const TAB_SPRING = [520, 24] as const;
const FADE_SPRING = [300, 30] as const;
const HOP_SPRING = [520, 16] as const;
const APPEAR_STAGGER = 0.008;
const ACCEPT_STAGGER = 0.016;

interface Letter {
  el: HTMLSpanElement;
  o: Spring;
  y: Spring;
}

const reducedMotion = () => typeof window.matchMedia === "function" && window.matchMedia("(prefers-reduced-motion: reduce)").matches;

type Props = Omit<TextareaHTMLAttributes<HTMLTextAreaElement>, "value" | "onChange"> & {
  value: string;
  onValue(v: string): void;
  /** The whole sentence offered; shown while what is typed is the start of it. */
  suggestion?: string | null;
};

export function GhostTextarea({ value, onValue, suggestion, className = "", placeholder, onKeyDown, onFocus, onBlur, "aria-describedby": describedBy, ...rest }: Props) {
  const ta = useRef<HTMLTextAreaElement>(null);
  const layer = useRef<HTMLDivElement>(null);
  const ghost = useRef<HTMLSpanElement>(null);
  const tab = useRef<HTMLSpanElement>(null);
  const hintId = useId();
  const [focused, setFocused] = useState(false);
  const [dismissed, setDismissed] = useState(false);
  // while accepting: the length typed before Tab (the layer draws the text)
  const [accepting, setAccepting] = useState<number | null>(null);

  const offered =
    accepting === null &&
    !dismissed &&
    focused &&
    !!suggestion &&
    value.length < suggestion.length &&
    suggestion.toLowerCase().startsWith(value.toLowerCase());
  const rest_ = offered && suggestion ? suggestion.slice(value.length) : "";

  // one loop for this field; letters are rebuilt when the offer changes
  const engine = useRef<{ loop: SpringLoop; tabS: Spring; letters: Letter[] } | null>(null);
  useEffect(() => {
    const letters: Letter[] = [];
    const tabS = spring(0, ...TAB_SPRING);
    const loop = new SpringLoop(() => {
      const e = engine.current;
      if (!e) return;
      const t = clamp(e.tabS.x, -0.2, 1.2);
      if (tab.current) {
        tab.current.style.opacity = clamp(t, 0, 1).toFixed(3);
        tab.current.style.transform = `scale(${(0.6 + 0.4 * clamp(t, 0, 1.2)).toFixed(4)})`;
      }
      for (const l of e.letters) {
        l.el.style.opacity = clamp(l.o.x, 0, 1).toFixed(3);
        l.el.style.transform = `translateY(${l.y.x.toFixed(2)}px)`;
      }
    });
    loop.add(tabS);
    engine.current = { loop, tabS, letters };
    return () => {
      loop.stop();
      engine.current = null;
    };
  }, []);

  // build the offered letters: one unbreakable span per word, so a line only wraps between words
  useLayoutEffect(() => {
    const e = engine.current;
    const host = ghost.current;
    if (!e || !host || accepting !== null) return;
    e.letters.forEach((l) => (e.loop.remove(l.o), e.loop.remove(l.y)));
    e.letters.length = 0;
    host.replaceChildren();
    if (!rest_) {
      e.tabS.t = 0;
      e.tabS.x = 0;
      e.loop.wake();
      return;
    }
    const reduce = reducedMotion();
    for (const part of rest_.split(/( )/)) {
      if (part === "") continue;
      if (part === " ") {
        host.append(" ");
        continue;
      }
      const word = document.createElement("span");
      word.style.whiteSpace = "nowrap";
      host.appendChild(word);
      for (const ch of part) {
        const el = document.createElement("span");
        el.className = "ghost-ch";
        el.textContent = ch;
        el.style.opacity = "0";
        word.appendChild(el);
        e.letters.push({ el, o: e.loop.add(spring(0, ...FADE_SPRING)), y: e.loop.add(spring(0, ...HOP_SPRING)) });
      }
    }
    e.letters.forEach((l, i) => {
      if (reduce) l.o.x = l.o.t = 1;
      else e.loop.after(i * APPEAR_STAGGER, () => (l.o.t = 1));
    });
    e.tabS.t = 1;
    e.loop.wake();
    // a new offer rebuilds; accepting keeps the letters it lights until it ends
  }, [rest_, accepting]);

  function accept() {
    const e = engine.current;
    if (!offered || !suggestion || !e) return;
    const reduce = reducedMotion();
    setAccepting(value.length);
    onValue(suggestion);
    e.tabS.v = reduce ? 0 : -9; // the key goes down and away
    e.tabS.t = 0;
    e.letters.forEach((l, i) =>
      e.loop.after(reduce ? 0 : i * ACCEPT_STAGGER, () => {
        l.el.classList.add("is-ok");
        if (!reduce) l.y.v = -70;
        l.o.t = 1;
      }),
    );
    e.loop.after(e.letters.length * ACCEPT_STAGGER + 0.45, () => setAccepting(null));
    e.loop.wake();
    requestAnimationFrame(() => {
      const el = ta.current;
      if (el) el.setSelectionRange(suggestion.length, suggestion.length);
    });
  }

  // the layer follows the textarea's scroll
  const syncScroll = () => {
    if (layer.current && ta.current) layer.current.scrollTop = ta.current.scrollTop;
  };

  const typed = accepting !== null ? value.slice(0, accepting) : value;
  return (
    <div className={`ghost-field${accepting !== null ? " is-accepting" : ""}`}>
      <textarea
        ref={ta}
        className={className}
        value={value}
        placeholder={offered ? undefined : placeholder}
        aria-describedby={[describedBy, offered ? hintId : null].filter(Boolean).join(" ") || undefined}
        onChange={(e) => {
          setDismissed(false);
          onValue(e.target.value);
        }}
        onKeyDown={(e) => {
          if (offered && e.key === "Tab" && !e.shiftKey && !e.altKey && !e.metaKey && !e.ctrlKey) {
            e.preventDefault();
            accept();
            return;
          }
          if (offered && e.key === "Escape") {
            // the first Esc only dismisses the suggestion; it does not close the row details
            e.preventDefault();
            e.stopPropagation();
            e.nativeEvent.stopImmediatePropagation();
            setDismissed(true);
            return;
          }
          onKeyDown?.(e);
        }}
        onFocus={(e) => {
          setFocused(true);
          onFocus?.(e);
        }}
        onBlur={(e) => {
          setFocused(false);
          onBlur?.(e);
        }}
        onScroll={syncScroll}
        {...rest}
      />
      <div ref={layer} className="ghost-layer" aria-hidden="true">
        <span className="ghost-typed">{typed}</span>
        <span ref={ghost} className="ghost-rest" />
        <span ref={tab} className="ghost-tab" style={{ opacity: 0 }}>
          Tab
        </span>
      </div>
      {offered && (
        <span id={hintId} className="visually-hidden">
          Suggestion: {suggestion}. Press Tab to use it, Escape to dismiss it.
        </span>
      )}
    </div>
  );
}
