"use client";
// The interactive sample: two runs lined up by milestone, an inspector with
// both snapshots, "Differences only", "Jump to difference", pins and reset.
// Rendered on the server with cache.merge selected, so the answer is readable
// before JavaScript loads.
import { useReducer, useRef, useState } from "react";
import { ArrowDownToLine, Filter, Pin, PinOff, RotateCcw, CircleDot } from "lucide-react";
import { conclusion, milestones, runs, type Milestone } from "@/demo/fixture";
import { demoReducer, firstDifferenceId, initialState, jsonLines, visibleMilestones } from "@/demo/state";

const byId = new Map(milestones.map((m) => [m.id, m]));
const changedCount = milestones.filter((m) => m.changed).length;

export function CompareDemo() {
  const [state, dispatch] = useReducer(demoReducer, initialState);
  const [announcement, setAnnouncement] = useState("");
  const rows = useRef(new Map<string, HTMLButtonElement>());
  const visible = visibleMilestones(state);
  const selected = byId.get(state.selected) as Milestone;
  const pinned = state.pins.includes(selected.id);

  const focusRow = (id: string) => requestAnimationFrame(() => rows.current.get(id)?.focus());

  const select = (id: string) => dispatch({ type: "select", id });
  const jump = () => {
    dispatch({ type: "jump" });
    focusRow(firstDifferenceId);
    setAnnouncement("Selected cache.merge, the first observed difference.");
  };
  const toggle = () => {
    const next = demoReducer(state, { type: "toggleDifferences" });
    dispatch({ type: "toggleDifferences" });
    setAnnouncement(next.differencesOnly ? `Showing the ${changedCount} milestones that differ.` : `Showing all ${milestones.length} milestones.`);
  };
  const pin = () => {
    if (pinned) return;
    dispatch({ type: "pin" });
    setAnnouncement(`Pinned ${selected.label} to the evidence tray.`);
  };
  const unpin = (id: string) => {
    dispatch({ type: "unpin", id });
    setAnnouncement(`Removed ${id} from the evidence tray.`);
  };
  const reset = () => {
    dispatch({ type: "reset" });
    setAnnouncement("Demo reset.");
  };
  // Moves from the selected row (not from the focused element, which may lag
  // a frame behind fast key presses); the target row exists, so focus it now.
  const onRowKey = (e: React.KeyboardEvent) => {
    const index = visible.findIndex((m) => m.id === state.selected);
    const to = e.key === "ArrowDown" ? index + 1 : e.key === "ArrowUp" ? index - 1 : e.key === "Home" ? 0 : e.key === "End" ? visible.length - 1 : null;
    if (to === null) return;
    const target = visible[Math.max(0, Math.min(visible.length - 1, to))];
    if (!target) return;
    e.preventDefault();
    select(target.id);
    rows.current.get(target.id)?.focus();
  };

  const inspector = <Inspector milestone={selected} pinned={pinned} onPin={pin} />;

  return (
    <div className="demo">
      <div className="frame" role="group" aria-label="Interactive sample: Compare runs">
        <div className="frame-bar">
          <span className="frame-lights" aria-hidden="true">
            <i />
            <i />
            <i />
          </span>
          <span className="frame-title">Compare runs</span>
          <span className="frame-sample">Interactive sample · synthetic data</span>
        </div>

        <div className="frame-runs">
          <p className="run-chip">
            <span className="run-name">{runs.baseline.name}</span> <span className="run-detail">{runs.baseline.detail}</span>
          </p>
          <span className="run-vs" aria-hidden="true">
            vs
          </span>
          <p className="run-chip">
            <span className="run-name">{runs.candidate.name}</span> <span className="run-detail">{runs.candidate.detail}</span>
          </p>
        </div>

        <div className="frame-toolbar">
          <button type="button" className="tool tool-accent" onClick={jump}>
            <ArrowDownToLine size={16} aria-hidden="true" />
            Jump to difference
          </button>
          <button type="button" className="tool" role="switch" aria-checked={state.differencesOnly} onClick={toggle}>
            <Filter size={16} aria-hidden="true" />
            Differences only
            <span className="switch" aria-hidden="true" />
          </button>
          <button type="button" className="tool tool-quiet" onClick={reset}>
            <RotateCcw size={16} aria-hidden="true" />
            Reset demo
          </button>
          <p className="frame-count">
            {changedCount} of {milestones.length} milestones differ
          </p>
        </div>

        <div className="frame-body">
          <div className="timeline">
            <div className="timeline-head" aria-hidden="true">
              <span>#</span>
              <span>Milestone</span>
              <span>{runs.baseline.name}</span>
              <span>{runs.candidate.name}</span>
            </div>
            <ol className="timeline-rows" aria-label="Milestones of both runs">
              {visible.map((m) => {
                const isSelected = m.id === state.selected;
                const isFirst = m.id === firstDifferenceId;
                return (
                  <li key={m.id} className="timeline-item">
                    <button
                      type="button"
                      ref={(el) => {
                        if (el) rows.current.set(m.id, el);
                        else rows.current.delete(m.id);
                      }}
                      className={`row${m.changed ? " row-changed" : ""}${isFirst ? " row-first" : ""}${isSelected ? " row-selected" : ""}`}
                      aria-current={isSelected ? "true" : undefined}
                      onClick={() => select(m.id)}
                      onKeyDown={onRowKey}
                    >
                      <span className="row-seq">{m.baseline.seq}</span>
                      <span className="row-label">
                        <code>{m.label}</code>
                        {isFirst && (
                          <span className="first-badge">
                            <CircleDot size={12} aria-hidden="true" />
                            First observed difference
                          </span>
                        )}
                      </span>
                      <span className="row-side">
                        <span className="row-side-name">{runs.baseline.name}</span>
                        {m.baseline.summary}
                      </span>
                      <span className="row-side">
                        <span className="row-side-name">{runs.candidate.name}</span>
                        <span className={m.changed ? "row-value-changed" : undefined}>{m.candidate.summary}</span>
                      </span>
                      <span className="sr-only">{m.changed ? ", differs" : ", same in both runs"}</span>
                    </button>
                    {isSelected && <div className="inline-inspector">{inspector}</div>}
                  </li>
                );
              })}
            </ol>
          </div>
          <div className="side-inspector">{inspector}</div>
        </div>

        <p className="conclusion">
          <CircleDot size={16} aria-hidden="true" />
          <span>{conclusion}</span>
        </p>
      </div>

      <EvidenceTray pins={state.pins} onUnpin={unpin} />
      <p className="sr-only" role="status" aria-live="polite">
        {announcement}
      </p>
    </div>
  );
}

