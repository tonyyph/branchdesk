import { useEffect, useRef, useState } from "react";
import { SpringLoop, clamp, spring } from "./spring";
import "./motion.css";

// Streaming reply (after designbookmark.com/motion/streaming-reply): the
// question rises in, the answer bubble opens as a small "Thinking" pill, then
// the reply arrives a word at a time, each word rising and sharpening on its
// own spring while the bubble grows to hold it. Springs as in stream.js:
// entrances 300/22, bubble width and height 260/26, "Thinking" fade 300/30,
// each word 340/26; question at 0.15 s, bubble at 0.75 s, words from 2.1 s,
// 70 ms apart. Plays once per question (no loop in an app).
//
// Screen readers get the whole answer once, when it has arrived; the moving
// words are hidden from them.

const PAD_X = 14;
const PAD_Y = 9;
const LINE = 40; // closed bubble height

const reducedMotion = () => typeof window.matchMedia === "function" && window.matchMedia("(prefers-reduced-motion: reduce)").matches;

export interface StreamingReplyProps {
  question: string;
  answer: string;
  /** Called once the last word has arrived. */
  onDone?(): void;
}

export function StreamingReply({ question, answer, onDone }: StreamingReplyProps) {
  const chat = useRef<HTMLDivElement>(null);
  const me = useRef<HTMLDivElement>(null);
  const ai = useRef<HTMLDivElement>(null);
  const think = useRef<HTMLSpanElement>(null);
  const text = useRef<HTMLParagraphElement>(null);
  const [done, setDone] = useState(false);
  const doneCb = useRef(onDone);
  useEffect(() => {
    doneCb.current = onDone;
  });

  useEffect(() => {
    const c = chat.current, m = me.current, a = ai.current, t = think.current, p = text.current;
    if (!c || !m || !a || !t || !p) return;
    const reduce = reducedMotion();
    const meS = spring(0, 300, 22), aiS = spring(0, 300, 22);
    const W = spring(0, 260, 26), H = spring(LINE, 260, 26), T = spring(1, 300, 30);
    const full = () => c.offsetWidth * 0.9;

    p.replaceChildren();
    p.style.width = `${full() - PAD_X * 2}px`;
    const list = answer.split(" ");
    const words = list.map((w, i) => {
      const el = document.createElement("span");
      el.className = "stream-word";
      el.textContent = w;
      el.style.opacity = "0";
      p.appendChild(el);
      if (i < list.length - 1) p.append(" ");
      return { el, s: spring(0, 340, 26), on: false };
    });

    const loop = new SpringLoop(() => {
      m.style.opacity = clamp(meS.x, 0, 1).toFixed(3);
      m.style.transform = `translateY(${((1 - meS.x) * 14).toFixed(2)}px) scale(${(0.92 + 0.08 * meS.x).toFixed(4)})`;
      a.style.opacity = clamp(aiS.x, 0, 1).toFixed(3);
      a.style.transform = `translateY(${((1 - aiS.x) * 14).toFixed(2)}px)`;
      a.style.width = `${W.x.toFixed(2)}px`;
      a.style.height = `${H.x.toFixed(2)}px`;
      t.style.opacity = clamp(T.x, 0, 1).toFixed(3);
      for (const w of words) {
        if (!w.on) continue;
        const v = clamp(w.s.x, 0, 1.2);
        w.el.style.opacity = clamp(v, 0, 1).toFixed(3);
        w.el.style.transform = `translateY(${((1 - w.s.x) * 6).toFixed(2)}px)`;
        w.el.style.filter = v < 0.98 ? `blur(${((1 - clamp(v, 0, 1)) * 4).toFixed(2)}px)` : "none";
      }
    });
    [meS, aiS, W, H, T, ...words.map((w) => w.s)].forEach((s) => loop.add(s));
    W.x = W.t = t.offsetWidth + PAD_X * 2;

    const finish = () => {
      setDone(true);
      doneCb.current?.();
    };
    const lastHeight = (el: HTMLElement) => p.offsetTop + el.offsetTop + el.offsetHeight + PAD_Y;

    if (reduce) {
      // Reduce Motion: everything in place at once, no rising or blurring
      meS.x = meS.t = aiS.x = aiS.t = 1;
      T.x = T.t = 0;
      W.x = W.t = full();
      for (const w of words) {
        w.on = true;
        w.s.x = w.s.t = 1;
      }
      const last = words[words.length - 1];
      H.x = H.t = last ? lastHeight(last.el) : LINE;
      loop.wake();
      queueMicrotask(finish);
    } else {
      loop.after(0.15, () => (meS.t = 1));
      loop.after(0.75, () => (aiS.t = 1));
      loop.after(2.1, () => {
        T.t = 0;
        W.t = full();
        words.forEach((w, i) =>
          loop.after(i * 0.07, () => {
            w.on = true;
            w.s.t = 1;
            H.t = lastHeight(w.el);
          }),
        );
        loop.after(words.length * 0.07 + 0.4, finish);
      });
    }
    return () => loop.stop();
  }, [question, answer]);

  return (
    <div ref={chat} className="stream">
      <div ref={me} className="stream-msg stream-me" style={{ opacity: 0 }}>
        {question}
      </div>
      <div ref={ai} className="stream-msg stream-ai" style={{ opacity: 0 }} aria-hidden="true">
        <span ref={think} className="stream-think">
          Thinking
        </span>
        <p ref={text} className="stream-text" />
      </div>
      <p className="visually-hidden" aria-live="polite">
        {done ? answer : ""}
      </p>
    </div>
  );
}
