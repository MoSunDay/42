-- Schema v16: XianBond humanized NPC relationship persistence & daily 10-NPC social dialogue log.

CREATE TABLE IF NOT EXISTS npc_bonds (
    char_id INTEGER NOT NULL,
    npc_id TEXT NOT NULL,
    affinity INTEGER NOT NULL DEFAULT 0,
    talk_count_total INTEGER NOT NULL DEFAULT 0,
    pk_wins INTEGER NOT NULL DEFAULT 0,
    pk_losses INTEGER NOT NULL DEFAULT 0,
    party_battles INTEGER NOT NULL DEFAULT 0,
    last_talk_day INTEGER NOT NULL DEFAULT 0,
    last_gift_day INTEGER NOT NULL DEFAULT 0,
    updated_at_ms INTEGER NOT NULL,
    PRIMARY KEY (char_id, npc_id)
);

CREATE TABLE IF NOT EXISTS npc_daily_talks (
    char_id INTEGER NOT NULL,
    reset_day INTEGER NOT NULL,
    npc_id TEXT NOT NULL,
    event_kind TEXT NOT NULL,
    event_resolved INTEGER NOT NULL DEFAULT 0,
    created_at_ms INTEGER NOT NULL,
    PRIMARY KEY (char_id, reset_day, npc_id)
);

CREATE INDEX IF NOT EXISTS idx_npc_daily_talks_char_day
    ON npc_daily_talks(char_id, reset_day);
