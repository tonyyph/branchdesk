import { useId } from "react";
import type { Note } from "../../ipc/contract";
import { useNoteAutosave } from "./autosave";
import { GhostTextarea } from "./GhostTextarea";
import type { SaveStatus } from "./autosave";
import "./notes.css";

const STATUS_TEXT: Record<SaveStatus, string> = {
  saved: "Saved",
  editing: "Edited",
  saving: "Saving…",
  failed: "Failed",
  conflict: "Not saved",
};

interface Props {
  note: Note;
  onSaved(n: Note): void;
  label?: string;
  autoFocus?: boolean;
  /** A first sentence offered as a ghost suggestion (Tab to use it). */
  suggestion?: string | null;
}

export function NoteEditor({ note, onSaved, label = "Note", autoFocus = false, suggestion = null }: Props) {
  const s = useNoteAutosave(note, onSaved);
  const id = useId();
  return (
    <div className={`note-editor note-${s.status}`}>
      <div className="note-head">
        <label htmlFor={id}>{label}</label>
        <span id={`${id}-status`} className="save-status" role="status" aria-live="polite" data-testid="save-status">
          {s.status === "saving" && <span className="spinner" aria-hidden="true" />}
          {STATUS_TEXT[s.status]}
        </span>
      </div>
      {s.recovered && (
        <p className="note-msg">Recovered text that had not been saved before Branch Desk closed.</p>
      )}
      <GhostTextarea
        id={id}
        className="note-text"
        value={s.body}
        rows={4}
        autoFocus={autoFocus}
        placeholder="What does this row show? It saves as you type."
        onValue={s.edit}
        suggestion={suggestion}
        aria-describedby={`${id}-status`}
      />
      {s.status === "failed" && (
        <div className="note-msg note-msg-error" role="alert">
          <p>
            <strong>Not saved.</strong> {s.error} Your text is kept on this Mac and will be offered again if you close
            Branch Desk.
          </p>
          <button type="button" className="btn-secondary small" onClick={s.retry}>
            Retry
          </button>
        </div>
      )}
      {s.status === "conflict" && s.conflict && (
        <div className="note-msg note-msg-error" role="alert">
          <p>
            <strong>This note was changed elsewhere.</strong> Saved version:{" "}
            <q className="note-quote">{s.conflict.body.slice(0, 160) || "(empty)"}</q>
          </p>
          <div className="note-actions">
            <button type="button" className="btn-secondary small" onClick={s.keepMine}>
              Keep my text
            </button>
            <button type="button" className="btn-secondary small" onClick={s.useSaved}>
              Use the saved version
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
