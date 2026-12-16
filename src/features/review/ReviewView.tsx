import { useCallback, useEffect, useRef, useState } from "react";
import type { FormEvent } from "react";
import {
  isCommandError,
  reviewEntryDiff,
  reviewFileDiff,
  reviewNoteAdd,
  reviewNoteDelete,
  reviewOverview,
  reviewRepoAdd,
  reviewRepoRemove,
  reviewSession,
  reviewSetVerdict,
  reviewTick,
} from "../../ipc/contract";
import type {
  ReviewDiffDto,
  ReviewEntry,
  ReviewEntryKind,
  ReviewFile,
  ReviewNote,
  ReviewOverviewDto,
  ReviewSessionDto,
  ReviewSessionSummary,
  ReviewVerdict,
  Workspace,
} from "../../ipc/contract";
import { HunkText } from "../git/DiffText";
import { formatWhen } from "../notes/time";
import { Icon } from "../../ui/icons";
import { PathText } from "../../ui/PathText";
import { EmptyArt } from "../../ui/illustrations";
import "./review.css";

/** The page pulls what the recorder wrote this often while it is visible. */
export const REVIEW_POLL_MS = 3000;

interface Props {
  workspace: Workspace;
}

function message(e: unknown): string {
  return isCommandError(e) ? e.message : String(e);
}

const KIND_LABEL: Record<ReviewEntryKind, string> = {
  modified: "Edited",
  added: "Created",
  deleted: "Deleted",
  discarded: "Discarded",
  offline: "Changed while Branch Desk was closed",
  committed: "Committed",
  parked: "Stashed: review parked",
  resumed: "Stash popped: review resumed",
  switched: "HEAD moved: review follows the work",
};

export function sessionState(s: ReviewSessionSummary["session"]): string {
  if (s.state === "active") return "Active";
  if (s.state === "parked") return "Parked in a stash";
  switch (s.end_reason) {
    case "committed":
      return "Committed";
    case "switched":
      return "Left on another commit";
    case "stash_dropped":
      return "Stash dropped";
    case "discarded":
      return "Changes discarded";
    default:
      return "Archived";
  }
}

export function progressLine(p: ReviewSessionSummary["progress"]): string {
  const parts = [`${p.good} good`];
  if (p.needs_change > 0) parts.push(`${p.needs_change} need${p.needs_change === 1 ? "s" : ""} change`);
  parts.push(`${p.undecided} not decided`);
  return `${parts.join(", ")}. ${p.percent_good}% good`;
}

function dirOf(path: string): string {
  const i = path.lastIndexOf("/");
  return i < 0 ? "" : path.slice(0, i + 1);
}

function timeOf(ms: number): string {
  return new Date(ms).toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit", second: "2-digit" });
}

function Counts({ added, deleted }: { added: number; deleted: number }) {
  return (
    <span className="review-counts small">
      <span className="git-add">+{added}</span> <span className="git-del">−{deleted}</span>
    </span>
  );
}

function ProgressBar({ p }: { p: ReviewSessionSummary["progress"] }) {
  const total = p.good + p.needs_change + p.undecided;
  const w = (n: number) => `${total === 0 ? 0 : (n / total) * 100}%`;
  return (
    <span className="review-bar" aria-hidden="true">
      <span className="review-bar-good" style={{ width: w(p.good) }} />
      <span className="review-bar-needs" style={{ width: w(p.needs_change) }} />
    </span>
  );
}

type Shown = { kind: "file"; path: string } | { kind: "entry"; id: string };

