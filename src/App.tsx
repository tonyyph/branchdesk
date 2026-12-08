import { useEffect, useState } from "react";
import { appVersion, isCommandError, openSample } from "./ipc/contract";
import type { AppVersion, Sample } from "./ipc/contract";
import { SampleView } from "./features/investigations/SampleView";

type SampleState =
  | { status: "idle" }
  | { status: "loading" }
  | { status: "ready"; sample: Sample }
  | { status: "error"; message: string };

function errorMessage(e: unknown): string {
  if (isCommandError(e)) return `${e.message} (${e.code})`;
  return e instanceof Error ? e.message : String(e);
}

export default function App() {
  const [version, setVersion] = useState<AppVersion | null>(null);
  const [versionError, setVersionError] = useState<string | null>(null);
  const [sample, setSample] = useState<SampleState>({ status: "idle" });

  useEffect(() => {
    appVersion().then(setVersion, (e: unknown) => setVersionError(errorMessage(e)));
  }, []);

  async function onOpenSample() {
    setSample({ status: "loading" });
    try {
      setSample({ status: "ready", sample: await openSample() });
    } catch (e) {
      setSample({ status: "error", message: errorMessage(e) });
    }
  }

  return (
    <div className="app">
      <aside className="sidebar" aria-label="Workspace">
        <div className="wordmark">Branchdesk</div>
        <nav>
          <h2 className="nav-title">Workspace</h2>
          <p className="nav-empty">No repository open</p>
          <h2 className="nav-title">Samples</h2>
          <button
            type="button"
            className="nav-item"
            aria-current={sample.status === "ready" ? "page" : undefined}
            onClick={onOpenSample}
          >
            Duplicate tx after foreground
          </button>
        </nav>
      </aside>

      <main className="main">
        <header className="toolbar">
          <h1 className="toolbar-title">{sample.status === "ready" ? "Sample runs" : "Welcome"}</h1>
          <button type="button" className="btn-primary" onClick={onOpenSample} disabled={sample.status === "loading"}>
            Open sample
          </button>
        </header>

        <section className="content" aria-live="polite">
          {sample.status === "idle" && (
            <div className="empty">
              <h2>Compare a good run with a bad run</h2>
              <p className="muted">
                Open the built-in sample to load two recorded runs of the same bug — no device or database needed.
              </p>
              <button type="button" className="btn-primary" onClick={onOpenSample}>
                Open sample
              </button>
            </div>
          )}
          {sample.status === "loading" && <p className="muted">Parsing sample runs…</p>}
          {sample.status === "error" && (
            <div className="error" role="alert">
              <strong>Could not open the sample.</strong> {sample.message}
            </div>
          )}
          {sample.status === "ready" && <SampleView sample={sample.sample} />}
        </section>

        <footer className="statusbar">
          {version ? (
            <span data-testid="app-version">
              {version.name} {version.version} · Tauri {version.tauri_version} · event schema v
              {version.event_schema_version}
            </span>
          ) : versionError ? (
            <span className="health-warning" role="alert">
              <span aria-hidden="true">⚠</span> Backend unavailable: {versionError}
            </span>
          ) : (
            <span className="muted">Connecting to backend…</span>
          )}
        </footer>
      </main>
    </div>
  );
}
