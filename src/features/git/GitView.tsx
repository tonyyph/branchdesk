import { useEffect, useState } from "react";
import {
  gitContext,
  isCommandError,
  noteCreate,
  pinGitChange,
  runCaptureGit,
  workspaceChooseRepo,
} from "../../ipc/contract";
import type {
  Evidence,
  GitContextDto,
  GitFileDiff,
  GitSideName,
  GitSnapshotDto,
  InvestigationDto,
  Note,
  PinDto,
  StoredRun,
  Workspace,
} from "../../ipc/contract";
import { NoteEditor } from "../notes/NoteEditor";
import { formatWhen } from "../notes/time";
import { HunkText, headLabel, noHunksReason } from "./DiffText";
import "./git.css";
import { PathText } from "../../ui/PathText";
import { EmptyArt } from "../../ui/illustrations";

interface Props {
  workspace: Workspace;
  investigation: InvestigationDto;
  /** Run to show first (from Compare), else the first run with Git context. */
  initialRunId: string | null;
  onWorkspaceChange(w: Workspace): void;
  onCaptured(): void;
  onPinned(p: PinDto): void;
  onNoteCreated(n: Note): void;
  onNoteSaved(n: Note): void;
}

function message(e: unknown): string {
  if (isCommandError(e)) return e.message;
  return e instanceof Error ? e.message : String(e);
}

type Load = { status: "loading" } | { status: "ready"; ctx: GitContextDto } | { status: "error"; message: string };

interface PinTarget {
  snapshotId: string;
  side: GitSideName;
  path: string;
  hunk: number | null;
}

function pinOf(evidence: Evidence[], t: PinTarget): Evidence | undefined {
  return evidence.find((e) => {
    const p = e.provenance;
    return (
      (e.kind === "git_hunk" || e.kind === "git_file") &&
      p.git_snapshot_id === t.snapshotId &&
      p.side === t.side &&
      p.path === t.path &&
      (p.hunk_index ?? null) === t.hunk
    );
  });
}

