import type { GitFileDiff, GitHunk } from "../../ipc/contract";

/** One hunk as unified diff lines; `+`/`-` lines are marked for colour and for screen readers. */
export function HunkText({ hunk, maxLines }: { hunk: Pick<GitHunk, "header" | "text">; maxLines?: number }) {
  const lines = hunk.text.replace(/\n$/, "").split("\n").slice(1); // header is shown separately
  const shown = maxLines !== undefined ? lines.slice(0, maxLines) : lines;
  return (
    <pre className="diff" aria-label={`Lines of ${hunk.header}`}>
      {shown.map((l, i) => {
        const kind = l.startsWith("+") ? "add" : l.startsWith("-") ? "del" : l.startsWith("\\") ? "meta" : "ctx";
        return (
          <span key={i} className={`diff-line diff-${kind}`}>
            {kind === "add" && <span className="sr-only">added: </span>}
            {kind === "del" && <span className="sr-only">removed: </span>}
            {l || " "}
            {"\n"}
          </span>
        );
      })}
      {shown.length < lines.length && (
        <span className="diff-line diff-meta">
          {lines.length - shown.length} more line{lines.length - shown.length === 1 ? "" : "s"}
          {"\n"}
        </span>
      )}
    </pre>
  );
}

/** Why a file has no hunks to show, if it has none. */
export function noHunksReason(f: GitFileDiff): string | null {
  if (f.withheld) return `Content not stored: ${f.withheld}.`;
  if (f.binary) return "Binary file: only the fact that it changed is stored.";
  if (f.hunks.length === 0 && f.truncated) return "Not stored: the diff was over the size limit.";
  if (f.hunks.length === 0) return f.change === "mode" ? "Only the file mode changed." : "No text changes.";
  return null;
}

export function fileStat(f: GitFileDiff): string {
  if (f.binary) return "binary";
  return `+${f.added ?? 0} −${f.deleted ?? 0}`;
}

/** `main @ a43eb5e`, `detached @ 9f2c1d0`, `main (no commits yet)`. */
export function headLabel(h: { branch: string | null; short: string | null; detached: boolean; unborn: boolean }) {
  if (h.unborn) return `${h.branch ?? "HEAD"} (no commits yet)`;
  return `${h.detached ? "detached HEAD" : (h.branch ?? "HEAD")} @ ${h.short ?? "?"}`;
}
