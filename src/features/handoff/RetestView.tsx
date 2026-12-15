import { useEffect, useState } from "react";
import {
  isCommandError,
  playbookDelete,
  playbookDraft,
  playbookList,
  playbookSave,
  retestRun,
  type Assertion,
  type Milestone,
  type InvestigationDto,
  type Playbook,
  type PlaybookBody,
  type QueryRef,
  type Retest,
  type Verdict,
} from "../../ipc/contract";
import "../http/http.css";
import "./handoff.css";
import { goToView } from "../shell/navigate";
import { Checklist } from "../motion/Checklist";
import { EmptyArt } from "../../ui/illustrations";

interface Props {
  investigation: InvestigationDto;
}

const VERDICT: Record<Verdict, { icon: string; label: string; cls: string }> = {
  pass: { icon: "✓", label: "Pass", cls: "verdict-pass" },
  fail: { icon: "✕", label: "Fail", cls: "verdict-fail" },
  inconclusive: { icon: "?", label: "Inconclusive", cls: "verdict-inconclusive" },
};

export function VerdictBadge({ v }: { v: Verdict }) {
  const x = VERDICT[v];
  return (
    <span className={`verdict ${x.cls}`}>
      <span aria-hidden="true">{x.icon} </span>
      {x.label}
    </span>
  );
}

function message(e: unknown): string {
  return isCommandError(e) ? e.message : e instanceof Error ? e.message : String(e);
}

function showValue(v: unknown): string {
  return v === undefined ? "—" : JSON.stringify(v);
}

/** Text typed as an expected value: JSON when it parses, else a string. */
function parseExpected(text: string): unknown {
  try {
    return JSON.parse(text) as unknown;
  } catch {
    return text;
  }
}

interface Editing {
  id: string | null;
  name: string;
  body: PlaybookBody;
  /** expected values as typed, one per assertion */
  expectedText: string[];
  from?: string;
}

function editingOf(p: { id: string | null; name: string; body: PlaybookBody }, from?: string): Editing {
  return { id: p.id, name: p.name, body: structuredClone(p.body), expectedText: p.body.assertions.map((a) => JSON.stringify(a.expected)), ...(from ? { from } : {}) };
}

