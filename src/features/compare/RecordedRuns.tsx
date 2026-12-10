import { useState } from "react";
import { isCommandError, type ImportedRun, type InvestigationDto, type StoredRun } from "../../ipc/contract";

interface Props {
  investigation: InvestigationDto;
  onCompare(baseline: string, candidate: string): void;
  /** Opens the native picker; resolves null when cancelled. */
  onImport(): Promise<ImportedRun | null>;
}

const PLATFORM: Record<string, string> = { ios: "iOS Simulator", android: "Android", file: "backend log", service: "backend service" };

/** Live runs kept on disk (one device or source each) and imported run files. */
export function recordedRuns(inv: InvestigationDto): StoredRun[] {
  return inv.runs.filter((r) => r.persistence === "recorded" && (r.origin.kind === "capture" || r.origin.kind === "import"));
}

function platformOf(r: StoredRun): string {
  if (r.origin.kind === "import") {
    return `imported file, ${r.sources.map((s) => s.source_id).join(" + ")}`;
  }
  const kind = typeof r.origin.source_kind === "string" ? r.origin.source_kind : (r.sources[0]?.source_id.split(":")[0] ?? "");
  return PLATFORM[kind] ?? "live source";
}

/** Pick two recorded live runs (e.g. iOS and Android) and open them in Compare. */
export function RecordedRuns({ investigation, onCompare, onImport }: Props) {
  const runs = recordedRuns(investigation);
  const [baseline, setBaseline] = useState(runs[0]?.id ?? "");
  const [candidate, setCandidate] = useState(runs[1]?.id ?? "");
  const [importing, setImporting] = useState(false);
  const [result, setResult] = useState<{ ok: string; errors: string[] } | { error: string } | null>(null);

  async function doImport() {
    setImporting(true);
    setResult(null);
    try {
      const r = await onImport();
      if (r) {
        const ok = `Imported ${r.run.label}: ${r.events} events from ${r.sources.map((s) => `${s.source_id} (${s.event_count})`).join(", ")}.`;
        setResult({ ok, errors: r.errors_total > 0 ? [`${r.errors_total} line(s) skipped`, ...r.errors] : [] });
        // pick the newest two runs so a second import is ready to compare
        const ids = [...runs.map((x) => x.id).filter((id) => id !== r.run.id), r.run.id];
        setBaseline(ids.length >= 2 ? (ids[ids.length - 2] ?? "") : r.run.id);
        setCandidate(r.run.id);
      }
    } catch (e) {
      setResult({ error: isCommandError(e) ? e.message : e instanceof Error ? e.message : String(e) });
    } finally {
      setImporting(false);
    }
  }

  const importer = (
    <div className="recorded-import">
      <button type="button" className="btn-secondary" data-action="import-run" disabled={importing} onClick={() => void doImport()}>
        {importing ? "Importing…" : "Import a run file…"}
      </button>
      <span className="muted small"> JSON lines in event contract v1, e.g. a run written by a team that does not use the helper yet.</span>
      {result && "ok" in result && (
        <p className="small" role="status">
          {result.ok}
          {result.errors.length > 0 && <span className="muted"> {result.errors.join("; ")}</span>}
        </p>
      )}
      {result && "error" in result && (
        <p className="error small" role="alert">
          {result.error}
        </p>
      )}
    </div>
  );

  if (runs.length === 0) {
    return (
      <section className="recorded-runs" aria-label="Recorded live runs">
        <h2>Recorded live runs</h2>
        <p className="muted small">
          None yet. In Live, capture with <strong>Record to disk</strong> on (Android, iOS Simulator or a backend log), or import
          a run file; recorded and imported runs show up here and can be compared with each other.
        </p>
        {importer}
      </section>
    );
  }
  const options = runs.map((r) => (
    <option key={r.id} value={r.id}>
      {r.label} ({platformOf(r)}, {r.event_count} {r.origin.kind === "import" ? "events" : "lines"})
    </option>
  ));
  return (
    <section className="recorded-runs" aria-label="Recorded live runs">
      <h2>Recorded live runs</h2>
      <ul className="small">
        {runs.map((r) => (
          <li key={r.id}>
            <strong>{r.label}</strong>{" "}
            <span className="muted">
              · {platformOf(r)} · {r.event_count} {r.origin.kind === "import" ? "events" : "lines"}
            </span>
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
        <p className="muted small">Record or import one more run to compare two of them.</p>
      )}
      {importer}
    </section>
  );
}
