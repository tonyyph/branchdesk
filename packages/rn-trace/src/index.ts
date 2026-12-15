/**
 * @branchdesk/rn-trace — opt-in events from a React Native app, in
 * Branch Desk's event contract v1 (one JSON object per line).
 *
 * - Off unless enabled: the default is `__DEV__`, so a production build
 *   emits nothing and never evaluates payload functions.
 * - No native module, no global patching: `fetch` is untouched; a request
 *   attempt gives you the headers to add (the request id) yourself.
 * - Payloads are lazy (`() => object`), sanitized (secret-looking keys
 *   become "[REDACTED]") and, for snapshots, limited to an allowlist of
 *   fields per step.
 * - Lines go to `console.log` by default: Android shows them in logcat
 *   (tag ReactNativeJS), the iOS Simulator in its unified log; Branch Desk
 *   captures both. Pass `sink` to send them elsewhere.
 */

export const SCHEMA_VERSION = 1;

export type Json = null | boolean | number | string | Json[] | { [key: string]: Json };
type Payload = Record<string, unknown>;

export interface TracerOptions {
  /** Default: `__DEV__` when defined, else false. */
  enabled?: boolean;
  /** Names this recording, e.g. "good" or "bad". */
  runId: string;
  /** Default "mobile.app". */
  sourceId?: string;
  /** Default `console.log`. Receives one JSON line per event. */
  sink?: (line: string) => void;
  /** Snapshot fields kept per step, as paths: `after_count`, `after.transactions[].id`. */
  allowlist?: Record<string, readonly string[]>;
  /** Extra key names to hide (case-insensitive), on top of the built-in ones. */
  hideKeys?: readonly string[];
  /** Clock and ids, for tests. */
  now?: () => Date;
  newId?: (prefix: string) => string;
  /** Longest JSON line emitted; longer payloads are replaced by a note. Default 16 000. */
  maxLineChars?: number;
}

export interface Event {
  schema_version: number;
  run_id: string;
  source: { id: string; kind: "mobile" };
  seq: number;
  source_time: string;
  ingest_time: string;
  operation: string;
  step: string;
  correlation?: { operation_id?: string; request_id?: string };
  payload: Record<string, Json>;
  quality?: { truncated_fields: string[] };
}

export interface RequestAttempt {
  readonly requestId: string;
  readonly attempt: number;
  /**
   * Add these to your request: `{ "X-Request-Id": "req_…", "X-Operation-Id": "op_…" }`
   * (header names configurable per request); empty when disabled. A backend
   * that logs both lands its events in the same operation as the app's.
   */
  readonly headers: Readonly<Record<string, string>>;
  response(status: number, payload?: () => Payload): void;
  error(message: string, payload?: () => Payload): void;
}

export interface Operation {
  readonly id: string;
  readonly name: string;
  step(step: string, payload?: () => Payload): void;
  /** Like `step`, but keeps only the fields allowlisted for this step. */
  snapshot(step: string, data: () => unknown): void;
  /** One send of a request. Call again for a retry: same operation, new request id. */
  request(info: { method: string; route: string; header?: string; operationHeader?: string }, payload?: () => Payload): RequestAttempt;
}

export interface Tracer {
  readonly enabled: boolean;
  operation(name: string, id?: string): Operation;
}

const BUILT_IN_SECRETS = ["authorization", "cookie", "password", "passwd", "secret", "token", "api_key", "apikey", "private_key", "access_key"];

declare const __DEV__: boolean | undefined;

function defaultEnabled(): boolean {
  return typeof __DEV__ !== "undefined" && __DEV__ === true;
}

let counter = 0;
function defaultId(prefix: string): string {
  counter = (counter + 1) % 0xffff;
  const rand = Math.floor(Math.random() * 0xffffffff)
    .toString(16)
    .padStart(8, "0");
  return `${prefix}_${rand}${counter.toString(16).padStart(4, "0")}`;
}

/** Turns anything into JSON values, hiding secret-looking keys. */
export function sanitize(value: unknown, hide: readonly string[] = [], depth = 0): Json {
  if (depth > 20) return "[too deep]";
  if (value === null || value === undefined) return null;
  if (typeof value === "string" || typeof value === "boolean") return value;
  if (typeof value === "number") return Number.isFinite(value) ? value : String(value);
  if (typeof value === "bigint") return value.toString();
  if (value instanceof Date) return value.toISOString();
  if (Array.isArray(value)) return value.map((v) => sanitize(v, hide, depth + 1));
  if (typeof value === "object") {
    const out: { [key: string]: Json } = {};
    for (const [k, v] of Object.entries(value as Record<string, unknown>)) {
      const lower = k.toLowerCase().replace(/-/g, "_");
      const secret = BUILT_IN_SECRETS.some((s) => lower.includes(s)) || hide.some((h) => h.toLowerCase() === lower);
      out[k] = secret && v !== null && v !== undefined ? "[REDACTED]" : sanitize(v, hide, depth + 1);
    }
    return out;
  }
  return String(value);
}