export function ReviewView({ workspace }: Props) {
  const [overview, setOverview] = useState<ReviewOverviewDto | null>(null);
  const [repoId, setRepoId] = useState<string | null>(null);
  const [sessionId, setSessionId] = useState<string | null>(null);
  const [session, setSession] = useState<ReviewSessionDto | null>(null);
  const [shown, setShown] = useState<Shown | null>(null);
  const [diff, setDiff] = useState<ReviewDiffDto | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);

  const repos = overview?.repos ?? [];
  const repo = repos.find((r) => r.repo.id === repoId) ?? repos[0] ?? null;
  const sessions = repo?.sessions ?? [];
  const current =
    sessions.find((s) => s.session.id === sessionId) ??
    sessions.find((s) => s.session.state === "active") ??
    sessions[0] ??
    null;
  const currentId = current?.session.id ?? null;

  const loadOverview = useCallback(async () => {
    const o = await reviewOverview(workspace.id);
    if (alive.current) setOverview(o);
  }, [workspace.id]);

  // only the answer for the session still shown is kept
  const wanted = useRef<string | null>(null);
  const loadSession = useCallback(async (id: string | null) => {
    wanted.current = id;
    if (!id) return;
    const s = await reviewSession(id);
    if (alive.current && wanted.current === id) setSession(s);
  }, []);

  // first load, then pull while the window is visible
  useEffect(() => {
    loadOverview().catch((e: unknown) => setError(message(e)));
    const t = window.setInterval(() => {
      if (document.visibilityState === "visible") void loadOverview().catch(() => undefined);
    }, REVIEW_POLL_MS);
    return () => window.clearInterval(t);
  }, [loadOverview]);

  const updatedAt = current?.session.updated_at ?? 0;
  useEffect(() => {
    loadSession(currentId).catch((e: unknown) => setError(message(e)));
  }, [currentId, updatedAt, loadSession]);

  // the shown diff follows the session; a live file diff re-reads on each change
  const liveKey = shown?.kind === "file" ? updatedAt : 0;
  useEffect(() => {
    // an old answer stays until the new one arrives; DiffPane shows it only if it matches
    if (!shown || !currentId) return;
    let stop = false;
    const p = shown.kind === "file" ? reviewFileDiff(currentId, shown.path) : reviewEntryDiff(shown.id);
    p.then(
      (d) => {
        if (!stop) setDiff(d);
      },
      (e: unknown) => {
        if (!stop) setError(message(e));
      },
    );
    return () => {
      stop = true;
    };
  }, [shown, currentId, liveKey]);

  async function act(name: string, f: () => Promise<void>) {
    setBusy(name);
    setError(null);
    try {
      await f();
    } catch (e) {
      setError(message(e));
    } finally {
      if (alive.current) setBusy(null);
    }
  }

  const refresh = () =>
    act("refresh", async () => {
      await reviewTick();
      await loadOverview();
      await loadSession(currentId);
    });

  const addRepo = () =>
    act("add", async () => {
      const r = await reviewRepoAdd(workspace.id);
      if (r) {
        await reviewTick();
        setRepoId(r.id);
        setSessionId(null);
      }
      await loadOverview();
    });

  const removeRepo = (id: string) =>
    act("remove", async () => {
      await reviewRepoRemove(id);
      setRepoId(null);
      setSessionId(null);
      await loadOverview();
    });

  const setVerdict = (path: string, v: ReviewVerdict) =>
    act(`verdict:${path}`, async () => {
      if (!currentId) return;
      const s = await reviewSetVerdict(currentId, path, v);
      setSession(s);
      await loadOverview();
    });

  function pickSession(id: string) {
    setSessionId(id);
    setShown(null);
  }

  return (
    <div className="page review-page">
      <header className="toolbar">
        <h1 className="toolbar-title">Change review</h1>
        {repos.length > 1 ? (
          <label className="review-repo-pick small">
            <span className="sr-only">Repository</span>
            <select
              value={repo?.repo.id ?? ""}
              onChange={(e) => {
                setRepoId(e.target.value);
                setSessionId(null);
                setShown(null);
              }}
            >
              {repos.map((r) => (
                <option key={r.repo.id} value={r.repo.id}>
                  {r.repo.name}
                </option>
              ))}
            </select>
          </label>
        ) : (
          repo && (
            <p className="repo-line" title={repo.repo.root}>
              <span className="repo-name">{repo.repo.name}</span>
              <PathText path={repo.repo.root} className="muted small" />
            </p>
          )
        )}
        <span className="faint small review-readonly">Records each save. Never writes to the repository.</span>
        {repo?.repo.origin === "added" && (
          <button
            type="button"
            className="btn-link small"
            disabled={busy !== null}
            onClick={() => void removeRepo(repo.repo.id)}
          >
            Stop reviewing
          </button>
        )}
        {repo && (
          <button
            type="button"
            className="btn-secondary"
            data-action="review-refresh"
            disabled={busy !== null}
            onClick={() => void refresh()}
          >
            {busy === "refresh" ? "Looking…" : "Refresh"}
          </button>
        )}
        <button
          type="button"
          className="btn-secondary"
          data-action="review-add-repo"
          disabled={busy !== null}
          onClick={() => void addRepo()}
        >
          Add repository…
        </button>
      </header>
      <section className="content review-content" aria-live="polite">
        {error && (
          <p className="note-msg note-msg-error" role="alert">
            {error}
          </p>
        )}
        {!overview && !error && <p className="muted">Reading reviews…</p>}
        {overview && repos.length === 0 && (
          <div className="empty">
            <EmptyArt name="git" />
            <h2>Review your changes as you make them</h2>
            <p className="muted">
              Branch Desk records every saved change in a Git repository between two commits, with its own diff. Mark each
              file Good or Needs change and keep notes that stay after you commit. Link the workspace's repository on the
              Git page, or add another one here.
            </p>
            <button type="button" className="btn-primary" disabled={busy !== null} onClick={() => void addRepo()}>
              Add repository…
            </button>
          </div>
        )}
        {repo?.error && (
          <p className="finding-warning" role="note">
            <span aria-hidden="true">⚠ </span>
            {repo.repo.name} can't be read right now ({repo.error}). What was recorded stays readable.
          </p>
        )}
        {repo && sessions.length === 0 && (
          <div className="empty">
            <EmptyArt name="git" small />
            <h2>No changes yet</h2>
            <p className="muted">
              Edit a file in {repo.repo.name}. Each save shows up here within a few seconds, with what it added and
              removed.
            </p>
          </div>
        )}
        {repo && sessions.length > 0 && (
          <div className="review-layout">
            <nav className="review-sessions" aria-label="Reviews">
              <h2 className="pane-title" aria-hidden="true">
                Reviews
              </h2>
              <ul>
                {sessions.map((s) => {
                  const on = s.session.id === currentId;
                  return (
                    <li key={s.session.id} className={on ? "is-current" : undefined}>
                      <button
                        type="button"
                        className="review-session-pick"
                        aria-current={on ? "true" : undefined}
                        onClick={() => pickSession(s.session.id)}
                      >
                        <span className="review-session-title">
                          <span className="faint">#{s.session.number}</span> {s.session.title}
                        </span>
                        <span className={`review-state review-state-${s.session.state} small`}>
                          {sessionState(s.session)}
                        </span>
                        <span className="review-session-meta small">
                          {s.files} file{s.files === 1 ? "" : "s"} <Counts added={s.added} deleted={s.deleted} />
                          <span className="faint">{s.progress.percent_good}% good</span>
                        </span>
                      </button>
                    </li>
                  );
                })}
              </ul>
            </nav>
            {session && current && session.summary.session.id === current.session.id && (
              <SessionPane
                dto={session}
                shown={shown}
                diff={diff}
                busy={busy}
                onShow={setShown}
                onVerdict={(p, v) => void setVerdict(p, v)}
                onNotesChanged={() => void loadSession(currentId)}
                onError={setError}
              />
            )}
          </div>
        )}
      </section>
    </div>
  );
}