/** Playbooks (QA steps, milestones, queries, assertions) and retests of a run. */
export function RetestView({ investigation }: Props) {
  const invId = investigation.investigation.id;
  const [playbooks, setPlaybooks] = useState<Playbook[]>([]);
  const [retests, setRetests] = useState<Retest[]>([]);
  const [editing, setEditing] = useState<Editing | null>(null);
  const [status, setStatus] = useState<{ ok?: string; error?: string } | null>(null);
  const runs = investigation.runs.filter((r) => r.persistence === "recorded" && r.event_count > 0);
  const [runId, setRunId] = useState(runs[0]?.id ?? "");
  const [withQueries, setWithQueries] = useState(false);
  const [busy, setBusy] = useState(false);
  const [shown, setShown] = useState<Retest | null>(null);

  useEffect(() => {
    let live = true;
    playbookList(invId).then(
      (d) => {
        if (!live) return;
        setPlaybooks(d.playbooks);
        setRetests(d.retests);
        const first = d.playbooks[0];
        if (first) setEditing(editingOf(first));
        setShown(d.retests[0] ?? null);
      },
      (e: unknown) => live && setStatus({ error: message(e) }),
    );
    return () => {
      live = false;
    };
  }, [invId]);

  async function newDraft() {
    setStatus(null);
    try {
      const d = await playbookDraft(invId);
      setEditing(editingOf({ id: null, name: d.name, body: d.body }, d.from));
    } catch (e) {
      setStatus({ error: message(e) });
    }
  }

  function update(f: (b: PlaybookBody) => void) {
    setEditing((cur) => {
      if (!cur) return cur;
      const body = structuredClone(cur.body);
      f(body);
      return { ...cur, body };
    });
  }

  async function save() {
    if (!editing) return;
    setStatus(null);
    const body: PlaybookBody = {
      ...editing.body,
      steps: editing.body.steps.map((s) => s.trim()).filter((s) => s.length > 0),
      assertions: editing.body.assertions.map((a, i) => ({ ...a, expected: parseExpected(editing.expectedText[i] ?? "null") })),
    };
    try {
      const p = await playbookSave(invId, editing.id, editing.name, body);
      setPlaybooks((cur) => [p, ...cur.filter((x) => x.id !== p.id)]);
      setEditing(editingOf(p));
      setStatus({ ok: `Saved ${p.name} (revision ${p.revision}).` });
    } catch (e) {
      setStatus({ error: message(e) });
    }
  }

  async function remove() {
    if (!editing?.id) return;
    const id = editing.id;
    try {
      await playbookDelete(id);
      setPlaybooks((cur) => cur.filter((p) => p.id !== id));
      setRetests((cur) => cur.filter((r) => r.playbook_id !== id));
      setEditing(null);
      setStatus({ ok: "Playbook deleted with its retests." });
    } catch (e) {
      setStatus({ error: message(e) });
    }
  }

  async function retest() {
    if (!editing?.id || !runId) return;
    setBusy(true);
    setStatus(null);
    try {
      const r = (await retestRun(editing.id, invId, runId, withQueries)).retest;
      setRetests((cur) => [r, ...cur]);
      setShown(r);
    } catch (e) {
      setStatus({ error: message(e) });
    } finally {
      setBusy(false);
    }
  }

  function setMilestone(i: number, patch: Partial<Milestone>) {
    update((x) => {
      const m = x.milestones[i];
      if (!m) return;
      if (patch.name !== undefined && patch.name !== m.name) {
        for (const a of x.assertions) if (a.milestone === m.name) a.milestone = patch.name;
        for (const q of x.queries) if (q.bind_milestone === m.name) q.bind_milestone = patch.name;
      }
      Object.assign(m, patch);
    });
  }
  function setAssertion(i: number, patch: Partial<Assertion>) {
    update((x) => {
      const a = x.assertions[i];
      if (a) Object.assign(a, patch);
    });
  }
  function setQuery(i: number, patch: Partial<QueryRef>) {
    update((x) => {
      const q = x.queries[i];
      if (q) Object.assign(q, patch);
    });
  }

  const b = editing?.body;
  const milestoneNames = b?.milestones.map((m) => m.name) ?? [];

  return (
    <div className="page http-page handoff-page">
      <header className="toolbar">
        <h1 className="toolbar-title">Retest</h1>
        <button type="button" className="btn-secondary" onClick={() => void newDraft()}>
          New playbook from pins
        </button>
      </header>
      <div className="handoff-body">
      {status?.error && (
        <p className="note-msg note-msg-error" role="alert">
          {status.error}
        </p>
      )}
      {status?.ok && (
        <p className="note-msg" role="status">
          {status.ok}
        </p>
      )}
      <div className="http-layout handoff-layout">
        <nav className="http-list" aria-label="Playbooks">
          <h2 className="small muted">Playbooks</h2>
          {playbooks.length === 0 && (
            <p className="muted small">
              None yet. Pin a compare row or database rows, then{" "}
              <button type="button" className="btn-link small" onClick={() => void newDraft()}>
                make a playbook from the pins
              </button>
              .
            </p>
          )}
          <ul>
            {playbooks.map((p) => (
              <li key={p.id}>
                <button type="button" className={`http-item${p.id === editing?.id ? " is-selected" : ""}`} onClick={() => setEditing(editingOf(p))}>
                  {p.name} <span className="muted small">r{p.revision}</span>
                </button>
              </li>
            ))}
          </ul>
        </nav>

        {editing && b ? (
          <section className="http-main" aria-label="Playbook">
            {editing.from && <p className="muted small">Draft from {editing.from}. Check it, then save.</p>}
            <label className="pick">
              <span>Name</span>
              <input value={editing.name} onChange={(e) => setEditing({ ...editing, name: e.target.value })} />
            </label>
            <label className="pick">
              <span>QA steps (one per line)</span>
              <textarea rows={Math.max(3, b.steps.length + 1)} value={b.steps.join("\n")} onChange={(e) => update((x) => (x.steps = e.target.value.split("\n")))} />
            </label>

            <h2 className="small">Milestones</h2>
            <table className="handoff-table handoff-table-fluid">
              <thead>
                <tr>
                  <th>Name</th>
                  <th>Operation</th>
                  <th>Step</th>
                  <th>Source kind</th>
                  <th />
                </tr>
              </thead>
              <tbody>
                {b.milestones.map((m, i) => (
                  <tr key={i}>
                    <td data-label="Name">
                      <input aria-label={`Milestone ${i + 1} name`} value={m.name} onChange={(e) => setMilestone(i, { name: e.target.value })} />
                    </td>
                    <td data-label="Operation">
                      <input aria-label={`Milestone ${i + 1} operation`} className="mono" value={m.operation} onChange={(e) => setMilestone(i, { operation: e.target.value })} />
                    </td>
                    <td data-label="Step">
                      <input aria-label={`Milestone ${i + 1} step`} className="mono" value={m.step} onChange={(e) => setMilestone(i, { step: e.target.value })} />
                    </td>
                    <td data-label="Source kind">
                      <input aria-label={`Milestone ${i + 1} source kind`} placeholder="any" value={m.source_kind ?? ""} onChange={(e) => setMilestone(i, { source_kind: e.target.value.trim() || null })} />
                    </td>
                    <td className="handoff-row-action">
                      <button type="button" className="btn-link small" onClick={() => update((x) => void x.milestones.splice(i, 1))}>
                        Remove
                      </button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
            <button type="button" className="btn-link small" onClick={() => update((x) => void x.milestones.push({ name: `Milestone ${x.milestones.length + 1}`, operation: "", step: "", source_kind: null }))}>
              Add milestone
            </button>

            <h2 className="small">Assertions</h2>
            <p className="muted small">A field of a milestone's event must equal the expected value (JSON, or plain text). A missing milestone or field makes the check inconclusive, never a pass.</p>
            <table className="handoff-table handoff-table-fluid">
              <thead>
                <tr>
                  <th>Label</th>
                  <th>Milestone</th>
                  <th>Field</th>
                  <th>Expected</th>
                  <th />
                </tr>
              </thead>
              <tbody>
                {b.assertions.map((a: Assertion, i) => (
                  <tr key={i}>
                    <td data-label="Label">
                      <input aria-label={`Assertion ${i + 1} label`} value={a.label} onChange={(e) => setAssertion(i, { label: e.target.value })} />
                    </td>
                    <td data-label="Milestone">
                      <select aria-label={`Assertion ${i + 1} milestone`} value={a.milestone} onChange={(e) => setAssertion(i, { milestone: e.target.value })}>
                        {milestoneNames.map((n) => (
                          <option key={n} value={n}>
                            {n}
                          </option>
                        ))}
                      </select>
                    </td>
                    <td data-label="Field">
                      <input aria-label={`Assertion ${i + 1} field`} className="mono" value={a.path} onChange={(e) => setAssertion(i, { path: e.target.value })} />
                    </td>
                    <td data-label="Expected">
                      <input
                        aria-label={`Assertion ${i + 1} expected`}
                        className="mono"
                        value={editing.expectedText[i] ?? ""}
                        onChange={(e) => setEditing({ ...editing, expectedText: editing.expectedText.map((t, k) => (k === i ? e.target.value : t)) })}
                      />
                    </td>
                    <td className="handoff-row-action">
                      <button
                        type="button"
                        className="btn-link small"
                        onClick={() => setEditing({ ...editing, body: { ...b, assertions: b.assertions.filter((_, k) => k !== i) }, expectedText: editing.expectedText.filter((_, k) => k !== i) })}
                      >
                        Remove
                      </button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
            <button
              type="button"
              className="btn-link small"
              disabled={milestoneNames.length === 0}
              onClick={() =>
                setEditing({
                  ...editing,
                  body: { ...b, assertions: [...b.assertions, { label: "New check", milestone: milestoneNames[0] ?? "", path: "payload.", expected: null }] },
                  expectedText: [...editing.expectedText, "null"],
                })
              }
            >
              Add assertion
            </button>

            {b.queries.length > 0 && (
              <>
                <h2 className="small">Saved queries</h2>
                <ul className="small handoff-queries">
                  {b.queries.map((q, i) => (
                    <li key={i}>
                      <strong>{q.name}</strong>
                      {q.bind_milestone && q.param ? (
                        <span className="muted">
                          {" "}
                          · :{q.param} from the request id of {q.bind_milestone}
                        </span>
                      ) : null}{" "}
                      <label>
                        expected rows{" "}
                        <input
                          aria-label={`Query ${i + 1} expected rows`}
                          className="handoff-num"
                          inputMode="numeric"
                          value={q.expect_rows ?? ""}
                          onChange={(e) => setQuery(i, { expect_rows: e.target.value.trim() === "" ? null : Number(e.target.value) })}
                        />
                      </label>{" "}
                      <button type="button" className="btn-link small" onClick={() => update((x) => void x.queries.splice(i, 1))}>
                        Remove
                      </button>
                    </li>
                  ))}
                </ul>
              </>
            )}
            <div className="handoff-actions">
              <button type="button" className="btn-primary" onClick={() => void save()}>
                Save playbook
              </button>
              {editing.id && (
                <button type="button" className="btn-secondary" onClick={() => void remove()}>
                  Delete playbook
                </button>
              )}
            </div>
          </section>
        ) : (
          <section className="http-main" aria-label="Playbook">
            <div className="empty-inline">
              <EmptyArt name="retest" small />
              <h2>Check a fix against the good run</h2>
              <p className="muted">Choose a playbook, or make one from this investigation's pins: the good run's values become what a fixed build must show.</p>
            </div>
          </section>
        )}

        <aside className="http-vars" aria-label="Retest a run">
          <h2 className="small">Retest a run</h2>
          <Checklist
            title="Steps"
            items={[
              { label: "Make a playbook from this investigation's pins", done: !!editing },
              { label: "Save it", done: !!editing?.id },
              { label: "Pick a run recorded after the fix and press Retest", done: !!editing?.id && retests.some((r) => r.playbook_id === editing.id) },
            ]}
          />
          {!editing?.id ? (
            <p className="muted small">Save the playbook first. Then a recorded run can be checked against it.</p>
          ) : runs.length === 0 ? (
            <p className="muted small">
              No recorded run yet.{" "}
              <button type="button" className="btn-link small" onClick={() => goToView("live")}>
                Record one in Live
              </button>{" "}
              or{" "}
              <button type="button" className="btn-link small" onClick={() => goToView("runs")}>
                import a run file
              </button>
              .
            </p>
          ) : (
            <>
              <label className="pick">
                <span>Run</span>
                <select value={runId} onChange={(e) => setRunId(e.target.value)}>
                  {runs.map((r) => (
                    <option key={r.id} value={r.id}>
                      {r.label}
                    </option>
                  ))}
                </select>
              </label>
              <label className="small">
                <input type="checkbox" checked={withQueries} onChange={(e) => setWithQueries(e.target.checked)} /> Also run the saved queries (read only)
              </label>
              <button type="button" className="btn-primary" disabled={busy} onClick={() => void retest()}>
                {busy ? "Retesting…" : "Retest this run"}
              </button>
            </>
          )}
          {shown && <RetestResult r={shown} />}
          {retests.length > 0 && (
            <>
              <h2 className="small">Earlier retests</h2>
              <ul className="small handoff-history">
                {retests.map((r) => (
                  <li key={r.id}>
                    <button type="button" className={`http-item${shown?.id === r.id ? " is-selected" : ""}`} onClick={() => setShown(r)}>
                      <VerdictBadge v={r.verdict} /> {r.run_label} <span className="muted">· {new Date(r.created_at).toLocaleString()}</span>
                    </button>
                  </li>
                ))}
              </ul>
            </>
          )}
        </aside>
      </div>
      </div>
    </div>
  );
}

function RetestResult({ r }: { r: Retest }) {
  return (
    <section className="handoff-result" aria-label="Retest result">
      <p>
        <VerdictBadge v={r.verdict} /> <strong>{r.run_label}</strong>
      </p>
      <p className="small muted">{r.result.summary}</p>
      <ul className="small handoff-checks">
        {r.result.assertions.map((a, i) => (
          <li key={i}>
            <VerdictBadge v={a.verdict} /> {a.label}
            <span className="muted">
              {" "}
              · expected <span className="mono">{showValue(a.expected)}</span>, got <span className="mono">{showValue(a.actual ?? undefined)}</span> · {a.reason}
            </span>
          </li>
        ))}
        {r.result.queries.map((q, i) => (
          <li key={`q${i}`}>
            <VerdictBadge v={q.verdict} /> Query {q.name}
            {q.value ? <span className="mono"> {q.value}</span> : null}
            <span className="muted"> · {q.reason}</span>
          </li>
        ))}
      </ul>
    </section>
  );
}
