# Sample · Duplicate transaction after foreground (fixture v1.0.0)

All data here is synthetic. No real accounts, people, tokens or devices.

## The bug in one paragraph

The user pays *Demo Coffee*. The app inserts an optimistic row (`local_7f3a`, `client_ref: cr_55`, `pending`)
and sends `POST /v1/payments`, which answers `202` without a server id. The app goes to background.
On foreground the app runs `refresh_transactions`: `GET /v1/transactions?since=cursor_42`.
The backend returns **exactly one** transaction, `tx_1001` (`client_ref: cr_55`, `posted`), in both runs.

- **good** – `cache.merge` reconciles by `client_ref`: the optimistic row is replaced. Cache 2 rows, list 2 rows, one Demo Coffee.
- **bad** – `cache.merge` keeps `local_7f3a` next to `tx_1001`. Cache 3 rows, list 3 rows, Demo Coffee twice.

So the first observed difference is `refresh_transactions / cache.merge` on `mobile.android`.
Everything before it (including both backend `http.response` events) is equal once volatile fields are ignored.
`render.list` also differs, but only as a consequence.

## Files

| File | What it exercises |
|---|---|
| `manifest.json` | Sample metadata and the list of runs. `role` is `baseline`, `candidate` or `variant`. |
| `runs/good.jsonl` | Baseline. |
| `runs/bad.jsonl` | Candidate. Different operation/request/trace IDs; backend clock is 1.8 s *behind* mobile (good: 0.35 s ahead). |
| `runs/bad-missing-snapshot.jsonl` | `cache.merge` lost; a `capture.gap` event with `quality.gap` sits where it was. |
| `runs/good-retry.jsonl` | First `http.request` times out (`http.error`), retried under the **same** `operation_id`, new `request_id`. |
| `runs/bad-parallel.jsonl` | Foreground refresh and pull-to-refresh overlap: two `refresh_transactions` operations interleaved. |
| `runs/bad-malformed-line.jsonl` | Copy of bad with line 7 cut mid-object (57 bytes). |
| `runs/unsupported-version.jsonl` | One event with `schema_version: 2`. |
| `expected/parse.json` | Event counts per run/source and parse errors with line and byte offset. |
| `expected/compare/*.json` | What a correct compare must report for each pair. |

`expected/` is written **by hand from the story above**, never by running Branch Desk code, so it can catch a wrong algorithm.
`scripts/gen-fixtures.mjs` regenerates `runs/*.jsonl` deterministically; `node scripts/gen-fixtures.mjs --check` fails on drift.

## Event contract v1 (one JSON object per line, UTF-8, `\n`)

```json
{
  "schema_version": 1,
  "run_id": "good",
  "source": { "id": "mobile.android", "kind": "mobile" },
  "seq": 9,
  "source_time": "2026-12-08T09:12:06.453Z",
  "ingest_time": "2026-12-08T09:12:06.457Z",
  "operation": "refresh_transactions",
  "step": "cache.merge",
  "correlation": { "operation_id": "op_8c1e3f07" },
  "payload": { "after_count": 2, "after": { "transactions": [ "…" ] } },
  "quality": { "gap": { "reason": "source_overrun", "dropped_events": 1 } }
}
```

| Field | Required | Meaning |
|---|---|---|
| `schema_version` | yes | Must be `1`. Anything else is rejected as `unsupported_version` — never guessed. |
| `run_id` | yes | Must equal the run's id in the manifest. |
| `source.id` / `source.kind` | yes | Producer, e.g. `mobile.android` / `mobile`. `kind` ∈ `mobile`, `backend`, `database`, `git`, `tool`. |
| `seq` | yes | Per-source sequence, starts at 1, strictly increasing. Order *within* a source; says nothing across sources. |
| `source_time` | no | Producer clock, RFC 3339. May be skewed or absent (e.g. `render.list`). Display only. |
| `ingest_time` | yes | Capture clock, RFC 3339. |
| `operation` | yes | Business name of the operation (`refresh_transactions`). Used to align across runs. |
| `step` | yes | Milestone inside the operation (`http.response`, `cache.merge`). Used to align across runs. |
| `correlation` | no | `operation_id` groups one operation, `request_id` identifies one send attempt, `trace_id`/`span_id`/`parent_span_id` give parent/child when the source has them. Random per run: link events **within** a run, never align two runs by them. |
| `payload` | yes | JSON object, **already sanitized** by the producer. Keys `authorization`, `cookie`, `set-cookie`, `password`, `access_token`, `refresh_token`, `api_key`, `secret` (any case) must be `"[REDACTED]"` or `null`; otherwise the line is rejected. |
| `quality` | no | `gap: { reason, dropped_events? }` marks known loss before this point; `truncated_fields: [path]` lists payload fields cut by the producer. |

Unknown top-level fields are rejected so typos do not pass silently.

### Parser limits

- Line size limit (default 256 KiB). A longer line is skipped without being buffered whole and reported as `line_too_long`.
- Each error carries a 1-based `line`, the `byte_offset` of the line start, and a `column` when the JSON parser gives one.
- One bad line does not drop the rest of the file. Error kinds: `line_too_long`, `invalid_utf8`, `invalid_json`, `unsupported_version`, `invalid_event`, `unsanitized_payload`, `run_mismatch`.
- Empty lines are ignored. A file without a trailing newline is accepted.

## How to read a run quickly

```sh
# steps in order, one per line
jq -r '[.seq, .source.id, .operation, .step] | @tsv' fixtures/foreground-duplicate-tx/v1/runs/bad.jsonl
# the two cache.merge snapshots side by side
jq -c 'select(.step=="cache.merge") | .payload.after.transactions | map(.id)' fixtures/foreground-duplicate-tx/v1/runs/{good,bad}.jsonl
```

In the app: **Open sample** loads `manifest.json` and all runs through the Rust parser and shows their metadata.
