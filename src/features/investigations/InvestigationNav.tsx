import { useState } from "react";
import type { FormEvent, KeyboardEvent } from "react";
import type { Investigation } from "../../ipc/contract";
import type { View } from "../session/session";

interface Props {
  investigations: Investigation[];
  currentId: string | null;
  view: View;
  /** Investigation id whose title is being edited (e.g. right after "New"). */
  renamingId: string | null;
  onRenamingChange(id: string | null): void;
  onOpen(id: string): void;
  onCreate(): void;
  onRename(id: string, title: string): Promise<string | null>;
  onView(v: View): void;
  /** Small count shown at the right of a view button (runs, notes…). */
  badges?: Partial<Record<View, NavBadge>>;
}

export interface NavBadge {
  text: string;
  /** "chg": differences, "add": running captures; default: muted. */
  tone?: "chg" | "add";
  /** Spoken instead of the bare number. */
  label: string;
}

const VIEWS: { value: View; label: string }[] = [
  { value: "compare", label: "Compare" },
  { value: "runs", label: "Runs" },
  { value: "notes", label: "Notes" },
  { value: "git", label: "Git" },
  { value: "live", label: "Live" },
  { value: "http", label: "HTTP" },
  { value: "db", label: "Databases" },
  { value: "retest", label: "Retest" },
  { value: "export", label: "Export" },
];

function RenameForm({
  inv,
  onDone,
  onRename,
}: {
  inv: Investigation;
  onDone(): void;
  onRename(id: string, title: string): Promise<string | null>;
}) {
  const [title, setTitle] = useState(inv.title);
  const [error, setError] = useState<string | null>(null);
  async function submit(e: FormEvent) {
    e.preventDefault();
    const err = await onRename(inv.id, title);
    if (err) setError(err);
    else onDone();
  }
  function onKeyDown(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.preventDefault();
      onDone();
    }
  }
  return (
    <form className="rename" onSubmit={(e) => void submit(e)}>
      <input
        aria-label="Investigation title"
        value={title}
        maxLength={200}
        // the user just asked to rename: put the caret there
        autoFocus
        onFocus={(e) => e.currentTarget.select()}
        onChange={(e) => setTitle(e.target.value)}
        onKeyDown={onKeyDown}
        aria-invalid={error ? true : undefined}
      />
      {error && (
        <p className="rename-error" role="alert">
          {error}
        </p>
      )}
      <div className="rename-actions">
        <button type="submit" className="btn-secondary small">
          Save title
        </button>
        <button type="button" className="btn-link small" onClick={onDone}>
          Cancel
        </button>
      </div>
    </form>
  );
}

export function InvestigationNav({
  investigations,
  currentId,
  view,
  renamingId,
  onRenamingChange,
  onOpen,
  onCreate,
  onRename,
  onView,
  badges = {},
}: Props) {
  return (
    <div className="inv-nav">
      <div className="nav-row">
        <h2 className="nav-title">Investigations</h2>
        <button type="button" className="btn-link small nav-link" onClick={onCreate}>
          New
        </button>
      </div>
      {investigations.length === 0 && <p className="nav-empty">None yet</p>}
      <ul className="inv-list">
        {investigations.map((inv) => {
          const current = inv.id === currentId;
          return (
            <li key={inv.id}>
              {renamingId === inv.id ? (
                <RenameForm inv={inv} onRename={onRename} onDone={() => onRenamingChange(null)} />
              ) : (
                <div className={`inv-item${current ? " inv-current" : ""}`}>
                  <button
                    type="button"
                    className="inv-open"
                    aria-current={current ? "true" : undefined}
                    onClick={() => onOpen(inv.id)}
                  >
                    {inv.title}
                  </button>
                  {current && (
                    <button
                      type="button"
                      className="btn-link small nav-link"
                      onClick={() => onRenamingChange(inv.id)}
                      aria-label={`Rename ${inv.title}`}
                    >
                      Rename
                    </button>
                  )}
                </div>
              )}
              {current && (
                <div className="view-nav" role="group" aria-label="Views">
                  {VIEWS.map((v) => {
                    const b = badges[v.value];
                    return (
                      <button
                        key={v.value}
                        type="button"
                        className="nav-item"
                        aria-current={view === v.value ? "page" : undefined}
                        aria-description={b?.label}
                        onClick={() => onView(v.value)}
                      >
                        <span className="nav-label">{v.label}</span>
                        {b && (
                          <span className={`nav-badge${b.tone ? ` nav-badge-${b.tone}` : ""}`} aria-hidden="true">
                            {b.text}
                          </span>
                        )}
                      </button>
                    );
                  })}
                </div>
              )}
            </li>
          );
        })}
      </ul>
    </div>
  );
}