interface PaneProps {
  dto: ReviewSessionDto;
  shown: Shown | null;
  diff: ReviewDiffDto | null;
  busy: string | null;
  onShow(s: Shown | null): void;
  onVerdict(path: string, v: ReviewVerdict): void;
  onNotesChanged(): void;
  onError(m: string): void;
}

function SessionPane({ dto, shown, diff, busy, onShow, onVerdict, onNotesChanged, onError }: PaneProps) {
  const s = dto.summary;
  const live = s.session.state === "active";
  const changed = dto.files.filter((f) => f.state === "changed");
  const done = dto.files.filter((f) => f.state !== "changed");
  return (
    <div className="review-main">
      <header className="review-head">
        <h2 className="review-title">
          <span className="faint">#{s.session.number}</span> {s.session.title}
        </h2>
        <p className="muted small">
          {sessionState(s.session)}
          {s.session.branch && (
            <>
              {" on "}
              <span className="mono">{s.session.branch}</span>
            </>
          )}
          {", started "}
          {formatWhen(s.session.started_at)}
          {s.session.ended_at !== null && `, ended ${formatWhen(s.session.ended_at)}`}
        </p>
        <p className="review-summary">
          <strong>
            {s.files} file{s.files === 1 ? "" : "s"}
          </strong>{" "}
          <Counts added={s.added} deleted={s.deleted} />
          <ProgressBar p={s.progress} />
          <span className="muted small">{progressLine(s.progress)}</span>
        </p>
      </header>
      <div className="review-body">
        <div className="review-files-col">
          <section aria-label="Files">
            <h3 className="review-group-title">
              Files <span className="muted">{changed.length}</span>
            </h3>
            {changed.length === 0 && <p className="muted small review-pad">No file is changed in this review now.</p>}
            <ul className="review-files">
              {changed.map((f) => (
                <FileRow
                  key={f.path}
                  file={f}
                  live={live}
                  open={shown?.kind === "file" && shown.path === f.path}
                  busy={busy === `verdict:${f.path}`}
                  onOpen={() => onShow(shown?.kind === "file" && shown.path === f.path ? null : { kind: "file", path: f.path })}
                  onVerdict={(v) => onVerdict(f.path, v)}
                />
              ))}
            </ul>
            {done.length > 0 && (
              <>
                <h3 className="review-group-title">
                  Committed or discarded <span className="muted">{done.length}</span>
                </h3>
                <ul className="review-files">
                  {done.map((f) => (
                    <FileRow
                      key={f.path}
                      file={f}
                      live={false}
                      open={shown?.kind === "file" && shown.path === f.path}
                      busy={false}
                      onOpen={() =>
                        onShow(shown?.kind === "file" && shown.path === f.path ? null : { kind: "file", path: f.path })
                      }
                      onVerdict={(v) => onVerdict(f.path, v)}
                    />
                  ))}
                </ul>
              </>
            )}
          </section>
          {shown && <DiffPane shown={shown} diff={diff} onClose={() => onShow(null)} />}
        </div>
        <Timeline
          dto={dto}
          shown={shown}
          onShow={onShow}
          selectedPath={shown?.kind === "file" ? shown.path : null}
          onNotesChanged={onNotesChanged}
          onError={onError}
        />
      </div>
    </div>
  );
}

