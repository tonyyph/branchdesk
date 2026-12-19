import type { AppVersion } from "../../ipc/contract";
import type { View } from "../session/session";

/** Shortcut hints in the status bar, for the view in use. */
const DEFAULT_KEYS: [string, string][] = [
  ["⌘K", "Actions"],
  ["⌘1–9", "Views"]
];
const VIEW_KEYS: Partial<Record<View, [string, string][]>> = {
  compare: [
    ["↑↓", "Move"],
    ["N", "Next difference"],
    ["U", "Unchanged steps"],
    ["⌘J", "First difference"],
    ["Esc", "Close"]
  ],
  notes: [
    ["⌘F", "Search"],
    ["⌘K", "Actions"]
  ],
  live: [
    ["⌘F", "Find"],
    ["⌘K", "Actions"]
  ]
};

export interface StatusBarProps {
  version: AppVersion | null;
  versionError: string | null;
  notice: string | null;
  /** The view whose shortcuts are shown; null → the general ones. */
  keysFor: View | null;
}

/** Version, the latest notice (announced politely) and the shortcuts for the view in use. */
export function StatusBar({ version, versionError, notice, keysFor }: StatusBarProps) {
  return (
      <footer className="statusbar">
        {version ? (
          <span className="statusbar-version" data-testid="app-version">
            {version.name} {version.version} · Tauri {version.tauri_version} ·
            event schema v{version.event_schema_version}
          </span>
        ) : versionError ? (
          <span className="health-warning" role="alert">
            <span aria-hidden="true">⚠</span> Backend unavailable:{" "}
            {versionError}
          </span>
        ) : (
          <span className="muted">Connecting to backend…</span>
        )}
        <span
          className="statusbar-notice"
          aria-live="polite"
          data-testid="notice"
        >
          {notice}
        </span>
        <span className="statusbar-keys" aria-label="Shortcuts">
          {((keysFor && VIEW_KEYS[keysFor]) ?? DEFAULT_KEYS).map(
            ([k, what]) => (
              <span key={what} className="statusbar-key">
                <kbd>{k}</kbd>
                {what}
              </span>
            )
          )}
        </span>
      </footer>
  );
}
