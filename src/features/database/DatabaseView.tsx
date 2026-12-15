import { useEffect, useState } from "react";
import {
  dbCancel,
  dbChooseSqlite,
  dbDeleteProfile,
  dbDeleteQuery,
  dbRequestIds,
  dbRun,
  dbSaveProfile,
  dbSaveQuery,
  dbTest,
  dbWorkspace,
  isCommandError,
  pinDbRows,
} from "../../ipc/contract";
import type {
  DbCell,
  DbConfig,
  DbProfile,
  DbRun,
  DbServerInfo,
  DbTable,
  InvestigationDto,
  Note,
  ParamType,
  PinDto,
  QueryDraft,
  SavedQuery,
} from "../../ipc/contract";
import { NoteEditor } from "../notes/NoteEditor";
import "../http/http.css";
import "./database.css";
import { PathText } from "../../ui/PathText";
import { EmptyArt } from "../../ui/illustrations";

interface Props {
  workspaceId: string;
  investigation: InvestigationDto | null;
  onPinned(p: PinDto): void;
  onNoteSaved(n: Note): void;
}

const PARAM_TYPES: ParamType[] = ["text", "int", "bigint", "numeric", "bool", "timestamp", "date", "uuid"];

const NEW_QUERY: QueryDraft = {
  name: "New query",
  sql: "SELECT * FROM transactions WHERE client_ref = :client_ref",
  params: [{ name: "client_ref", type: "text" }],
  row_cap: 500,
  timeout_ms: 10_000,
};

const NEW_PG: DbConfig = { kind: "postgres", host: "127.0.0.1", port: 5432, database: "", user: "", sslmode: "disable" };

function message(e: unknown): string {
  if (isCommandError(e)) return e.message;
  return e instanceof Error ? e.message : String(e);
}

function toDraft(q: SavedQuery): QueryDraft {
  return { name: q.name, sql: q.sql, params: q.params, row_cap: q.row_cap, timeout_ms: q.timeout_ms };
}

function when(ms: number): string {
  return new Date(ms).toLocaleString("en-GB", { hour12: false });
}

/** A typed value: NULL and empty text look different, long values say how long they are. */
export function CellView({ cell }: { cell: DbCell }) {
  switch (cell.kind) {
    case "null":
      return <span className="db-null">NULL</span>;
    case "redacted":
      return <span className="db-redacted">[REDACTED]</span>;
    case "bytes":
      return (
        <span className="mono db-muted">
          0x{cell.value}
          {cell.full_len !== undefined && cell.full_len > 32 ? "…" : ""} ({cell.full_len} bytes)
        </span>
      );
    case "other":
      return (
        <span className="db-muted">
          ({cell.db_type}, {cell.full_len} bytes, not shown)
        </span>
      );
    case "text":
      if (cell.value === "") return <span className="db-empty" title="empty text, not NULL">""</span>;
      break;
    default:
      break;
  }
  const v = cell.value ?? "";
  // in a grid a long value would stretch its row: show the start, the rest on hover
  const short = v.length > GRID_CHARS ? `${v.slice(0, GRID_CHARS)}…` : v;
  const total = cell.full_len ?? (v.length > GRID_CHARS ? v.length : undefined);
  return (
    <span className={`mono db-${cell.kind}`} title={total !== undefined ? v : undefined}>
      {short}
      {total !== undefined && (
        <span className="db-muted">
          {" "}
          ({total.toLocaleString("en-US")} characters{cell.full_len !== undefined ? ", first 4,096 kept" : ""})
        </span>
      )}
    </span>
  );
}

/** Characters of a value shown inside a grid cell. */
const GRID_CHARS = 120;

