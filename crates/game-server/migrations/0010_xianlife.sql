-- Schema v10: XianLife independent life-skill profiles (1 profession per char_id),
-- all-battle vigor logs, seasonal leaderboard history, and 仙坊代工委造 escrow orders.

CREATE TABLE IF NOT EXISTS character_life_profiles (
    char_id INTEGER PRIMARY KEY REFERENCES characters(char_id),
    profession TEXT NULL CHECK(
        profession IS NULL OR profession IN ('equip_forge', 'alchemy', 'artifact_craft', 'beast_taming')
    ),
    vigor INTEGER NOT NULL DEFAULT 120 CHECK(vigor >= 0 AND vigor <= 1000),
    daily_vigor_gained INTEGER NOT NULL DEFAULT 0 CHECK(daily_vigor_gained >= 0),
    daily_vigor_day_key INTEGER NOT NULL DEFAULT 0,
    daily_talisman_used INTEGER NOT NULL DEFAULT 0 CHECK(daily_talisman_used >= 0),
    daily_talisman_day_key INTEGER NOT NULL DEFAULT 0,
    season_score INTEGER NOT NULL DEFAULT 0 CHECK(season_score >= 0),
    lifetime_score INTEGER NOT NULL DEFAULT 0 CHECK(lifetime_score >= 0),
    total_crafts INTEGER NOT NULL DEFAULT 0 CHECK(total_crafts >= 0),
    best_rank INTEGER NULL CHECK(best_rank IS NULL OR best_rank >= 1),
    active_rank INTEGER NULL CHECK(active_rank IS NULL OR active_rank >= 1),
    active_rank_score INTEGER NOT NULL DEFAULT 0 CHECK(active_rank_score >= 0),
    active_rank_epoch INTEGER NULL CHECK(active_rank_epoch IS NULL OR active_rank_epoch >= 1),
    last_respec_at INTEGER NULL,
    version INTEGER NOT NULL DEFAULT 1,
    updated_at INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_life_rank
    ON character_life_profiles(profession, season_score DESC, lifetime_score DESC, total_crafts DESC, char_id ASC);

CREATE TABLE IF NOT EXISTS life_vigor_logs (
    log_id INTEGER PRIMARY KEY AUTOINCREMENT,
    battle_id INTEGER NOT NULL,
    char_id INTEGER NOT NULL REFERENCES characters(char_id),
    opponent_char_id INTEGER NULL,
    battle_kind TEXT NOT NULL,
    won INTEGER NOT NULL CHECK(won IN (0, 1)),
    delta INTEGER NOT NULL,
    vigor_after INTEGER NOT NULL CHECK(vigor_after >= 0),
    suspicious_flag INTEGER NOT NULL DEFAULT 0 CHECK(suspicious_flag IN (0, 1)),
    created_at INTEGER NOT NULL,
    UNIQUE(battle_id, char_id)
);

CREATE INDEX IF NOT EXISTS idx_life_vigor_opponent_24h
    ON life_vigor_logs(char_id, opponent_char_id, won, created_at);

CREATE TABLE IF NOT EXISTS life_rank_history (
    war_epoch INTEGER NOT NULL,
    profession TEXT NOT NULL CHECK(
        profession IN ('equip_forge', 'alchemy', 'artifact_craft', 'beast_taming')
    ),
    char_id INTEGER NOT NULL REFERENCES characters(char_id),
    final_rank INTEGER NOT NULL CHECK(final_rank >= 1),
    season_score INTEGER NOT NULL CHECK(season_score >= 0),
    rolled_score INTEGER NOT NULL CHECK(rolled_score >= 0),
    recorded_at INTEGER NOT NULL,
    PRIMARY KEY (war_epoch, profession, char_id)
);

CREATE TABLE IF NOT EXISTS life_commissions (
    commission_id INTEGER PRIMARY KEY AUTOINCREMENT,
    client_char_id INTEGER NOT NULL REFERENCES characters(char_id),
    target_crafter_char_id INTEGER NULL REFERENCES characters(char_id),
    accepted_crafter_char_id INTEGER NULL REFERENCES characters(char_id),
    profession TEXT NOT NULL CHECK(
        profession IN ('equip_forge', 'alchemy', 'artifact_craft', 'beast_taming')
    ),
    action_kind TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    escrow_silver INTEGER NOT NULL CHECK(escrow_silver >= 0),
    escrow_items_json TEXT NOT NULL DEFAULT '[]',
    locked_pet_ids_json TEXT NOT NULL DEFAULT '[]',
    vigor_cost INTEGER NOT NULL CHECK(vigor_cost > 0),
    status TEXT NOT NULL CHECK(status IN ('open', 'completed', 'cancelled', 'expired')),
    result_json TEXT NULL,
    expires_at INTEGER NOT NULL,
    version INTEGER NOT NULL DEFAULT 1,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_life_commissions_open
    ON life_commissions(status, profession, expires_at);

CREATE INDEX IF NOT EXISTS idx_life_commissions_client
    ON life_commissions(client_char_id, status);
