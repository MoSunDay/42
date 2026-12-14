-- Schema v13: XianTier per-character star difficulty clear records & first-clear milestone tracking.
-- Idempotent DDL (`CREATE TABLE IF NOT EXISTS` / `CREATE INDEX IF NOT EXISTS`); zero destructive changes.

CREATE TABLE IF NOT EXISTS character_challenge_star_records (
    char_id INTEGER NOT NULL,
    challenge_kind TEXT NOT NULL,
    highest_cleared_star INTEGER NOT NULL DEFAULT 0,
    first_clear_stars_mask INTEGER NOT NULL DEFAULT 0,
    total_clears INTEGER NOT NULL DEFAULT 0,
    clears_by_star_json TEXT NOT NULL DEFAULT '{}',
    fastest_turns_highest INTEGER,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (char_id, challenge_kind)
);

CREATE INDEX IF NOT EXISTS idx_challenge_star_records_kind_star
    ON character_challenge_star_records (challenge_kind, highest_cleared_star DESC);
