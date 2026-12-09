# Backend database fixture (stage 11)

Synthetic, hand-written. What the backend's database holds after the runs in
`../runs/`: the payment with `client_ref = cr_55` created **one** row,
`tx_1001`. The bad run's `render.list` shows **two** "Demo Coffee 125.000 ₫"
rows (`local_7f3a` pending from the optimistic insert, and `tx_1001`), so the
duplicate is on the client, not in the database.

| File | Use |
|---|---|
| `seed.postgres.sql` | `psql -f` into an empty database (tests create a throw-away cluster) |
| `seed.sqlite.sql` | `sqlite3 ledger.sqlite < seed.sqlite.sql` |

Saved queries the tests and the smoke use:

```sql
-- "Transaction of a request" (:request_id text), e.g. req_6c2d1a88 → tx_1001
SELECT t.id, t.client_ref, t.status, t.amount, t.currency, t.merchant, t.note, t.created_at
FROM payment_requests r JOIN transactions t ON t.id = r.transaction_id
WHERE r.request_id = :request_id;

-- "Transactions of a payment" (:client_ref text): cr_55 → 1 row
SELECT * FROM transactions WHERE client_ref = :client_ref ORDER BY created_at;
```

Edge cases inside: `note` NULL (tx_0999) vs empty string (tx_1001); `amount`
numeric(14,2); `created_at` with milliseconds and a time zone; `receipt` longer
than the 4 KB preview; `meta.provider.api_key` and the `card_token` column are
hidden by redaction; `public_id` is a UUID.

Expected (hand-checked): request `req_6c2d1a88` → exactly 1 row (`tx_1001`,
amount `125000.00`, note empty, not NULL); `client_ref = cr_55` → 1 row;
`req_3e8c0d71` → 0 rows (a GET creates no transaction).
