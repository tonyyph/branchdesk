import { useEffect, useState } from "react";
import { gitCompare, isCommandError } from "../../ipc/contract";
import type { GitCompareDto, GitSide } from "../../ipc/contract";
import { headLabel } from "./DiffText";
import "./git.css";

interface Props {
  /** Stored run ids; null when the run is not in the store. */
  baselineRunId: string | null;
  candidateRunId: string | null;
  onOpenGit(runId: string | null): void;
}

function counts(s: GitSide): string {
  const c = s.counts;
  const parts = [
    c.staged && `${c.staged} staged`,
    c.unstaged && `${c.unstaged} unstaged`,
    c.untracked && `${c.untracked} untracked`,
    c.conflicted && `${c.conflicted} conflicted`,
  ].filter(Boolean);
  return parts.length ? parts.join(", ") : "clean";
}

function Side({ label, side }: { label: string; side: GitSide | null }) {
  return (
    <p className="strip-side">
      <span className="strip-label">{label}</span>
      {side ? (
        <>
          <span className="mono">{headLabel(side)}</span>
          <span className="muted">{counts(side)}</span>
          {side.busy && <span className="badge badge-warn">busy</span>}
        </>
      ) : (
        <span className="muted">no Git context</span>
      )}
    </p>
  );
}

/** Committed and uncommitted context of the two runs, under the Compare toolbar. */
export function GitStrip({ baselineRunId, candidateRunId, onOpenGit }: Props) {
  const [state, setState] = useState<{
    key: string;
    dto: GitCompareDto | null;
    error: string | null;
  } | null>(null);
  const key = `${baselineRunId}\u0000${candidateRunId}`;

  useEffect(() => {
    if (!baselineRunId || !candidateRunId) return;
    let live = true;
    gitCompare(baselineRunId, candidateRunId).then(
      (dto) => live && setState({ key, dto, error: null }),
      (e: unknown) =>
        live &&
        setState({
          key,
          dto: null,
          error: isCommandError(e) ? e.message : String(e),
        }),
    );
    return () => {
      live = false;
    };
  }, [baselineRunId, candidateRunId, key]);

  if (!baselineRunId || !candidateRunId) return null;
  const cur = state?.key === key ? state : null;
  const dto = cur?.dto ?? null;
  if (cur?.error) {
    return (
      <p className="git-strip muted small" role="note">
        Git context unavailable: {cur.error}
      </p>
    );
  }
  if (!dto)
    return <p className="git-strip muted small">Reading Git context…</p>;
  if (!dto.baseline && !dto.candidate) {
    return (
      <div className="git-strip small" aria-label="Git context">
        <span className="muted">These runs have no Git context.</span>
        <button
          type="button"
          className="btn-link small"
          onClick={() => onOpenGit(candidateRunId)}
        >
          Record it in Git
        </button>
      </div>
    );
  }

  const c = dto.committed;
  const changedUncommitted = dto.uncommitted.filter((u) => !u.same_change);
  let committedText: string;
  if (c?.same_head) committedText = "Same commit on both sides.";
  else if (c) {
    const parts = [
      c.ahead &&
        `${c.ahead} commit${c.ahead === 1 ? "" : "s"} only in candidate`,
      c.behind && `${c.behind} only in baseline`,
    ].filter(Boolean);
    committedText = `${parts.join(", ")}, ${c.files.length === 1 ? "1 file differs" : `${c.files.length} files differ`}.`;
  } else if (dto.baseline && dto.candidate)
    committedText = `Commits not compared: ${dto.committed_unavailable}.`;
  else committedText = "Only one run has Git context.";

  return (
    <section className="git-strip small" aria-label="Git context">
      <div className="strip-sides">
        <Side label="Baseline" side={dto.baseline} />
        <Side label="Candidate" side={dto.candidate} />
      </div>
      <div className="strip-diff">
        <p>
          <span className="strip-label">Committed</span>
          <span>
            {committedText}
            {c && c.commits.length > 0 && (
              <span className="muted">
                {" "}
                Latest: <q>{c.commits[0]?.subject}</q>
              </span>
            )}
          </span>
        </p>
        <p>
          <span className="strip-label">Uncommitted</span>
          <span>
            {dto.baseline && dto.candidate
              ? changedUncommitted.length === 0
                ? "Same uncommitted changes on both sides."
                : `${changedUncommitted.length === 1 ? "1 path differs" : `${changedUncommitted.length} paths differ`}: ${changedUncommitted
                    .slice(0, 3)
                    .map((u) => u.path)
                    .join(", ")}${changedUncommitted.length > 3 ? ", …" : ""}`
              : "n/a"}
          </span>
        </p>
      </div>
      <button
        type="button"
        className="btn-link small"
        onClick={() => onOpenGit(candidateRunId)}
      >
        Open Git context
      </button>
    </section>
  );
}
