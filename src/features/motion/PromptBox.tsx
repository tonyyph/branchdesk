import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { SpringLoop, clamp, spring, type Spring } from "./spring";
import "./motion.css";

// Prompt box (after designbookmark.com/motion/prompt-box): the field grows
// with the text on a spring, Send turns into Stop while it works, and a status
// line opens above the text. Springs as in prompt.js: field height 420/34
// (up to 88 px), status line 380/30, Send↔Stop 520/30. The field empties
// 0.3 s after sending, as in the original.
//
// The parent owns the work: it gets `onSend(text)` / `onStop()` and passes
// back `busy` and `status`. No self-typing demo loop: in the app the field
// belongs to the person. Enter sends, Shift+Enter is a new line.

export interface PromptStatus {
  kind: "think" | "done";
  text: string;
}

export interface PromptBoxProps {
  label: string;
  placeholder: string;
  busy: boolean;
  status: PromptStatus | null;
  onSend(text: string): void;
  onStop(): void;
}

const MAX_H = 88;
const LINE_H = 22;
const reducedMotion = () => typeof window.matchMedia === "function" && window.matchMedia("(prefers-reduced-motion: reduce)").matches;

export function PromptBox({ label, placeholder, busy, status, onSend, onStop }: PromptBoxProps) {
  const field = useRef<HTMLTextAreaElement>(null);
  const statusEl = useRef<HTMLDivElement>(null);
  const arrow = useRef<HTMLElement>(null);
  const stop = useRef<HTMLElement>(null);
  const engine = useRef<{ loop: SpringLoop; H: Spring; SH: Spring; M: Spring } | null>(null);
  const [value, setValue] = useState("");
  // the last status stays drawn while the line closes
  const [shown, setShown] = useState<PromptStatus | null>(status);
  if (status && status !== shown) setShown(status);

  useLayoutEffect(() => {
    const H = spring(LINE_H, 420, 34);
    const SH = spring(0, 380, 30);
    const M = spring(0, 520, 30);
    const loop = new SpringLoop(() => {
      if (field.current) field.current.style.height = `${H.x.toFixed(2)}px`;
      const s = statusEl.current;
      if (s) {
        s.style.height = `${(Math.max(0, SH.x) * 30).toFixed(2)}px`;
        s.style.opacity = clamp(SH.x, 0, 1).toFixed(3);
      }
      const m = clamp(M.x, 0, 1.2);
      if (arrow.current) arrow.current.style.transform = `scale(${Math.max(0, 1 - m)}) rotate(${(m * 90).toFixed(2)}deg)`;
      if (stop.current) stop.current.style.transform = `scale(${Math.max(0, m)})`;
    });
    [H, SH, M].forEach((s) => loop.add(s));
    engine.current = { loop, H, SH, M };
    return () => {
      loop.stop();
      engine.current = null;
    };
  }, []);

  // measure the text and spring the field toward it
  const fit = () => {
    const e = engine.current, f = field.current;
    if (!e || !f) return;
    f.style.height = "auto";
    e.H.t = Math.min(Math.max(f.scrollHeight, LINE_H), MAX_H);
    f.style.height = `${e.H.x}px`;
    if (reducedMotion()) e.H.x = e.H.t;
    e.loop.wake();
  };
  useLayoutEffect(fit, [value]);

  useEffect(() => {
    const e = engine.current;
    if (!e) return;
    e.M.t = busy ? 1 : 0;
    e.SH.t = status ? 1 : 0;
    if (reducedMotion()) {
      e.M.x = e.M.t;
      e.SH.x = e.SH.t;
    }
    e.loop.wake();
  }, [busy, status]);

  const ready = busy || value.trim() !== "";
  const send = () => {
    const text = value.trim();
    if (busy || !text) return;
    onSend(text);
    engine.current?.loop.after(0.3, () => setValue(""));
  };

  return (
    <form
      className="pb"
      onSubmit={(e) => {
        e.preventDefault();
        if (busy) onStop();
        else send();
      }}
    >
      <div ref={statusEl} className={`pb-status${shown ? ` is-${shown.kind}` : ""}`} aria-live="polite">
        <span className="pb-mark" aria-hidden="true" />
        <span className="pb-label">{shown?.text}</span>
      </div>
      <div className="pb-row">
        <textarea
          ref={field}
          className="pb-field"
          rows={1}
          value={value}
          aria-label={label}
          placeholder={placeholder}
          onChange={(e) => setValue(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
              e.preventDefault();
              send();
            }
          }}
        />
        <button type="submit" className={`pb-send${ready ? " is-ready" : ""}`} aria-label={busy ? "Stop" : "Send"} disabled={!ready}>
          <i ref={arrow} aria-hidden="true">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.4" strokeLinecap="round" strokeLinejoin="round">
              <path d="M12 19V5M6 11l6-6 6 6" />
            </svg>
          </i>
          <i ref={stop} className="pb-stop" aria-hidden="true" />
        </button>
      </div>
    </form>
  );
}
