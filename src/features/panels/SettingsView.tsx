import type { ThemeSetting } from "../settings/theme";
import { ZOOM_STEPS } from "../shell/zoom";
import { SIDEBAR } from "../shell/layout";
import { Icon } from "../../ui/icons";

const THEMES: { value: ThemeSetting; label: string; hint: string }[] = [
  { value: "system", label: "System", hint: "Follows macOS" },
  { value: "light", label: "Light", hint: "Arctic Silver" },
  { value: "dark", label: "Dark", hint: "Midnight Graphite" },
];

export interface SettingsProps {
  theme: ThemeSetting;
  onTheme(t: ThemeSetting): void;
  zoom: number;
  onZoom(dir: -1 | 0 | 1): void;
  sidebarWidth: number;
  onSidebarWidth(w: number): void;
  sidebarHidden: boolean;
  onToggleSidebar(): void;
  onShortcuts(): void;
  onDiagnostics(): void;
}

/** Settings that already exist elsewhere (menu, ⌘K, top bar), gathered on one page. Kept in localStorage, like before. */
export function SettingsView(p: SettingsProps) {
  const i = ZOOM_STEPS.indexOf(p.zoom);
  return (
    <div className="page panel-page settings-page">
      <header className="toolbar">
        <h1 className="toolbar-title">Settings</h1>
      </header>
      <div className="panel-body">
        <section className="settings-group" aria-labelledby="set-appearance">
          <h2 id="set-appearance">Appearance</h2>
          <div className="theme-cards" role="radiogroup" aria-label="Theme">
            {THEMES.map((t) => (
              <label key={t.value} className="theme-card">
                <input type="radio" name="settings-theme" value={t.value} checked={p.theme === t.value} onChange={() => p.onTheme(t.value)} />
                <span className={`theme-swatch theme-swatch-${t.value}`} aria-hidden="true" />
                <span className="theme-card-text">
                  <span className="theme-card-label">
                    <Icon name={t.value} /> {t.label}
                  </span>
                  <span className="muted small">{t.hint}</span>
                </span>
              </label>
            ))}
          </div>
          <div className="settings-row">
            <div>
              <p className="settings-label">Zoom</p>
              <p className="muted small">Also View › Zoom In / Out (⌘= / ⌘−).</p>
            </div>
            <div className="stepper" role="group" aria-label="Zoom">
              <button type="button" className="btn-secondary" aria-label="Zoom out" disabled={i <= 0} onClick={() => p.onZoom(-1)}>
                −
              </button>
              <output aria-live="polite">{Math.round(p.zoom * 100)} %</output>
              <button type="button" className="btn-secondary" aria-label="Zoom in" disabled={i >= ZOOM_STEPS.length - 1} onClick={() => p.onZoom(1)}>
                +
              </button>
              <button type="button" className="btn-link small" disabled={p.zoom === 1} onClick={() => p.onZoom(0)}>
                Actual size
              </button>
            </div>
          </div>
        </section>

        <section className="settings-group" aria-labelledby="set-layout">
          <h2 id="set-layout">Layout</h2>
          <div className="settings-row">
            <div>
              <p className="settings-label">Sidebar</p>
              <p className="muted small">Hide it with ⌘\ or the button at the top left.</p>
            </div>
            <label className="switch">
              <input type="checkbox" checked={!p.sidebarHidden} onChange={p.onToggleSidebar} />
              <span>Show sidebar</span>
            </label>
          </div>
          <div className="settings-row">
            <div>
              <p className="settings-label">Sidebar width</p>
              <p className="muted small">Drag its edge, or set it here.</p>
            </div>
            <div className="stepper">
              <input
                type="range"
                aria-label="Sidebar width"
                min={SIDEBAR.min}
                max={SIDEBAR.max}
                step={8}
                value={p.sidebarWidth}
                onChange={(e) => p.onSidebarWidth(Number(e.target.value))}
              />
              <output>{p.sidebarWidth} px</output>
              <button type="button" className="btn-link small" disabled={p.sidebarWidth === SIDEBAR.initial} onClick={() => p.onSidebarWidth(SIDEBAR.initial)}>
                Reset
              </button>
            </div>
          </div>
        </section>

        <section className="settings-group" aria-labelledby="set-help">
          <h2 id="set-help">Help</h2>
          <div className="settings-row">
            <div>
              <p className="settings-label">Keyboard shortcuts</p>
              <p className="muted small">Every action, with its keys (⌘/).</p>
            </div>
            <button type="button" className="btn-secondary" onClick={p.onShortcuts}>
              Show shortcuts
            </button>
          </div>
          <div className="settings-row">
            <div>
              <p className="settings-label">Diagnostics</p>
              <p className="muted small">Counts and states only, previewed before saving.</p>
            </div>
            <button type="button" className="btn-secondary" onClick={p.onDiagnostics}>
              Export diagnostics…
            </button>
          </div>
        </section>
      </div>
    </div>
  );
}