export function GitView(props: Props) {
  const { workspace, investigation, initialRunId, onWorkspaceChange } = props;
  const [load, setLoad] = useState<Load>({ status: "loading" });
  const [reload, setReload] = useState(0);
  const [runId, setRunId] = useState<string | null>(initialRunId);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const invId = investigation.investigation.id;

  useEffect(() => {
    let live = true;
    gitContext(invId).then(
      (ctx) => live && setLoad({ status: "ready", ctx }),
      (e: unknown) => live && setLoad({ status: "error", message: message(e) }),
    );
    return () => {
      live = false;
    };
  }, [invId, reload, workspace.root_path]);

  async function chooseRepo() {
    setBusy("repo");
    setError(null);
    try {
      const w = await workspaceChooseRepo(workspace.id);
      if (w) onWorkspaceChange(w);
    } catch (e) {
      setError(message(e));
    } finally {
      setBusy(null);
    }
  }

  async function capture(run: StoredRun) {
    setBusy(`capture:${run.id}`);
    setError(null);
    try {
      await runCaptureGit(run.id);
      setRunId(run.id);
      setReload((n) => n + 1);
      props.onCaptured();
    } catch (e) {
      setError(message(e));
    } finally {
      setBusy(null);
    }
  }

  const ctx = load.status === "ready" ? load.ctx : null;
  const byRun = new Map((ctx?.snapshots ?? []).map((s) => [s.run_id, s]));
  const runs = investigation.runs;
  const shownRunId =
    runId && runs.some((r) => r.id === runId) ? runId : (runs.find((r) => byRun.has(r.id))?.id ?? runs[0]?.id ?? null);
  const shown = shownRunId ? byRun.get(shownRunId) : undefined;
  const repo = ctx?.repo ?? null;
  const canCapture = !!repo?.available;

  return (
    <div className="page git-page">
      <header className="toolbar">
        <h1 className="toolbar-title">Git context</h1>
        {repo && (
          <p className="repo-line" title={repo.root}>
            <span className="repo-name">{repo.name}</span>
            <PathText path={repo.root} className="muted small" />
          </p>
        )}
        <span className="faint small git-readonly">Read only. Branch Desk never writes to the repository.</span>
        {(repo || !ctx) && (
          <button type="button" className="btn-secondary" disabled={busy !== null} onClick={() => void chooseRepo()}>
            {repo ? "Change repository…" : "Choose repository…"}
          </button>
        )}
      </header>
      <section className="content git-content" aria-live="polite">
        {error && (
          <p className="note-msg note-msg-error" role="alert">
            {error}
          </p>
        )}
        {load.status === "loading" && <p className="muted">Reading Git context…</p>}
        {load.status === "error" && (
          <p className="note-msg note-msg-error" role="alert">
            Git context could not be read: {load.message}
          </p>
        )}
        {ctx && !repo && (
          <div className="empty">
            <EmptyArt name="git" />
            <h2>Link this workspace to its Git repository</h2>
            <p className="muted">
              Branch Desk records the branch, HEAD and uncommitted changes next to each run, so you can see what code a
              run came from. It only reads the repository: no checkout, stash, fetch or lock.
            </p>
            <button type="button" className="btn-primary" disabled={busy !== null} onClick={() => void chooseRepo()}>
              Choose repository…
            </button>
          </div>
        )}
        {repo && !repo.available && (
          <p className="finding-warning" role="note">
            <span aria-hidden="true">⚠ </span>
            The repository can't be read right now ({repo.problem}). Context already recorded for runs stays readable.
          </p>
        )}
        {ctx && (repo || ctx.snapshots.length > 0) && (
          <div className="git-layout">
            <div className="git-runs-pane">
              <h2 className="pane-title" aria-hidden="true">
                Runs
              </h2>
              <ul className="git-runs" aria-label="Runs">
                {runs.length === 0 && <li className="muted small">This investigation has no runs yet.</li>}
                {runs.map((r) => {
                  const s = byRun.get(r.id);
                  return (
                    <li key={r.id} className={`git-run${r.id === shownRunId ? " is-current" : ""}`}>
                      <button
                        type="button"
                        className="git-run-pick"
                        aria-current={r.id === shownRunId ? "true" : undefined}
                        onClick={() => setRunId(r.id)}
                      >
                        <span className="git-run-label">{r.label}</span>{" "}
                        <span className={`git-run-head mono${s ? "" : " faint"}`}>
                          {s ? headLabel(s.snapshot.head) : "No Git context"}
                        </span>
                      </button>
                      {canCapture && (
                        <button
                          type="button"
                          className="btn-link small"
                          disabled={busy !== null}
                          onClick={() => void capture(r)}
                        >
                          {busy === `capture:${r.id}` ? "Reading…" : s ? "Record again" : "Record current Git state"}
                        </button>
                      )}
                    </li>
                  );
                })}
              </ul>
            </div>
            <div className="git-snapshot">
              {shown ? (
                <SnapshotView key={shown.id} dto={shown} {...props} />
              ) : (
                <div className="empty">
                  <EmptyArt name="git" small />
                  <h2>No Git context for this run</h2>
                  <p className="muted">
                    The sample runs were recorded without it. Choose <strong>Record current Git state</strong> to attach
                    the repository as it is now; runs recorded live will get it when they start.
                  </p>
                </div>
              )}
            </div>
          </div>
        )}
      </section>
    </div>
  );
}

