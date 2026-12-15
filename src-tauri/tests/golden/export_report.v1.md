# Duplicate after foreground \# not a heading

Exported from Branch Desk 0.1.0 on 2026-12-10 09:00 UTC.

## Summary

The bad merge keeps local\_7f3a.

1\. not a list  
\- not a list either; token=\[REDACTED\]

## Build and commit

- App: Branch Desk 0.1.0 (debug)
- Commit: 4c3df27 on fix/dedupe-merge, 1 changed file
- Run: Imported: bad (bad.jsonl), 16 events

## Steps to reproduce

1. Pay 125.000 ₫ to \*Demo Coffee\*
2. Send the app to the background, then bring it back
3. Open Transactions \| look for \[duplicates\] \<b\>

## Expected and actual

| Check | Expected | Actual | Result |
|---|---|---|---|
| after\_count is 2 | 2 | 3 | fail |
| Transaction of a request | 1 row | — | inconclusive |

## Retest

- Playbook: Retest: duplicate
- Run: Imported: bad
- Result: **fail** (1 pass, 1 fail, 1 inconclusive)
- At: 2026-12-10 08:55 UTC

## Evidence

### refresh\_transactions cache.merge

`compare_row` · pinned 2026-12-09 10:00 UTC

> The local row survives. Authorization: \[REDACTED\]  
> Second line \`code\`  

| Field | Baseline | Candidate |
|---|---|---|
| payload.after\_count | 2 | 3 |
| payload.after.transactions\[0\].id | "tx\_1001" | "local\_7f3a" |

### 1 row × 3 columns from Transaction of a request (local)

`db_rows` · pinned 2026-12-09 10:05 UTC

| id | card\_number | note |
|---|---|---|
| tx\_1001 | \[REDACTED\] | a\|b |

```sql
SELECT id FROM t WHERE r = :request_id -- password=[REDACTED]
```

### 3 log lines

`log_lines` · pinned 2026-12-09 10:06 UTC

`````text
```
header: [REDACTED]
card_number=[REDACTED] end
````
`````

## Open questions

- Does iOS keep the optimistic row too?
- Why is \`merge\` matching by id?
