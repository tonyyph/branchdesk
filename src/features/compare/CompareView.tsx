import { useEffect, useMemo, useRef, useState } from "react";
import type { CSSProperties, KeyboardEvent, ReactNode } from "react";
import { Splitter } from "../../ui/Splitter";
import { INSPECTOR, autoInspector } from "../shell/layout";
import { compareSampleRuns, isCommandError } from "../../ipc/contract";
import type { CompareResult, CompareRow, RowAnchor } from "../../ipc/contract";
import { anchorOf, findAnchoredRow } from "./anchor";
import { Inspector } from "./Inspector";
import { Timeline } from "./Timeline";
import type { TimelineHandle } from "./Timeline";
import { VERDICT, changeSummary } from "./format";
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
  /** Pin / notes area shown at the top of the inspector. */
  renderPin?(result: CompareResult, row: CompareRow): ReactNode;
  /** Shown under the toolbar (Git context of the two runs). */
  context?: ReactNode;
  /** Inspector width set by dragging its edge; null follows the window. */
  inspectorWidth?: number | null;
  onInspectorWidth?(width: number | null): void;
}

const KIND_LABEL = {
  observed: "First difference",
  bounded: "Difference within an interval",
  unknown: "Data missing, difference unknown",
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

function Finding({ result, onJump }: { result: CompareResult; onJump(): void }) {
  const f = result.first_difference;
  return (
    <section className={`finding finding-${result.verdict}`} aria-label="Result">
      {f ? (
        <>
          <p className="finding-kind">
            {KIND_LABEL[f.kind]}
            {f.confidence === "ambiguous" && <span className="flag-text"> (ambiguous pairing)</span>}
          </p>
          <p className="finding-reason">
            <Reason text={f.reason} />
          </p>
          {f.row !== null && (
            <button type="button" className="btn-link" onClick={onJump}>
              Show this row
            </button>
          )}
        </>
      ) : (
        <p className="finding-kind">
          {result.verdict === "no_difference"
            ? "Every aligned event is equal once volatile fields are ignored."
            : "Only retries or capture gaps differ. Nothing changes in the business data."}
        </p>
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
  context,
  inspectorWidth = null,
  onInspectorWidth,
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

  function onKeyDown(e: KeyboardEvent) {
    if (e.key === "Escape" && inspectorOpen) {
      e.preventDefault();
      closeInspector();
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
      style={inspectorWidth ? ({ "--inspector-width": `${inspectorWidth}px` } as CSSProperties) : undefined}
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
        <p className="verdict" aria-live="polite">
          {state.status === "loading" ? "Comparing…" : result ? VERDICT[result.verdict] : ""}
        </p>
        <button type="button" className="btn-primary" data-action="jump-first-difference" onClick={jump} disabled={firstRow === null}>
          Jump to first difference
        </button>
      </header>
      {context}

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
          <Finding result={result} onJump={jump} />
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
          <div className={`compare-body${inspectorOpen && row ? " has-inspector" : ""}`}>
            <Timeline
              ref={timeline}
              result={result}
              selected={selected}
              onSelect={setSelected}
              onOpen={(i) => select(i, true)}
            />
            {inspectorOpen && row && onInspectorWidth && (
              <div className="inspector-edge" style={{ right: `var(--inspector-width)` }}>
                <Splitter
                  label="Resize row details"
                  pane="right"
                  value={inspectorWidth ?? autoInspector()}
                  min={INSPECTOR.min}
                  max={INSPECTOR.max}
                  initial={autoInspector()}
                  onChange={onInspectorWidth}
                />
              </div>
            )}
            {inspectorOpen && row && (
              <Inspector result={result} row={row} onClose={closeInspector} extras={renderPin?.(result, row)} />
            )}
          </div>
        </>
      )}
    </div>
  );
}
