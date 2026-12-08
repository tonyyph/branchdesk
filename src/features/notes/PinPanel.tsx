import { useState } from "react";
import { isCommandError, noteCreate, pinCompareRow } from "../../ipc/contract";
import type { CompareResult, CompareRow, InvestigationDto, Note, PinDto } from "../../ipc/contract";
import { anchorOf, sameAnchor } from "../compare/anchor";
import { NoteEditor } from "./NoteEditor";
import { formatWhen } from "./time";

interface Props {
  investigation: InvestigationDto | null;
  /** Why pins are unavailable (store failed to open), if they are. */
  unavailable: string | null;
  result: CompareResult;
  row: CompareRow;
  onPinned(pin: PinDto): void;
  onNoteCreated(n: Note): void;
  onNoteSaved(n: Note): void;
}

function message(e: unknown): string {
  if (isCommandError(e)) return e.message;
  return e instanceof Error ? e.message : String(e);
}

/** Top of the inspector: "Pin and add note", or the notes on this pinned row. */
export function PinPanel({ investigation, unavailable, result, row, onPinned, onNoteCreated, onNoteSaved }: Props) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [focusId, setFocusId] = useState<string | null>(null);

  if (!investigation) {
    return <p className="pin-bar muted small">{unavailable ?? "Open an investigation to pin rows and take notes."}</p>;
  }
  const inv = investigation;
  const anchor = anchorOf(result, row);
  const evidence = inv.evidence.find((e) => sameAnchor(e.provenance.anchor, anchor));
  const notes = evidence ? inv.notes.filter((n) => n.evidence_id === evidence.id) : [];

  async function pin() {
    setBusy(true);
    setError(null);
    try {
      const p = await pinCompareRow(inv.investigation.id, anchor, "");
      setFocusId(p.note?.id ?? null);
      onPinned(p);
    } catch (e) {
      setError(message(e));
    } finally {
      setBusy(false);
    }
  }

  async function addNote(evidenceId: string) {
    setBusy(true);
    setError(null);
    try {
      const n = await noteCreate(inv.investigation.id, evidenceId, "");
      setFocusId(n.id);
      onNoteCreated(n);
    } catch (e) {
      setError(message(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <section className="pin-panel" aria-label="Notes on this row">
      {evidence ? (
        <>
          <p className="pinned-line small">
            <span className="pin-mark" aria-hidden="true" />
            Pinned {formatWhen(evidence.created_at)}. The snapshot stays readable even if the runs are deleted.
          </p>
          {notes.map((n) => (
            <NoteEditor key={n.id} note={n} onSaved={onNoteSaved} autoFocus={n.id === focusId} />
          ))}
          {notes.length === 0 && (
            <button type="button" className="btn-secondary small" disabled={busy} onClick={() => void addNote(evidence.id)}>
              Add note
            </button>
          )}
        </>
      ) : (
        <button type="button" className="btn-secondary small" disabled={busy} onClick={() => void pin()}>
          {busy ? "Pinning…" : "Pin and add note"}
        </button>
      )}
      {error && (
        <p className="note-msg note-msg-error" role="alert">
          <strong>Not saved.</strong> {error}
        </p>
      )}
    </section>
  );
}
