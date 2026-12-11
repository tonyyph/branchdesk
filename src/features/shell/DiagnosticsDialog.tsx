import { useEffect, useRef, useState } from "react";
import { diagnosticsPreview, diagnosticsSave, type DiagnosticsDto } from "../../ipc/contract";
import "./shell.css";

/** Help › Export Diagnostics…: read the exact text, then save it with the save panel. */
export function DiagnosticsDialog({ onClose }: { onClose: () => void }) {
  const [diag, setDiag] = useState<DiagnosticsDto | null>(null);
  const [status, setStatus] = useState<string>("");
  const [busy, setBusy] = useState(false);
  const back = useRef<Element | null>(document.activeElement);
  const save = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    diagnosticsPreview().then(
      (d) => {
        setDiag(d);
        setTimeout(() => save.current?.focus(), 0);
      },
      (e: unknown) => setStatus(`Could not collect diagnostics: ${(e as { message?: string }).message ?? String(e)}`),
    );
    const prev = back.current;
    return () => (prev as HTMLElement | null)?.focus?.();
  }, []);

  async function onSave() {
    if (!diag) return;
    setBusy(true);
    try {
      const name = await diagnosticsSave(diag.sha256);
      setStatus(name ? `Saved ${name}.` : "Not saved.");
    } catch (e) {
      setStatus(`Not saved: ${(e as { message?: string }).message ?? String(e)}`);
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="palette-backdrop diag-backdrop" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div
        className="diag-dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="diag-title"
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            e.preventDefault();
            onClose();
          }
        }}
      >
        <h2 id="diag-title">Export diagnostics</h2>
        <p className="small muted">
          This is the whole file. It has counts, versions and states only: no notes, titles, payloads, source names or paths in your home folder.
        </p>
        <pre className="diag-text mono small" tabIndex={0} aria-label="Diagnostics text">
          {diag?.text ?? "Collecting…"}
        </pre>
        <div className="diag-actions">
          <span className="small" role="status">
            {status}
          </span>
          <button type="button" className="btn-secondary" onClick={onClose}>
            Close
          </button>
          <button type="button" className="btn-primary" ref={save} disabled={!diag || busy} onClick={() => void onSave()}>
            Save…
          </button>
        </div>
      </div>
    </div>
  );
}
