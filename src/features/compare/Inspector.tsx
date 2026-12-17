import { useEffect, useMemo, useState } from "react";
import type { ReactNode } from "react";
import { compareRowEvents } from "../../ipc/contract";
import type { CompareEvent, CompareResult, CompareRow, RowEvents } from "../../ipc/contract";
import { CONFIDENCE, LARGE_PAYLOAD_CHARS, NOTE, PREVIEW_LINES, STATUS, short, splitPath } from "./format";
import { ALIGN_LIMIT, alignLines } from "./lineDiff";
import type { AlignedLine, SideLine } from "./lineDiff";
import { CopyButton } from "../../ui/CopyButton";

function timeOf(iso: string): string {
  const t = iso.indexOf("T");
  return t >= 0 ? iso.slice(t + 1) : iso;
}

const FIELDS_SHOWN = 8;

function ChangedFields({ row }: { row: CompareRow }) {
  const [all, setAll] = useState(false);
  const depth = (p: string) => (p.match(/[.[]/g) ?? []).length;
  // shallowest first: counts and top-level values explain more than deep array elements
  const sorted = [...row.field_diffs].sort((a, b) => depth(a.path) - depth(b.path));
  const shown = all ? sorted : sorted.slice(0, FIELDS_SHOWN);
  const hidden = sorted.length - shown.length;
  return (
    <section className="fields" aria-label="Changed fields">
      <h3 className="sr-only">Changed fields</h3>
      <ul className="field-list">
        {shown.map((d) => {
          const { prefix, leaf } = splitPath(d.path.replace(/^payload\./, ""));
          return (
            <li key={d.path} className="field">
              <span className="field-path mono">
                <span className="field-prefix">{prefix}</span>
                <span className="field-leaf">{leaf}</span>
              </span>
              <span className="field-values mono">
                <span className="field-a">{short(d.baseline, 120)}</span>
                <span className="field-arrow" aria-label="becomes">
                  →
                </span>
                <span className="field-b">{short(d.candidate, 120)}</span>
              </span>
            </li>
          );
        })}
      </ul>
      {(hidden > 0 || all) && sorted.length > FIELDS_SHOWN && (
        <button type="button" className="btn-link small" onClick={() => setAll((x) => !x)}>
          {all ? "Show fewer fields" : `Show all ${sorted.length} changed fields`}
        </button>
      )}
      {row.field_diffs_truncated && <p className="muted small">More fields differ than the engine reports.</p>}
    </section>
  );
}

interface SideText {
  event: CompareEvent | null;
  lines: string[];
  large: boolean;
  total: number;
  kb: number;
}

function sideText(event: CompareEvent | null, expanded: boolean): SideText {
  // no payload yet: a packed compare loads it when the row is shown
  if (!event || event.payload === undefined) return { event, lines: [], large: false, total: 0, kb: 0 };
  const text = JSON.stringify(event.payload, null, 2);
  const all = text.split("\n");
  const large = text.length > LARGE_PAYLOAD_CHARS;
  return { event, lines: large && !expanded ? all.slice(0, PREVIEW_LINES) : all, large, total: all.length, kb: text.length / 1024 };
}

const MARK: Record<AlignedLine["kind"], string> = { same: "", changed: "~", added: "+", missing: "−" };

/** One snapshot column. Its text content is exactly the payload text (lines joined by "\n"). */
function Column({ label, lines, side }: { label: string; lines: AlignedLine[]; side: "left" | "right" }) {
  return (
    <pre className="json snap-col" tabIndex={0} aria-label={`${label} payload`}>
      {lines.map((l, i) => {
        const line: SideLine | null = side === "left" ? l.left : l.right;
        if (!line) return <span key={i} className="ln ln-filler" aria-hidden="true" />;
        const nl = line.n === 1 ? "" : "\n";
        return (
          <span key={i} className={`ln ln-${l.kind}`} data-n={line.n} data-m={l.kind === "same" ? "" : MARK[l.kind]} title={line.text.length > 70 ? line.text.trim() : undefined}>
            <span className="nl">{nl}</span>
            {line.text}
          </span>
        );
      })}
    </pre>
  );
}

function PlainColumn({ label, lines }: { label: string; lines: string[] }) {
  return (
    <pre className="json json-plain" tabIndex={0} aria-label={`${label} payload`}>
      {lines.join("\n")}
    </pre>
  );
}

function SideHead({ label, runLabel, side }: { label: string; runLabel: string; side: SideText }) {
  const e = side.event;
  return (
    <div className="snap-head">
      <b>
        {label} · {runLabel}
      </b>{" "}
      {e ? (
        <span className="mono muted">
          seq {e.seq} · {timeOf(e.ingest_time)}{" "}
          <CopyButton
            text={JSON.stringify({ source: e.source_id, seq: e.seq, ingest_time: e.ingest_time, ...e.correlation })}
            what={`${label.toLowerCase()} event ids and time`}
          />
        </span>
      ) : (
        <span className="muted">No event on this side.</span>
      )}
    </div>
  );
}

type Fetched = { key: string; row: number } & ({ ok: true; events: RowEvents } | { ok: false; message: string });

/**
 * The row with its payloads. A large compare comes without them
 * (`payloads_key`); they are fetched when the row is shown. A response for a
 * row or compare that is no longer shown is dropped (fast keyboard moves,
 * a new compare while one is loading).
 */
function useRowPayloads(result: CompareResult, row: CompareRow): { row: CompareRow; loading: boolean; error: string | null; retry: () => void } {
  const key = result.payloads_key;
  const needs = key !== undefined && ((row.baseline && !row.baseline.payload) || (row.candidate && !row.candidate.payload));
  const [fetched, setFetched] = useState<Fetched | null>(null);
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    if (!needs || key === undefined) return;
    let current = true;
    compareRowEvents(key, row.index).then(
      (events) => current && setFetched({ key, row: row.index, ok: true, events }),
      (e: unknown) =>
        current &&
        setFetched({ key, row: row.index, ok: false, message: (e as { message?: string })?.message ?? "the payloads could not be loaded" }),
    );
    return () => {
      current = false;
    };
  }, [needs, key, row.index, attempt]);
  const mine = fetched && fetched.key === key && fetched.row === row.index ? fetched : null;
  if (!needs) return { row, loading: false, error: null, retry: () => {} };
  const retry = () => setAttempt((n) => n + 1);
  if (!mine) return { row, loading: true, error: null, retry };
  if (!mine.ok) return { row, loading: false, error: mine.message, retry };
  // the full events replace the light ones (times, seq, quality and the payload)
  return {
    row: { ...row, baseline: mine.events.baseline ?? row.baseline, candidate: mine.events.candidate ?? row.candidate },
    loading: false,
    error: null,
    retry,
  };
}

