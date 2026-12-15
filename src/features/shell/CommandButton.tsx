import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { AnimatePresence, motion, useMotionValue, useReducedMotion, useSpring } from "motion/react";
import { Icon } from "../../ui/icons";
import { PaletteList, usePalette } from "./ActionPalette";
import type { Action } from "./commands";

// Command button (after designbookmark.com/motion/command-button, MIT): a
// quiet pill that carries its shortcut. Clicking it, ⌘K or View › Action
// Palette… stretch it open into the action field, with the matching actions
// below; Esc, a click outside or running an action folds it back. Springs as
// in the original: the press 520/34 mass 0.6, the open 300 with damping
// 34 − bounce/100 × 20 (bounce 30 → 28), the swap 180 ms.
//
// Branch Desk keeps one action list for menu, keys and palette (App.tsx), so
// this component never runs a shortcut itself: the app opens it. It only
// listens to keys to light ⌘ and K while they are held.

const PRESS = { stiffness: 520, damping: 34, mass: 0.6 };
const BOUNCE = 30;
const OPEN = { type: "spring" as const, stiffness: 300, damping: 34 - (BOUNCE / 100) * 20 };
const SWAP = { duration: 0.18, ease: [0.23, 1, 0.32, 1] as [number, number, number, number] };
const BLUR_IN = { opacity: 0, filter: "blur(4px)" };
const SHOWN = { opacity: 1, filter: "blur(0px)", transition: { ...SWAP, delay: 0.06 } };
const BLUR_OUT = { opacity: 0, filter: "blur(4px)", transition: SWAP };

function Key({ label, on = false }: { label: string; on?: boolean }) {
  return (
    <kbd className="cmd-key" data-on={on || undefined}>
      {label}
    </kbd>
  );
}

/** The open field: the palette's input in the pill, its list under the pill (the pill clips); mounts when opened, so focus moves in and comes back on close. */
function Field({ actions, onClose, host }: { actions: Action[]; onClose(): void; host: HTMLElement | null }) {
  const model = usePalette(actions, onClose);
  return (
    <>
      <motion.div key="field" className="cmd-field" initial={BLUR_IN} animate={SHOWN} exit={BLUR_OUT}>
        <Icon name="search" className="cmd-icon" />
        <input className="cmd-input" placeholder="Search actions: go to, compare, export…" {...model.inputProps} />
        <Key label="Esc" />
      </motion.div>
      {host &&
        createPortal(
          <motion.div className="cmd-pop" initial={{ opacity: 0, y: -4 }} animate={{ opacity: 1, y: 0, transition: { ...SWAP, delay: 0.08 } }}>
            <PaletteList model={model} className="cmd-list" />
          </motion.div>,
          host,
        )}
    </>
  );
}

export interface CommandButtonProps {
  open: boolean;
  actions: Action[];
  onOpen(): void;
  onClose(): void;
}

export function CommandButton({ open, actions, onOpen, onClose }: CommandButtonProps) {
  const root = useRef<HTMLDivElement>(null);
  const reduce = useReducedMotion();
  const [held, setHeld] = useState({ meta: false, k: false });
  const [host, setHost] = useState<HTMLDivElement | null>(null);
  const button = useRef<HTMLButtonElement>(null);
  const wasOpen = useRef(open);
  // opened from this button: the button was swapped for the field, so focus
  // comes back to the new button (opened from elsewhere, the palette gives it
  // back to where it was, outside this pill)
  useEffect(() => {
    const a = document.activeElement;
    // the field is still fading out (and holds focus) or focus fell to the page
    if (wasOpen.current && !open && (!a || a === document.body || (root.current?.contains(a) ?? false))) {
      button.current?.focus({ preventScroll: true });
    }
    wasOpen.current = open;
  }, [open]);

  // the press is a motion value with a spring on it: no re-render per frame
  const pressTarget = useMotionValue(1);
  const scale = useSpring(pressTarget, PRESS);
  const press = (down: boolean) => pressTarget.set(down && !reduce ? 0.97 : 1);

  // light ⌘ and K while they are held (the app's action list opens the field)
  useEffect(() => {
    if (open) {
      pressTarget.set(1);
      return;
    }
    // keys released while the field was open never reached these listeners
    queueMicrotask(() => setHeld({ meta: false, k: false }));
    const sync = (e: KeyboardEvent, down: boolean) => {
      const next = { meta: e.metaKey, k: down && e.metaKey && (e.key.toLowerCase() === "k" || e.code === "KeyK") };
      setHeld((cur) => (cur.meta === next.meta && cur.k === next.k ? cur : next));
      pressTarget.set(next.k && !reduce ? 0.97 : 1);
    };
    const onDown = (e: KeyboardEvent) => sync(e, true);
    const onUp = (e: KeyboardEvent) => sync(e, false);
    const release = () => {
      setHeld({ meta: false, k: false });
      pressTarget.set(1);
    };
    window.addEventListener("keydown", onDown);
    window.addEventListener("keyup", onUp);
    window.addEventListener("blur", release);
    return () => {
      window.removeEventListener("keydown", onDown);
      window.removeEventListener("keyup", onUp);
      window.removeEventListener("blur", release);
    };
  }, [open, reduce, pressTarget]);

  // a click outside folds it back
  useEffect(() => {
    if (!open) return;
    const away = (e: PointerEvent) => {
      if (!root.current?.contains(e.target as Node)) onClose();
    };
    document.addEventListener("pointerdown", away);
    return () => document.removeEventListener("pointerdown", away);
  }, [open, onClose]);

  return (
    <div ref={root} className="cmd" data-open={open || undefined} role={open ? "dialog" : undefined} aria-label={open ? "Actions" : undefined}>
      <motion.div
        layout
        transition={{ layout: reduce ? { duration: 0 } : OPEN }}
        style={{ scale, borderRadius: 10 }}
        className="cmd-pill"
        onPointerDown={() => !open && press(true)}
        onPointerUp={() => press(false)}
        onPointerLeave={() => press(false)}
      >
        <AnimatePresence mode="popLayout" initial={false}>
          {open ? (
            <Field key="field" actions={actions} onClose={onClose} host={host} />
          ) : (
            <motion.button
              key="button"
              type="button"
              ref={button}
              className="cmd-button"
              aria-keyshortcuts="Meta+K"
              aria-haspopup="dialog"
              aria-expanded={false}
              onClick={onOpen}
              initial={BLUR_IN}
              animate={SHOWN}
              exit={BLUR_OUT}
            >
              <Icon name="search" className="cmd-icon" />
              <span className="cmd-label">Search actions</span>
              <span className="cmd-keys" aria-hidden="true">
                <Key label="⌘" on={!open && held.meta} />
                <Key label="K" on={!open && held.k} />
              </span>
            </motion.button>
          )}
        </AnimatePresence>
      </motion.div>
      <div ref={setHost} />
    </div>
  );
}
