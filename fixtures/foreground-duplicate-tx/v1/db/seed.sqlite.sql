-- Synthetic data, hand-written; same records as seed.postgres.sql (SQLite
-- types: decimals as text in a NUMERIC column keep their scale only when
-- not integral; timestamps as ISO text).
CREATE TABLE transactions (
    id            TEXT PRIMARY KEY,
    client_ref    TEXT NOT NULL,
    status        TEXT NOT NULL,
    amount        DECIMAL(14, 2) NOT NULL,
    amount_minor  INTEGER NOT NULL,
    currency      TEXT NOT NULL,
    merchant      TEXT,
    note          TEXT,
    created_at    TIMESTAMP NOT NULL,
    posted_at     TIMESTAMP,
    meta          JSON,
    receipt       TEXT,
    public_id     TEXT NOT NULL,
    card_token    TEXT
);

CREATE TABLE payment_requests (
    request_id      TEXT PRIMARY KEY,
    operation_id    TEXT NOT NULL,
    route           TEXT NOT NULL,
    client_ref      TEXT,
    transaction_id  TEXT REFERENCES transactions (id),
    received_at     TIMESTAMP NOT NULL
);

INSERT INTO transactions VALUES
  ('tx_0999', 'cr_41', 'posted', 45000.00, 45000, 'VND', 'Demo Bakery', NULL,
   '2026-12-08T01:10:00Z', '2026-12-08T01:10:02Z', '{"source": "api"}', 'Receipt 0999', 'a3c1e7d2-0f5b-4c39-9a51-2f6b3d0c0999', 'card_tok_fake_0999'),
  ('tx_1001', 'cr_55', 'posted', 125000.00, 125000, 'VND', 'Demo Coffee', '',
   '2026-12-08T02:00:00.125Z', '2026-12-08T02:00:03.500Z',
   '{"source": "api", "idempotency": "cr_55", "provider": {"name": "fakepay", "api_key": "not-a-real-key"}}',
   'Receipt 1001: ' || replace(hex(zeroblob(600)), '00', 'line item; '), 'b7d4f0e1-6a2c-4e8b-8f13-55c0a1d01001', 'card_tok_fake_1001');

INSERT INTO payment_requests VALUES
  ('req_0b7e4f12', 'op_0a5c3e19', 'POST /v1/payments', 'cr_55', 'tx_1001', '2026-12-08T01:59:59.900Z'),
  ('req_a41f9b20', 'op_7e2d90b4', 'GET /v1/transactions', NULL, NULL, '2026-12-08T02:00:10Z'),
  ('req_6c2d1a88', 'op_e03b7d55', 'POST /v1/payments', 'cr_55', 'tx_1001', '2026-12-08T02:00:00.010Z'),
  ('req_3e8c0d71', 'op_19fd6a2e', 'GET /v1/transactions', NULL, NULL, '2026-12-08T02:00:12Z');
