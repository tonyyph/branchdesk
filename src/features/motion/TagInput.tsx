import { useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { SpringLoop, clamp, spring, type Spring } from "./spring";
import "./motion.css";

// Tag input (after designbookmark.com/motion/tag-input): type a word, press
// Enter, and it turns into a chip that pops into the row; ✕ shrinks a chip
// away and the chips after it slide over on their own. Springs as in
// tags.js: width 340/26 (from 0), scale 420/16 (from 0.5), opacity 300/26;
// a removed chip shrinks to 0.6 and leaves after 0.45 s.
//
// Enter, comma or space adds (a pasted list is split); Backspace in an empty
// field removes the last chip; a word already there pops that chip instead
// of adding it twice. No self-typing demo loop.

interface Chip {
  id: number;
  word: string;
  dead: boolean;
}
interface Anim {
  w: Spring;
  s: Spring;
  o: Spring;
  full: number;
}

export interface TagInputProps {
  label: string;
  placeholder: string;
  /** Shown under the field; replaced by the problem when a word is refused. */
  help: string;
  tags: string[];
  onChange(tags: string[]): void;
  /** Returns why a word can't be added, or null. */
  check?(word: string): string | null;
  max?: number;
}

const SEP = /[\s,]+/;
const reducedMotion = () => typeof window.matchMedia === "function" && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();

let nextId = 1;

export function TagInput({ label, placeholder, help, tags, onChange, check, max = 100 }: TagInputProps) {
  const box = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const helpId = useId();
  const [chips, setChips] = useState<Chip[]>(() => tags.map((word) => ({ id: nextId++, word, dead: false })));
  const [draft, setDraft] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  const anims = useRef(new Map<number, Anim>());
  const born = useRef(new Set<number>()); // chips to animate in (the rest appear as they are)
  const engine = useRef<SpringLoop | null>(null);

  const live = chips.filter((c) => !c.dead);
  const liveWords = live.map((c) => c.word);

  // the parent changed the list (loaded, or saved and cleaned up): take it as it is
  const [seen, setSeen] = useState(tags);
  if (tags !== seen) {
    setSeen(tags);
    if (tags.join("\n") !== liveWords.join("\n")) setChips(tags.map((word) => ({ id: nextId++, word, dead: false })));
  }

  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const loop = new SpringLoop(() => {
      for (const [id, a] of anims.current) {
        const c = el.querySelector<HTMLElement>(`[data-chip="${id}"]`);
        if (!c) continue;
        c.style.width = `${Math.max(0, a.w.x).toFixed(2)}px`;
        c.style.opacity = clamp(a.o.x, 0, 1).toFixed(3);
        c.style.transform = `scale(${a.s.x.toFixed(4)})`;
        // a leaving chip also gives back its gap, so the next one slides all the way
        c.style.marginRight = a.w.t === 0 ? `${(-6 * (1 - clamp(a.w.x / (a.full || 1), 0, 1))).toFixed(2)}px` : "";
      }
    });
    engine.current = loop;
    return () => {
      loop.stop();
      engine.current = null;
    };
  }, []);

  // new chips: measure the word, then grow to it
  useLayoutEffect(() => {
    const el = box.current, loop = engine.current;
    if (!el || !loop) return;
    const reduce = reducedMotion();
    for (const id of born.current) {
      const inner = el.querySelector<HTMLElement>(`[data-chip="${id}"] .tag-in`);
      if (!inner) continue;
      const full = inner.offsetWidth;
      const a: Anim = { full, w: loop.add(spring(reduce ? full : 0, 340, 26)), s: loop.add(spring(reduce ? 1 : 0.5, 420, 16)), o: loop.add(spring(reduce ? 1 : 0, 300, 26)) };
      a.w.t = full;
      a.s.t = 1;
      a.o.t = 1;
      anims.current.set(id, a);
    }
    born.current.clear();
    loop.wake();
  }, [chips]);

  useEffect(() => () => anims.current.clear(), []);

  const emit = (next: Chip[]) => {
    onChange(next.filter((c) => !c.dead).map((c) => c.word));
  };

  const pop = (id: number) => {
    const a = anims.current.get(id);
    if (!a || reducedMotion()) return;
    a.s.x = 0.85;
    a.s.v = 4;
    engine.current?.wake();
  };

  /** Adds the words it can; returns the ones it refused, so they stay in the field. */
  const add = (words: string[]): string[] => {
    let next = chips;
    const refused: string[] = [];
    let why: string | null = null;
    for (const raw of words) {
      const word = raw.trim();
      if (!word) continue;
      const there = next.find((c) => !c.dead && same(c.word, word));
      if (there) {
        pop(there.id);
        continue;
      }
      const bad = check?.(word) ?? (next.filter((c) => !c.dead).length >= max ? `At most ${max}.` : null);
      if (bad) {
        refused.push(word);
        why ??= bad;
        continue;
      }
      const c = { id: nextId++, word, dead: false };
      born.current.add(c.id);
      next = [...next, c];
    }
    setProblem(why);
    if (next !== chips) {
      setChips(next);
      emit(next);
    }
    return refused;
  };

  const remove = (id: number) => {
    const c = chips.find((x) => x.id === id);
    if (!c || c.dead) return;
    const next = chips.map((x) => (x.id === id ? { ...x, dead: true } : x));
    setChips(next);
    emit(next);
    setProblem(null);
    const a = anims.current.get(id);
    const gone = () => {
      anims.current.delete(id);
      setChips((cs) => cs.filter((x) => x.id !== id));
    };
    if (!a || reducedMotion()) return gone();
    a.w.t = 0;
    a.o.t = 0;
    a.s.t = 0.6;
    engine.current?.after(0.45, gone);
  };

  const commit = (text: string, all: boolean) => {
    const parts = text.split(SEP);
    const rest = all ? "" : (parts.pop() ?? "");
    const refused = add(parts);
    setDraft([...refused, rest].filter(Boolean).join(" "));
  };

  return (
    <div className="tags">
      <div ref={box} className="tags-field" onClick={() => input.current?.focus()}>
        {chips.map((c) => (
          <span key={c.id} className="tag" data-chip={c.id} aria-hidden={c.dead || undefined}>
            <span className="tag-in">
              <span className="tag-word">{c.word}</span>
              <button
                type="button"
                className="tag-x"
                aria-label={`Remove ${c.word}`}
                tabIndex={c.dead ? -1 : 0}
                onClick={(e) => {
                  e.stopPropagation();
                  remove(c.id);
                  input.current?.focus();
                }}
              >
                <svg viewBox="0 0 24 24" aria-hidden="true">
                  <path d="M7 7l10 10M17 7 7 17" />
                </svg>
              </button>
            </span>
          </span>
        ))}
        <input
          ref={input}
          type="text"
          className="tags-input"
          value={draft}
          aria-label={label}
          aria-describedby={helpId}
          placeholder={live.length ? "" : placeholder}
          autoComplete="off"
          spellCheck={false}
          onChange={(e) => {
            const v = e.target.value;
            // typed a separator: add what came before it; pasted a list: add all of it
            if (SEP.test(v)) commit(v, v.length - draft.length > 1);
            else {
              setDraft(v);
              setProblem(null);
            }
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !e.nativeEvent.isComposing) {
              e.preventDefault();
              commit(draft, true);
            } else if (e.key === "Backspace" && draft === "") {
              const last = [...chips].reverse().find((c) => !c.dead);
              if (last) remove(last.id);
            }
          }}
          onBlur={() => draft.trim() && commit(draft, true)}
        />
      </div>
      <p id={helpId} className={`tags-help${problem ? " is-problem" : ""}`} aria-live="polite">
        {problem ?? help}
      </p>
    </div>
  );
}
