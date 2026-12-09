import { useCallback, useEffect, useRef, useState } from "react";
import {
  androidApps,
  androidChooseAdb,
  androidForgetAdb,
  androidStatus,
  deviceName,
  isCommandError,
} from "../../ipc/contract";
import type { AndroidApp, AndroidDevice, AndroidStatus } from "../../ipc/contract";

export interface AndroidChoice {
  serial: string;
  /** null: every process of the device */
  package: string | null;
  tag: string | null;
}

interface Props {
  disabled: boolean;
  /** null while no usable device is chosen */
  onChange(choice: AndroidChoice | null): void;
}

function message(e: unknown): string {
  if (isCommandError(e)) return e.message;
  return e instanceof Error ? e.message : String(e);
}

function stateWord(d: AndroidDevice): string {
  if (typeof d.state === "object") return d.state.other;
  return { device: "ready", offline: "offline", unauthorized: "unauthorized", no_permissions: "no permission", missing: "not connected" }[
    d.state
  ];
}

const ALL = "";

/** Where adb is, which devices are attached, which app and tag to follow. */
export function AndroidPicker({ disabled, onChange }: Props) {
  const [status, setStatus] = useState<AndroidStatus | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [serial, setSerial] = useState<string | null>(null);
  const [apps, setApps] = useState<{ serial: string; list: AndroidApp[] | null; error: string | null } | null>(null);
  const [pkg, setPkg] = useState(ALL);
  const [tag, setTag] = useState("");
  const serialRef = useRef<string | null>(null);
  const tagRef = useRef("");

  // tell the parent in the same event as the change, so a click on Start
  // right after never sees an older choice
  const emit = useCallback(
    (sr: string | null, p: string, t: string) => {
      const tt = t.trim();
      onChange(sr ? { serial: sr, package: p === ALL ? null : p, tag: tt === "" ? null : tt } : null);
    },
    [onChange],
  );

  const apply = useCallback((s: AndroidStatus) => {
    setStatus(s);
    // keep the chosen device if it is still usable; otherwise pick the only usable one
    const usable = s.devices.filter((d) => d.state === "device");
    const cur = serialRef.current;
    const next = cur && usable.some((d) => d.serial === cur) ? cur : usable.length === 1 ? (usable[0]?.serial ?? null) : null;
    if (next !== cur) {
      serialRef.current = next;
      setSerial(next);
      setPkg(ALL);
      emit(next, ALL, tagRef.current);
    }
  }, [emit]);

  useEffect(() => {
    let live = true;
    androidStatus().then(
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

  async function refresh() {
    setLoading(true);
    setError(null);
    try {
      apply(await androidStatus());
    } catch (e) {
      setError(message(e));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    if (!serial) return;
    let live = true;
    androidApps(serial).then(
      (list) => live && setApps({ serial, list, error: null }),
      (e: unknown) => live && setApps({ serial, list: null, error: message(e) }),
    );
    return () => {
      live = false;
    };
  }, [serial]);


  async function choose() {
    setError(null);
    try {
      const s = await androidChooseAdb();
      if (s) apply(s);
    } catch (e) {
      setError(message(e));
    }
  }

  async function forget() {
    setError(null);
    try {
      apply(await androidForgetAdb());
    } catch (e) {
      setError(message(e));
    }
  }

  const appList = apps && apps.serial === serial ? apps : null;

  return (
    <section className="android-picker" aria-label="Android device">
      <div className="android-adb small">
        {status?.adb ? (
          <p>
            adb {status.adb.version} <span className="mono">{status.adb.path}</span>{" "}
            <span className="muted">(found via {status.adb.found_by})</span>
          </p>
        ) : status?.adb_problem ? (
          <p className="warn" role="alert">
            {status.adb_problem.message}
          </p>
        ) : (
          <p className="muted">{loading ? "Looking for adb…" : ""}</p>
        )}
        <button type="button" className="btn-secondary small" disabled={disabled} onClick={() => void choose()}>
          Choose adb…
        </button>
        {status?.chosen_path && (
          <button type="button" className="btn-secondary small" disabled={disabled} onClick={() => void forget()}>
            Find adb automatically
          </button>
        )}
        <button type="button" className="btn-secondary small" disabled={disabled || loading} onClick={() => void refresh()}>
          {loading ? "Refreshing…" : "Refresh devices"}
        </button>
      </div>
      {error && (
        <p className="note-msg note-msg-error" role="alert">
          {error}
        </p>
      )}
      {status?.devices_problem && (
        <p className="warn small" role="alert">
          {status.devices_problem.message}
        </p>
      )}
      {status?.adb && status.devices.length === 0 && !loading && (
        <p className="muted small">
          No device attached. Connect a phone with USB debugging on, or start an emulator, then refresh.
        </p>
      )}
      {status && status.devices.length > 0 && (
        <fieldset className="android-devices" disabled={disabled}>
          <legend className="small muted">Device</legend>
          {status.devices.map((d) => {
            const usable = d.state === "device";
            return (
              <label key={d.serial} className={`android-device${usable ? "" : " is-unusable"}`}>
                <input
                  type="radio"
                  name="android-device"
                  value={d.serial}
                  checked={serial === d.serial}
                  disabled={!usable}
                  onChange={() => {
                    serialRef.current = d.serial;
                    setSerial(d.serial);
                    setPkg(ALL);
                    emit(d.serial, ALL, tag);
                  }}
                />
                <span>
                  <strong>{deviceName(d)}</strong>{" "}
                  <span className={usable ? "muted" : "warn"}>{stateWord(d)}</span>
                  {d.model && d.avd && <span className="muted"> · {d.model}</span>}
                  {d.problem && <span className="android-problem small">{d.problem}</span>}
                </span>
              </label>
            );
          })}
        </fieldset>
      )}
      {serial && (
        <div className="android-filter">
          <label className="pick">
            <span>App</span>
            <select value={pkg} disabled={disabled || !appList?.list} onChange={(e) => {
                setPkg(e.target.value);
                emit(serial, e.target.value, tag);
              }}>
              <option value={ALL}>All processes</option>
              {appList?.list?.map((a) => (
                <option key={a.package} value={a.package}>
                  {a.package}
                  {a.pids.length > 0 ? ` (running, pid ${a.pids.join(", ")})` : " (not running)"}
                </option>
              ))}
            </select>
          </label>
          <label className="pick">
            <span>Tag</span>
            <input
              type="text"
              value={tag}
              placeholder="any"
              spellCheck={false}
              disabled={disabled}
              onChange={(e) => {
                tagRef.current = e.target.value;
                setTag(e.target.value);
                emit(serial, pkg, e.target.value);
              }}
              aria-describedby="android-tag-hint"
            />
          </label>
          <span id="android-tag-hint" className="muted small">
            {pkg === ALL ? "Every process of this device" : "Follows the app across restarts"}
          </span>
          {appList?.error && <span className="warn small">{appList.error}</span>}
        </div>
      )}
    </section>
  );
}
