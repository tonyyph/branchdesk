import { useState } from "react";
import type { InvestigationDto, StoredRun } from "../../ipc/contract";

interface Props {
  investigation: InvestigationDto;
  onCompare(baseline: string, candidate: string): void;
}

const PLATFORM: Record<string, string> = { ios: "iOS Simulator", android: "Android", file: "backend log", service: "backend service" };

/** Live runs kept on disk; each comes from one device or source. */
export function recordedRuns(inv: InvestigationDto): StoredRun[] {
  return inv.runs.filter((r) => r.persistence === "recorded" && r.origin.kind === "capture");
}

function platformOf(r: StoredRun): string {
  const kind = typeof r.origin.source_kind === "string" ? r.origin.source_kind : (r.sources[0]?.source_id.split(":")[0] ?? "");
  return PLATFORM[kind] ?? "live source";
}

/** Pick two recorded live runs (e.g. iOS and Android) and open them in Compare. */
export function RecordedRuns({ investigation, onCompare }: Props) {
  const runs = recordedRuns(investigation);
  const [baseline, setBaseline] = useState(runs[0]?.id ?? "");
  const [candidate, setCandidate] = useState(runs[1]?.id ?? "");
  if (runs.length === 0) {
    return (
      <section className="recorded-runs" aria-label="Recorded live runs">
        <h2>Recorded live runs</h2>
        <p className="muted small">
          None yet. In Live, capture with <strong>Record to disk</strong> on (Android, iOS Simulator or a backend log); stopped
          recordings show up here and can be compared with each other.
        </p>
      </section>
    );
  }
  const options = runs.map((r) => (
    <option key={r.id} value={r.id}>
      {r.label} ({platformOf(r)}, {r.event_count} lines)
    </option>
  ));
  return (
    <section className="recorded-runs" aria-label="Recorded live runs">
      <h2>Recorded live runs</h2>
      <ul className="small">
        {runs.map((r) => (
          <li key={r.id}>
            <strong>{r.label}</strong> <span className="muted">· {platformOf(r)} · {r.event_count} lines</span>
          </li>
        ))}
      </ul>
      {runs.length >= 2 ? (
        <div className="recorded-pick">
          <label className="pick">
            <span>Baseline</span>
            <select value={baseline} onChange={(e) => setBaseline(e.target.value)}>
              {options}
            </select>
          </label>
          <label className="pick">
            <span>Candidate</span>
            <select value={candidate} onChange={(e) => setCandidate(e.target.value)}>
              {options}
            </select>
          </label>
          <button type="button" className="btn-primary" disabled={!baseline || !candidate || baseline === candidate} onClick={() => onCompare(baseline, candidate)}>
            Compare these runs
          </button>
        </div>
      ) : (
        <p className="muted small">Record one more run to compare two of them.</p>
      )}
    </section>
  );
}
