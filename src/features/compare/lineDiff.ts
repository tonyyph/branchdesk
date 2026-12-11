/**
 * Side-by-side line alignment of two pretty-printed snapshots, for the Compare
 * detail pane. Pure; the payload text itself is never changed.
 */
export type LineKind = "same" | "changed" | "added" | "missing";

export interface SideLine {
  /** 1-based line number in that snapshot. */
  n: number;
  text: string;
}

export interface AlignedLine {
  kind: LineKind;
  /** null: no line on this side (hatched filler). */
  left: SideLine | null;
  right: SideLine | null;
}

/** Above this many lines per side the alignment is skipped (lines shown in order). */
export const ALIGN_LIMIT = 1500;

/** Longest common subsequence on whole lines; runs of − then + become "changed" pairs. */
export function alignLines(a: string[], b: string[]): AlignedLine[] {
  if (a.length > ALIGN_LIMIT || b.length > ALIGN_LIMIT) return unaligned(a, b);
  const n = a.length;
  const m = b.length;
  // lcs[i][j] = LCS length of a[i..] and b[j..]
  const lcs: Uint16Array[] = Array.from({ length: n + 1 }, () => new Uint16Array(m + 1));
  for (let i = n - 1; i >= 0; i--) {
    const row = lcs[i] as Uint16Array;
    const next = lcs[i + 1] as Uint16Array;
    for (let j = m - 1; j >= 0; j--) {
      row[j] = a[i] === b[j] ? (next[j + 1] as number) + 1 : Math.max(next[j] as number, row[j + 1] as number);
    }
  }
  const out: AlignedLine[] = [];
  let del: SideLine[] = [];
  let ins: SideLine[] = [];
  const flush = () => {
    const k = Math.max(del.length, ins.length);
    for (let x = 0; x < k; x++) {
      const l = del[x] ?? null;
      const r = ins[x] ?? null;
      out.push({ kind: l && r ? "changed" : l ? "missing" : "added", left: l, right: r });
    }
    del = [];
    ins = [];
  };
  let i = 0;
  let j = 0;
  while (i < n || j < m) {
    if (i < n && j < m && a[i] === b[j]) {
      flush();
      out.push({ kind: "same", left: { n: i + 1, text: a[i] as string }, right: { n: j + 1, text: b[j] as string } });
      i++;
      j++;
    } else if (j < m && (i >= n || ((lcs[i] as Uint16Array)[j + 1] as number) >= ((lcs[i + 1] as Uint16Array)[j] as number))) {
      ins.push({ n: j + 1, text: b[j] as string });
      j++;
    } else {
      del.push({ n: i + 1, text: a[i] as string });
      i++;
    }
  }
  flush();
  return out;
}

function unaligned(a: string[], b: string[]): AlignedLine[] {
  const k = Math.max(a.length, b.length);
  const out: AlignedLine[] = [];
  for (let x = 0; x < k; x++) {
    const l = x < a.length ? { n: x + 1, text: a[x] as string } : null;
    const r = x < b.length ? { n: x + 1, text: b[x] as string } : null;
    out.push({ kind: !l ? "added" : !r ? "missing" : l.text === r.text ? "same" : "changed", left: l, right: r });
  }
  return out;
}
