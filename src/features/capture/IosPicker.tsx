import { useCallback, useEffect, useRef, useState } from "react";
import { iosApps, iosStatus, isCommandError, simDeviceName } from "../../ipc/contract";
import type { IosStatus, SimApp } from "../../ipc/contract";

export interface IosChoice {
  udid: string;
  process: string | null;
  subsystem: string | null;
}

interface Props {
  disabled: boolean;
  onChange(choice: IosChoice | null): void;
}

const ALL = "";
const OTHER = "\u0000other";

function message(e: unknown): string {
  if (isCommandError(e)) return e.message;
  return e instanceof Error ? e.message : String(e);
}

/** Which booted simulator, which process. Only booted simulators can be chosen. */
export function IosPicker({ disabled, onChange }: Props) {
  const [status, setStatus] = useState<IosStatus | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [udid, setUdid] = useState<string | null>(null);
  const [apps, setApps] = useState<{ udid: string; list: SimApp[] | null; error: string | null } | null>(null);
  const [proc, setProc] = useState(ALL);
  const [custom, setCustom] = useState("");
  const [subsystem, setSubsystem] = useState("");
  const latest = useRef({ udid: null as string | null, proc: ALL, custom: "", subsystem: "" });

  // report in the same event as the change (a click on Start right after sees it)
  const emit = useCallback(
    (patch: Partial<typeof latest.current>) => {
      const next = { ...latest.current, ...patch };
      latest.current = next;
      const process = next.proc === OTHER ? next.custom.trim() || null : next.proc === ALL ? null : next.proc;
      onChange(next.udid ? { udid: next.udid, process, subsystem: next.subsystem.trim() || null } : null);
    },
    [onChange],
  );

  const apply = useCallback(
    (s: IosStatus) => {
      setStatus(s);
      const booted = s.devices.filter((d) => d.state === "Booted");
      const cur = latest.current.udid;
      const next = cur && booted.some((d) => d.udid === cur) ? cur : booted.length === 1 ? (booted[0]?.udid ?? null) : null;
      if (next !== cur) {
        setUdid(next);
        setProc(ALL);
        emit({ udid: next, proc: ALL });
      }
    },
    [emit],
  );

  useEffect(() => {
    let live = true;
    iosStatus().then(
      (s) => {
        if (!live) return;
        apply(s);
        setLoading(false);
      },
      (e: unknown) => {
        if (!live) return;
        setError(message(e));
        setLoading(false);
      },
    );
    return () => {
      live = false;
    };
  }, [apply]);

  useEffect(() => {
    if (!udid) return;
    let live = true;
    iosApps(udid).then(
      (list) => live && setApps({ udid, list, error: null }),
      (e: unknown) => live && setApps({ udid, list: null, error: message(e) }),
    );
    return () => {
      live = false;
    };
  }, [udid]);

  async function refresh() {
    setLoading(true);
    setError(null);
    try {
      apply(await iosStatus());
    } catch (e) {
      setError(message(e));
    } finally {
      setLoading(false);
    }
  }

  const appList = apps && apps.udid === udid ? apps : null;

  return (
    <section className="android-picker" aria-label="iOS Simulator">
      <div className="android-adb small">
        {status?.xcode ? (
          <p>
            Xcode at <span className="mono">{status.xcode.developer_dir}</span>{" "}
            <span className="muted">(found via {status.xcode.found_by})</span>
          </p>
        ) : status?.problem ? (
          <p className="warn" role="alert">
            {status.problem.message}
          </p>
        ) : (
          <p className="muted">{loading ? "Looking for Xcode…" : ""}</p>
        )}
        <button type="button" className="btn-secondary small" disabled={disabled || loading} onClick={() => void refresh()}>
          {loading ? "Refreshing…" : "Refresh simulators"}
        </button>
      </div>
      <p className="muted small">
        iOS Simulator only: logs of a simulator on this Mac, read with <span className="mono">xcrun simctl</span>. Physical iPhones
        are not supported.
      </p>
      {error && (
        <p className="note-msg note-msg-error" role="alert">
          {error}
        </p>
      )}
      {status?.hint && <p className="warn small">{status.hint}</p>}
      {status && status.devices.length > 0 && (
        <fieldset className="android-devices ios-devices" disabled={disabled}>
          <legend className="small muted">Simulator</legend>
          {status.devices.map((d) => {
            const usable = d.state === "Booted";
            return (
              <label key={d.udid} className={`android-device${usable ? "" : " is-unusable"}`}>
                <input
                  type="radio"
                  name="ios-device"
                  value={d.udid}
                  checked={udid === d.udid}
                  disabled={!usable}
                  onChange={() => {
                    setUdid(d.udid);
                    setProc(ALL);
                    emit({ udid: d.udid, proc: ALL });
                  }}
                />
                <span>
                  <strong>{simDeviceName(d)}</strong> <span className={usable ? "muted" : "warn"}>{d.state.toLowerCase()}</span>
                  {d.problem && usable === false && <span className="android-problem small">{d.problem}</span>}
                </span>
              </label>
            );
          })}
        </fieldset>
      )}
      {udid && (
        <div className="android-filter">
          <label className="pick">
            <span>Process</span>
            <select
              value={proc}
              disabled={disabled}
              onChange={(e) => {
                setProc(e.target.value);
                emit({ proc: e.target.value });
              }}
            >
              <option value={ALL}>All processes</option>
              {appList?.list
                ?.filter((a) => a.executable)
                .map((a) => (
                  <option key={a.bundle_id} value={a.executable ?? ""}>
                    {a.display_name ?? a.executable} ({a.bundle_id}
                    {a.pid ? `, pid ${a.pid}` : ""})
                  </option>
                ))}
              <option value={OTHER}>Another process by name…</option>
            </select>
          </label>
          {proc === OTHER && (
            <label className="pick">
              <span>Name</span>
              <input
                type="text"
                value={custom}
                spellCheck={false}
                placeholder="executable"
                disabled={disabled}
                onChange={(e) => {
                  setCustom(e.target.value);
                  emit({ custom: e.target.value });
                }}
              />
            </label>
          )}
          <label className="pick">
            <span>Subsystem</span>
            <input
              type="text"
              value={subsystem}
              placeholder="any"
              spellCheck={false}
              disabled={disabled}
              onChange={(e) => {
                setSubsystem(e.target.value);
                emit({ subsystem: e.target.value });
              }}
            />
          </label>
          {appList?.error && <span className="warn small">{appList.error}</span>}
        </div>
      )}
    </section>
  );
}