/** Keeps only `paths` (`a.b`, `list[].id`) of `value`. */
export function pick(value: unknown, paths: readonly string[]): Json {
  const out: { [key: string]: Json } = {};
  for (const path of paths) {
    const parts = path.split(".");
    merge(out, parts, value);
  }
  return out;
}

function merge(target: { [key: string]: Json }, parts: string[], src: unknown): void {
  const [head, ...rest] = parts;
  if (head === undefined || src === null || typeof src !== "object") return;
  const isList = head.endsWith("[]");
  const key = isList ? head.slice(0, -2) : head;
  const v = (src as Record<string, unknown>)[key];
  if (v === undefined) return;
  if (isList) {
    if (!Array.isArray(v)) return;
    const existing = Array.isArray(target[key]) ? (target[key] as Json[]) : [];
    target[key] = v.map((item, i) => {
      if (rest.length === 0) return sanitize(item);
      const slot = existing[i];
      const obj: { [key: string]: Json } = slot && typeof slot === "object" && !Array.isArray(slot) ? slot : {};
      merge(obj, rest, item);
      return obj;
    });
    return;
  }
  if (rest.length === 0) {
    target[key] = sanitize(v);
    return;
  }
  const slot = target[key];
  const obj: { [key: string]: Json } = slot && typeof slot === "object" && !Array.isArray(slot) ? slot : {};
  merge(obj, rest, v);
  target[key] = obj;
}

const NOOP_ATTEMPT: RequestAttempt = Object.freeze({
  requestId: "",
  attempt: 0,
  headers: Object.freeze({}),
  response() {},
  error() {},
});

export function createTracer(opts: TracerOptions): Tracer {
  const enabled = opts.enabled ?? defaultEnabled();
  const sink = opts.sink ?? ((line: string) => console.log(line));
  const now = opts.now ?? (() => new Date());
  const newId = opts.newId ?? defaultId;
  const source = { id: opts.sourceId ?? "mobile.app", kind: "mobile" as const };
  const hide = opts.hideKeys ?? [];
  const maxLine = opts.maxLineChars ?? 16_000;
  let seq = 0;

  function emit(operation: string, step: string, correlation: Event["correlation"], payload: Json, truncated?: string[]): void {
    const t = now().toISOString();
    const ev: Event = {
      schema_version: SCHEMA_VERSION,
      run_id: opts.runId,
      source,
      seq: ++seq, // contract v1: starts at 1 per source
      source_time: t,
      ingest_time: t,
      operation,
      step,
      ...(correlation && Object.keys(correlation).length > 0 ? { correlation } : {}),
      payload: payload && typeof payload === "object" && !Array.isArray(payload) ? payload : { value: payload },
      ...(truncated && truncated.length > 0 ? { quality: { truncated_fields: truncated } } : {}),
    };
    let line = JSON.stringify(ev);
    if (line.length > maxLine) {
      ev.payload = { note: `payload of ${line.length} characters left out (limit ${maxLine})` };
      ev.quality = { truncated_fields: ["$"] };
      line = JSON.stringify(ev);
    }
    sink(line);
  }

  function lazy(p?: () => unknown): Json {
    if (!p) return {};
    try {
      return sanitize(p(), hide);
    } catch (e) {
      return { payload_error: e instanceof Error ? e.message : String(e) };
    }
  }

  return {
    enabled,
    operation(name: string, id?: string): Operation {
      const opId = id ?? newId("op");
      if (!enabled) {
        return { id: opId, name, step() {}, snapshot() {}, request: () => NOOP_ATTEMPT };
      }
      let attempts = 0;
      return {
        id: opId,
        name,
        step(step, payload) {
          emit(name, step, { operation_id: opId }, lazy(payload));
        },
        snapshot(step, data) {
          const allowed = opts.allowlist?.[step];
          if (!allowed) {
            emit(name, step, { operation_id: opId }, {}, ["$"]);
            return;
          }
          let picked: Json;
          try {
            picked = sanitize(pick(data(), allowed), hide);
          } catch (e) {
            picked = { payload_error: e instanceof Error ? e.message : String(e) };
          }
          emit(name, step, { operation_id: opId }, picked);
        },
        request(info, payload) {
          attempts += 1;
          const requestId = newId("req");
          const corr = { operation_id: opId, request_id: requestId };
          emit(name, "http.request", corr, sanitize({ method: info.method, route: info.route, attempt: attempts, ...(payload ? (lazy(payload) as object) : {}) }, hide));
          const attempt = attempts;
          return {
            requestId,
            attempt,
            headers: Object.freeze({ [info.header ?? "X-Request-Id"]: requestId, [info.operationHeader ?? "X-Operation-Id"]: opId }),
            response(status, p) {
              emit(name, "http.response", corr, sanitize({ status, ...(p ? (lazy(p) as object) : {}) }, hide));
            },
            error(message, p) {
              emit(name, "http.error", corr, sanitize({ message, ...(p ? (lazy(p) as object) : {}) }, hide));
            },
          };
        },
      };
    },
  };
}
