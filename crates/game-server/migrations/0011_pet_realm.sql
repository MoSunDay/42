-- Schema v11: XianPetRealm (L01 万灵栖境) hourly visible Bing+ spawn persistence,
-- per-character lure incense / daily fatigue state, and structured capture audit logs.

CREATE TABLE IF NOT EXISTS pet_realm_spawns (
    spawn_id INTEGER PRIMARY KEY AUTOINCREMENT,
    map_id TEXT NOT NULL,
    hour_bucket INTEGER NOT NULL,
    archetype_id TEXT NOT NULL,
    pet_snapshot_json TEXT NOT NULL,
    grade TEXT NOT NULL CHECK(grade IN ('bing', 'yi', 'jia')),
    rating_score INTEGER NOT NULL CHECK(rating_score >= 120),
    pos_x INTEGER NOT NULL,
    pos_y INTEGER NOT NULL,
    state TEXT NOT NULL CHECK(state IN ('available', 'engaged', 'captured', 'defeated', 'expired')),
    engaged_by_char_id INTEGER NULL REFERENCES characters(char_id),
    winner_char_id INTEGER NULL REFERENCES characters(char_id),
    spawned_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    UNIQUE(map_id, hour_bucket)
);

CREATE INDEX IF NOT EXISTS idx_pet_realm_spawns_active
    ON pet_realm_spawns(map_id, state, expires_at DESC);

CREATE TABLE IF NOT EXISTS character_pet_realm_state (
    char_id INTEGER PRIMARY KEY REFERENCES characters(char_id),
    lure_expires_at INTEGER NOT NULL DEFAULT 0 CHECK(lure_expires_at >= 0),
    daily_day INTEGER NOT NULL DEFAULT 0 CHECK(daily_day >= 0),
    hidden_encounters_today INTEGER NOT NULL DEFAULT 0 CHECK(hidden_encounters_today >= 0),
    hidden_captures_today INTEGER NOT NULL DEFAULT 0 CHECK(hidden_captures_today >= 0),
    hourly_captures_today INTEGER NOT NULL DEFAULT 0 CHECK(hourly_captures_today >= 0),
    updated_at INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS pet_realm_capture_logs (
    log_id INTEGER PRIMARY KEY AUTOINCREMENT,
    battle_id INTEGER NOT NULL,
    spawn_id INTEGER NULL REFERENCES pet_realm_spawns(spawn_id),
    char_id INTEGER NOT NULL REFERENCES characters(char_id),
    pet_id INTEGER NOT NULL,
    archetype_id TEXT NOT NULL,
    grade TEXT NOT NULL CHECK(grade IN ('wu', 'ding', 'bing', 'yi', 'jia')),
    rating_score INTEGER NOT NULL CHECK(rating_score >= 0),
    is_hourly_boss INTEGER NOT NULL DEFAULT 0 CHECK(is_hourly_boss IN (0, 1)),
    tool_item_def_id TEXT NULL,
    created_at INTEGER NOT NULL,
    UNIQUE(battle_id, char_id, pet_id)
);

CREATE INDEX IF NOT EXISTS idx_pet_realm_capture_logs_char
    ON pet_realm_capture_logs(char_id, created_at DESC);
