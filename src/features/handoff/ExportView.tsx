import { useEffect, useState } from "react";
import {
  exportCatalog,
  exportGet,
  exportPreview,
  exportSave,
  isCommandError,
  playbookList,
  type EvidenceChoice,
  type ExportCatalog,
  type ExportOptions,
  type ExportPreview,
  type ExportSummary,
  type InvestigationDto,
  type Playbook,
  type Retest,
} from "../../ipc/contract";
import "../http/http.css";
import "./handoff.css";
import { VerdictBadge } from "./RetestView";
import { goToView } from "../shell/navigate";

interface Props {
  investigation: InvestigationDto;
}

function message(e: unknown): string {
  return isCommandError(e) ? e.message : e instanceof Error ? e.message : String(e);
}

/** Choose what goes into a Markdown handoff, read the exact text, save it with the save panel. */
export function ExportView({ investigation }: Props) {
  const invId = investigation.investigation.id;
  const [catalog, setCatalog] = useState<ExportCatalog | null>(null);
  const [playbooks, setPlaybooks] = useState<Playbook[]>([]);
  const [retests, setRetests] = useState<Retest[]>([]);
  const [opts, setOpts] = useState<ExportOptions | null>(null);
  const [questionsText, setQuestionsText] = useState("");
  const [shownPreview, setShownPreview] = useState<{ key: string; preview: ExportPreview | null; error: string | null } | null>(null);
  const [status, setStatus] = useState<{ ok?: string; error?: string } | null>(null);
  const [exports, setExports] = useState<ExportSummary[]>([]);
  const [opened, setOpened] = useState<{ id: string; markdown: string } | null>(null);
  const [saving, setSaving] = useState(false);
  const [version, setVersion] = useState(0);

  useEffect(() => {
    let live = true;
    Promise.all([exportCatalog(invId), playbookList(invId)]).then(
      ([c, p]) => {
        if (!live) return;
        setCatalog(c);
        setExports(c.exports);
        setPlaybooks(p.playbooks);
        setRetests(p.retests);
        setQuestionsText(c.questions.join("\n"));
        setOpts({
          title: c.title,
          summary: null,
          build: true,
          playbook_id: p.playbooks[0]?.id ?? null,
          // the latest failing retest says most to QA; else the latest one
          retest_id: (p.retests.find((r) => r.verdict === "fail") ?? p.retests[0])?.id ?? null,
          evidence: c.evidence.map((e) => ({ id: e.id, fields: null, notes: true })),
          loose_notes: false,
          questions: c.questions,
        });
      },
      (e: unknown) => live && setStatus({ error: message(e) }),
    );
    return () => {
      live = false;
    };
  }, [invId]);

  // the preview follows every choice (debounced); saving writes exactly the shown text
  const wanted = opts ? JSON.stringify([opts, version]) : "";
  useEffect(() => {
    if (!opts) return;
    let live = true;
    const t = window.setTimeout(() => {
      exportPreview(invId, opts).then(
        (p) => live && setShownPreview({ key: wanted, preview: p, error: null }),
        (e: unknown) => live && setShownPreview({ key: wanted, preview: null, error: message(e) }),
      );
    }, 250);
    return () => {
      live = false;
      window.clearTimeout(t);
    };
  }, [invId, opts, wanted]);
  const previewing = !!opts && shownPreview?.key !== wanted;
  const preview = previewing ? null : (shownPreview?.preview ?? null);
  const previewError = previewing ? null : (shownPreview?.error ?? null);

  function set(patch: Partial<ExportOptions>) {
    setStatus(null);
    setOpts((o) => (o ? { ...o, ...patch } : o));
  }

  function choice(id: string): EvidenceChoice | undefined {
    return opts?.evidence.find((c) => c.id === id);
  }

  function setChoice(id: string, next: EvidenceChoice | null) {
    if (!opts || !catalog) return;
    // keep the catalog's order
    const map = new Map(opts.evidence.map((c) => [c.id, c]));
    if (next) map.set(id, next);
    else map.delete(id);
    set({ evidence: catalog.evidence.flatMap((e) => map.get(e.id) ?? []) });
  }

  function toggleField(id: string, all: string[], field: string) {
    const c = choice(id);
    if (!c) return;
    const cur = c.fields ?? all;
    const next = cur.includes(field) ? cur.filter((f) => f !== field) : all.filter((f) => f === field || cur.includes(f));
    setChoice(id, { ...c, fields: next.length === all.length ? null : next });
  }

  async function save() {
    if (!opts || !preview) return;
    setSaving(true);
    setStatus(null);
    try {
      const r = await exportSave(invId, opts, { exported_at: preview.exported_at, sha256: preview.sha256 });
      if (!r) {
        setStatus({ ok: "Not saved: the save panel was closed. Nothing was written." });
      } else {
        setExports((cur) => [r.export, ...cur]);
        setStatus({ ok: `Saved ${r.export.file_name} to ${r.path}. This text is kept as written; later note edits do not change it.` });
      }
    } catch (e) {
      if (isCommandError(e) && e.code === "preview_outdated") {
        setStatus({ error: `${e.message}` });
        setVersion((v) => v + 1);
      } else {
        setStatus({ error: message(e) });
      }
    } finally {
      setSaving(false);
    }
  }

  async function open(id: string) {
    if (opened?.id === id) {
      setOpened(null);
      return;
    }
    try {
      const r = await exportGet(id);
      setOpened({ id, markdown: r.markdown });
    } catch (e) {
      setStatus({ error: message(e) });
    }
  }

  if (!catalog || !opts) {
    return (
      <div className="page http-page handoff-page">
        <header className="toolbar">
          <h1 className="toolbar-title">Export</h1>
        </header>
        {status?.error ? (
          <p className="note-msg note-msg-error" role="alert">
            {status.error}
          </p>
        ) : (
          <p className="muted handoff-pad">Loading…</p>
        )}
      </div>
    );
  }

  const shownRetests = retests.filter((r) => !opts.playbook_id || r.playbook_id === opts.playbook_id);

  return (
    <div className="page http-page handoff-page">
      <header className="toolbar">
        <h1 className="toolbar-title">Export</h1>
        <button type="button" className="btn-primary" disabled={!preview || previewing || saving} onClick={() => void save()}>
          {saving ? "Saving…" : "Save as Markdown…"}
        </button>
      </header>
      <div className="handoff-body">
      {status?.error && (
        <p className="note-msg note-msg-error" role="alert">
          {status.error}
        </p>
      )}
      {previewError && (
        <p className="note-msg note-msg-error" role="alert">
          {previewError}
        </p>
      )}
      {status?.ok && (
        <p className="note-msg" role="status">
          {status.ok}
        </p>
      )}
      <div className="export-layout">
        <section className="export-options" aria-label="What to include">
          <label className="pick">
            <span>Title</span>
            <input value={opts.title} onChange={(e) => set({ title: e.target.value })} />
          </label>
          <label className="pick">
            <span>Summary</span>
            <textarea rows={3} value={opts.summary ?? ""} placeholder="What happens, on which build, and how often." onChange={(e) => set({ summary: e.target.value.trim() ? e.target.value : null })} />
          </label>
          <label className="small">
            <input type="checkbox" checked={opts.build} onChange={(e) => set({ build: e.target.checked })} /> Build, commit and runs
          </label>
          <label className="pick">
            <span>Steps to reproduce from</span>
            <select value={opts.playbook_id ?? ""} onChange={(e) => set({ playbook_id: e.target.value || null, retest_id: null })}>
              <option value="">No playbook</option>
              {playbooks.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.name}
                </option>
              ))}
            </select>
          </label>
          <label className="pick">
            <span>Expected and actual from</span>
            <select value={opts.retest_id ?? ""} onChange={(e) => set({ retest_id: e.target.value || null })}>
              <option value="">The chosen compare rows</option>
              {shownRetests.map((r) => (
                <option key={r.id} value={r.id}>
                  Retest of {r.run_label}: {r.verdict} ({new Date(r.created_at).toLocaleString()})
                </option>
              ))}
            </select>
          </label>
          {opts.retest_id && (() => {
            const r = retests.find((x) => x.id === opts.retest_id);
            return r ? (
              <p className="small">
                <VerdictBadge v={r.verdict} /> <span className="muted">{r.result.summary}</span>
              </p>
            ) : null;
          })()}

          <h2 className="small">Pinned evidence</h2>
          {catalog.evidence.length === 0 && (
            <p className="muted small">
              Nothing pinned yet. Pin a row in Compare, lines in Live or rows in Databases.{" "}
              <button type="button" className="btn-link small" onClick={() => goToView("compare")}>
                Go to Compare
              </button>
            </p>
          )}
          <ul className="export-evidence">
            {catalog.evidence.map((e) => {
              const c = choice(e.id);
              return (
                <li key={e.id}>
                  <label>
                    <input type="checkbox" checked={!!c} onChange={(ev) => setChoice(e.id, ev.target.checked ? { id: e.id, fields: null, notes: true } : null)} /> {e.title}{" "}
                    <span className="muted small mono">{e.kind}</span>
                  </label>
                  {c && (
                    <div className="export-fields">
                      {e.notes > 0 && (
                        <label className="small">
                          <input type="checkbox" checked={c.notes} onChange={(ev) => setChoice(e.id, { ...c, notes: ev.target.checked })} /> {e.notes === 1 ? "Its note" : `Its ${e.notes} notes`}
                        </label>
                      )}
                      {e.fields.length > 0 && (
                        <fieldset>
                          <legend className="small muted">{e.kind === "db_rows" ? "Columns" : "Fields"}</legend>
                          {e.fields.map((f) => (
                            <label key={f} className="small mono">
                              <input type="checkbox" checked={(c.fields ?? e.fields).includes(f)} onChange={() => toggleField(e.id, e.fields, f)} /> {f}
                            </label>
                          ))}
                        </fieldset>
                      )}
                    </div>
                  )}
                </li>
              );
            })}
          </ul>
          {catalog.loose_notes > 0 && (
            <label className="small">
              <input type="checkbox" checked={opts.loose_notes} onChange={(e) => set({ loose_notes: e.target.checked })} /> Notes not attached to a pin ({catalog.loose_notes})
            </label>
          )}
          <label className="pick">
            <span>Open questions (one per line)</span>
            <textarea
              rows={4}
              value={questionsText}
              onChange={(e) => {
                setQuestionsText(e.target.value);
                set({ questions: e.target.value.split("\n").map((q) => q.trim()).filter((q) => q.length > 0) });
              }}
            />
          </label>
          <p className="muted small">Secrets, configured redacted fields and values kept in the Keychain are replaced with [REDACTED] in the text. Markdown characters in your text are escaped.</p>

          {exports.length > 0 && (
            <>
              <h2 className="small">Earlier exports</h2>
              <ul className="small export-history">
                {exports.map((x) => (
                  <li key={x.id}>
                    <button type="button" className={`http-item${opened?.id === x.id ? " is-selected" : ""}`} onClick={() => void open(x.id)}>
                      {x.file_name} <span className="muted">· {new Date(x.created_at).toLocaleString()} · {x.bytes} bytes</span>
                    </button>
                  </li>
                ))}
              </ul>
            </>
          )}
        </section>

        <section className="export-preview" aria-label={opened ? "Earlier export" : "Preview"}>
          <p className="small muted export-preview-head">
            <strong>{opened ? "Earlier export" : "Preview"}</strong>{" "}
            {opened
              ? "The text of that export, exactly as it was written."
              : previewing
                ? "Updating the preview…"
                : preview
                  ? `This exact text is what will be saved (${preview.file_name}, ${preview.markdown.length} characters).`
                  : "No preview."}
          </p>
          <pre className="export-text" data-testid="export-preview" tabIndex={0}>
            {opened ? opened.markdown : (shownPreview?.preview?.markdown ?? "")}
          </pre>
        </section>
      </div>
      </div>
    </div>
  );
}
