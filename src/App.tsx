import { useEffect, useState } from "react";
import { appVersion, isCommandError, openSample } from "./ipc/contract";
import type { AppVersion, Sample } from "./ipc/contract";
import { SampleView } from "./features/investigations/SampleView";
import { CompareView } from "./features/compare/CompareView";
import { useTheme } from "./features/settings/theme";
import type { ThemeSetting } from "./features/settings/theme";

type SampleState =
  | { status: "idle" }
  | { status: "loading" }
  | { status: "ready"; sample: Sample }
  | { status: "error"; message: string };

type View = "compare" | "runs";

function errorMessage(e: unknown): string {
  if (isCommandError(e)) return `${e.message} (${e.code})`;
  return e instanceof Error ? e.message : String(e);
}

const THEMES: { value: ThemeSetting; label: string }[] = [
  { value: "system", label: "System" },
  { value: "light", label: "Light" },
  { value: "dark", label: "Dark" },
];

export default function App() {
  const [version, setVersion] = useState<AppVersion | null>(null);
  const [versionError, setVersionError] = useState<string | null>(null);
  const [sample, setSample] = useState<SampleState>({ status: "idle" });
  const [view, setView] = useState<View>("compare");
  const [pair, setPair] = useState({ baseline: "good", candidate: "bad" });
  const [theme, setTheme] = useTheme();

  useEffect(() => {
    appVersion().then(setVersion, (e: unknown) => setVersionError(errorMessage(e)));
  }, []);

  async function onOpenSample() {
    setSample({ status: "loading" });
    try {
      const s = await openSample();
      const base = s.runs.find((r) => r.role === "baseline")?.run_id ?? s.runs[0]?.run_id ?? "";
      const cand = s.runs.find((r) => r.role === "candidate")?.run_id ?? base;
      setPair({ baseline: base, candidate: cand });
      setView("compare");
      setSample({ status: "ready", sample: s });
    } catch (e) {
      setSample({ status: "error", message: errorMessage(e) });
    }
  }

  const ready = sample.status === "ready" ? sample.sample : null;

  return (
    <div className="app">
      <aside className="sidebar" aria-label="Workspace">
        <div className="wordmark">Branchdesk</div>
        <nav className="nav" aria-label="Investigation">
          <h2 className="nav-title">Repository</h2>
          <p className="nav-empty">None open yet</p>
          <h2 className="nav-title">Sample investigation</h2>
          {ready ? (
            <>
              <p className="nav-context">{ready.title}</p>
              {(["compare", "runs"] as const).map((v) => (
                <button
                  key={v}
                  type="button"
                  className="nav-item"
                  aria-current={view === v ? "page" : undefined}
                  onClick={() => setView(v)}
                >
                  {v === "compare" ? "Compare" : "Runs"}
                </button>
              ))}
            </>
          ) : (
            <button type="button" className="nav-item" onClick={onOpenSample}>
              Duplicate transaction after foreground
            </button>
          )}
        </nav>
        <fieldset className="theme-pick">
          <legend>Appearance</legend>
          <div className="segmented">
            {THEMES.map((t) => (
              <label key={t.value}>
                <input
                  type="radio"
                  name="theme"
                  value={t.value}
                  checked={theme === t.value}
                  onChange={() => setTheme(t.value)}
                />
                <span>{t.label}</span>
              </label>
            ))}
          </div>
        </fieldset>
      </aside>

      <main className="main">
        {ready && view === "compare" ? (
          <CompareView
            runs={ready.runs}
            baseline={pair.baseline}
            candidate={pair.candidate}
            onPairChange={(baseline, candidate) => setPair({ baseline, candidate })}
          />
        ) : (
          <div className="page">
            <header className="toolbar">
              <h1 className="toolbar-title">{ready ? "Runs in this sample" : "Welcome"}</h1>
              {!ready && (
                <button
                  type="button"
                  className="btn-primary"
                  onClick={onOpenSample}
                  disabled={sample.status === "loading"}
                >
                  Open sample
                </button>
              )}
            </header>
            <section className="content" aria-live="polite">
              {sample.status === "idle" && (
                <div className="empty">
                  <h2>Find where a good run and a bad run part ways</h2>
                  <p className="muted">
                    The sample holds two recordings of a duplicate-transaction bug, plus edge cases. It runs offline,
                    no device or database needed.
                  </p>
                  <button type="button" className="btn-primary" onClick={onOpenSample}>
                    Open sample
                  </button>
                </div>
              )}
              {sample.status === "loading" && <p className="muted">Reading sample runs…</p>}
              {sample.status === "error" && (
                <div className="error" role="alert">
                  <strong>The sample could not be opened.</strong> {sample.message}
                </div>
              )}
              {ready && <SampleView sample={ready} />}
            </section>
          </div>
        )}

        <footer className="statusbar">
          {version ? (
            <span data-testid="app-version">
              {version.name} {version.version}, Tauri {version.tauri_version}, event schema v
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
