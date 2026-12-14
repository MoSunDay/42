-- Schema v14: Persistent hashed remember-account login tokens (zero plaintext token/password storage).
-- Idempotent DDL (`CREATE TABLE IF NOT EXISTS` / `CREATE INDEX IF NOT EXISTS`); zero destructive changes.

CREATE TABLE IF NOT EXISTS account_remember_tokens (
    token_id INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id INTEGER NOT NULL REFERENCES accounts(account_id),
    token_hash TEXT NOT NULL UNIQUE,
    device_label TEXT NOT NULL DEFAULT '',
    expires_at_ms INTEGER NOT NULL CHECK(expires_at_ms > 0),
    last_used_at_ms INTEGER NOT NULL CHECK(last_used_at_ms >= 0),
    revoked INTEGER NOT NULL DEFAULT 0 CHECK(revoked IN (0, 1)),
    created_at_ms INTEGER NOT NULL CHECK(created_at_ms >= 0)
);

CREATE INDEX IF NOT EXISTS idx_account_remember_tokens_account_active
    ON account_remember_tokens (account_id, revoked, last_used_at_ms DESC, token_id DESC);