function FileRow({
  file,
  live,
  open,
  busy,
  onOpen,
  onVerdict,
}: {
  file: ReviewFile;
  live: boolean;
  open: boolean;
  busy: boolean;
  onOpen(): void;
  onVerdict(v: ReviewVerdict): void;
}) {
  const name = file.path.slice(dirOf(file.path).length);
  const gone = file.state !== "changed";
  return (
    <li className={`review-file${open ? " is-current" : ""}${gone ? " is-gone" : ""}`}>
      <button type="button" className="review-file-pick" aria-expanded={open} onClick={onOpen}>
        <span className="review-path mono" title={file.path}>
          <span className="faint">{dirOf(file.path)}</span>
          {name}
        </span>
        <span className="review-file-meta small">
          {gone ? (
            <span className="faint">{file.state === "committed" ? "committed" : "discarded"}</span>
          ) : (
            <Counts added={file.added} deleted={file.deleted} />
          )}
          <span className="faint">
            {file.modifications} change{file.modifications === 1 ? "" : "s"}
          </span>
        </span>
      </button>
      {!gone && (
        <span className="review-verdict" role="group" aria-label={`Verdict for ${file.path}`}>
          <button
            type="button"
            className="review-verdict-btn is-good"
            aria-pressed={file.verdict === "good"}
            disabled={busy}
            title={live ? undefined : "This review has ended"}
            onClick={() => onVerdict(file.verdict === "good" ? "undecided" : "good")}
          >
            <Icon name="good" size={14} />
            Good
          </button>
          <button
            type="button"
            className="review-verdict-btn is-needs"
            aria-pressed={file.verdict === "needs_change"}
            disabled={busy}
            onClick={() => onVerdict(file.verdict === "needs_change" ? "undecided" : "needs_change")}
          >
            <Icon name="needs-change" size={14} />
            Needs change
          </button>
        </span>
      )}
    </li>
  );
}

function DiffPane({ shown, diff, onClose }: { shown: Shown; diff: ReviewDiffDto | null; onClose(): void }) {
  const ready = diff && (shown.kind === "file" ? diff.path === shown.path && !diff.entry : diff.entry?.id === shown.id);
  const d = ready ? diff.diff : null;
  const title =
    shown.kind === "file"
      ? `${shown.path}, since the last commit`
      : ready && diff.entry
        ? `${diff.entry.path ?? "Review"}, ${KIND_LABEL[diff.entry.kind].toLowerCase()} at ${timeOf(diff.entry.at)}`
        : "Change";
  return (
    <section className="review-diff" aria-label={title}>
      <header className="review-diff-head">
        <h3 className="mono small">{title}</h3>
        {ready && diff.live && <span className="badge">Live</span>}
        <button type="button" className="btn-link small" onClick={onClose}>
          Close
        </button>
      </header>
      {!ready && <p className="muted small review-pad">Reading…</p>}
      {ready && !d && (
        <p className="muted small review-pad">
          Only the line counts are kept for this change (older entries and work done while Branch Desk was closed).
        </p>
      )}
      {d?.withheld && <p className="muted small review-pad">Content not shown: {d.withheld}.</p>}
      {d && d.redacted_lines > 0 && (
        <p className="muted small review-pad">
          {d.redacted_lines} line{d.redacted_lines === 1 ? "" : "s"} had a value that looked like a secret; it was
          replaced with [REDACTED].
        </p>
      )}
      {d && !d.withheld && d.hunks.length === 0 && <p className="muted small review-pad">No text changes.</p>}
      {d?.hunks.map((h, i) => (
        <div key={i} className="git-hunk">
          <div className="git-hunk-head">
            <span className="mono small">{h.header}</span>
          </div>
          <HunkText hunk={{ header: h.header, text: `${h.header}\n${h.text}` }} />
        </div>
      ))}
      {d?.truncated && <p className="muted small review-pad">The rest of this diff was over the size limit.</p>}
    </section>
  );
}

