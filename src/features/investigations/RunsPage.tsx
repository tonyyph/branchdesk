import { RecordedRuns } from "../compare/RecordedRuns";
import { SampleView } from "./SampleView";
import type { ImportedRun, InvestigationDto, Sample } from "../../ipc/contract";
import { BranchMark } from "../../ui/icons";
import { EmptyArt } from "../../ui/illustrations";

export interface RunsPageProps {
  /** The loaded sample, if any. */
  ready: Sample | null;
  inv: InvestigationDto | null;
  /** The open investigation came from the sample (its runs live in the sample). */
  isSampleInvestigation: boolean;
  restoring: boolean;
  sampleIdle: boolean;
  sampleLoading: boolean;
  sampleError: string | null;
  storeLoading: boolean;
  onOpenSample(): void;
  onGoToNotes(): void;
  onCompareRecorded(baseline: string, candidate: string): void;
  onImport(): Promise<ImportedRun | null>;
}

/** The Runs page, and the welcome page before anything is open. */
export function RunsPage({
  ready,
  inv,
  isSampleInvestigation,
  restoring,
  sampleIdle,
  sampleLoading,
  sampleError,
  storeLoading,
  onOpenSample,
  onGoToNotes,
  onCompareRecorded,
  onImport
}: RunsPageProps) {
  const title = ready ? "Runs in this sample" : inv ? inv.investigation.title : "Welcome";
  return (
    <div className="page">
      <header className="toolbar">
        <h1 className="toolbar-title">{title}</h1>
        {!ready && !inv && (
          <button
            type="button"
            className="btn-primary"
            onClick={onOpenSample}
            disabled={sampleLoading || storeLoading}
          >
            Open sample
          </button>
        )}
      </header>
      <section className="content" aria-live="polite">
        {restoring && sampleIdle && (
          <p className="muted">Opening your last investigation…</p>
        )}
        {!restoring && !inv && sampleIdle && (
          <div className="empty welcome">
            <BranchMark />
            <h2>Find where a good run and a bad run part ways</h2>
            <p className="muted">
              The sample holds two recordings of a duplicate-transaction bug,
              plus edge cases. It runs offline, no device or database needed.
            </p>
            <button
              type="button"
              className="btn-primary"
              onClick={onOpenSample}
              disabled={storeLoading}
            >
              Open sample
            </button>
          </div>
        )}
        {inv && !isSampleInvestigation && (
          <div className="empty">
            <EmptyArt name="runs" />
            <h2>No runs in this investigation yet</h2>
            <p className="muted">
              Recording runs from a device arrives with live capture. Notes
              already work here; to try Compare, open the sample
              investigation.
            </p>
            <div className="empty-actions">
              <button
                type="button"
                className="btn-secondary"
                onClick={onGoToNotes}
              >
                Go to notes
              </button>
              <button
                type="button"
                className="btn-secondary"
                onClick={onOpenSample}
              >
                Open sample
              </button>
            </div>
          </div>
        )}
        {sampleLoading && (
          <p className="muted">Reading sample runs…</p>
        )}
        {sampleError !== null && (
          <div className="error" role="alert">
            <strong>The sample could not be opened.</strong> {sampleError}
          </div>
        )}
        {ready && <SampleView sample={ready} />}
        {inv && (
          <RecordedRuns
            key={inv.investigation.id}
            investigation={inv}
            onCompare={onCompareRecorded}
            onImport={onImport}
          />
        )}
      </section>
    </div>
  );
}
