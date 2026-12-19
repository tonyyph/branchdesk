import { useEffect, useMemo, useRef, useState } from "react";
import type { CSSProperties, KeyboardEvent, ReactNode } from "react";
import { Splitter } from "../../ui/Splitter";
import { DETAIL } from "../shell/layout";

/** The timeline keeps at least this height under the row details (compare.css `.timeline`). */
const TIMELINE_MIN = 90;
import { compareSampleRuns, isCommandError } from "../../ipc/contract";
import type { CompareResult, CompareRow, RowAnchor } from "../../ipc/contract";
import { anchorOf, findAnchoredRow } from "./anchor";
import { Inspector } from "./Inspector";
import { Timeline } from "./Timeline";
import type { StepMode, TimelineHandle } from "./Timeline";
import { STATUS, VERDICT, changeSummary } from "./format";
import "./compare.css";

type State =
  | { status: "loading" }
  | { status: "ready"; result: CompareResult }
  | { status: "error"; message: string };

interface Props {
  runs: { run_id: string; label: string }[];
  /** How to compare two runs (default: runs of the open sample). */
  load?(baseline: string, candidate: string): Promise<CompareResult>;
  baseline: string;
  candidate: string;
  onPairChange(baseline: string, candidate: string): void;
  /** Row to select when the comparison loads (restored session, opened note). */
  initialAnchor?: RowAnchor | null;
  initialOpen?: boolean;
  /** Called on every selection change; used to save the session. */
  onSelectionChange?(anchor: RowAnchor | null, open: boolean): void;
  /**
   * Pin / notes for a row: calls `render` with the header action and the
   * notes column (null when the row is not pinned).
   */
  renderPin?(result: CompareResult, row: CompareRow, render: (action: ReactNode, notes: ReactNode | null) => ReactNode): ReactNode;
  /** Rows pinned as evidence (a dot in the timeline). */
  isPinned?(result: CompareResult, row: CompareRow): boolean;
  /** Shown under the finding (Git context of the two runs). */
  context?: ReactNode;
  /** Height of the row details pane set by dragging its edge; null: default. */
  detailHeight?: number | null;
  onDetailHeight?(height: number | null): void;
}

const KIND_LABEL = {
  observed: "Runs diverge at",
  bounded: "Bounded difference",
  unknown: "Data missing at",
} as const;

/** Engine reasons quote steps in backticks; show those as code. */
export function Reason({ text }: { text: string }) {
  return (
    <>
      {text.split("`").map((part, i) =>
        i % 2 === 1 ? (
          <code key={i} className="mono">
            {part}
          </code>
        ) : (
          part
        ),
      )}
    </>
  );
}

/** Divergence bar: one cell per step (or per bucket of steps in long runs). */
const MAX_CELLS = 120;

type CellState = "same" | "chg" | "gap" | "explained";

interface Cell {
  from: number;
  to: number; // inclusive
  state: CellState;
  /** Row a click selects: the first difference in the cell, else its first row. */
  target: number;
  op: string;
}

function cellsOf(result: CompareResult): Cell[] {
  const rows = result.rows;
  const size = Math.max(1, Math.ceil(rows.length / MAX_CELLS));
  const rank: Record<CellState, number> = { same: 0, explained: 1, gap: 2, chg: 3 };
  const out: Cell[] = [];
  for (let from = 0; from < rows.length; from += size) {
    const to = Math.min(rows.length, from + size) - 1;
    let state: CellState = "same";
    let target = from;
    for (let i = from; i <= to; i++) {
      const r = rows[i] as CompareRow;
      const st: CellState =
        r.status === "changed" && r.significant ? "chg" : r.note === "capture_gap" ? "gap" : r.status === "same" ? "same" : r.significant ? "chg" : "explained";
      if (rank[st] > rank[state]) {
        state = st;
        target = i;
      }
    }
    out.push({ from, to, state, target, op: rows[from]?.operation ?? "" });
  }
  return out;
}

