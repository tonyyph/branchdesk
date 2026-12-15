# @branchdesk/rn-trace

A small, opt-in TypeScript helper that makes a React Native app emit
Branch Desk events (event contract v1, one JSON object per line). One file,
no dependencies, no native module.

- **Off by default in production.** `enabled` defaults to `__DEV__`; when
  off, nothing is emitted, payload functions are never called and request
  attempts return no headers.
- **Nothing global is patched.** `fetch`, XHR and `console` are untouched. A
  request attempt hands you the headers to add (`X-Request-Id`,
  `X-Operation-Id`); you add them to your own call.
- **Lazy, sanitized payloads.** Pass `() => ({ … })`. Keys containing
  `authorization`, `cookie`, `password`, `passwd`, `secret`, `token`,
  `api_key`, `apikey`, `private_key` or `access_key` (any case), plus the
  exact names in your `hideKeys`, become `"[REDACTED]"`. Snapshots keep only allowlisted
  fields. Lines longer than `maxLineChars` (16 000) are replaced by a note.
- Lines go to `console.log`, so Android shows them in logcat (tag
  `ReactNativeJS`) and the iOS Simulator in its unified log; Branch Desk's
  Android and iOS captures read both. Pass `sink` to write them elsewhere
  (a file, a test array).

## Use

Copy `src/index.ts` into your app (or point Metro at this folder, as
`examples/ledger-demo/app/metro.config.js` does).

```ts
import { createTracer } from "./rn-trace";

const tracer = createTracer({
  runId: "bad",                         // names the recording
  sourceId: "mobile.app",               // default
  allowlist: {
    "cache.merge": ["before_count", "after_count", "after.transactions[].id", "after.transactions[].status"],
  },
});

const op = tracer.operation("refresh_transactions");   // one user action
op.step("app.foreground");
const attempt = op.request({ method: "GET", route: "/v1/transactions" }, () => ({ since: cursor }));
const res = await fetch(url, { headers: { ...attempt.headers, Accept: "application/json" } });
attempt.response(res.status, () => ({ count: body.transactions.length }));
// a retry is a new attempt: same operation, new request id, attempt 2
op.snapshot("cache.merge", () => ({ before_count, after_count, after }));  // only allowlisted fields kept
```

| API | Emits |
|---|---|
| `tracer.operation(name, id?)` | nothing; groups the next events (`operation`, `correlation.operation_id`) |
| `op.step(step, payload?)` | one event |
| `op.snapshot(step, data)` | one event with only the step's allowlisted paths; no allowlist → empty payload marked truncated |
| `op.request({method, route, header?, operationHeader?}, payload?)` | `http.request` (method, route, attempt); returns `{requestId, attempt, headers, response(), error()}` |
| `attempt.response(status, payload?)` / `attempt.error(message, payload?)` | `http.response` / `http.error` with the same request id |

Log the two headers on your backend and emit its events with the same
`correlation.request_id` / `operation_id`: Branch Desk then links the app's
request to the backend's lines and compares both sides of a run together
(see `examples/ledger-demo/backend/server.ts`).

## Production

Leave `enabled` unset. If you turn it on for an internal build, keep
snapshots on an allowlist, add your own sensitive field names to
`hideKeys`, and remember that `console.log` output can be read by anyone
with the device's logs.

Tests: `src/index.test.ts` (run by `pnpm test` at the repository root).
