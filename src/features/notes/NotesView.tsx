import { useEffect, useState } from "react";
import { isCommandError, noteCreate, workspaceSearch } from "../../ipc/contract";
import type {
  CompareRow,
  Evidence,
  GitFileDiff,
  InvestigationDto,
  LiveItem,
  Note,
  RowAnchor,
  SearchHit,
} from "../../ipc/contract";
import { STATUS, changeSummary } from "../compare/format";
import { HunkText, fileStat, headLabel } from "../git/DiffText";
import "../git/git.css";
import { NoteEditor } from "./NoteEditor";
import { CellView } from "../database/DatabaseView";
import type { DbCell } from "../../ipc/contract";
import { formatWhen } from "./time";
import "./notes.css";
import "../database/database.css";
import { EmptyArt } from "../../ui/illustrations";

interface Props {
  workspaceId: string;
  investigation: InvestigationDto;
  onOpenRow(anchor: RowAnchor): void;
  onOpenHit(hit: SearchHit): void;
  onNoteCreated(n: Note): void;
  onNoteSaved(n: Note): void;
}

function isCompareRow(e: Evidence): e is Evidence & { snapshot: CompareRow } {
  return e.kind === "compare_row" && typeof (e.snapshot as Partial<CompareRow>).status === "string";
}

interface GitEvidence {
  branch: string | null;
  short: string | null;
  detached: boolean;
  unborn: boolean;
  side: "staged" | "unstaged";
  captured_at: number;
  file: GitFileDiff;
}

function isGit(e: Evidence): boolean {
  return (e.kind === "git_hunk" || e.kind === "git_file") && typeof e.snapshot === "object" && "file" in e.snapshot;
}

/** A pinned file or hunk, as it was in the recorded snapshot (not the repository now). */
function GitSnapshotLines({ evidence }: { evidence: Evidence }) {
  const g = evidence.snapshot as unknown as GitEvidence;
  return (
    <div className="git-evidence">
      <p className="snapshot-line small muted">
        <span className="mono">{headLabel(g)}</span>, {g.side}, {fileStat(g.file)}, recorded {formatWhen(g.captured_at)}
      </p>
      {g.file.hunks.map((h, i) => (
        <div key={i}>
          <p className="mono small muted">{h.header}</p>
          <HunkText hunk={h} maxLines={40} />
        </div>
      ))}
    </div>
  );
}

function isLogLines(e: Evidence): boolean {
  return e.kind === "log_lines" && Array.isArray((e.snapshot as { lines?: unknown }).lines);
}

function time(ms: number): string {
  const d = new Date(ms);
  return `${d.toLocaleTimeString("en-GB", { hour12: false })}.${String(d.getMilliseconds()).padStart(3, "0")}`;
}

/** Pinned log lines as they were captured (sanitized). */
function LogSnapshotLines({ evidence }: { evidence: Evidence }) {
  const lines = (evidence.snapshot as { lines: LiveItem[] }).lines;
  const shown = lines.slice(0, 40);
  return (
    <div className="log-evidence">
      <pre className="mono small">
        {shown
          .map((l) =>
            l.log
              ? `${time(l.log.device_ms)} ${l.log.level} ${l.log.tag} (pid ${l.log.pid}): ${l.text}`
              : `${time(l.at_ms)} ${l.kind === "line" ? "" : `[${l.kind}] `}${l.text}`,
          )
          .join("\n")}
      </pre>
      {lines.length > shown.length && <p className="muted small">and {lines.length - shown.length} more lines</p>}
    </div>
  );
}

interface DbRowsSnapshot {
  database: { name: string; kind: string; env: string };
  query: { name: string; template: string; params: { name: string; value: string }[] };
  executed_at: number;
  columns: { name: string }[];
  rows: DbCell[][];
  result_rows: number;
}