type Loaded = ReturnType<typeof useRowPayloads>;

function Snapshots({ result, loaded }: { result: CompareResult; loaded: Loaded }) {
  const { row, loading, error, retry } = loaded;
  const [expanded, setExpanded] = useState(false);
  const a = useMemo(() => sideText(row.baseline, expanded), [row.baseline, expanded]);
  const b = useMemo(() => sideText(row.candidate, expanded), [row.candidate, expanded]);
  // very long payloads (expanded) are shown as plain text: no per-line alignment
  const plain = a.lines.length > ALIGN_LIMIT || b.lines.length > ALIGN_LIMIT;
  const lines = useMemo(() => (plain ? [] : alignLines(a.lines, b.lines)), [plain, a.lines, b.lines]);
  const large = a.large || b.large;
  const gaps = [row.baseline, row.candidate].flatMap((e) => (e?.quality.gap ? [e.quality.gap] : []));
  if (loading || error) {
    return (
      <div className="snapshots" aria-busy={loading}>
        {loading ? (
          <p className="muted small" role="status">
            Loading the payloads of this row…
          </p>
        ) : (
          <p className="large-note" role="alert">
            Could not load the payloads: {error}.{" "}
            <button type="button" className="btn-link" onClick={retry}>
              Try again
            </button>
          </p>
        )}
      </div>
    );
  }
  return (
    <div className="snapshots">
      {gaps.map((g, i) => (
        <p key={i} className="large-note">
          Capture gap: {g.reason}
          {g.dropped_events !== undefined ? `, ${g.dropped_events} dropped` : ""}
        </p>
      ))}
      {large && (
        <p className="large-note">
          Large payload: {Math.max(a.kb, b.kb).toFixed(0)} KB, {Math.max(a.total, b.total)} lines.{" "}
          {!expanded && `Showing the first ${PREVIEW_LINES}.`}{" "}
          <button type="button" className="btn-link" onClick={() => setExpanded((x) => !x)}>
            {expanded ? "Show less" : "Show full payload"}
          </button>
        </p>
      )}
      <div className="snap-grid">
        <section className="snapshot" aria-label="Baseline snapshot">
          <SideHead label="Baseline" runLabel={result.baseline.label} side={a} />
          {a.event && (plain ? <PlainColumn label="Baseline" lines={a.lines} /> : <Column label="Baseline" lines={lines} side="left" />)}
        </section>
        <section className="snapshot" aria-label="Candidate snapshot">
          <SideHead label="Candidate" runLabel={result.candidate.label} side={b} />
          {b.event && (plain ? <PlainColumn label="Candidate" lines={b.lines} /> : <Column label="Candidate" lines={lines} side="right" />)}
        </section>
      </div>
    </div>
  );
}

