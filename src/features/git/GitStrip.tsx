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

function Head({ label, side }: { label: string; side: GitSide | null }) {
  if (!side) return <span className="strip-head muted">{label}: no Git state</span>;
  return (
    <span className="strip-head mono" title={`${label}: ${counts(side)}`}>
      {headLabel(side)}
      {side.busy && <span className="badge badge-warn">busy</span>}
    </span>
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
      <p className="git-strip muted" role="note">
        <span className="strip-label">Git</span> Git context unavailable: {cur.error}
      </p>
    );
  }
  if (!dto)
    return (
      <p className="git-strip muted">
        <span className="strip-label">Git</span> Reading Git context…
      </p>
    );
  if (!dto.baseline && !dto.candidate) {
    return (
      <div className="git-strip" aria-label="Git context">
        <span className="strip-label">Git</span>
        <span className="muted strip-diff">These runs have no Git context.</span>
        <button type="button" className="btn-link" onClick={() => onOpenGit(candidateRunId)}>
          Record it in Git
        </button>
      </div>
    );
  }

  const c = dto.committed;
  const changedUncommitted = dto.uncommitted.filter((u) => !u.same_change);
  const parts: string[] = [];
  if (c?.same_head) parts.push("Same commit on both sides.");
  else if (c) {
    const ahead = c.ahead ? `${c.ahead} commit${c.ahead === 1 ? "" : "s"} only in candidate` : "";
    const behind = c.behind ? `${c.behind} only in baseline` : "";
    const subject = c.commits[0]?.subject;
    parts.push(`${[ahead, behind].filter(Boolean).join(", ")}${subject ? `: “${subject}”` : ""}`);
    parts.push(c.files.length === 1 ? "1 file differs" : `${c.files.length} files differ`);
  } else if (dto.baseline && dto.candidate) parts.push(`Commits not compared: ${dto.committed_unavailable}.`);
  else parts.push("Only one run has Git context.");
  if (dto.baseline && dto.candidate) {
    const n = changedUncommitted.length;
    parts.push(
      n === 0
        ? "same uncommitted changes"
        : `${n === 1 ? "1 uncommitted path differs" : `${n} uncommitted paths differ`}: ${changedUncommitted
            .slice(0, 3)
            .map((u) => u.path)
            .join(", ")}${n > 3 ? ", …" : ""}`,
    );
  }
  const text = parts.filter(Boolean).join(" · ");

  return (
    <section className="git-strip" aria-label="Git context">
      <span className="strip-label">Git</span>
      <p className="strip-diff" title={text}>
        <Head label="Baseline" side={dto.baseline} />
        <span className="strip-arrow" aria-label="to">
          →
        </span>
        <Head label="Candidate" side={dto.candidate} />
        <span className="strip-sep" aria-hidden="true">
          ·
        </span>
        <span className="strip-text">{text}</span>
      </p>
      <button type="button" className="btn-link" onClick={() => onOpenGit(candidateRunId)}>
        Open Git context
      </button>
    </section>
  );
}
