-- Schema v8: Authoritative anti-cheat audit trail, account sanctions & idempotency receipts.

CREATE TABLE IF NOT EXISTS anticheat_audit_events (
    event_id         INTEGER PRIMARY KEY AUTOINCREMENT,
    ts_ms            INTEGER NOT NULL,
    account_id       INTEGER NOT NULL,
    char_id          INTEGER,
    rule_code        TEXT NOT NULL,
    severity_points  INTEGER NOT NULL,
    cumulative_score INTEGER NOT NULL,
    action           TEXT NOT NULL,
    enforced         INTEGER NOT NULL CHECK (enforced IN (0, 1)),
    detail           TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_ac_audit_ts
    ON anticheat_audit_events(ts_ms DESC);

CREATE INDEX IF NOT EXISTS idx_ac_audit_account_ts
    ON anticheat_audit_events(account_id, ts_ms DESC);

CREATE TABLE IF NOT EXISTS anticheat_sanctions (
    account_id    INTEGER PRIMARY KEY,
    status        TEXT NOT NULL CHECK (status IN ('active', 'appealed', 'lifted')),
    reason_code   TEXT NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    expires_at_ms INTEGER,
    appeal_note   TEXT NOT NULL DEFAULT ''
);

CREATE TABLE IF NOT EXISTS idempotency_receipts (
    account_id    INTEGER NOT NULL,
    idem_key_hex  TEXT NOT NULL,
    status        TEXT NOT NULL CHECK (status IN ('in_flight', 'completed')),
    created_at_ms INTEGER NOT NULL,
    PRIMARY KEY (account_id, idem_key_hex)
);

CREATE INDEX IF NOT EXISTS idx_idem_created
    ON idempotency_receipts(created_at_ms);
