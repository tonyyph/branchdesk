import { useEffect, useMemo, useRef, useState } from "react";
import type { KeyboardEvent, ReactNode } from "react";
import { compareSampleRuns, isCommandError } from "../../ipc/contract";
import type { CompareResult, CompareRow, RowAnchor } from "../../ipc/contract";
import { anchorOf, findAnchoredRow } from "./anchor";
import { Inspector } from "./Inspector";
import { Timeline } from "./Timeline";
import type { TimelineHandle } from "./Timeline";
import { VERDICT } from "./format";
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

  const row = result && selected !== null ? result.rows[selected] : undefined;
  const runOptions = runs.map((r) => (
    <option key={r.run_id} value={r.run_id}>
      {r.label}
    </option>
  ));

  return (
    <div className="compare" onKeyDown={onKeyDown}>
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
        <button type="button" className="btn-primary" onClick={jump} disabled={firstRow === null}>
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
          <div className={`compare-body${inspectorOpen && row ? " has-inspector" : ""}`}>
            <Timeline
              ref={timeline}
              result={result}
              selected={selected}
              onSelect={setSelected}
              onOpen={(i) => select(i, true)}
            />
            {inspectorOpen && row && (
              <Inspector result={result} row={row} onClose={closeInspector} extras={renderPin?.(result, row)} />
            )}
          </div>
        </>
      )}
    </div>
  );
}
