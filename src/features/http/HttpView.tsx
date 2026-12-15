import { useEffect, useState } from "react";
import {
  correlateRequest,
  httpCancel,
  httpDeleteRequest,
  httpHistory,
  httpSaveEnv,
  httpSaveRequest,
  httpSend,
  httpWorkspace,
  isCommandError,
  redactFieldsSet,
} from "../../ipc/contract";
import type {
  Correlation,
  HttpBody,
  HttpExchange,
  HttpRequestDef,
  HttpRequestDraft,
  HttpWorkspace,
  InvestigationDto,
  Note,
  PinDto,
} from "../../ipc/contract";
import { CorrelationPanel } from "../capture/CorrelationPanel";
import "../capture/live.css";
import "./http.css";
import { TagInput } from "../motion/TagInput";
import { EmptyArt } from "../../ui/illustrations";

interface Props {
  workspaceId: string;
  investigation: InvestigationDto | null;
  onPinned(p: PinDto): void;
  onNoteSaved(n: Note): void;
}

type Env = "local" | "staging";
const METHODS: HttpRequestDraft["method"][] = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];

const EMPTY: HttpRequestDraft = {
  name: "New request",
  method: "GET",
  url: "{{base_url}}/",
  headers: [],
  body: "",
  timeout_ms: 10_000,
  request_id_header: "X-Request-Id",
};

function message(e: unknown): string {
  if (isCommandError(e)) return e.message;
  return e instanceof Error ? e.message : String(e);
}

function clock(ms: number): string {
  return new Date(ms).toLocaleTimeString("en-GB", { hour12: false });
}

function toDraft(r: HttpRequestDef): HttpRequestDraft {
  const { name, method, url, headers, body, timeout_ms, request_id_header } = r;
  return { name, method, url, headers, body, timeout_ms, request_id_header };
}

function BodyView({ body }: { body: HttpBody }) {
  switch (body.kind) {
    case "empty":
      return <p className="muted small">No body.</p>;
    case "json":
      return <pre className="mono http-body">{JSON.stringify(body.json, null, 2)}</pre>;
    case "invalid_json":
      return (
        <>
          <p className="warn small">The response says JSON but is not valid JSON ({body.error}).</p>
          <pre className="mono http-body">{body.text}</pre>
        </>
      );
    case "binary":
      return <p className="muted small">Binary body, {body.bytes} bytes read (not shown).</p>;
    default:
      return <pre className="mono http-body">{body.text}</pre>;
  }
}

function outcomeText(x: HttpExchange): string {
  switch (x.outcome) {
    case "response":
      return `${x.status ?? ""} in ${x.duration_ms} ms`;
    case "timeout":
      return `Timed out after ${x.duration_ms} ms`;
    case "cancelled":
      return `Cancelled after ${x.duration_ms} ms`;
    case "failed":
      return `Failed after ${x.duration_ms} ms`;
  }
}

interface VarRow {
  name: string;
  value: string;
  secret: boolean;
  /** Secret rows: the Keychain has a value. */
  set: boolean;
}

/** The same rule the store applies when saving (commands/backend.rs). */
function fieldNameProblem(w: string): string | null {
  if (w.length > 64) return `“${w.slice(0, 20)}…” is longer than 64 characters.`;
  if (!/^[A-Za-z0-9_.-]+$/.test(w)) return `“${w}” is not a field name: use letters, digits, _ - .`;
  return null;
}