export function DatabaseView({ workspaceId, investigation, onPinned, onNoteSaved }: Props) {
  const [profiles, setProfiles] = useState<DbProfile[]>([]);
  const [queries, setQueries] = useState<SavedQuery[]>([]);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [profileId, setProfileId] = useState<string | null>(null);
  const [editing, setEditing] = useState<{ id: string | null; name: string; env: "local" | "staging"; config: DbConfig; password: string } | null>(null);
  const [tested, setTested] = useState<{ id: string; info: DbServerInfo; tables: DbTable[] } | null>(null);
  const [queryId, setQueryId] = useState<string | null>(null);
  const [draft, setDraft] = useState<QueryDraft>(NEW_QUERY);
  const [dirty, setDirty] = useState(true);
  const [values, setValues] = useState<string[]>([""]);
  const [requestIds, setRequestIds] = useState<string[]>([]);
  const [running, setRunning] = useState<string | null>(null);
  const [run, setRun] = useState<DbRun | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [rows, setRows] = useState<Set<number>>(new Set());
  const [cols, setCols] = useState<Set<number>>(new Set());
  const [pinned, setPinned] = useState<{ title: string; note: Note | null } | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let live = true;
    dbWorkspace(workspaceId).then(
      (w) => {
        if (!live) return;
        setProfiles(w.profiles);
        setQueries(w.queries);
        setProfileId(w.profiles[0]?.id ?? null);
        const q = w.queries[0];
        if (q) {
          setQueryId(q.id);
          setDraft(toDraft(q));
          setValues(q.params.map(() => ""));
          setDirty(false);
        }
      },
      (e: unknown) => live && setLoadError(message(e)),
    );
    return () => {
      live = false;
    };
  }, [workspaceId]);

  const invId = investigation?.investigation.id ?? null;
  useEffect(() => {
    if (!invId) return;
    let live = true;
    dbRequestIds(invId).then(
      (ids) => live && setRequestIds(ids),
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [invId]);

  const profile = profiles.find((p) => p.id === profileId) ?? null;

  function upsertProfile(p: DbProfile) {
    setProfiles((cur) => (cur.some((x) => x.id === p.id) ? cur.map((x) => (x.id === p.id ? p : x)) : [...cur, p]));
    setProfileId(p.id);
  }

  async function saveProfile() {
    if (!editing) return;
    setBusy(true);
    setError(null);
    try {
      const p = await dbSaveProfile(workspaceId, {
        id: editing.id,
        name: editing.name,
        env: editing.env,
        config: editing.config,
        password: editing.password === "" ? null : editing.password,
      });
      upsertProfile(p);
      setEditing(null);
    } catch (e) {
      setError(message(e));
    } finally {
      setBusy(false);
    }
  }

  async function addSqlite() {
    setError(null);
    try {
      const p = await dbChooseSqlite(workspaceId, "local");
      if (p) upsertProfile(p);
    } catch (e) {
      setError(message(e));
    }
  }

  async function test() {
    if (!profile) return;
    setBusy(true);
    setError(null);
    setTested(null);
    try {
      const t = await dbTest(profile.id);
      setTested({ id: profile.id, ...t });
    } catch (e) {
      setError(message(e));
    } finally {
      setBusy(false);
    }
  }

  async function removeProfile() {
    if (!profile) return;
    try {
      await dbDeleteProfile(profile.id);
      setProfiles((cur) => cur.filter((p) => p.id !== profile.id));
      setProfileId(null);
    } catch (e) {
      setError(message(e));
    }
  }

  function editDraft(patch: Partial<QueryDraft>) {
    setDraft((d) => {
      const next = { ...d, ...patch };
      if (patch.params) setValues((v) => patch.params?.map((_, i) => v[i] ?? "") ?? v);
      return next;
    });
    setDirty(true);
  }

  async function saveQuery(): Promise<string | null> {
    setError(null);
    try {
      const q = await dbSaveQuery(workspaceId, queryId, draft);
      setQueries((cur) => (cur.some((x) => x.id === q.id) ? cur.map((x) => (x.id === q.id ? q : x)) : [...cur, q]));
      setQueryId(q.id);
      setDirty(false);
      return q.id;
    } catch (e) {
      setError(message(e));
      return null;
    }
  }

  async function runQuery() {
    if (!profile) return;
    const id = dirty || !queryId ? await saveQuery() : queryId;
    if (!id) return;
    const token = `run-${Date.now()}-${Math.random().toString(36).slice(2)}`;
    setRunning(token);
    setError(null);
    setRun(null);
    setPinned(null);
    setRows(new Set());
    setCols(new Set());
    try {
      const r = await dbRun(token, profile.id, id, values);
      setRun(r);
      setCols(new Set(r.result.columns.map((_, i) => i)));
    } catch (e) {
      setError(message(e));
    } finally {
      setRunning(null);
    }
  }

  async function pin() {
    if (!run || !invId) return;
    setError(null);
    try {
      const p = await pinDbRows(invId, run.token, [...rows].sort((a, b) => a - b), [...cols].sort((a, b) => a - b), "");
      setPinned({ title: p.evidence.title, note: p.note });
      onPinned(p);
    } catch (e) {
      setError(message(e));
    }
  }

  function toggle(set: Set<number>, i: number, update: (s: Set<number>) => void) {
    const next = new Set(set);
    if (next.has(i)) next.delete(i);
    else next.add(i);
    update(next);
  }

  const pgEdit = editing?.config.kind === "postgres" ? editing.config : null;

  return (
    <div className="page http-page db-page">
      <header className="toolbar">
        <h1 className="toolbar-title">Databases</h1>
        <span className="faint small db-readonly">Read only. A query runs only when you press Run.</span>
        <button type="button" className="btn-secondary" onClick={() => setEditing({ id: null, name: "Ledger (local)", env: "local", config: NEW_PG, password: "" })}>
          Add PostgreSQL
        </button>
        <button type="button" className="btn-secondary" onClick={() => void addSqlite()}>
          Add SQLite file…
        </button>
      </header>
      {loadError && (
        <p className="note-msg note-msg-error" role="alert">
          {loadError}
        </p>
      )}
      <div className="http-layout db-layout">
        <nav className="http-list" aria-label="Connections and queries">
          <h2 className="small muted">Connections</h2>
          {profiles.length === 0 && (
            <p className="muted small">
              None yet. Your databases are only read, never changed.{" "}
              <button type="button" className="btn-link small" onClick={() => void addSqlite()}>
                Add an SQLite file
              </button>
            </p>
          )}
          <ul>
            {profiles.map((p) => (
              <li key={p.id}>
                <button
                  type="button"
                  className={`http-item${p.id === profileId ? " is-selected" : ""}`}
                  onClick={() => {
                    setProfileId(p.id);
                    setTested(null);
                  }}
                >
                  <span className="mono http-method">{p.config.kind === "postgres" ? "PG" : "SQLite"}</span> {p.name}{" "}
                  <span className="muted small">{p.env}</span>
                </button>
              </li>
            ))}
          </ul>
          <h2 className="small muted">Saved queries</h2>
          <ul>
            {queries.map((q) => (
              <li key={q.id}>
                <button
                  type="button"
                  className={`http-item${q.id === queryId ? " is-selected" : ""}`}
                  onClick={() => {
                    setQueryId(q.id);
                    setDraft(toDraft(q));
                    setValues(q.params.map(() => ""));
                    setDirty(false);
                    setRun(null);
                  }}
                >
                  {q.name}
                </button>
              </li>
            ))}
            <li>
              <button
                type="button"
                className="btn-link small"
                onClick={() => {
                  setQueryId(null);
                  setDraft(NEW_QUERY);
                  setValues([""]);
                  setDirty(true);
                  setRun(null);
                }}
              >
                New query
              </button>
            </li>
          </ul>
        </nav>

        <section className="http-main" aria-label="Query">
          {editing && (
            <section className="db-profile-edit" aria-label="Connection">
              <div className="http-line">
                <label className="pick">
                  <span>Name</span>
                  <input type="text" value={editing.name} onChange={(e) => setEditing({ ...editing, name: e.target.value })} />
                </label>
                <label className="pick">
                  <span>Environment</span>
                  <select value={editing.env} onChange={(e) => setEditing({ ...editing, env: e.target.value as "local" | "staging" })}>
                    <option value="local">Local</option>
                    <option value="staging">Staging</option>
                  </select>
                </label>
              </div>
              {pgEdit && (
                <>
                  <div className="http-line">
                    {(["host", "database", "user"] as const).map((k) => (
                      <label key={k} className="pick">
                        <span>{k[0]?.toUpperCase() + k.slice(1)}</span>
                        <input type="text" spellCheck={false} value={pgEdit[k]} onChange={(e) => setEditing({ ...editing, config: { ...pgEdit, [k]: e.target.value } })} />
                      </label>
                    ))}
                    <label className="pick">
                      <span>Port</span>
                      <input type="number" value={pgEdit.port} onChange={(e) => setEditing({ ...editing, config: { ...pgEdit, port: Number(e.target.value) } })} />
                    </label>
                    <label className="pick">
                      <span>TLS</span>
                      <select value={pgEdit.sslmode} onChange={(e) => setEditing({ ...editing, config: { ...pgEdit, sslmode: e.target.value as "disable" | "verify-full" } })}>
                        <option value="disable">Off (this Mac only)</option>
                        <option value="verify-full">Verify certificate</option>
                      </select>
                    </label>
                    <label className="pick">
                      <span>Password</span>
                      <input
                        type="password"
                        autoComplete="off"
                        placeholder={editing.id && profile?.has_password ? "stored in Keychain" : "not set"}
                        value={editing.password}
                        onChange={(e) => setEditing({ ...editing, password: e.target.value })}
                      />
                    </label>
                  </div>
                  <p className="muted small">
                    Use a role that can only read (not a superuser). Every query runs in a read-only transaction with a time limit and a
                    row limit, and is rolled back.
                  </p>
                </>
              )}
              <div className="http-line">
                <button type="button" className="btn-primary small" disabled={busy} onClick={() => void saveProfile()}>
                  Save connection
                </button>
                <button type="button" className="btn-secondary small" onClick={() => setEditing(null)}>
                  Cancel
                </button>
              </div>
            </section>
          )}

          {profile && !editing && (
            <section className="db-profile" aria-label="Connection details">
              <p className="small">
                <strong>{profile.name}</strong> · {profile.env} ·{" "}
                {profile.config.kind === "postgres" ? (
                  <span className="mono">{`${profile.config.user}@${profile.config.host}:${profile.config.port}/${profile.config.database}`}</span>
                ) : (
                  <>
                    <PathText path={profile.config.path} /> <span className="mono">(read only)</span>
                  </>
                )}{" "}
                {profile.config.kind === "postgres" && <span className="muted">{profile.has_password ? "password in Keychain" : "no password"}</span>}
              </p>
              <div className="http-line">
                <button type="button" className="btn-secondary small" disabled={busy} onClick={() => void test()}>
                  {busy ? "Testing…" : "Test connection"}
                </button>
                <button
                  type="button"
                  className="btn-secondary small"
                  onClick={() => setEditing({ id: profile.id, name: profile.name, env: profile.env, config: profile.config, password: "" })}
                >
                  Edit
                </button>
                <button type="button" className="btn-link small" onClick={() => void removeProfile()}>
                  Remove
                </button>
              </div>
              {tested?.id === profile.id && (
                <div className="db-tested small" role="status">
                  <p>
                    Connected: {tested.info.version}
                    {tested.info.user && ` as ${tested.info.user}`}
                    {tested.info.database && ` to ${tested.info.database}`}.
                  </p>
                  {tested.info.warnings.map((w) => (
                    <p key={w} className="warn">
                      {w}
                    </p>
                  ))}
                  <details open>
                    <summary>Tables ({tested.tables.length})</summary>
                    <ul className="db-schema">
                      {tested.tables.map((t) => (
                        <li key={`${t.schema ?? ""}.${t.name}`}>
                          <details>
                            <summary className="mono">{t.schema && t.schema !== "public" ? `${t.schema}.${t.name}` : t.name}</summary>
                            <ul>
                              {t.columns.map(([c, ty]) => (
                                <li key={c} className="mono">
                                  {c} <span className="muted">{ty}</span>
                                </li>
                              ))}
                            </ul>
                          </details>
                        </li>
                      ))}
                    </ul>
                  </details>
                </div>
              )}
            </section>
          )}

          <section className="db-query" aria-label="Saved query">
            <div className="http-line">
              <label className="pick">
                <span>Query name</span>
                <input type="text" value={draft.name} onChange={(e) => editDraft({ name: e.target.value })} />
              </label>
              <button type="button" className="btn-secondary small" disabled={!dirty} onClick={() => void saveQuery()}>
                {dirty ? "Save query" : "Saved"}
              </button>
              {queryId && (
                <button
                  type="button"
                  className="btn-link small"
                  onClick={() => {
                    void dbDeleteQuery(queryId).then(() => {
                      setQueries((cur) => cur.filter((q) => q.id !== queryId));
                      setQueryId(null);
                      setDraft(NEW_QUERY);
                      setDirty(true);
                    });
                  }}
                >
                  Delete
                </button>
              )}
            </div>
            <label className="pick http-body-edit">
              <span>SQL (one statement; parameters as :name)</span>
              <textarea className="mono" rows={5} spellCheck={false} value={draft.sql} onChange={(e) => editDraft({ sql: e.target.value })} />
            </label>
            <fieldset className="http-headers">
              <legend className="small muted">Parameters (always sent separately, never pasted into the SQL)</legend>
              {draft.params.map((p, i) => (
                <div key={i} className="http-line">
                  <span className="mono">:</span>
                  <input
                    className="mono"
                    type="text"
                    aria-label={`Parameter ${i + 1} name`}
                    value={p.name}
                    onChange={(e) => editDraft({ params: draft.params.map((x, k) => (k === i ? { ...x, name: e.target.value } : x)) })}
                  />
                  <select
                    aria-label={`Parameter ${i + 1} type`}
                    value={p.type}
                    onChange={(e) => editDraft({ params: draft.params.map((x, k) => (k === i ? { ...x, type: e.target.value as ParamType } : x)) })}
                  >
                    {PARAM_TYPES.map((t) => (
                      <option key={t}>{t}</option>
                    ))}
                  </select>
                  <input
                    className="mono http-grow"
                    type="text"
                    aria-label={`Value of :${p.name}`}
                    placeholder="value"
                    value={values[i] ?? ""}
                    onChange={(e) => setValues(values.map((v, k) => (k === i ? e.target.value : v)))}
                  />
                  {requestIds.length > 0 && (
                    <select
                      aria-label={`Fill :${p.name} from a request id`}
                      value=""
                      onChange={(e) => e.target.value && setValues(values.map((v, k) => (k === i ? e.target.value : v)))}
                    >
                      <option value="">Use a request id…</option>
                      {requestIds.map((r) => (
                        <option key={r} value={r}>
                          {r}
                        </option>
                      ))}
                    </select>
                  )}
                  <button type="button" className="btn-link small" onClick={() => editDraft({ params: draft.params.filter((_, k) => k !== i) })}>
                    Remove
                  </button>
                </div>
              ))}
              <button type="button" className="btn-link small" onClick={() => editDraft({ params: [...draft.params, { name: `p${draft.params.length + 1}`, type: "text" }] })}>
                Add parameter
              </button>
            </fieldset>
            <div className="http-line small">
              <label className="pick">
                <span>Row limit</span>
                <input type="number" min={1} max={10000} value={draft.row_cap} onChange={(e) => editDraft({ row_cap: Number(e.target.value) })} />
              </label>
              <label className="pick">
                <span>Timeout (ms)</span>
                <input type="number" min={100} max={300000} value={draft.timeout_ms} onChange={(e) => editDraft({ timeout_ms: Number(e.target.value) })} />
              </label>
              {running ? (
                <button type="button" className="btn-secondary" onClick={() => void dbCancel(running)}>
                  Cancel
                </button>
              ) : (
                <button type="button" className="btn-primary" disabled={!profile} onClick={() => void runQuery()}>
                  {profile ? `Run on ${profile.name}` : "Choose a connection to run"}
                </button>
              )}
            </div>
          </section>

          {error && (
            <p className="note-msg note-msg-error" role="alert">
              {error}
            </p>
          )}
          {running && <p className="small muted">Running…</p>}
          {!run && !running && !error && (
            <div className="empty-inline">
              <EmptyArt name="db" small />
              <h2>{profile ? "Rows show here after Run" : "Add a database to query"}</h2>
              <p className="muted small">
                {profile
                  ? "Nothing runs until you press Run. The session is read only and stops at the row limit."
                  : "Add a PostgreSQL connection or an SQLite file. Branch Desk only reads it, never changes it."}
              </p>
            </div>
          )}

          {run && (
            <section className="db-result" aria-label="Result">
              <p className="small">
                <strong>
                  {run.result.rows.length} {run.result.rows.length === 1 ? "row" : "rows"}
                </strong>{" "}
                from {run.profile_name} ({run.env}), {when(run.executed_at)}, {run.result.elapsed_ms} ms
                {run.result.truncated && <span className="warn"> · stopped at the row limit ({run.result.row_cap}); there are more</span>}
              </p>
              <div className="db-grid-wrap">
                <table className="db-grid">
                  <thead>
                    <tr>
                      <th />
                      {run.result.columns.map((c, i) => (
                        <th key={i} scope="col">
                          <label>
                            <input type="checkbox" aria-label={`Column ${c.name}`} checked={cols.has(i)} onChange={() => toggle(cols, i, setCols)} />{" "}
                            <span className="mono">{c.name}</span>
                          </label>
                          <span className="muted db-type">
                            {c.db_type}
                            {c.hidden && " · hidden"}
                          </span>
                        </th>
                      ))}
                    </tr>
                  </thead>
                  <tbody>
                    {run.result.rows.map((r, i) => (
                      <tr key={i} className={rows.has(i) ? "is-selected" : undefined}>
                        <td>
                          <input type="checkbox" aria-label={`Row ${i + 1}`} checked={rows.has(i)} onChange={() => toggle(rows, i, setRows)} />
                        </td>
                        {r.map((cell, k) => (
                          <td key={k}>
                            <CellView cell={cell} />
                          </td>
                        ))}
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
              <div className="http-line">
                {pinned ? (
                  <span className="small" role="status">
                    Pinned: {pinned.title}
                  </span>
                ) : (
                  <button type="button" className="btn-secondary small" disabled={!invId || rows.size === 0 || cols.size === 0} onClick={() => void pin()}>
                    {rows.size === 0 ? "Select rows to pin" : `Pin ${rows.size} ${rows.size === 1 ? "row" : "rows"} × ${cols.size} columns`}
                  </button>
                )}
              </div>
              {pinned?.note && <NoteEditor note={pinned.note} onSaved={onNoteSaved} autoFocus />}
            </section>
          )}
        </section>
      </div>
    </div>
  );
}