/** Pinned database rows, with the query that produced them. */
function DbRowsSnapshotView({ evidence }: { evidence: Evidence }) {
  const s = evidence.snapshot as unknown as DbRowsSnapshot;
  return (
    <div className="db-evidence">
      <p className="snapshot-line small muted">
        {s.database.name} ({s.database.kind}, {s.database.env}), ran {formatWhen(s.executed_at)}
        {s.query.params.length > 0 && `, ${s.query.params.map((p) => `:${p.name} = ${p.value}`).join(", ")}`}; {s.rows.length} of {s.result_rows} rows
      </p>
      <pre className="mono small">{s.query.template}</pre>
      <table className="db-grid">
        <thead>
          <tr>
            {s.columns.map((c) => (
              <th key={c.name} className="mono">
                {c.name}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {s.rows.map((r, i) => (
            <tr key={i}>
              {r.map((cell, k) => (
                <td key={k}>
                  <CellView cell={cell} />
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

/** The pinned snapshot, read from the store: no run or buffer needed. */
function Snapshot({ evidence }: { evidence: Evidence }) {
  if (evidence.kind === "db_rows" && Array.isArray((evidence.snapshot as { rows?: unknown }).rows)) {
    return <DbRowsSnapshotView evidence={evidence} />;
  }
  if (isGit(evidence)) return <GitSnapshotLines evidence={evidence} />;
  if (isLogLines(evidence)) return <LogSnapshotLines evidence={evidence} />;
  if (!isCompareRow(evidence)) return null;
  const row = evidence.snapshot;
  const status = STATUS[row.status];
  return (
    <p className="snapshot-line pin-line small">
      <span className={`status status-${row.status}`}>
        <span className="glyph" aria-hidden="true">
          {status.glyph}
        </span>
        {status.label}
      </span>{" "}
      <span className="mono muted">{changeSummary(row) || "no field changes"}</span>
    </p>
  );
}

const SEARCH_DELAY_MS = 250;

/** The snippet with the first match of the query marked (case-insensitive). */
function Marked({ text, q }: { text: string; q: string }) {
  const i = text.toLocaleLowerCase().indexOf(q.toLocaleLowerCase());
  if (!q || i < 0) return <>{text}</>;
  return (
    <>
      {text.slice(0, i)}
      <mark>{text.slice(i, i + q.length)}</mark>
      {text.slice(i + q.length)}
    </>
  );
}

export function NotesView({ workspaceId, investigation, onOpenRow, onOpenHit, onNoteCreated, onNoteSaved }: Props) {
  const [query, setQuery] = useState("");
  const [found, setFound] = useState<{ q: string; hits: SearchHit[] | null; error: string | null } | null>(null);
  const [busy, setBusy] = useState(false);
  const [createError, setCreateError] = useState<string | null>(null);
  const [focusId, setFocusId] = useState<string | null>(null);
  const q = query.trim();

  useEffect(() => {
    if (!q) return;
    let live = true;
    const t = setTimeout(() => {
      workspaceSearch(workspaceId, q).then(
        (hits) => live && setFound({ q, hits, error: null }),
        (e: unknown) => live && setFound({ q, hits: null, error: isCommandError(e) ? e.message : String(e) }),
      );
    }, SEARCH_DELAY_MS);
    return () => {
      live = false;
      clearTimeout(t);
    };
  }, [q, workspaceId]);

  const results = q && found?.q === q ? found : null;
  const evidenceById = new Map(investigation.evidence.map((e) => [e.id, e]));
  const notes = [...investigation.notes].sort((a, b) => b.created_at - a.created_at);

  async function newNote() {
    setBusy(true);
    setCreateError(null);
    try {
      const n = await noteCreate(investigation.investigation.id, null, "");
      setFocusId(n.id);
      onNoteCreated(n);
    } catch (e) {
      setCreateError(isCommandError(e) ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="page notes-page">
      <header className="toolbar">
        <h1 className="toolbar-title">Notes</h1>
        <input
          type="search"
          data-find
          className="search"
          placeholder="Search notes and pins in this workspace"
          aria-label="Search notes and pins in this workspace"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
        />
        <button type="button" className="btn-primary" disabled={busy} onClick={() => void newNote()}>
          New note
        </button>
      </header>
      <section className="content notes-content">
        <div className="notes-column">
          {createError && (
            <p className="note-msg note-msg-error" role="alert">
              <strong>Not saved.</strong> {createError}
            </p>
          )}
          {q && (
            <section aria-label="Search results" className="search-results">
              {!results ? (
                <p className="muted" role="status">
                  Searching…
                </p>
              ) : results.error ? (
                <p className="note-msg note-msg-error" role="alert">
                  Search failed: {results.error}
                </p>
              ) : results.hits && results.hits.length === 0 ? (
                <p className="muted" role="status">
                  Nothing in this workspace matches “{q}”.
                </p>
              ) : (
                <ul className="hits">
                  <li className="hits-count" aria-hidden="true">
                    {results.hits?.length === 1 ? "1 result" : `${results.hits?.length ?? 0} results`} for “{q}”
                  </li>
                  {results.hits?.map((h) => (
                    <li key={`${h.kind}:${h.id}`}>
                      <button type="button" className="hit" onClick={() => onOpenHit(h)}>
                        <span className="hit-title">
                          <span className="mono">{h.title}</span>
                          <span className="faint small">
                            {h.kind === "note" ? "Note" : "Pin"} in {h.investigation_title}, {formatWhen(h.updated_at)}
                          </span>
                        </span>
                        {h.kind === "note" && (
                          <span className="hit-snippet">{h.snippet ? <Marked text={h.snippet} q={q} /> : "(empty note)"}</span>
                        )}
                      </button>
                    </li>
                  ))}
                </ul>
              )}
            </section>
          )}

          {notes.length === 0 ? (
            <div className="empty">
              <EmptyArt name="notes" />
              <h2>No notes yet</h2>
              <p className="muted">
                In Compare, select a row and choose <strong>Pin and add note</strong>; in Git, pin a file or hunk. What
                you pin is saved with the note, so it stays readable after the runs or the branch are gone.
              </p>
            </div>
          ) : (
            <ul className="note-list" aria-label="Notes in this investigation">
              {notes.map((n) => {
                const ev = n.evidence_id ? evidenceById.get(n.evidence_id) : undefined;
                const anchor = ev?.provenance.anchor;
                return (
                  <li key={n.id} className="note-card">
                    <div className="note-card-head">
                      <h2 className="note-card-title">
                        {ev ? <span className="mono">{ev.title}</span> : "Note"}
                      </h2>
                      <span className="faint small note-card-meta">
                        {ev ? `Pinned ${formatWhen(ev.created_at)}` : `Written ${formatWhen(n.created_at)}`}
                      </span>
                      {anchor && (
                        <button type="button" className="btn-link small" onClick={() => onOpenRow(anchor)}>
                          Show row in Compare
                        </button>
                      )}
                    </div>
                    {ev && <Snapshot evidence={ev} />}
                    <NoteEditor
                      note={n}
                      onSaved={onNoteSaved}
                      autoFocus={n.id === focusId}
                      label={ev ? `Note on ${ev.title}` : "Note"}
                    />
                  </li>
                );
              })}
            </ul>
          )}
        </div>
      </section>
    </div>
  );
}