function Finding({
  result,
  selected,
  onJump,
  onSelect,
}: {
  result: CompareResult;
  selected: number | null;
  onJump(): void;
  onSelect(row: number): void;
}) {
  const f = result.first_difference;
  const cells = useMemo(() => cellsOf(result), [result]);
  // operation names under their cells, when an operation spans more than one cell
  const groups: { op: string; count: number }[] = [];
  for (const c of cells) {
    const g = groups[groups.length - 1];
    if (g && g.op === c.op) g.count++;
    else groups.push({ op: c.op, count: 1 });
  }
  const row = f?.row != null ? result.rows[f.row] : undefined;
  const tone = f ? (f.kind === "observed" ? "chg" : "warn") : result.verdict === "difference" ? "chg" : "same";
  return (
    <section className={`finding finding-${result.verdict}`} aria-label="Result">
      <div className="finding-line">
        {f ? (
          <>
            <span className={`finding-kind finding-${tone}`}>{KIND_LABEL[f.kind]}</span>
            {row && (
              <span className="finding-step mono">
                {row.operation} › {row.step}
              </span>
            )}
            {f.row !== null && <span className="muted">Row {f.row + 1}</span>}
            {f.confidence === "ambiguous" && <span className="flag-text">(ambiguous pairing)</span>}
            <span className="finding-reason muted">
              <Reason text={f.reason} />
            </span>
            {f.row !== null && (
              <button type="button" className="btn-link finding-show" onClick={onJump}>
                Show row
              </button>
            )}
          </>
        ) : (
          <span className="finding-kind finding-same">
            {result.verdict === "no_difference"
              ? "Every aligned event is equal once volatile fields are ignored."
              : "Only retries or capture gaps differ. Nothing changes in the business data."}
          </span>
        )}
      </div>
      <div className="dbar" aria-hidden="true">
        {cells.map((c) => {
          const on = selected !== null && selected >= c.from && selected <= c.to;
          const r = result.rows[c.target];
          const what = c.state === "same" ? STATUS.same.label : c.state === "gap" ? "Gap" : c.state === "explained" ? "Retry or explained" : r ? STATUS[r.status].label : "";
          return (
            <span
              key={c.from}
              className={`dcell dcell-${c.state}${on ? " is-on" : ""}`}
              title={`${c.from === c.to ? `Row ${c.from + 1}` : `Rows ${c.from + 1}–${c.to + 1}`}: ${r ? `${r.operation} › ${r.step}` : ""} · ${what}`}
              onClick={() => onSelect(c.target)}
            />
          );
        })}
      </div>
      {groups.some((g) => g.count > 1) && (
        <div className="dbar-ops" aria-hidden="true">
          {groups.map((g, i) => (
            <span key={i} style={{ flex: g.count }} title={g.op}>
              {g.count > 1 ? g.op : ""}
            </span>
          ))}
        </div>
      )}
      {result.warnings.map((w) => (
        <p key={w} className="finding-warning" role="note">
          <span aria-hidden="true">⚠ </span>
          {w}
        </p>
      ))}
    </section>
  );
}

/** What "Find in timeline" searches: operation, step, source, change, field paths, ids. */
function rowText(result: CompareResult, r: CompareRow): string {
  const ids = [r.baseline, r.candidate].flatMap((e) => (e ? Object.values(e.correlation ?? {}) : []));
  return [r.operation, r.step, result.sources[r.source]?.label ?? "", changeSummary(r), ...r.field_diffs.map((d) => d.path), ...ids]
    .join(" ")
    .toLowerCase();
}

