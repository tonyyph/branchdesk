import { useState } from "react";
import type { View } from "../session/session";
import { Icon } from "../../ui/icons";
import { searchTopics } from "./content";
import { STEPS, progressOf, resetOnboarding, setHidden, useOnboarding } from "./onboarding";
import type { StepId } from "./onboarding";
import "./guide.css";

interface Props {
  /** "Show me" for a checklist step. */
  onStep(id: StepId): void;
  onOpenView(v: View): void;
  /** Labels of the views, for the "Open …" buttons. */
  viewLabel: Record<View, string>;
}

export function GuideView({ onStep, onOpenView, viewLabel }: Props) {
  const ob = useOnboarding();
  const p = progressOf(ob);
  const [query, setQuery] = useState("");
  const topics = searchTopics(query);
  const searching = query.trim() !== "";
  return (
    <div className="page panel-page guide-page">
      <header className="toolbar">
        <h1 className="toolbar-title">Guide</h1>
        <input
          type="search"
          className="guide-search"
          data-find
          placeholder="Search the guide"
          aria-label="Search the guide"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Escape") setQuery("");
          }}
        />
      </header>
      <div className="panel-body guide-body">
        {!searching && (
          <section className="guide-start" aria-labelledby="guide-start-title">
            <div className="guide-start-head">
              <h2 id="guide-start-title">Get started</h2>
              <span className="muted small" aria-live="polite">
                {p.done === p.total ? "All done. You know your way around." : `${p.done} of ${p.total} done`}
              </span>
              <span className="guide-meter" aria-hidden="true">
                <span style={{ width: `${(p.done / p.total) * 100}%` }} />
              </span>
            </div>
            <ol className="guide-steps">
              {STEPS.map((s, i) => {
                const done = ob.done.includes(s.id);
                const next = p.next?.id === s.id;
                return (
                  <li key={s.id} className={`guide-step${done ? " is-done" : ""}${next ? " is-next" : ""}`}>
                    <span className="guide-step-mark" aria-hidden="true">
                      {done ? <Icon name="good" size={14} /> : i + 1}
                    </span>
                    <div className="guide-step-text">
                      <h3>
                        {s.title}
                        {done && <span className="sr-only"> (done)</span>}
                      </h3>
                      <p className="muted small">{s.body}</p>
                    </div>
                    <button
                      type="button"
                      className={next ? "btn-primary small" : "btn-secondary small"}
                      data-action={`guide-step-${s.id}`}
                      onClick={() => onStep(s.id)}
                    >
                      {done ? "Show again" : s.action}
                    </button>
                  </li>
                );
              })}
            </ol>
            <p className="guide-start-foot small">
              {ob.hidden ? (
                <button type="button" className="btn-link small" onClick={() => setHidden(false)}>
                  Show the checklist in the sidebar
                </button>
              ) : (
                p.done < p.total && (
                  <button type="button" className="btn-link small" onClick={() => setHidden(true)}>
                    Hide checklist from the sidebar
                  </button>
                )
              )}
              {p.done > 0 && (
                <button type="button" className="btn-link small" onClick={resetOnboarding}>
                  Start over
                </button>
              )}
            </p>
          </section>
        )}
        <section className="guide-topics" aria-label={searching ? "Search results" : "How to"}>
          {!searching && <h2>How to</h2>}
          {searching && (
            <p className="muted small" aria-live="polite">
              {topics.length === 0
                ? "Nothing in the guide matches. Try another word, or ⌘K to search actions."
                : `${topics.length} topic${topics.length === 1 ? "" : "s"}`}
            </p>
          )}
          {topics.map((t) => (
            <details key={`${t.id}:${searching ? "s" : "b"}`} className="guide-topic" open={searching}>
              <summary>
                <span className="guide-topic-title">{t.title}</span>
                {t.keys && <kbd className="guide-keys">{t.keys}</kbd>}
                <span className="guide-topic-summary muted small">{t.summary}</span>
              </summary>
              <ol className="guide-topic-steps">
                {t.steps.map((s) => (
                  <li key={s}>{s}</li>
                ))}
              </ol>
              {t.notes && (
                <ul className="guide-topic-notes muted small">
                  {t.notes.map((n) => (
                    <li key={n}>{n}</li>
                  ))}
                </ul>
              )}
              {t.view && (
                <button type="button" className="btn-secondary small" onClick={() => t.view && onOpenView(t.view)}>
                  Open {viewLabel[t.view]}
                </button>
              )}
            </details>
          ))}
        </section>
        <p className="muted small guide-more">
          Every command is in the menu bar and in the action palette (⌘K). The full guide is{" "}
          <span className="mono">docs/user-guide.md</span> in the Branch Desk repository.
        </p>
      </div>
    </div>
  );
}

/** Sidebar shortcut to the checklist while it is not finished. */
export function GetStartedPill({ onOpen }: { onOpen(): void }) {
  const ob = useOnboarding();
  const p = progressOf(ob);
  if (ob.hidden || p.done === p.total) return null;
  return (
    <button type="button" className="get-started" onClick={onOpen} aria-label={`Get started, ${p.done} of ${p.total} done`}>
      <Icon name="guide" />
      <span className="get-started-text">
        <span className="get-started-title">Get started</span>
        <span className="get-started-next small">{p.next ? `Next: ${p.next.title}` : ""}</span>
      </span>
      <span className="get-started-count small" aria-hidden="true">
        {p.done}/{p.total}
      </span>
    </button>
  );
}