function SnapshotView({ dto, investigation, onPinned, onNoteCreated, onNoteSaved }: Props & { dto: GitSnapshotDto }) {
  const s = dto.snapshot;
  const h = s.head;
  const untracked = s.status.filter((e) => e.kind === "untracked");
  const conflicted = s.status.filter((e) => e.kind === "unmerged");
  return (
    <article aria-label="Recorded Git state">
      <header className="git-head">
        <h2 className="git-branch mono">{headLabel(h)}</h2>
        <div className="badges">
          {h.detached && <span className="badge">Detached HEAD</span>}
          {h.unborn && <span className="badge">No commits yet</span>}
          {s.repo.worktree && <span className="badge">Linked worktree</span>}
          {(s.busy.index_lock || s.busy.operation) && <span className="badge badge-warn">Repository busy</span>}
        </div>
        {h.subject && <p className="git-subject">{h.subject}</p>}
        <p className="muted small">
          Recorded {formatWhen(dto.captured_at)} from {s.repo.name}
          {s.upstream && `, ${s.upstream.ahead} ahead and ${s.upstream.behind} behind ${s.upstream.name}`}
        </p>
      </header>
      {s.warnings.length > 0 && (
        <ul className="git-warnings">
          {s.warnings.map((w) => (
            <li key={w} className="finding-warning" role="note">
              <span aria-hidden="true">⚠ </span>
              {w}
            </li>
          ))}
        </ul>
      )}
      {s.counts.staged + s.counts.unstaged + s.counts.untracked + s.counts.conflicted === 0 && (
        <p className="muted">The working tree was clean: the run came from {h.short ?? "HEAD"} exactly.</p>
      )}
      {(["staged", "unstaged"] as const).map((side) =>
        s[side].files.length > 0 ? (
          <section key={side} className="git-group" aria-label={side === "staged" ? "Staged changes" : "Unstaged changes"}>
            <h3 className="git-group-title">
              {side === "staged" ? "Staged" : "Unstaged"} <span className="muted">{s[side].files.length}</span>
            </h3>
            {s[side].files.map((f) => (
              <FileBlock
                key={f.path}
                file={f}
                side={side}
                snapshotId={dto.id}
                investigation={investigation}
                defaultOpen={s[side].files.length <= 6}
                onPinned={onPinned}
                onNoteCreated={onNoteCreated}
                onNoteSaved={onNoteSaved}
              />
            ))}
            {s[side].files_omitted > 0 && <p className="muted small">{s[side].files_omitted} more files not listed.</p>}
          </section>
        ) : null,
      )}
      {conflicted.length > 0 && (
        <section className="git-group" aria-label="Conflicts">
          <h3 className="git-group-title">Conflicted</h3>
          <ul className="git-paths mono small">
            {conflicted.map((e) => (
              <li key={e.path}>{e.path}</li>
            ))}
          </ul>
        </section>
      )}
      {untracked.length > 0 && (
        <section className="git-group" aria-label="Untracked files">
          <h3 className="git-group-title">
            Untracked <span className="muted">{untracked.length}</span>
          </h3>
          <ul className="git-paths mono small">
            {untracked.map((e) => (
              <li key={e.path}>{e.path}</li>
            ))}
          </ul>
        </section>
      )}
    </article>
  );
}

interface FileProps {
  file: GitFileDiff;
  side: GitSideName;
  snapshotId: string;
  investigation: InvestigationDto;
  defaultOpen: boolean;
  onPinned(p: PinDto): void;
  onNoteCreated(n: Note): void;
  onNoteSaved(n: Note): void;
}

const CHANGE_LETTER: Record<GitFileDiff["change"], string> = {
  added: "A",
  deleted: "D",
  modified: "M",
  renamed: "R",
  copied: "C",
  mode: "M",
};

function dirOf(path: string): string {
  const i = path.lastIndexOf("/");
  return i < 0 ? "" : path.slice(0, i + 1);
}

