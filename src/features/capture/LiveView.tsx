import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  captureFind,
  captureList,
  capturePoll,
  captureStart,
  captureStop,
  correlateRequest,
  isCommandError,
  isFinal,
  pinCaptureLines,
} from "../../ipc/contract";
import type { CaptureInfo, CaptureSource, Correlation, InvestigationDto, LineRef, LiveItem, Note, PinDto } from "../../ipc/contract";
import { NoteEditor } from "../notes/NoteEditor";
import { AndroidPicker } from "./AndroidPicker";
import type { AndroidChoice } from "./AndroidPicker";
import { BackendPicker } from "./BackendPicker";
import type { BackendChoice } from "./BackendPicker";
import { CorrelationPanel } from "./CorrelationPanel";
import { IosPicker } from "./IosPicker";
import type { IosChoice } from "./IosPicker";
import { frameAfterCommit, liveMetrics } from "./metrics";
import "./live.css";
import { CopyButton } from "../../ui/CopyButton";
import { EmptyArt } from "../../ui/illustrations";

interface Props {
  workspaceId: string;
  investigation: InvestigationDto;
  /** A capture started or stopped: the investigation's runs changed. */
  onRunsChanged(): void;
  onPinned(p: PinDto): void;
  onNoteSaved(n: Note): void;
}

/** Lines kept in the view; Rust keeps more (see the buffer counter). */
export const VIEW_MAX = 5000;
const POLL_MS = 100;
const POLL_MAX = 2000;
const ROW_PX = 22;
const OVERSCAN = 20;

const ANDROID = "android";
/** Lines pinned at once at most (Rust checks too). */
const PIN_MAX = 200;

const SOURCES: {
  value: string;
  label: string;
  source: CaptureSource | null;
}[] = [
  { value: ANDROID, label: "Android device (adb)", source: null },
  { value: "ios", label: "iOS Simulator", source: null },
  { value: "backend", label: "Backend log or service", source: null },
  {
    value: "steady",
    label: "Synthetic, 500 lines/s",
    source: { kind: "synthetic", profile: "steady", rate_per_sec: 500 },
  },
  {
    value: "faults",
    label: "Synthetic with faults",
    source: { kind: "synthetic", profile: "faults", rate_per_sec: 200 },
  },
];

function message(e: unknown): string {
  if (isCommandError(e)) return e.message;
  return e instanceof Error ? e.message : String(e);
}

const nf = new Intl.NumberFormat("en-US");

function bytes(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
  return `${(n / (1024 * 1024)).toFixed(1)} MB`;
}

function clock(ms: number): string {
  const d = new Date(ms);
  return `${d.toLocaleTimeString("en-GB", { hour12: false })}.${String(d.getMilliseconds()).padStart(3, "0")}`;
}

function stateText(info: CaptureInfo): string {
  const s = info.state;
  switch (s.status) {
    case "starting":
      return "Starting…";
    case "running":
      return "Capturing";
    case "reconnecting":
      return s.waiting ? `Waiting: ${s.waiting}` : `Source ended, reconnecting (attempt ${s.attempt})`;
    case "stopping":
      return "Stopping…";
    case "stopped":
      return s.reason === "stopped" ? "Stopped" : `Stopped: ${s.reason}`;
    case "failed":
      return `Failed: ${s.message}`;
  }
}

function recordingText(info: CaptureInfo): string {
  const r = info.recording;
  if (!r) return "Not recording: this run is discarded when Branch Desk restarts.";
  const size = `${bytes(r.bytes)} of ${bytes(r.limit_bytes)}`;
  const behind = r.dropped > 0 ? ` ${nf.format(r.dropped)} lines not recorded.` : "";
  switch (r.status) {
    case "recording":
      return `Recording to disk: ${size}.${behind}`;
    case "finished":
      return `Recorded ${nf.format(r.lines)} lines (${bytes(r.bytes)}).${behind}`;
    case "limit_reached":
      return `Recording limit reached at ${bytes(r.bytes)}; the rest is live only.${behind}`;
    case "disk_full":
      return `Disk full: the recording stopped at ${bytes(r.bytes)}. The live view continues.${behind}`;
    case "failed":
      return `Recording failed: ${r.message ?? "write error"}. The live view continues.`;
  }
}