export function HttpView({ workspaceId, investigation, onPinned, onNoteSaved }: Props) {
  const [ws, setWs] = useState<HttpWorkspace | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [draft, setDraft] = useState<HttpRequestDraft>(EMPTY);
  const [dirty, setDirty] = useState(false);
  const [env, setEnv] = useState<Env>("local");
  const [vars, setVars] = useState<VarRow[] | null>(null);
  const [varsMsg, setVarsMsg] = useState<string | null>(null);
  const [fields, setFields] = useState<string[]>([]);
  const [sendId, setSendId] = useState<string | null>(null);
  const [result, setResult] = useState<HttpExchange | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [confirm, setConfirm] = useState<string | null>(null);
  const [history, setHistory] = useState<HttpExchange[]>([]);
  const [corr, setCorr] = useState<Correlation | null>(null);

  useEffect(() => {
    let live = true;
    httpWorkspace(workspaceId).then(
      (w) => {
        if (!live) return;
        setWs(w);
        setFields(w.redact_fields);
        const first = w.requests[0];
        if (first) {
          setSelected(first.id);
          setDraft(toDraft(first));
        }
      },
      (e: unknown) => live && setLoadError(message(e)),
    );
    return () => {
      live = false;
    };
  }, [workspaceId]);

  const envDto = ws?.envs.find((e) => e.name === env);
  const rows: VarRow[] =
    vars ??
    (envDto
      ? [
          ...Object.entries(envDto.vars).map(([name, value]) => ({ name, value, secret: false, set: false })),
          ...Object.entries(envDto.secrets).map(([name, set]) => ({ name, value: "", secret: true, set })),
        ]
      : []);

  useEffect(() => {
    if (!selected) return;
    let live = true;
    httpHistory(selected).then(
      (h) => live && setHistory(h),
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [selected]);

  function pick(r: HttpRequestDef | null) {
    setSelected(r?.id ?? null);
    setDraft(r ? toDraft(r) : EMPTY);
    setDirty(r === null);
    setResult(null);
    setError(null);
    setConfirm(null);
    setCorr(null);
    setHistory([]);
  }

  function edit(patch: Partial<HttpRequestDraft>) {
    setDraft((d) => ({ ...d, ...patch }));
    setDirty(true);
  }

  async function save(): Promise<string | null> {
    setError(null);
    try {
      const r = await httpSaveRequest(workspaceId, selected, draft);
      setWs((w) =>
        w ? { ...w, requests: w.requests.some((x) => x.id === r.id) ? w.requests.map((x) => (x.id === r.id ? r : x)) : [...w.requests, r] } : w,
      );
      setSelected(r.id);
      setDirty(false);
      return r.id;
    } catch (e) {
      setError(message(e));
      return null;
    }
  }

  async function remove() {
    if (!selected) return;
    try {
      await httpDeleteRequest(selected);
      setWs((w) => (w ? { ...w, requests: w.requests.filter((x) => x.id !== selected) } : w));
      pick(null);
      setDirty(false);
    } catch (e) {
      setError(message(e));
    }
  }

  async function send(confirmRepeat: boolean) {
    const id = dirty || !selected ? await save() : selected;
    if (!id) return;
    const sid = `send-${Date.now()}-${Math.random().toString(36).slice(2)}`;
    setSendId(sid);
    setError(null);
    setConfirm(null);
    setCorr(null);
    try {
      const x = await httpSend({
        workspace_id: workspaceId,
        investigation_id: investigation?.investigation.id ?? null,
        request_id: id,
        env,
        send_id: sid,
        confirm_repeat: confirmRepeat,
      });
      setResult(x);
      setHistory((h) => [x, ...h]);
    } catch (e) {
      if (isCommandError(e) && e.code === "confirm_repeat") setConfirm(e.message);
      else setError(message(e));
    } finally {
      setSendId(null);
    }
  }

  async function saveVars() {
    setVarsMsg(null);
    const plain: Record<string, string> = {};
    const secrets: { name: string; value: string | null }[] = [];
    for (const r of rows) {
      const name = r.name.trim();
      if (!name) continue;
      if (r.secret) secrets.push({ name, value: r.value === "" ? null : r.value });
      else plain[name] = r.value;
    }
    try {
      const saved = await httpSaveEnv(workspaceId, env, plain, secrets);
      setWs((w) => (w ? { ...w, envs: w.envs.map((e) => (e.name === env ? saved : e)) } : w));
      setVars(null);
      setVarsMsg("Saved. Secret values are in the Keychain.");
    } catch (e) {
      setVarsMsg(message(e));
    }
  }

  async function saveFields() {
    try {
      const f = await redactFieldsSet(fields);
      setFields(f);
      setVarsMsg(`Hidden fields saved (${f.length}).`);
    } catch (e) {
      setVarsMsg(message(e));
    }
  }

  async function findInCaptures(cid: string) {
    if (!investigation) return;
    try {
      setCorr(await correlateRequest(investigation.investigation.id, cid, null));
    } catch (e) {
      setError(message(e));
    }
  }

  function setRow(i: number, patch: Partial<VarRow>) {
    setVars(rows.map((r, k) => (k === i ? { ...r, ...patch } : r)));
  }

  const nonIdempotent = draft.method === "POST" || draft.method === "PATCH";

  return (
    <div className="page http-page">
      <header className="toolbar">
        <h1 className="toolbar-title">HTTP requests</h1>
        <label className="pick">
          <span>Environment</span>
          <select
            value={env}
            onChange={(e) => {
              setEnv(e.target.value as Env);
              setVars(null);
              setVarsMsg(null);
            }}
          >
            <option value="local">Local</option>
            <option value="staging">Staging</option>
          </select>
        </label>
        <button type="button" className="btn-secondary" onClick={() => pick(null)}>
          New request
        </button>
      </header>
      {loadError && (
        <p className="note-msg note-msg-error" role="alert">
          {loadError}
        </p>
      )}
      <div className="http-layout">
        <div className="http-side">
          <nav className="http-list" aria-label="Saved requests">
            <h2 className="pane-title" aria-hidden="true">
              Saved requests
            </h2>
            {ws?.requests.length === 0 && (
              <p className="muted small">
                No saved request yet. Fill in the form and press Send; it is saved for next time.{" "}
                <button type="button" className="btn-link small" onClick={() => document.querySelector<HTMLInputElement>(".http-main input")?.focus()}>
                  Start a request
                </button>
              </p>
            )}
            <ul>
              {ws?.requests.map((r) => (
                <li key={r.id}>
                  <button type="button" className={`http-item${r.id === selected ? " is-selected" : ""}`} onClick={() => pick(r)}>
                    <span className={`mono http-method http-method-${r.method}`}>{r.method}</span> {r.name}
                  </button>
                </li>
              ))}
            </ul>
          </nav>
          <aside className="http-vars" aria-label={`Variables for ${env}`}>
            <h2 className="pane-title">Variables · {env === "local" ? "Local" : "Staging"}</h2>
            {rows.map((r, i) => (
              <div key={i} className="http-var">
                <input className="mono" type="text" aria-label={`Variable ${i + 1} name`} value={r.name} onChange={(e) => setRow(i, { name: e.target.value })} />
                {r.secret ? (
                  <input
                    type="password"
                    aria-label={`Variable ${i + 1} secret value`}
                    placeholder={r.set ? "stored in Keychain" : "not set"}
                    value={r.value}
                    autoComplete="off"
                    onChange={(e) => setRow(i, { value: e.target.value })}
                  />
                ) : (
                  <input className="mono" type="text" aria-label={`Variable ${i + 1} value`} value={r.value} onChange={(e) => setRow(i, { value: e.target.value })} />
                )}
                <label className="check small">
                  <input type="checkbox" checked={r.secret} onChange={(e) => setRow(i, { secret: e.target.checked, value: "", set: false })} />
                  Secret
                </label>
                <button type="button" className="btn-link small" onClick={() => setVars(rows.filter((_, k) => k !== i))}>
                  Remove
                </button>
              </div>
            ))}
            <div className="http-line">
              <button type="button" className="btn-link small" onClick={() => setVars([...rows, { name: "", value: "", secret: false, set: false }])}>
                Add variable
              </button>
              <button type="button" className="btn-secondary small" onClick={() => void saveVars()}>
                Save variables
              </button>
            </div>
            <p className="muted small">Secret values are kept in the macOS Keychain, never in Branch Desk’s files, and are hidden wherever they show up.</p>
            <div className="pick http-fields">
              <span aria-hidden="true">Also hide these fields</span>
              <TagInput
                label="Also hide these fields"
                placeholder="e.g. ssn, card_number"
                help="Press Enter to add a field name. Its value is shown as [REDACTED]."
                tags={fields}
                onChange={setFields}
                check={fieldNameProblem}
              />
            </div>
            <button type="button" className="btn-secondary small" onClick={() => void saveFields()}>
              Save hidden fields
            </button>
            {varsMsg && (
              <p className="small" role="status">
                {varsMsg}
              </p>
            )}
          </aside>
        </div>

        <section className="http-main" aria-label="Request">
          <div className="http-request">
            <div className="http-line">
              <label className="pick">
                <span>Name</span>
                <input type="text" value={draft.name} onChange={(e) => edit({ name: e.target.value })} />
              </label>
            </div>
            <div className="http-line">
              <select aria-label="Method" value={draft.method} onChange={(e) => edit({ method: e.target.value as HttpRequestDraft["method"] })}>
                {METHODS.map((m) => (
                  <option key={m}>{m}</option>
                ))}
              </select>
              <input
                className="mono http-url"
                type="text"
                aria-label="URL"
                spellCheck={false}
                value={draft.url}
                onChange={(e) => edit({ url: e.target.value })}
              />
              {sendId ? (
                <button type="button" className="btn-secondary" onClick={() => void httpCancel(sendId)}>
                  Cancel
                </button>
              ) : (
                <button type="button" className="btn-primary" onClick={() => void send(false)}>
                  Send
                </button>
              )}
            </div>
            <p className="muted small">
              Use <span className="mono">{"{{name}}"}</span> for variables. Each send gets a new id in the{" "}
              <span className="mono">{draft.request_id_header}</span> header. Sent once: no retries, redirects not followed.
              {nonIdempotent && " Sending a POST or PATCH again asks first."}
            </p>
            <fieldset className="http-headers">
              <legend className="small muted">Headers</legend>
              {draft.headers.map((h, i) => (
                <div key={i} className="http-line">
                  <input
                    className="mono"
                    type="text"
                    aria-label={`Header ${i + 1} name`}
                    value={h.name}
                    onChange={(e) => edit({ headers: draft.headers.map((x, k) => (k === i ? { ...x, name: e.target.value } : x)) })}
                  />
                  <input
                    className="mono http-grow"
                    type="text"
                    aria-label={`Header ${i + 1} value`}
                    value={h.value}
                    onChange={(e) => edit({ headers: draft.headers.map((x, k) => (k === i ? { ...x, value: e.target.value } : x)) })}
                  />
                  <button type="button" className="btn-link small" onClick={() => edit({ headers: draft.headers.filter((_, k) => k !== i) })}>
                    Remove
                  </button>
                </div>
              ))}
              <button type="button" className="btn-link small" onClick={() => edit({ headers: [...draft.headers, { name: "", value: "" }] })}>
                Add header
              </button>
            </fieldset>
            {draft.method !== "GET" && draft.method !== "HEAD" && (
              <label className="pick http-body-edit">
                <span>Body</span>
                <textarea className="mono" rows={5} spellCheck={false} value={draft.body} onChange={(e) => edit({ body: e.target.value })} />
              </label>
            )}
            <div className="http-line small">
              <label className="pick">
                <span>Timeout (ms)</span>
                <input
                  type="number"
                  min={1}
                  max={300000}
                  value={draft.timeout_ms}
                  onChange={(e) => edit({ timeout_ms: Number(e.target.value) })}
                />
              </label>
              <label className="pick">
                <span>Request id header</span>
                <input type="text" value={draft.request_id_header} onChange={(e) => edit({ request_id_header: e.target.value })} />
              </label>
              <button type="button" className="btn-secondary small" disabled={!dirty} onClick={() => void save()}>
                {dirty ? "Save request" : "Saved"}
              </button>
              {selected && (
                <button type="button" className="btn-link small" onClick={() => void remove()}>
                  Delete
                </button>
              )}
            </div>

            {error && (
              <p className="note-msg note-msg-error" role="alert">
                {error}
              </p>
            )}
            {confirm && (
              <div className="http-confirm" role="alert">
                <p className="warn small">{confirm}</p>
                <button type="button" className="btn-primary small" onClick={() => void send(true)}>
                  Send again anyway
                </button>
                <button type="button" className="btn-secondary small" onClick={() => setConfirm(null)}>
                  Don’t send
                </button>
              </div>
            )}
            {sendId && <p className="small muted">Sending… </p>}
          </div>
          <div className="http-below">
            <div className="http-response-area">
              {!result && (
                <div className="empty-inline">
                  <EmptyArt name="http" small />
                  <p className="faint http-nothing">Nothing sent yet for this request.</p>
                  <p className="faint small">Press Send: the response, its timing and headers show here.</p>
                </div>
              )}

              {result && (
                <section className="http-result" aria-label="Response">
                  <p className="live-state">
                    <strong className={result.outcome !== "response" || (result.status ?? 0) >= 400 ? "warn" : undefined}>{outcomeText(result)}</strong>
                    <span className="muted small mono">{result.url}</span>
                  </p>
                  {result.data.error && <p className="warn small">{result.data.error}</p>}
                  <p className="small">
                    Request id <span className="mono">{result.correlation_id}</span>{" "}
                    {investigation && (
                      <button type="button" className="btn-link small" onClick={() => void findInCaptures(result.correlation_id)}>
                        Find in captures
                      </button>
                    )}
                  </p>
                  {result.data.response && (
                    <>
                      <details className="small">
                        <summary>Response headers ({result.data.response.headers.length})</summary>
                        <ul className="mono http-headers-list">
                          {result.data.response.headers.map((h, i) => (
                            <li key={i}>
                              {h.name}: {h.value}
                            </li>
                          ))}
                        </ul>
                      </details>
                      {result.data.response.truncated && (
                        <p className="small muted">Only the first {Math.round(result.data.response.bytes_read / 1024)} KB of the body was read.</p>
                      )}
                      <BodyView body={result.data.response.body} />
                    </>
                  )}
                </section>
              )}
              {corr && investigation && (
                <CorrelationPanel
                  investigationId={investigation.investigation.id}
                  correlation={corr}
                  anchor={null}
                  onClose={() => setCorr(null)}
                  onPinned={onPinned}
                  onNoteSaved={onNoteSaved}
                />
              )}
            </div>
            {history.length > 0 && (
              <section className="http-history" aria-label="Sent before">
                <h2 className="pane-title">Sent before</h2>
                <ul>
                  {history.map((x) => (
                    <li key={x.id} className="small">
                      <button type="button" className="btn-link small" onClick={() => setResult(x)}>
                        {clock(x.sent_at)} · {x.env} · {outcomeText(x)}
                      </button>{" "}
                      <span className="mono muted">{x.correlation_id}</span>
                    </li>
                  ))}
                </ul>
              </section>
            )}
          </div>
        </section>

      </div>
    </div>
  );
}
