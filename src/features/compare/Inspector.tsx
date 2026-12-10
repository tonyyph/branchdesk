import { useState } from "react";
import type { ReactNode } from "react";
import type { CompareEvent, CompareResult, CompareRow } from "../../ipc/contract";
import { CONFIDENCE, LARGE_PAYLOAD_CHARS, NOTE, PREVIEW_LINES, STATUS, short } from "./format";
import { CopyButton } from "../../ui/CopyButton";

function timeOf(iso: string): string {
  const t = iso.indexOf("T");
  return t >= 0 ? iso.slice(t + 1) : iso;
}

const FIELDS_SHOWN = 4;

function ChangedFields({ row }: { row: CompareRow }) {
  const [all, setAll] = useState(false);
  const depth = (p: string) => (p.match(/[.[]/g) ?? []).length;
  // shallowest first: counts and top-level values explain more than deep array elements
  const sorted = [...row.field_diffs].sort((a, b) => depth(a.path) - depth(b.path));
  const shown = all ? sorted : sorted.slice(0, FIELDS_SHOWN);
  const hidden = sorted.length - shown.length;
  return (
    <section aria-label="Changed fields">
      <h3>Changed fields</h3>
      <table className="diffs">
        <thead>
          <tr>
            <th scope="col">Field</th>
            <th scope="col">Baseline</th>
            <th scope="col">Candidate</th>
          </tr>
        </thead>
        <tbody>
          {shown.map((d) => (
            <tr key={d.path}>
              <th scope="row" className="mono">
                {d.path.replace(/^payload\./, "")}
              </th>
              <td className="mono">{short(d.baseline, 60)}</td>
              <td className="mono">{short(d.candidate, 60)}</td>
            </tr>
          ))}
        </tbody>
      </table>
      {(hidden > 0 || all) && sorted.length > FIELDS_SHOWN && (
        <button type="button" className="btn-link small" onClick={() => setAll((x) => !x)}>
          {all ? "Show fewer fields" : `Show all ${sorted.length} changed fields`}
        </button>
      )}
      {row.field_diffs_truncated && <p className="muted small">More fields differ than the engine reports.</p>}
    </section>
  );
}

function Payload({ label, event, runLabel }: { label: string; event: CompareEvent | null; runLabel: string }) {
  const [expanded, setExpanded] = useState(false);
  if (!event) {
    return (
      <section className="snapshot" aria-label={`${label} snapshot`}>
        <h3>
          {label} <span className="muted">({runLabel})</span>
        </h3>
        <p className="muted">No event on this side.</p>
      </section>
    );
  }
  const text = JSON.stringify(event.payload, null, 2);
  const large = text.length > LARGE_PAYLOAD_CHARS;
  const lines = text.split("\n");
  const shown = large && !expanded ? lines.slice(0, PREVIEW_LINES).join("\n") : text;
  const gap = event.quality.gap;
  const gapLine = gap ? `${gap.reason}${gap.dropped_events !== undefined ? `, ${gap.dropped_events} dropped` : ""}` : null;
  const meta: [string, string][] = [
    ["Captured", event.ingest_time],
    ...(event.source_time ? ([["Source clock", event.source_time]] as [string, string][]) : []),
    ...Object.entries(event.correlation).map(([k, v]): [string, string] => [k.replace(/_/g, " "), v ?? ""]),
  ];
  return (
    <section className="snapshot" aria-label={`${label} snapshot`}>
      <h3>
        {label} <span className="muted">({runLabel})</span>
      </h3>
      <p className="event-line mono">
        {event.source_id}, seq {event.seq}, {timeOf(event.ingest_time)}{" "}
        <CopyButton text={JSON.stringify({ source: event.source_id, seq: event.seq, ingest_time: event.ingest_time, ...event.correlation })} what={`${label.toLowerCase()} event ids and time`} />
      </p>
      {gapLine && <p className="large-note">Capture gap: {gapLine}</p>}
      <details className="event-details">
        <summary>IDs and clocks</summary>
        <dl className="event-meta">
          {meta.map(([k, v]) => (
            <div key={k}>
              <dt>{k}</dt>
              <dd className="mono">
                {v} {v && <CopyButton text={v} what={k} />}
              </dd>
            </div>
          ))}
        </dl>
      </details>
      {large && (
        <p className="large-note">
          Large payload: {(text.length / 1024).toFixed(0)} KB, {lines.length} lines.{" "}
          {!expanded && `Showing the first ${PREVIEW_LINES}.`}{" "}
          <button type="button" className="btn-link" onClick={() => setExpanded((x) => !x)}>
            {expanded ? "Show less" : "Show full payload"}
          </button>
        </p>
      )}
      <pre className="json" tabIndex={0} aria-label={`${label} payload`}>
        {shown}
      </pre>
    </section>
  );
}

interface Props {
  result: CompareResult;
  row: CompareRow;
  onClose(): void;
  /** Pin / notes for this row. */
  extras?: ReactNode;
}

export function Inspector({ result, row, onClose, extras }: Props) {
  const op = result.operations[row.operation_pair];
  const status = STATUS[row.status];
  const note = row.note ? NOTE[row.note] : null;
  const isFirst = result.first_difference?.row === row.index;
  return (
    <aside className="inspector" aria-label="Row details">
      <header className="inspector-head">
        <div>
          <p className={`status status-${row.status}`}>
            <span className="glyph" aria-hidden="true">
              {status.glyph}
            </span>
            {status.label}
            {isFirst && <span className="first-tag">First difference</span>}
          </p>
          <h2 className="inspector-title">
            {row.operation} <span className="mono">{row.step}</span>
          </h2>
          <p className="muted mono small">{result.sources[row.source]?.label}</p>
        </div>
        <button type="button" className="btn-icon" onClick={onClose} aria-label="Close details (Escape)">
          ×
        </button>
      </header>

      {extras}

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

      {row.field_diffs.length > 0 && <ChangedFields row={row} />}

      <Payload label="Baseline" event={row.baseline} runLabel={result.baseline.label} />
      <Payload label="Candidate" event={row.candidate} runLabel={result.candidate.label} />
    </aside>
  );
}