function FileBlock({ file, side, snapshotId, investigation, defaultOpen, onPinned, onNoteCreated, onNoteSaved }: FileProps) {
  const [open, setOpen] = useState(defaultOpen);
  const reason = noHunksReason(file);
  const target = (hunk: number | null): PinTarget => ({ snapshotId, side, path: file.path, hunk });
  const bodyId = `${snapshotId}-${side}-${file.path}`;
  return (
    <div className="git-file">
      <div className="git-file-head">
        <button
          type="button"
          className="git-file-toggle"
          aria-expanded={open}
          aria-controls={bodyId}
          onClick={() => setOpen(!open)}
        >
          <span className="chev" aria-hidden="true">
            {open ? "▾" : "▸"}
          </span>
          <span className={`git-st git-st-${file.change}`} aria-hidden="true">
            {CHANGE_LETTER[file.change]}
          </span>
          <span className="git-path mono" title={file.path}>
            <span className="faint">{dirOf(file.path)}</span>
            {file.path.slice(dirOf(file.path).length)}
          </span>
          {file.old_path && <span className="faint small git-from"> from {file.old_path}</span>}
        </button>
        <span className="git-stat small">
          <span className="sr-only">{file.change}, </span>
          {file.binary ? (
            <span className="faint">binary</span>
          ) : (
            <>
              <span className="git-add">+{file.added ?? 0}</span> <span className="git-del">−{file.deleted ?? 0}</span>
            </>
          )}
        </span>
        <PinControl
          label="Pin file"
          target={target(null)}
          investigation={investigation}
          onPinned={onPinned}
          onNoteCreated={onNoteCreated}
          onNoteSaved={onNoteSaved}
          noteLabel={`Note on ${file.path}`}
        />
      </div>
      {open && (
        <div id={bodyId} className="git-file-body">
          {reason && <p className="muted small">{reason}</p>}
          {file.redacted_lines > 0 && (
            <p className="muted small">
              {file.redacted_lines} line{file.redacted_lines === 1 ? "" : "s"} had a value that looked like a secret; it
              was replaced with [REDACTED] before saving.
            </p>
          )}
          {file.hunks.map((h, i) => (
            <div key={i} className="git-hunk">
              <div className="git-hunk-head">
                <span className="mono small">{h.header}</span>
                <PinControl
                  label="Pin hunk"
                  target={target(i)}
                  investigation={investigation}
                  onPinned={onPinned}
                  onNoteCreated={onNoteCreated}
                  onNoteSaved={onNoteSaved}
                  noteLabel={`Note on ${file.path} hunk ${i + 1}`}
                />
              </div>
              <HunkText hunk={h} />
            </div>
          ))}
          {file.truncated && file.hunks.length > 0 && (
            <p className="muted small">The rest of this file's diff was over the size limit and is not stored.</p>
          )}
        </div>
      )}
    </div>
  );
}

function PinControl({
  label,
  target,
  investigation,
  onPinned,
  onNoteCreated,
  onNoteSaved,
  noteLabel,
}: {
  label: string;
  target: PinTarget;
  investigation: InvestigationDto;
  onPinned(p: PinDto): void;
  onNoteCreated(n: Note): void;
  onNoteSaved(n: Note): void;
  noteLabel: string;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [focusId, setFocusId] = useState<string | null>(null);
  const evidence = pinOf(investigation.evidence, target);
  const notes = evidence ? investigation.notes.filter((n) => n.evidence_id === evidence.id) : [];

  async function pin() {
    setBusy(true);
    setError(null);
    try {
      const p = await pinGitChange(
        investigation.investigation.id,
        target.snapshotId,
        target.side,
        target.path,
        target.hunk,
        "",
      );
      setFocusId(p.note?.id ?? null);
      onPinned(p);
    } catch (e) {
      setError(message(e));
    } finally {
      setBusy(false);
    }
  }

  async function addNote(id: string) {
    setBusy(true);
    try {
      const n = await noteCreate(investigation.investigation.id, id, "");
      setFocusId(n.id);
      onNoteCreated(n);
    } catch (e) {
      setError(message(e));
    } finally {
      setBusy(false);
    }
  }

  if (!evidence) {
    return (
      <span className="pin-control">
        <button type="button" className="btn-link small" disabled={busy} onClick={() => void pin()}>
          {busy ? "Pinning…" : label}
        </button>
        {error && (
          <span className="note-msg-error small" role="alert">
            Not pinned: {error}
          </span>
        )}
      </span>
    );
  }
  return (
    <div className="pin-control is-pinned">
      <span className="pinned-line small">
        <span className="pin-mark" aria-hidden="true" />
        Pinned {formatWhen(evidence.created_at)}
      </span>
      {notes.map((n) => (
        <NoteEditor key={n.id} note={n} onSaved={onNoteSaved} autoFocus={n.id === focusId} label={noteLabel} />
      ))}
      {notes.length === 0 && (
        <button type="button" className="btn-link small" disabled={busy} onClick={() => void addNote(evidence.id)}>
          Add note
        </button>
      )}
    </div>
  );
}
