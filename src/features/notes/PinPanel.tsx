import { useState } from "react";
import type { ReactNode } from "react";
import { isCommandError, noteCreate, pinCompareRow } from "../../ipc/contract";
import type { CompareResult, CompareRow, InvestigationDto, Note, PinDto } from "../../ipc/contract";
import { anchorOf, sameAnchor } from "../compare/anchor";
import { NoteEditor } from "./NoteEditor";
import { suggestNote } from "./suggest";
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
  /** Places the two parts: the header action ("Pin and add note" / "Pinned") and the notes column (null: not pinned). */
  render(action: ReactNode, notes: ReactNode | null): ReactNode;
}

function message(e: unknown): string {
  if (isCommandError(e)) return e.message;
  return e instanceof Error ? e.message : String(e);
}

/** Pin control for the Compare row details, and the notes column once the row is pinned. */
export function PinPanel({ investigation, unavailable, result, row, onPinned, onNoteCreated, onNoteSaved, render }: Props) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [focusId, setFocusId] = useState<string | null>(null);

  if (!investigation) {
    const why = unavailable ?? "Open an investigation to pin rows and take notes.";
    return render(
      <span className="pin-off" title={why}>
        <span aria-hidden="true">◌</span> Notes off
      </span>,
      <section className="pin-panel" aria-label="Notes on this row">
        <p className="muted small">{why}</p>
      </section>,
    );
  }
  const inv = investigation;
  const anchor = anchorOf(result, row);
  const evidence = inv.evidence.find((e) => sameAnchor(e.provenance.anchor, anchor));
  const notes = evidence ? inv.notes.filter((n) => n.evidence_id === evidence.id) : [];
  const suggestion = suggestNote(result, row);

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

  const failed = error && (
    <p className="note-msg note-msg-error" role="alert">
      <strong>Not saved.</strong> {error}
    </p>
  );

  if (!evidence) {
    return render(
      <button type="button" className="btn-secondary" disabled={busy} onClick={() => void pin()}>
        {busy ? "Pinning…" : "Pin and add note"}
      </button>,
      failed ? <section className="pin-panel" aria-label="Notes on this row">{failed}</section> : null,
    );
  }
  return render(
    <span className="pinned-tag">
      <span className="pin-mark" aria-hidden="true" />
      Pinned
    </span>,
    <section className="pin-panel" aria-label="Notes on this row">
      <header className="pin-head">
        <p className="pin-when">Pinned {formatWhen(evidence.created_at)}</p>
        <p className="small muted">The snapshot stays readable even if the runs are deleted.</p>
      </header>
      <div className="pin-notes">
        {notes.map((n) => (
          <NoteEditor key={n.id} note={n} onSaved={onNoteSaved} autoFocus={n.id === focusId} suggestion={suggestion} />
        ))}
        <button type="button" className="btn-add-note" disabled={busy} onClick={() => void addNote(evidence.id)}>
          Add note
        </button>
        {failed}
      </div>
    </section>,
  );
}
