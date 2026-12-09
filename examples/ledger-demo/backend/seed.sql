-- Synthetic demo data. One older transaction; the demo payment adds tx_1001.
CREATE TABLE transactions (
    id            TEXT PRIMARY KEY,
    client_ref    TEXT NOT NULL UNIQUE,
    status        TEXT NOT NULL,
    amount        DECIMAL(14, 2) NOT NULL,
    amount_minor  INTEGER NOT NULL,
    currency      TEXT NOT NULL,
    merchant      TEXT,
    note          TEXT,
    created_at    TIMESTAMP NOT NULL
);
CREATE TABLE payment_requests (
    request_id      TEXT PRIMARY KEY,
    operation       TEXT NOT NULL,
    route           TEXT NOT NULL,
    client_ref      TEXT,
    transaction_id  TEXT REFERENCES transactions (id),
    received_at     TIMESTAMP NOT NULL
);
INSERT INTO transactions VALUES ('tx_0999', 'cr_41', 'posted', 45000.00, 45000, 'VND', 'Demo Bakery', NULL, '2026-12-08T01:10:00Z');