export function CompareView({
  runs,
  load = compareSampleRuns,
  baseline,
  candidate,
  onPairChange,
  initialAnchor = null,
  initialOpen = false,
  onSelectionChange,
  renderPin,
  isPinned,
  context,
  detailHeight = null,
  onDetailHeight,
}: Props) {
  const [attempt, setAttempt] = useState(0);
  const pairKey = `${baseline}\u0000${candidate}`;
  const loadKey = `${pairKey}\u0000${attempt}`;
  // results and selection are tagged with the pair they belong to, so a new
  // pair reads as "loading / nothing selected" without resetting state in an effect
  const [loaded, setLoaded] = useState<{ key: string; state: State } | null>(null);
  // key "" = the user has not selected anything yet (the initial anchor applies)
  const [selection, setSelection] = useState<{ key: string; row: number | null; open: boolean }>({
    key: "",
    row: null,
    open: false,
  });
  const timeline = useRef<TimelineHandle>(null);
  const [find, setFind] = useState("");
  // Differences (unchanged steps folded) or All steps; null: Differences when the runs differ
  const [modeChoice, setModeChoice] = useState<StepMode | null>(null);

  useEffect(() => {
    let live = true;
    load(baseline, candidate).then(
      (result) => live && setLoaded({ key: loadKey, state: { status: "ready", result } }),
      (e: unknown) => {
        if (!live) return;
        const message = isCommandError(e) ? `${e.message} (${e.code})` : e instanceof Error ? e.message : String(e);
        setLoaded({ key: loadKey, state: { status: "error", message } });
      },
    );
    return () => {
      live = false;
    };
  }, [baseline, candidate, loadKey, load]);

  const state: State = loaded?.key === loadKey ? loaded.state : { status: "loading" };
  const result = state.status === "ready" ? state.result : null;
  // until the user selects something, the initial anchor decides the selection
  const anchoredRow = useMemo(
    () => (result && initialAnchor ? findAnchoredRow(result, initialAnchor) : null),
    [result, initialAnchor],
  );
  const anchorMissing =
    result !== null &&
    initialAnchor !== null &&
    initialAnchor.baseline_run_id === baseline &&
    initialAnchor.candidate_run_id === candidate &&
    anchoredRow === null &&
    selection.key !== pairKey;
  const current =
    selection.key === pairKey
      ? selection
      : { key: pairKey, row: anchoredRow, open: anchoredRow !== null && initialOpen };
  const selected = current.row;
  const inspectorOpen = current.open;
  // room for the row details: the body less the timeline's minimum, so the
  // splitter's value is the height the pane really has (0: not measured, as in jsdom)
  const [bodyEl, setBodyEl] = useState<HTMLDivElement | null>(null);
  const [room, setRoom] = useState(0);
  useEffect(() => {
    const el = bodyEl;
    if (!el || typeof ResizeObserver === "undefined") return;
    // the pane can grow by what the timeline has above its minimum
    const measure = () => {
      const timeline = el.querySelector<HTMLElement>(".timeline");
      const pane = el.querySelector<HTMLElement>("aside.inspector");
      if (!timeline || !pane) return;
      setRoom(Math.max(DETAIL.min, Math.floor(pane.offsetHeight + timeline.offsetHeight - TIMELINE_MIN)));
    };
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    // the pane comes and goes with the selection: watch it too
    let watched: Element | null = null;
    const mo = new MutationObserver(() => {
      const pane = el.querySelector("aside.inspector");
      if (pane === watched) return;
      if (watched) ro.unobserve(watched);
      if (pane) ro.observe(pane);
      watched = pane;
      measure();
    });
    mo.observe(el, { childList: true, subtree: true });
    return () => {
      ro.disconnect();
      mo.disconnect();
    };
  }, [bodyEl]);
  const detailMax = room > 0 ? Math.min(DETAIL.max, room) : DETAIL.max;
  // one height for the pane and its edge: what is drawn is what the keys step from
  // untouched, the row details take at most half the room, so the timeline keeps its rows on a small window
  const detailDefault = room > 0 ? Math.min(DETAIL.initial, Math.max(DETAIL.min, Math.round((room + TIMELINE_MIN) / 2))) : DETAIL.initial;
  const detailShown = Math.min(detailHeight ?? detailDefault, detailMax);

  function select(row: number | null, open: boolean) {
    setSelection({ key: pairKey, row, open });
    const r = result && row !== null ? result.rows[row] : undefined;
    onSelectionChange?.(result && r ? anchorOf(result, r) : null, open && r !== undefined);
  }
  const setSelected = (row: number) => select(row, current.open);
  const setInspectorOpen = (open: boolean) => select(current.row, open);

  const firstRow = result?.first_difference?.row ?? null;

  function jump() {
    if (firstRow === null) return;
    select(firstRow, true);
    timeline.current?.focus();
  }

  function closeInspector() {
    setInspectorOpen(false);
    timeline.current?.focus();
  }

  const diffCount = useMemo(() => (result ? result.rows.filter((r) => r.status !== "same" && r.significant).length : 0), [result]);
  const mode: StepMode = modeChoice ?? (diffCount > 0 ? "diff" : "all");
  const toggleMode = () => setModeChoice(mode === "diff" ? "all" : "diff");

  function onKeyDown(e: KeyboardEvent) {
    if (e.key === "Escape" && inspectorOpen) {
      e.preventDefault();
      closeInspector();
      return;
    }
    // U: unchanged steps on/off, unless typing
    const t = e.target as HTMLElement;
    const typing = t.closest("input, textarea, select, [contenteditable=true]");
    if ((e.key === "u" || e.key === "U") && !typing && !e.metaKey && !e.ctrlKey && !e.altKey && result) {
      e.preventDefault();
      toggleMode();
    }
  }

  const hits = useMemo(() => {
    const q = find.trim().toLowerCase();
    if (!result || !q) return [];
    return result.rows.filter((r) => rowText(result, r).includes(q)).map((r) => r.index);
  }, [result, find]);
  const hitAt = selected !== null ? hits.indexOf(selected) : -1;

  function findNext(dir: 1 | -1) {
    if (hits.length === 0) return;
    const from = selected ?? -1;
    const next = dir === 1 ? (hits.find((i) => i > from) ?? hits[0]) : ([...hits].reverse().find((i) => i < from) ?? hits[hits.length - 1]);
    if (next !== undefined) select(next, current.open);
  }

  function onFindKey(e: KeyboardEvent<HTMLInputElement>) {
    if (e.key === "Enter") {
      e.preventDefault();
      findNext(e.shiftKey ? -1 : 1);
    } else if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      setFind("");
      timeline.current?.focus();
    }
  }

  const row = result && selected !== null ? result.rows[selected] : undefined;
  const runOptions = runs.map((r) => (
    <option key={r.run_id} value={r.run_id}>
      {r.label}
    </option>
  ));

  return (
    <div
      className="compare"
      onKeyDown={onKeyDown}
      style={{ "--detail-height": `${detailShown}px` } as CSSProperties}
    >
      <header className="toolbar compare-toolbar">
        <div className="pair">
          <label className="pick">
            <span>Baseline</span>
            <select value={baseline} onChange={(e) => onPairChange(e.target.value, candidate)}>
              {runOptions}
            </select>
          </label>
          <button
            type="button"
            className="btn-icon"
            onClick={() => onPairChange(candidate, baseline)}
            aria-label="Swap baseline and candidate"
            title="Swap baseline and candidate"
          >
            ⇄
          </button>
          <label className="pick">
            <span>Candidate</span>
            <select value={candidate} onChange={(e) => onPairChange(baseline, e.target.value)}>
              {runOptions}
            </select>
          </label>
        </div>
        <p className={`verdict verdict-${result?.verdict ?? "none"}`} aria-live="polite">
          {state.status === "loading" ? (
            "Comparing…"
          ) : result ? (
            <>
              <span className="verdict-dot" aria-hidden="true" />
              {VERDICT[result.verdict]}
              {result.rows.length > 0 && (
                <span className="verdict-count">
                  {" "}
                  · {diffCount > 0 ? `${diffCount} of ${result.rows.length} steps` : `${result.rows.length} steps`}
                </span>
              )}
            </>
          ) : (
            ""
          )}
        </p>
        <div className="seg" role="group" aria-label="Steps shown (U)">
          <button type="button" aria-pressed={mode === "diff"} disabled={!result} onClick={() => setModeChoice("diff")} title="Fold unchanged steps (U)">
            Differences
          </button>
          <button type="button" aria-pressed={mode === "all"} disabled={!result} onClick={() => setModeChoice("all")} title="Show every step (U)">
            All steps
          </button>
        </div>
        <button
          type="button"
          className="btn-primary"
          data-action="jump-first-difference"
          data-key="⌘J"
          onClick={jump}
          disabled={firstRow === null}
        >
          Jump to first difference
        </button>
      </header>
      {!(result && result.rows.length > 0) && context}

      {state.status === "error" && (
        <div className="compare-state" role="alert">
          <p>
            <strong>The comparison could not run.</strong> {state.message}
          </p>
          <button type="button" className="btn-secondary" onClick={() => setAttempt((n) => n + 1)}>
            Try again
          </button>
        </div>
      )}
      {state.status === "loading" && (
        <div className="compare-state muted" role="status">
          Aligning {runs.find((r) => r.run_id === baseline)?.label} with {runs.find((r) => r.run_id === candidate)?.label}…
        </div>
      )}
      {result && result.rows.length === 0 && (
        <div className="compare-state">
          <p>
            <strong>Neither run has events to compare.</strong> Pick runs that parsed at least one event; the Runs view
            lists parse errors per run.
          </p>
        </div>
      )}
      {result && result.rows.length > 0 && (
        <>
          <Finding result={result} selected={selected} onJump={jump} onSelect={(i) => select(i, current.open)} />
          {context}
          {anchorMissing && (
            <p className="finding-warning compare-notice" role="note">
              <span aria-hidden="true">⚠ </span>
              The pinned row is not part of this comparison any more. Its snapshot is kept in Notes.
            </p>
          )}
          <div className="compare-find" role="search" aria-label="Find in timeline">
            <input
              type="search"
              data-find
              aria-label="Find in timeline"
              placeholder="Find step, field or id"
              value={find}
              onChange={(e) => {
                const q = e.target.value;
                setFind(q);
                const t = q.trim().toLowerCase();
                const first = t && result ? result.rows.find((r) => rowText(result, r).includes(t)) : undefined;
                if (first) select(first.index, current.open);
              }}
              onKeyDown={onFindKey}
            />
            {find.trim() && (
              <>
                <span className="small muted" aria-live="polite">
                  {hits.length === 0 ? "No match" : `${hitAt >= 0 ? hitAt + 1 : "–"} of ${hits.length}`}
                </span>
                <button type="button" className="btn-icon" aria-label="Previous match" title="Previous match (⇧Return)" disabled={hits.length === 0} onClick={() => findNext(-1)}>
                  ↑
                </button>
                <button type="button" className="btn-icon" aria-label="Next match" title="Next match (Return)" disabled={hits.length === 0} onClick={() => findNext(1)}>
                  ↓
                </button>
              </>
            )}
          </div>
          <div ref={setBodyEl} className={`compare-body${inspectorOpen && row ? " has-inspector" : ""}`}>
            <Timeline
              ref={timeline}
              result={result}
              selected={selected}
              onSelect={setSelected}
              onOpen={(i) => select(i, true)}
              mode={mode}
              isPinned={isPinned ? (r) => isPinned(result, r) : undefined}
            />
            {inspectorOpen && row && onDetailHeight && (
              <div className="inspector-edge">
                <Splitter
                  label="Resize row details"
                  pane="bottom"
                  value={detailShown}
                  min={DETAIL.min}
                  max={detailMax}
                  initial={detailDefault}
                  onChange={onDetailHeight}
                />
              </div>
            )}
            {inspectorOpen &&
              row &&
              (renderPin ? (
                renderPin(result, row, (action, notes) => <Inspector result={result} row={row} onClose={closeInspector} pinAction={action} notes={notes} />)
              ) : (
                <Inspector result={result} row={row} onClose={closeInspector} />
              ))}
          </div>
        </>
      )}
    </div>
  );
}