type Item = { at: number; entry: ReviewEntry; note?: never } | { at: number; note: ReviewNote; entry?: never };

function Timeline({
  dto,
  shown,
  onShow,
  selectedPath,
  onNotesChanged,
  onError,
}: {
  dto: ReviewSessionDto;
  shown: Shown | null;
  onShow(s: Shown): void;
  selectedPath: string | null;
  onNotesChanged(): void;
  onError(m: string): void;
}) {
  const [body, setBody] = useState("");
  const [onFile, setOnFile] = useState(false);
  const [saving, setSaving] = useState(false);
  const items: Item[] = [
    ...dto.entries.map((e) => ({ at: e.at, entry: e })),
    ...dto.notes.map((n) => ({ at: n.created_at, note: n })),
  ].sort((a, b) => b.at - a.at);
  const target = onFile && selectedPath ? selectedPath : null;

  async function add(e: FormEvent) {
    e.preventDefault();
    if (!body.trim()) return;
    setSaving(true);
    try {
      await reviewNoteAdd(dto.summary.session.id, target, body);
      setBody("");
      onNotesChanged();
    } catch (err) {
      onError(message(err));
    } finally {
      setSaving(false);
    }
  }

  async function remove(id: string) {
    try {
      await reviewNoteDelete(id);
      onNotesChanged();
    } catch (err) {
      onError(message(err));
    }
  }

  return (
    <aside className="review-timeline" aria-label="Timeline">
      <h3 className="review-group-title">
        Timeline <span className="muted">{dto.entries_total}</span>
      </h3>
      <form className="review-note-form" onSubmit={(e) => void add(e)}>
        <label className="sr-only" htmlFor="review-note">
          Note
        </label>
        <textarea
          id="review-note"
          rows={2}
          maxLength={20000}
          placeholder={target ? `Note on ${target}` : "Note on this review"}
          value={body}
          onChange={(e) => setBody(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) void add(e);
          }}
        />
        <div className="review-note-actions">
          {selectedPath && (
            <label className="small">
              <input type="checkbox" checked={onFile} onChange={(e) => setOnFile(e.target.checked)} /> On the open file
            </label>
          )}
          <button type="submit" className="btn-secondary small" disabled={saving || !body.trim()}>
            {saving ? "Saving…" : "Add note"}
          </button>
        </div>
      </form>
      <ol className="review-items">
        {items.map((it) =>
          it.entry ? (
            <li
              key={it.entry.id}
              className={`review-item review-kind-${it.entry.kind}${shown?.kind === "entry" && shown.id === it.entry.id ? " is-current" : ""}`}
            >
              <button
                type="button"
                className="review-item-pick"
                disabled={!it.entry.path}
                onClick={() => onShow({ kind: "entry", id: it.entry.id })}
              >
                <span className="review-item-time faint small">{timeOf(it.entry.at)}</span>
                <span className="review-item-what small">
                  {KIND_LABEL[it.entry.kind]}
                  {it.entry.path && (
                    <>
                      {" "}
                      <span className="mono review-item-path">{it.entry.path}</span>
                    </>
                  )}
                </span>
                {(it.entry.added > 0 || it.entry.deleted > 0) && (
                  <Counts added={it.entry.added} deleted={it.entry.deleted} />
                )}
              </button>
            </li>
          ) : (
            <li key={it.note.id} className="review-item review-note">
              <span className="review-item-time faint small">{timeOf(it.note.created_at)}</span>
              <div className="review-note-body">
                <span className="small faint">{it.note.path ? `Note on ${it.note.path}` : "Note"}</span>
                <p>{it.note.body}</p>
              </div>
              <button
                type="button"
                className="btn-link small"
                aria-label={`Delete note: ${it.note.body.slice(0, 40)}`}
                onClick={() => void remove(it.note.id)}
              >
                Delete
              </button>
            </li>
          ),
        )}
      </ol>
      {dto.entries_total > dto.entries.length && (
        <p className="faint small review-pad">
          Showing the newest {dto.entries.length} of {dto.entries_total} changes.
        </p>
      )}
    </aside>
  );
}