/** Short words for what is unusual about a line. */
function flags(i: LiveItem): string[] {
  const out: string[] = [];
  if (i.invalid_utf8) out.push("invalid UTF-8");
  if (i.truncated) out.push("cut at 64 KB");
  if (i.partial) out.push("no line end");
  return out;
}

const LEVEL: Record<string, string> = {
  V: "Verbose",
  D: "Debug",
  I: "Info",
  N: "Default",
  W: "Warning",
  E: "Error",
  F: "Fatal",
  A: "Assert",
};

type ViewItem = LiveItem | { kind: "skipped"; seq: number; count: number };

const STATE_WORD: Record<CaptureInfo["state"]["status"], string> = {
  starting: "starting",
  running: "capturing",
  reconnecting: "reconnecting",
  stopping: "stopping",
  stopped: "stopped",
  failed: "failed",
};

/** How many items left the front between two views of the list (appends keep object identity). */
export function droppedFromFront<T>(before: readonly T[], after: readonly T[]): number {
  const first = after[0];
  if (first === undefined || before.length === 0) return 0;
  const at = before.indexOf(first);
  return at > 0 ? at : 0;
}

export function LiveView({ workspaceId, investigation, onRunsChanged, onPinned, onNoteSaved }: Props) {
  const invId = investigation.investigation.id;
  const [sourceKey, setSourceKey] = useState("steady");
  const [android, setAndroid] = useState<AndroidChoice | null>(null);
  const [backend, setBackend] = useState<BackendChoice | null>(null);
  const [ios, setIos] = useState<IosChoice | null>(null);
  const onIos = useCallback((c: IosChoice | null) => setIos(c), []);
  const onBackend = useCallback((c: BackendChoice | null) => setBackend(c), []);
  /** Showing the source picker to start another capture. */
  const [composing, setComposing] = useState(false);
  const [captures, setCaptures] = useState<CaptureInfo[]>([]);
  const [corr, setCorr] = useState<{ c: Correlation; anchor: LineRef | null } | null>(null);
  const onAndroid = useCallback((c: AndroidChoice | null) => setAndroid(c), []);
  /** First and last selected seq (shift-click extends). */
  const [range, setRange] = useState<{ from: number; to: number } | null>(null);
  const [filter, setFilter] = useState<{
    requestId: string;
    items: LiveItem[];
  } | null>(null);
  const [findText, setFindText] = useState("");
  const [pinned, setPinned] = useState<{
    title: string;
    note: Note | null;
  } | null>(null);
  const [pinError, setPinError] = useState<string | null>(null);
  const [record, setRecord] = useState(true);
  const [info, setInfo] = useState<CaptureInfo | null>(null);
  const [items, setItems] = useState<ViewItem[]>([]);
  const [follow, setFollow] = useState(true);
  const [unseen, setUnseen] = useState(0);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [scroll, setScroll] = useState({ top: 0, height: 400 });
  const after = useRef(0);
  /** The capture shown, set at once when switching: a poll of the previous
   * capture that answers late must not switch the view back. */
  const viewed = useRef<string | null>(null);
  const list = useRef<HTMLDivElement>(null);
  const fresh = useRef<number[]>([]);
  const followRef = useRef(follow);
  useEffect(() => {
    followRef.current = follow;
  }, [follow]);

  // reattach to a capture of this investigation that is still running
  useEffect(() => {
    let live = true;
    captureList(invId).then(
      (all) => {
        if (live) setCaptures(all);
        const running = [...all].reverse().find((c) => !isFinal(c.state));
        if (live && running && viewed.current === null) {
          after.current = Math.max(0, running.last_seq - VIEW_MAX);
          viewed.current = running.id;
          setInfo(running);
        }
      },
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [invId]);

  // the investigation's other captures, for the switcher
  useEffect(() => {
    const t = setInterval(() => {
      captureList(invId).then(setCaptures, () => undefined);
    }, 2000);
    return () => clearInterval(t);
  }, [invId]);

  function view(cap: CaptureInfo) {
    after.current = Math.max(0, cap.last_seq - VIEW_MAX);
    setItems([]);
    setRange(null);
    setFilter(null);
    setPinned(null);
    setCorr(null);
    setUnseen(0);
    setFollow(true);
    followRef.current = true;
    viewed.current = cap.id;
    setInfo(cap);
  }

  // pull batches while a capture is attached: one state update per poll
  const captureId = info?.id ?? null;
  const ended = info ? isFinal(info.state) : true;
  useEffect(() => {
    if (!captureId) return;
    let live = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const tick = async () => {
      let full: boolean;
      try {
        const p = await capturePoll(captureId, after.current, POLL_MAX);
        if (!live || viewed.current !== captureId) return;
        full = p.items.length >= POLL_MAX;
        const last = p.items.at(-1);
        if (last) after.current = last.seq;
        if (p.items.length > 0 || p.missed > 0) {
          const add: ViewItem[] = p.missed > 0 ? [{ kind: "skipped", seq: after.current, count: p.missed }] : [];
          add.push(...p.items);
          fresh.current.push(...p.items.filter((i) => i.kind === "line").map((i) => i.at_ms));
          liveMetrics.lines += p.items.length;
          setItems((prev) => {
            const next = prev.concat(add);
            return next.length > VIEW_MAX ? next.slice(next.length - VIEW_MAX) : next;
          });
          if (!followRef.current) setUnseen((n) => n + p.items.length);
        }
        setInfo(p.info);
        if (isFinal(p.info.state) && p.items.length === 0) return; // drained
      } catch (e) {
        if (!live) return;
        setError(message(e));
        return;
      }
      timer = setTimeout(() => void tick(), full ? 0 : POLL_MS);
    };
    void tick();
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [captureId]);

  // after each commit: keep following; when paused, keep the line being read
  // in place even though old lines left the top of the view
  const shownBefore = useRef<ViewItem[]>([]);
  useLayoutEffect(() => {
    liveMetrics.commits += 1;
    const el = list.current;
    if (el && followRef.current) el.scrollTop = el.scrollHeight;
    else if (el) {
      const gone = droppedFromFront(shownBefore.current, items);
      if (gone > 0) el.scrollTop = Math.max(0, el.scrollTop - gone * ROW_PX);
    }
    shownBefore.current = items;
    const batch = fresh.current;
    fresh.current = [];
    frameAfterCommit(batch);
  }, [items]);

  useEffect(() => {
    const el = list.current;
    if (!el) return;
    if (typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(() => setScroll((s) => ({ ...s, height: el.clientHeight || s.height })));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  function onScroll() {
    const el = list.current;
    if (!el) return;
    setScroll({ top: el.scrollTop, height: el.clientHeight });
    const atBottom = el.scrollHeight - el.scrollTop - el.clientHeight < ROW_PX * 2;
    if (atBottom !== followRef.current) {
      setFollow(atBottom);
      followRef.current = atBottom;
      if (atBottom) setUnseen(0);
    }
  }

  function followLive() {
    setFollow(true);
    followRef.current = true;
    setUnseen(0);
    const el = list.current;
    if (el) el.scrollTop = el.scrollHeight;
  }

  function pauseView() {
    setFollow(false);
    followRef.current = false;
  }

  async function start() {
    setBusy(true);
    setError(null);
    try {
      const src: CaptureSource | null | undefined =
        sourceKey === ANDROID
          ? android && {
              kind: "android",
              serial: android.serial,
              package: android.package,
              tag: android.tag,
            }
          : sourceKey === "ios"
            ? ios && { kind: "ios", udid: ios.udid, process: ios.process, subsystem: ios.subsystem }
            : sourceKey === "backend"
            ? backend && { kind: "backend", source_id: backend.sourceId, from_start: backend.fromStart }
            : SOURCES.find((s) => s.value === sourceKey)?.source;
      if (!src) return;
      const i = await captureStart(invId, src, record);
      after.current = 0;
      setItems([]);
      setRange(null);
      setFilter(null);
      setPinned(null);
      setUnseen(0);
      setFollow(true);
      followRef.current = true;
      setCorr(null);
      viewed.current = i.id;
      setInfo(i);
      setComposing(false);
      captureList(invId).then(setCaptures, () => undefined);
      onRunsChanged();
    } catch (e) {
      setError(message(e));
    } finally {
      setBusy(false);
    }
  }

  async function findEverywhere(requestId: string, anchor: LineRef | null) {
    setError(null);
    try {
      setCorr({ c: await correlateRequest(invId, requestId, anchor), anchor });
    } catch (e) {
      setError(message(e));
    }
  }

  async function stop() {
    if (!info) return;
    setBusy(true);
    setError(null);
    try {
      const r = await captureStop(info.id);
      if (viewed.current === r.capture.id) setInfo(r.capture);
      captureList(invId).then(setCaptures, () => undefined);
      onRunsChanged();
    } catch (e) {
      setError(message(e));
    } finally {
      setBusy(false);
    }
  }

  function select(seq: number, extend: boolean) {
    setPinned(null);
    setPinError(null);
    setRange((r) => (extend && r ? { from: Math.min(r.from, seq), to: Math.max(r.from, seq) } : { from: seq, to: seq }));
  }

  async function find(requestId: string) {
    if (!info) return;
    setError(null);
    try {
      const f = await captureFind(info.id, requestId);
      setFilter({ requestId: f.request_id, items: f.items });
      setRange(null);
      pauseView();
    } catch (e) {
      setError(message(e));
    }
  }

  async function pin(from: number, to: number) {
    if (!info) return;
    setPinError(null);
    try {
      const p = await pinCaptureLines(invId, info.id, from, to, "");
      setPinned({ title: p.evidence.title, note: p.note });
      onPinned(p);
    } catch (e) {
      setPinError(message(e));
    }
  }

  const running = info !== null && !ended;
  const shown: ViewItem[] = filter ? filter.items : items;
  const first = Math.max(0, Math.floor(scroll.top / ROW_PX) - OVERSCAN);
  const last = Math.min(shown.length, Math.ceil((scroll.top + scroll.height) / ROW_PX) + OVERSCAN);
  const visible = shown.slice(first, last);
  const inRange = (seq: number) => range !== null && seq >= range.from && seq <= range.to;
  const picked = range ? shown.filter((i): i is LiveItem => i.kind !== "skipped" && inRange(i.seq)) : [];
  const sel = picked.length === 1 ? picked[0] : undefined;
  const c = info?.counters;
  const canStart =
    sourceKey === ANDROID ? android !== null : sourceKey === "ios" ? ios !== null : sourceKey === "backend" ? backend !== null : true;
  const showNew = composing || !running;
  const others = captures.filter((x) => x.id !== info?.id && !isFinal(x.state));

  return (
    <div className="page live-page">
      <header className="toolbar">
        <h1 className="toolbar-title">Live capture</h1>
        {!showNew && (
          <>
            <button type="button" className="btn-secondary" disabled={busy} onClick={() => setComposing(true)}>
              New capture
            </button>
            <button type="button" className="btn-danger" disabled={busy} onClick={() => void stop()}>
              {busy ? "Stopping…" : "Stop capture"}
            </button>
          </>
        )}
      </header>
      {showNew && (
        <section className="live-config" aria-label="New capture">
          <label className="pick live-config-row">
            <span className="live-config-key">Source</span>
            <select value={sourceKey} disabled={busy} onChange={(e) => setSourceKey(e.target.value)}>
              {SOURCES.map((s) => (
                <option key={s.value} value={s.value}>
                  {s.label}
                </option>
              ))}
            </select>
          </label>
          {sourceKey === ANDROID && <AndroidPicker disabled={busy} onChange={onAndroid} />}
          {sourceKey === "ios" && <IosPicker disabled={busy} onChange={onIos} />}
          {sourceKey === "backend" && <BackendPicker workspaceId={workspaceId} disabled={busy} onChange={onBackend} />}
          <div className="live-config-row live-config-foot">
            <label className="check">
              <input type="checkbox" name="record" checked={record} disabled={busy} onChange={(e) => setRecord(e.target.checked)} />
              Record to disk
            </label>
            <span className="faint small live-config-hint">
              Recorded runs can be compared. Live-only runs are dropped at the next launch.
            </span>
            {running && (
              <button type="button" className="btn-secondary" disabled={busy} onClick={() => setComposing(false)}>
                Cancel
              </button>
            )}
            <button type="button" className="btn-primary" disabled={busy || !canStart} onClick={() => void start()}>
              Start capture
            </button>
          </div>
        </section>
      )}

      <section className="live-body" aria-label="Live capture">
        {error && (
          <p className="note-msg note-msg-error" role="alert">
            {error}
          </p>
        )}
        {others.length > 0 && (
          <nav className="live-switch small" aria-label="Other captures of this investigation">
            <span className="muted">Also capturing:</span>
            {others.map((x) => (
              <button key={x.id} type="button" className="btn-link small" onClick={() => view(x)}>
                {x.label} ({STATE_WORD[x.state.status]})
              </button>
            ))}
          </nav>
        )}
        {info ? (
          <div className="live-status" role="status" aria-live="polite" aria-atomic="false">
            <p className="live-state">
              <span className={`live-dot live-${info.state.status}`} aria-hidden="true" />
              <strong>{stateText(info)}</strong>
              <span className="muted">
                {info.label}, generation {info.generation}
                {running && `, ${nf.format(Math.round(info.rate))} lines/s`}
              </span>
            </p>
            {c && (
              <p className="live-counters small" data-testid="live-counters">
                <span>Received {nf.format(c.received)}</span>
                <span>
                  In buffer {nf.format(info.retained)} ({bytes(info.retained_bytes)})
                  {info.evicted > 0 && `, ${nf.format(info.evicted)} older lines evicted`}
                </span>
                <span className={c.dropped > 0 ? "warn" : undefined}>Dropped {nf.format(c.dropped)}</span>
                <span className={c.gaps > 0 ? "warn" : undefined}>Gaps {nf.format(c.gaps)}</span>
                {c.invalid_utf8 + c.truncated + c.partial > 0 && (
                  <span>
                    Malformed {nf.format(c.invalid_utf8)} invalid UTF-8, {nf.format(c.truncated)} cut, {nf.format(c.partial)}{" "}
                    without line end
                  </span>
                )}
              </p>
            )}
            <p
              className={`small ${info.recording && ["disk_full", "failed"].includes(info.recording.status) ? "warn" : "muted"}`}
            >
              {recordingText(info)}
            </p>
            {info.stderr_tail.length > 0 && (
              <details className="small">
                <summary>Source messages ({info.stderr_tail.length})</summary>
                <pre className="mono">{info.stderr_tail.join("\n")}</pre>
              </details>
            )}
          </div>
        ) : (
          <div className="empty">
            <EmptyArt name="live" />
            <h2>Watch a source as it runs</h2>
            <p className="muted">
              Lines stream in as they arrive. Scroll up to read while capture continues; <strong>Stop capture</strong> ends the
              source. With <strong>Record to disk</strong> the run is kept in this investigation. Click a line to read it,
              shift-click to select several, then pin them with a note.
            </p>
          </div>
        )}

        <div className={`live-split${(range && picked.length > 0) || corr ? " has-side" : ""}`} hidden={!info}>
          <div className="live-main">
            {info && (
              <div className="live-view-bar">
                {follow ? (
                  <button type="button" className="btn-secondary small" onClick={pauseView}>
                    Pause view
                  </button>
                ) : (
                  <>
                    <span className="small" role="status">
                      View paused{running ? ", capture continues" : ""}
                      {unseen > 0 && `: ${nf.format(unseen)} new lines`}
                    </span>
                    <button type="button" className="btn-secondary small" onClick={followLive}>
                      Follow live
                    </button>
                  </>
                )}
                <form
                  className="live-find"
                  onSubmit={(e) => {
                    e.preventDefault();
                    if (findText.trim()) void find(findText.trim());
                  }}
                >
                  <input
                    type="search"
                    data-find
                    value={findText}
                    placeholder="request id"
                    aria-label="Find request id"
                    spellCheck={false}
                    onChange={(e) => setFindText(e.target.value)}
                  />
                  <button type="submit" className="btn-secondary small">
                    Find request
                  </button>
                </form>
                <span className="muted small">
                  Showing the last {nf.format(items.length)} lines
                  {items.length >= VIEW_MAX ? " (view limit)" : ""}
                </span>
              </div>
            )}
            {filter && (
              <p className="live-filter small" role="status">
                Request <span className="mono">{filter.requestId}</span>: {nf.format(filter.items.length)}{" "}
                {filter.items.length === 1 ? "line" : "lines"} in the buffer.{" "}
                <button type="button" className="btn-link small" onClick={() => setFilter(null)}>
                  Show all lines
                </button>
              </p>
            )}

            <div
              ref={list}
              className="live-list"
              role="log"
              aria-label="Captured lines"
              tabIndex={0}
              onScroll={onScroll}
              data-lines={shown.length}
              hidden={!info}
            >
              <div style={{ height: shown.length * ROW_PX, position: "relative" }}>
                {visible.map((it, k) => {
                  const top = (first + k) * ROW_PX;
                  if (it.kind === "skipped") {
                    return (
                      <div key={`skip-${it.seq}`} className="live-row live-gap" style={{ top }}>
                        <span className="live-kind">Skipped</span>
                        <span>{nf.format(it.count)} lines left the buffer before the view read them</span>
                      </div>
                    );
                  }
                  const f = flags(it);
                  return (
                    <div
                      key={it.seq}
                      className={`live-row live-${it.kind}${inRange(it.seq) ? " is-selected" : ""}`}
                      style={{ top }}
                      aria-selected={inRange(it.seq)}
                      onClick={(e) => select(it.seq, e.shiftKey)}
                    >
                      <span className="live-seq mono">{it.seq}</span>
                      <span className="live-time mono">{clock(it.log?.device_ms ?? it.at_ms)}</span>
                      {it.log && (
                        <span className={`live-level live-level-${it.log.level}`} title={LEVEL[it.log.level] ?? it.log.level}>
                          {it.log.level}
                        </span>
                      )}
                      {it.log && <span className="live-tag mono">{it.log.tag}</span>}
                      {it.stream === "stderr" && <span className="live-flag">stderr</span>}
                      {it.kind === "gap" && <span className="live-kind">⚠ Gap</span>}
                      {it.kind === "lifecycle" && <span className="live-kind">Source</span>}
                      {it.operation && (
                        <span className="live-op mono">
                          {it.operation} {it.step}
                        </span>
                      )}
                      {f.length > 0 && <span className="live-flag">{f.join(", ")}</span>}
                      <span className="live-text mono">{it.text}</span>
                    </div>
                  );
                })}
              </div>
            </div>

          </div>
          {(range && picked.length > 0) || corr ? (
            <aside className="live-side">
              {range && picked.length > 0 && (
                <section className="live-detail" aria-label="Selected line">
                  {sel ? (
                    <>
                      <p className="small muted">
                        Line {sel.seq}, generation {sel.generation}
                        {sel.log
                          ? `, device time ${clock(sel.log.device_ms)}, ${LEVEL[sel.log.level] ?? sel.log.level}, tag ${sel.log.tag}, pid ${sel.log.pid}`
                          : `, read ${clock(sel.at_ms)}`}
                        {sel.request_id && `, request ${sel.request_id}`}
                        {flags(sel).length > 0 && `, ${flags(sel).join(", ")}`}{" "}
                        {sel.request_id && <CopyButton text={sel.request_id} what="request id" short="id" />}
                        <CopyButton text={sel.log ? clock(sel.log.device_ms) : clock(sel.at_ms)} what="time" short="time" />
                        <CopyButton text={sel.text} what="line" short="line" />
                      </p>
                      <pre className="mono">{sel.text}</pre>
                    </>
                  ) : (
                    <p className="small">
                      {nf.format(picked.length)} lines selected ({picked[0]?.seq}–{picked.at(-1)?.seq}).
                    </p>
                  )}
                  <div className="live-detail-actions">
                    {pinned ? (
                      <span className="small" role="status">
                        Pinned: {pinned.title}
                      </span>
                    ) : (
                      <button
                        type="button"
                        className="btn-secondary small"
                        disabled={picked.length > PIN_MAX}
                        onClick={() => void pin(range.from, range.to)}
                      >
                        {picked.length === 1 ? "Pin line" : `Pin ${nf.format(picked.length)} lines`}
                      </button>
                    )}
                    {picked.length > PIN_MAX && <span className="warn small">Select at most {PIN_MAX} lines to pin.</span>}
                    {sel?.request_id && filter?.requestId !== sel.request_id && (
                      <button type="button" className="btn-secondary small" onClick={() => void find(sel.request_id ?? "")}>
                        Show request {sel.request_id}
                      </button>
                    )}
                    {sel?.request_id && info && (
                      <button
                        type="button"
                        className="btn-secondary small"
                        onClick={() => void findEverywhere(sel.request_id ?? "", { capture_id: info.id, seq: sel.seq })}
                      >
                        Find in all sources
                      </button>
                    )}
                  </div>
                  {pinError && (
                    <p className="note-msg note-msg-error" role="alert">
                      <strong>Not pinned.</strong> {pinError}
                    </p>
                  )}
                  {pinned?.note && <NoteEditor note={pinned.note} onSaved={onNoteSaved} autoFocus />}
                </section>
              )}
              {corr && (
                <CorrelationPanel
                  investigationId={invId}
                  correlation={corr.c}
                  anchor={corr.anchor}
                  onClose={() => setCorr(null)}
                  onPinned={onPinned}
                  onNoteSaved={onNoteSaved}
                />
              )}
            </aside>
          ) : null}
        </div>
      </section>
    </div>
  );
}
