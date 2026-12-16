import { useLayoutEffect, useRef, useState } from "react";
import type { FormEvent, KeyboardEvent } from "react";
import type { Investigation } from "../../ipc/contract";
import type { View } from "../session/session";
import { Icon } from "../../ui/icons";

interface Props {
  investigations: Investigation[];
  currentId: string | null;
  /** null while a top bar page (Settings, Notifications, Agent) is open. */
  view: View | null;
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

export const VIEWS: { value: View; label: string }[] = [
  { value: "compare", label: "Compare" },
  { value: "runs", label: "Runs" },
  { value: "notes", label: "Notes" },
  { value: "git", label: "Git" },
  { value: "review", label: "Review" },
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

/** Views in three groups, in the order the work goes: look, capture, report. */
const GROUPS: { label: string; views: View[] }[] = [
  { label: "Investigate", views: ["compare", "runs", "notes", "git", "review"] },
  { label: "Capture", views: ["live", "http", "db"] },
  { label: "Report", views: ["retest", "export"] },
];

function ViewNav({ view, onView, badges }: { view: View | null; onView(v: View): void; badges: Partial<Record<View, NavBadge>> }) {
  const box = useRef<HTMLDivElement>(null);
  const [mark, setMark] = useState<{ y: number; h: number } | null>(null);
  // the highlight slides to the current view; measured, so groups, zoom and
  // wrapped labels never put it on the wrong row
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const place = () => {
      const b = el.querySelector<HTMLElement>("[aria-current=page]");
      setMark(b ? { y: b.offsetTop, h: b.offsetHeight } : null);
    };
    place();
    if (typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(place);
    ro.observe(el);
    return () => ro.disconnect();
  }, [view]);
  return (
    <div className="view-nav" role="group" aria-label="Views" ref={box}>
      <span
        className="view-nav-indicator"
        aria-hidden="true"
        hidden={!mark}
        style={mark ? { transform: `translateY(${mark.y}px)`, height: mark.h } : undefined}
      />
      {GROUPS.map((g) => (
        <div key={g.label} className="view-group" role="group" aria-label={g.label}>
          <span className="view-group-label" aria-hidden="true">
            {g.label}
          </span>
          {g.views.map((value) => {
            const v = VIEWS.find((x) => x.value === value);
            if (!v) return null;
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
                <Icon name={v.value} className="nav-icon" />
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
      ))}
    </div>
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
  const current = investigations.find((x) => x.id === currentId) ?? null;
  const others = investigations.filter((x) => x.id !== currentId);
  return (
    <div className="inv-nav">
      <div className="nav-row">
        <h2 className="nav-title">Investigations</h2>
        <button type="button" className="nav-add" onClick={onCreate} title="New investigation">
          <Icon name="plus" className="nav-add-icon" />
          New
        </button>
      </div>
      {investigations.length === 0 && <p className="nav-empty">None yet</p>}
      {current && (
        <div className="inv-card">
          {renamingId === current.id ? (
            <RenameForm inv={current} onRename={onRename} onDone={() => onRenamingChange(null)} />
          ) : (
            <div className="inv-item inv-current">
              <button type="button" className="inv-open" aria-current="true" onClick={() => onOpen(current.id)}>
                {current.title}
              </button>
              <button
                type="button"
                className="inv-rename"
                onClick={() => onRenamingChange(current.id)}
                aria-label={`Rename ${current.title}`}
                title="Rename"
              >
                <Icon name="pen" />
              </button>
            </div>
          )}
          <ViewNav view={view} onView={onView} badges={badges} />
        </div>
      )}
      {others.length > 0 && (
        <>
          {current && <h3 className="nav-subtitle">Other investigations</h3>}
          <ul className="inv-list">
            {others.map((inv) => (
              <li key={inv.id}>
                {renamingId === inv.id ? (
                  <RenameForm inv={inv} onRename={onRename} onDone={() => onRenamingChange(null)} />
                ) : (
                  <div className="inv-item">
                    <button type="button" className="inv-open" onClick={() => onOpen(inv.id)}>
                      <span className="inv-dot" aria-hidden="true" />
                      <span className="inv-title">{inv.title}</span>
                    </button>
                  </div>
                )}
              </li>
            ))}
          </ul>
        </>
      )}
    </div>
  );
}
