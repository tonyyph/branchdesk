import { useEffect, useState } from "react";
import "./ui.css";

/** Copies `text`; falls back to a hidden text area where the Clipboard API is not allowed. */
export async function copyText(text: string): Promise<void> {
  try {
    await navigator.clipboard.writeText(text);
    return;
  } catch {
    /* fall back below */
  }
  const area = document.createElement("textarea");
  area.value = text;
  area.setAttribute("readonly", "");
  area.style.position = "fixed";
  area.style.opacity = "0";
  document.body.appendChild(area);
  area.select();
  try {
    if (!document.execCommand("copy")) throw new Error("copy refused");
  } finally {
    area.remove();
  }
}

interface Props {
  text: string;
  /** What is copied, for VoiceOver: "request id". */
  what: string;
  /** Visible word after "Copy" when several buttons sit together ("Copy id", "Copy time"). */
  short?: string;
}

/** A small "Copy" next to an id or a time. */
export function CopyButton({ text, what, short }: Props) {
  const [state, setState] = useState<"idle" | "done" | "failed">("idle");
  useEffect(() => {
    if (state === "idle") return;
    const t = window.setTimeout(() => setState("idle"), 1500);
    return () => window.clearTimeout(t);
  }, [state]);
  return (
    <button
      type="button"
      className="copy-btn"
      aria-label={state === "done" ? `Copied ${what}` : `Copy ${what}`}
      title={`Copy ${what}`}
      onClick={() => copyText(text).then(() => setState("done"), () => setState("failed"))}
    >
      {state === "done" ? "Copied" : state === "failed" ? "Not copied" : short ? `Copy ${short}` : "Copy"}
    </button>
  );
}
