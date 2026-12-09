import { useEffect, useState } from "react";
import {
  backendChooseCwd,
  backendChooseFile,
  backendChooseService,
  backendDeleteSource,
  backendSources,
  backendUpdateSource,
  isCommandError,
} from "../../ipc/contract";
import type { BackendSource } from "../../ipc/contract";

export interface BackendChoice {
  sourceId: string;
  fromStart: boolean;
}

interface Props {
  workspaceId: string;
  disabled: boolean;
  onChange(choice: BackendChoice | null): void;
}

function message(e: unknown): string {
  if (isCommandError(e)) return e.message;
  return e instanceof Error ? e.message : String(e);
}

/** Saved backend sources: log files to follow and services to run. */
export function BackendPicker({ workspaceId, disabled, onChange }: Props) {
  const [sources, setSources] = useState<BackendSource[] | null>(null);
  const [chosen, setChosen] = useState<string | null>(null);
  const [fromStart, setFromStart] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [editing, setEditing] = useState<{ id: string; name: string; args: string } | null>(null);

  useEffect(() => {
    let live = true;
    backendSources(workspaceId).then(
      (list) => {
        if (!live) return;
        setSources(list);
        if (list.length === 1 && list[0]) {
          setChosen(list[0].id);
          onChange({ sourceId: list[0].id, fromStart: false });
        }
      },
      (e: unknown) => live && setError(message(e)),
    );
    return () => {
      live = false;
    };
  }, [workspaceId, onChange]);

  function choose(id: string | null, start = fromStart) {
    setChosen(id);
    onChange(id ? { sourceId: id, fromStart: start } : null);
  }

  function upsert(src: BackendSource) {
    setSources((cur) => {
      const list = cur ?? [];
      return list.some((s) => s.id === src.id) ? list.map((s) => (s.id === src.id ? src : s)) : [...list, src];
    });
  }

  async function run(f: () => Promise<BackendSource | null>, select: boolean) {
    setError(null);
    try {
      const src = await f();
      if (src) {
        upsert(src);
        if (select) choose(src.id);
      }
    } catch (e) {
      setError(message(e));
    }
  }

  async function saveEdit() {
    if (!editing) return;
    const args = editing.args.split("\n").filter((a) => a.trim() !== "");
    await run(() => backendUpdateSource(editing.id, editing.name, args), false);
    setEditing(null);
  }

  async function remove(id: string) {
    setError(null);
    try {
      await backendDeleteSource(id);
      setSources((cur) => (cur ?? []).filter((s) => s.id !== id));
      if (chosen === id) choose(null);
    } catch (e) {
      setError(message(e));
    }
  }

  const current = sources?.find((s) => s.id === chosen);

  return (
    <section className="backend-picker" aria-label="Backend source">
      <div className="android-adb small">
        <p className="muted">
          Follow a log file your backend writes (JSON lines), or run the backend yourself. Files and programs are chosen with
          the system picker; a service runs only while you capture.
        </p>
        <button type="button" className="btn-secondary small" disabled={disabled} onClick={() => void run(() => backendChooseFile(workspaceId), true)}>
          Add log file…
        </button>
        <button type="button" className="btn-secondary small" disabled={disabled} onClick={() => void run(() => backendChooseService(workspaceId), true)}>
          Add service…
        </button>
      </div>
      {error && (
        <p className="note-msg note-msg-error" role="alert">
          {error}
        </p>
      )}
      {sources && sources.length === 0 && <p className="muted small">No backend source yet.</p>}
      {sources && sources.length > 0 && (
        <fieldset className="android-devices" disabled={disabled}>
          <legend className="small muted">Backend source</legend>
          {sources.map((s) => (
            <label key={s.id} className="android-device">
              <input type="radio" name="backend-source" value={s.id} checked={chosen === s.id} onChange={() => choose(s.id)} />
              <span>
                <strong>{s.name}</strong> <span className="muted">{s.kind === "file" ? "log file" : "service"}</span>
                <span className="android-problem small mono backend-path">
                  {s.kind === "file" ? s.path : [s.path, ...s.args].join(" ")}
                  {s.kind === "service" && s.cwd && ` (in ${s.cwd})`}
                </span>
              </span>
            </label>
          ))}
        </fieldset>
      )}
      {current && !editing && (
        <div className="android-filter">
          {current.kind === "file" ? (
            <label className="check">
              <input
                type="checkbox"
                checked={fromStart}
                disabled={disabled}
                onChange={(e) => {
                  setFromStart(e.target.checked);
                  choose(current.id, e.target.checked);
                }}
              />
              Read what the file already holds
            </label>
          ) : (
            <button type="button" className="btn-secondary small" disabled={disabled} onClick={() => void run(() => backendChooseCwd(current.id), false)}>
              Choose working folder…
            </button>
          )}
          <button
            type="button"
            className="btn-secondary small"
            disabled={disabled}
            onClick={() => setEditing({ id: current.id, name: current.name, args: current.args.join("\n") })}
          >
            {current.kind === "service" ? "Edit name and arguments" : "Rename"}
          </button>
          <button type="button" className="btn-link small" disabled={disabled} onClick={() => void remove(current.id)}>
            Remove
          </button>
        </div>
      )}
      {editing && current && (
        <div className="backend-edit">
          <label className="pick">
            <span>Name</span>
            <input type="text" value={editing.name} onChange={(e) => setEditing({ ...editing, name: e.target.value })} />
          </label>
          {current.kind === "service" && (
            <label className="pick backend-args">
              <span>Arguments, one per line</span>
              <textarea
                className="mono"
                rows={3}
                spellCheck={false}
                value={editing.args}
                onChange={(e) => setEditing({ ...editing, args: e.target.value })}
              />
            </label>
          )}
          <button type="button" className="btn-primary small" onClick={() => void saveEdit()}>
            Save
          </button>
          <button type="button" className="btn-secondary small" onClick={() => setEditing(null)}>
            Cancel
          </button>
        </div>
      )}
    </section>
  );
}