function Inspector({ milestone: m, pinned, onPin }: { milestone: Milestone; pinned: boolean; onPin(): void }) {
  const status = m.id === firstDifferenceId ? "Changed · first observed difference" : m.changed ? "Changed" : "Same in both runs";
  return (
    <section className="inspector" aria-label={`Snapshots of ${m.label}`}>
      <div className="inspector-head">
        <div>
          <h3 className="inspector-title">
            <code>{m.label}</code>
          </h3>
          <p className={`inspector-status${m.changed ? " is-changed" : ""}`}>{status}</p>
        </div>
        <button type="button" className={`tool${pinned ? " tool-done" : " tool-accent"}`} onClick={onPin} aria-disabled={pinned}>
          <Pin size={16} aria-hidden="true" />
          {pinned ? "Pinned" : "Pin evidence"}
        </button>
      </div>
      <p className="inspector-note">{m.note}</p>
      <div className="snapshots">
        <Snapshot title={runs.baseline.name} side={m.baseline} added={[]} />
        <Snapshot title={runs.candidate.name} side={m.candidate} added={m.added ?? []} />
      </div>
    </section>
  );
}

function Snapshot({ title, side, added }: { title: string; side: Milestone["baseline"]; added: (string | number)[][] }) {
  const lines = jsonLines(side.snapshot, added);
  return (
    <figure className="snapshot">
      <figcaption>
        <span className="snapshot-name">{title}</span>
        <span className="snapshot-meta">
          {side.source} · event {side.seq} · {side.time}
        </span>
      </figcaption>
      <pre>
        <code>
          {lines.map((l, i) => (
            <span key={i} className={`json-line${l.added ? " json-added" : ""}`} style={{ paddingInlineStart: `${l.indent * 2}ch` }}>
              {l.text}
              {l.added && <span className="added-tag">added</span>}
              {"\n"}
            </span>
          ))}
        </code>
      </pre>
    </figure>
  );
}

function EvidenceTray({ pins, onUnpin }: { pins: string[]; onUnpin(id: string): void }) {
  return (
    <section className="tray" aria-labelledby="tray-title">
      <h3 id="tray-title" className="tray-title">
        <Pin size={16} aria-hidden="true" />
        Evidence tray <span className="tray-count">{pins.length}</span>
      </h3>
      {pins.length === 0 ? (
        <p className="tray-empty">Nothing pinned yet. Pin the snapshot that shows the bug.</p>
      ) : (
        <ul className="tray-list">
          {pins.map((id) => {
            const m = byId.get(id) as Milestone;
            return (
              <li key={id} className={`tray-item${m.changed ? " is-changed" : ""}`}>
                <div>
                  <code>{m.label}</code>
                  <p>
                    {runs.baseline.name}: {m.baseline.summary} · {runs.candidate.name}: {m.candidate.summary}
                  </p>
                </div>
                <button type="button" className="tool tool-quiet" onClick={() => onUnpin(id)} aria-label={`Unpin ${m.label}`}>
                  <PinOff size={16} aria-hidden="true" />
                  Unpin
                </button>
              </li>
            );
          })}
        </ul>
      )}
      <p className="tray-foot">In the app, a pin is saved with the investigation, with a note, and stays readable after the run or the code changes.</p>
    </section>
  );
}