function IdsAndClocks({ result, row }: { result: CompareResult; row: CompareRow }) {
  const keys = new Set<string>();
  for (const e of [row.baseline, row.candidate]) for (const k of Object.keys(e?.correlation ?? {})) keys.add(k);
  const field = (e: CompareEvent | null, k: string): string => {
    if (!e) return "";
    if (k === "Source") return `${e.source_id}, seq ${e.seq}`;
    if (k === "Captured") return e.ingest_time;
    if (k === "Source clock") return e.source_time ?? "";
    return (e.correlation as Record<string, string | undefined>)[k] ?? "";
  };
  const rowsOf = ["Source", "Captured", "Source clock", ...keys];
  return (
    <div className="ids">
      <div className="ids-row ids-head">
        <span />
        <span>Baseline · {result.baseline.label}</span>
        <span>Candidate · {result.candidate.label}</span>
      </div>
      {rowsOf.map((k) => {
        const name = k.replace(/_/g, " ");
        return (
          <div key={k} className="ids-row">
            <span className="muted">{name}</span>
            {[row.baseline, row.candidate].map((e, i) => {
              const v = field(e, k);
              return (
                <span key={i} className="mono">
                  {v || <span className="faint">—</span>} {v && <CopyButton text={v} what={name} />}
                </span>
              );
            })}
          </div>
        );
      })}
      <p className="faint small">IDs and clocks differ between runs by design. They are shown for tracing and never used to pair steps.</p>
    </div>
  );
}

interface Props {
  result: CompareResult;
  row: CompareRow;
  onClose(): void;
  /** "Pin and add note" / "Pinned" in the header. */
  pinAction?: ReactNode;
  /** Notes column for a pinned row (null: not pinned). */
  notes?: ReactNode;
}

/** Row details: a pane under the timeline (a drawer over it in narrow windows). */
export function Inspector({ result, row, onClose, pinAction, notes }: Props) {
  const [tab, setTab] = useState<"snapshots" | "ids">("snapshots");
  const loaded = useRowPayloads(result, row);
  const op = result.operations[row.operation_pair];
  const status = STATUS[row.status];
  const note = row.note ? NOTE[row.note] : null;
  const isFirst = result.first_difference?.row === row.index;
  return (
    <aside className={`inspector${notes ? " has-notes" : ""}`} aria-label="Row details">
      <header className="inspector-head">
        <p className={`status status-${row.status}`}>
          <span className="glyph" aria-hidden="true">
            {status.glyph}
          </span>
          {status.label}
        </p>
        {isFirst && <span className="first-tag">First difference</span>}
        <h2 className="inspector-title">
          <span className="muted">{row.operation} ›</span> <span className="mono">{row.step}</span>
        </h2>
        <span className="inspector-src mono">{result.sources[row.source]?.label}</span>
        <span className="inspector-conf">{CONFIDENCE[row.confidence]}</span>
        <div className="seg" role="group" aria-label="Show">
          <button type="button" aria-pressed={tab === "snapshots"} onClick={() => setTab("snapshots")}>
            Snapshots
          </button>
          <button type="button" aria-pressed={tab === "ids"} onClick={() => setTab("ids")}>
            IDs and clocks
          </button>
        </div>
        {pinAction}
        <button type="button" className="btn-icon" onClick={onClose} aria-label="Close details (Escape)" title="Close (Esc)">
          ×
        </button>
      </header>

      <div className="inspector-body">
        <div className="inspector-fields">
          {(row.confidence !== "unique" || note) && (
            <div className={`explain${row.confidence === "ambiguous" ? " explain-warning" : ""}`}>
              {note && (
                <p>
                  <strong>
                    <span aria-hidden="true">{note.glyph}</span> {note.label}.
                  </strong>{" "}
                  {note.explain}
                </p>
              )}
              {row.confidence !== "unique" && (
                <p>
                  <strong>{row.confidence === "ambiguous" ? "Ambiguous pairing." : "Inferred pairing."}</strong>{" "}
                  {CONFIDENCE[row.confidence]} {op?.reason ? `${op.reason}.` : ""}
                </p>
              )}
              {op && op.alternatives.length > 0 && (
                <p>
                  Candidate operations that could match: <span className="mono">{op.alternatives.join(", ")}</span>
                </p>
              )}
            </div>
          )}
          {row.field_diffs.length > 0 ? (
            <ChangedFields row={row} />
          ) : (
            <p className="muted fields-none">
              {row.status === "same"
                ? "Every field is equal once volatile fields are ignored."
                : row.status === "added"
                  ? "Only the candidate has this step."
                  : row.status === "missing"
                    ? "Only the baseline has this step."
                    : "No field-level difference reported."}
            </p>
          )}
        </div>
        <div className="inspector-main">{tab === "snapshots" ? (
            <Snapshots result={result} loaded={loaded} />
          ) : loaded.loading || loaded.error ? (
            <Snapshots result={result} loaded={loaded} />
          ) : (
            <IdsAndClocks result={result} row={loaded.row} />
          )}</div>
        {notes && <div className="inspector-notes">{notes}</div>}
      </div>
    </aside>
  );
}
