import { useCallback, useEffect, useRef, useState } from "react";
import { isCommandError, noteGet, noteSave } from "../../ipc/contract";
import type { Note } from "../../ipc/contract";

/**
 * Note autosave.
 *
 * - One save in flight per note; edits made meanwhile are sent after it, on
 *   top of the revision it returned, so a note never conflicts with itself.
 * - "Saved" is shown only when `note_save` resolved, i.e. after COMMIT.
 * - Every edit is mirrored to a local draft (localStorage) until it is
 *   saved. If the save fails, the app quits, or the store is gone, the draft
 *   is offered back the next time the note opens: that is the recovery path.
 * - A stale revision (edited elsewhere) never overwrites: the user picks
 *   "Keep my text" or "Use the saved version".
 */

export type SaveStatus = "saved" | "editing" | "saving" | "failed" | "conflict";

export const SAVE_DELAY_MS = 600;

interface Draft {
  body: string;
  base_revision: number;
  at: number;
}

const draftKey = (noteId: string) => `branchdesk.draft.${noteId}`;

export function readDraft(noteId: string): Draft | null {
  try {
    const raw = localStorage.getItem(draftKey(noteId));
    if (!raw) return null;
    const d = JSON.parse(raw) as Partial<Draft>;
    return typeof d.body === "string" && typeof d.base_revision === "number"
      ? { body: d.body, base_revision: d.base_revision, at: typeof d.at === "number" ? d.at : 0 }
      : null;
  } catch {
    return null;
  }
}

function writeDraft(noteId: string, d: Draft) {
  try {
    localStorage.setItem(draftKey(noteId), JSON.stringify(d));
  } catch {
    /* storage full or unavailable: the in-memory text is still there */
  }
}

function clearDraft(noteId: string) {
  try {
    localStorage.removeItem(draftKey(noteId));
  } catch {
    /* ignore */
  }
}

// Every mounted editor registers a flush; the close handshake awaits them all.
const flushers = new Set<() => Promise<void>>();

/** Settles every pending note save (saved, or failed with its draft kept). */
export async function flushAllNotes(): Promise<void> {
  await Promise.allSettled([...flushers].map((f) => f()));
}

export interface NoteAutosave {
  body: string;
  status: SaveStatus;
  error: string | null;
  conflict: Note | null;
  /** Text from a local draft was restored when the editor opened. */
  recovered: boolean;
  edit(body: string): void;
  retry(): void;
  keepMine(): void;
  useSaved(): void;
}

function message(e: unknown): string {
  if (isCommandError(e)) return e.message;
  return e instanceof Error ? e.message : String(e);
}

export function useNoteAutosave(note: Note, onSaved: (n: Note) => void, delay = SAVE_DELAY_MS): NoteAutosave {
  const [initial] = useState(() => {
    const d = readDraft(note.id);
    return d && d.body !== note.body ? d : null;
  });
  const [body, setBody] = useState(initial?.body ?? note.body);
  const [status, setStatus] = useState<SaveStatus>(initial ? "editing" : "saved");
  const [error, setError] = useState<string | null>(null);
  const [conflict, setConflict] = useState<Note | null>(null);
  const [recovered, setRecovered] = useState(initial !== null);

  const latest = useRef(body);
  const saved = useRef(note.body);
  const revision = useRef(initial?.base_revision ?? note.revision);
  const inflight = useRef<Promise<void> | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const blocked = useRef(false); // conflict: wait for the user's choice
  // `save` re-schedules itself; a ref avoids referring to it before it exists
  const saveRef = useRef<() => Promise<void>>(() => Promise.resolve());
  const onSavedRef = useRef(onSaved);
  useEffect(() => {
    onSavedRef.current = onSaved;
  }, [onSaved]);

  const save = useCallback(async (): Promise<void> => {
    clearTimeout(timer.current);
    while (inflight.current) await inflight.current;
    if (blocked.current) return;
    if (latest.current === saved.current) {
      clearDraft(note.id);
      setStatus("saved");
      return;
    }
    const sending = latest.current;
    setStatus("saving");
    setError(null);
    const p = noteSave(note.id, sending, revision.current).then(
      (n) => {
        revision.current = n.revision;
        saved.current = n.body;
        onSavedRef.current(n);
        if (latest.current === sending) {
          // the store hides secrets on save: show what was kept, so the
          // editor and the store agree and nothing is sent again
          if (n.body !== sending) {
            latest.current = n.body;
            setBody(n.body);
          }
          clearDraft(note.id);
          setStatus("saved");
          setRecovered(false);
        } else {
          // newer text arrived while saving; keep its draft on the new base
          writeDraft(note.id, { body: latest.current, base_revision: n.revision, at: Date.now() });
          setStatus("editing");
          timer.current = setTimeout(() => void saveRef.current(), delay);
        }
      },
      async (e: unknown) => {
        const current = isCommandError(e) && e.code === "conflict" ? await noteGet(note.id).catch(() => null) : null;
        if (current) {
          blocked.current = true;
          setConflict(current);
          setStatus("conflict");
        } else {
          setError(message(e));
          setStatus("failed");
        }
      },
    );
    inflight.current = p.finally(() => {
      inflight.current = null;
    });
    await inflight.current;
  }, [note.id, delay]);

  useEffect(() => {
    saveRef.current = save;
  }, [save]);

  const edit = useCallback(
    (text: string) => {
      latest.current = text;
      setBody(text);
      writeDraft(note.id, { body: text, base_revision: revision.current, at: Date.now() });
      if (blocked.current) return;
      setStatus("editing");
      clearTimeout(timer.current);
      timer.current = setTimeout(() => void save(), delay);
    },
    [note.id, delay, save],
  );

  const flush = useCallback(async () => {
    clearTimeout(timer.current);
    if (blocked.current) return;
    if (latest.current !== saved.current || inflight.current) await save();
  }, [save]);

  // register for the close handshake; save what is pending when unmounting
  useEffect(() => {
    flushers.add(flush);
    return () => {
      flushers.delete(flush);
      void flush();
    };
  }, [flush]);

  // a recovered draft is saved like any other edit (a stale base → conflict UI)
  useEffect(() => {
    if (!initial) return;
    timer.current = setTimeout(() => void save(), delay);
    return () => clearTimeout(timer.current);
  }, [initial, save, delay]);

  return {
    body,
    status,
    error,
    conflict,
    recovered,
    edit,
    retry: () => void save(),
    keepMine: () => {
      if (!conflict) return;
      revision.current = conflict.revision;
      saved.current = conflict.body;
      blocked.current = false;
      setConflict(null);
      void save();
    },
    useSaved: () => {
      if (!conflict) return;
      blocked.current = false;
      revision.current = conflict.revision;
      saved.current = conflict.body;
      latest.current = conflict.body;
      setBody(conflict.body);
      setConflict(null);
      setRecovered(false);
      clearDraft(note.id);
      setStatus("saved");
      onSavedRef.current(conflict);
    },
  };
}
