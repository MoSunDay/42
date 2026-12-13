-- 《仙盟斩道》 Core Authoritative Relational Schema (SQLite WAL / PostgreSQL-ready)
-- Enforces ACID asset integrity, optimistic version locking, and DB-level A+ market redline.

CREATE TABLE IF NOT EXISTS schema_migrations (
    version INTEGER PRIMARY KEY,
    applied_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS accounts (
    account_id INTEGER PRIMARY KEY AUTOINCREMENT,
    username TEXT NOT NULL UNIQUE,
    password_hash TEXT NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS characters (
    char_id INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id INTEGER NOT NULL UNIQUE REFERENCES accounts(account_id),
    name TEXT NOT NULL UNIQUE,
    class_id TEXT NOT NULL,
    talents_json TEXT NOT NULL DEFAULT '[]',
    map_id TEXT NOT NULL DEFAULT 'M01',
    pos_x INTEGER NOT NULL DEFAULT 10,
    pos_y INTEGER NOT NULL DEFAULT 10,
    silver INTEGER NOT NULL DEFAULT 100000 CHECK(silver >= 0),
    salvage_dust INTEGER NOT NULL DEFAULT 0 CHECK(salvage_dust >= 0),
    spirit_anchor_jades INTEGER NOT NULL DEFAULT 0 CHECK(spirit_anchor_jades >= 0),
    burn_renewal_elixirs INTEGER NOT NULL DEFAULT 0 CHECK(burn_renewal_elixirs >= 0),
    wash_pills INTEGER NOT NULL DEFAULT 5 CHECK(wash_pills >= 0),
    guild_id INTEGER,
    version INTEGER NOT NULL DEFAULT 1,
    created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS items_equipment (
    item_id INTEGER PRIMARY KEY,
    owner_char_id INTEGER NOT NULL REFERENCES characters(char_id),
    slot TEXT NOT NULL,
    name TEXT NOT NULL,
    grade TEXT NOT NULL CHECK(grade IN ('Wu', 'Ding', 'Bing', 'Yi', 'Jia', 'D', 'C', 'B', 'A', 'S')),
    appearance_id TEXT NOT NULL DEFAULT '',
    identified INTEGER NOT NULL DEFAULT 1 CHECK(identified IN (0, 1)),
    primary_value INTEGER NOT NULL,
    secondary_value INTEGER NOT NULL,
    affixes_json TEXT NOT NULL DEFAULT '[]',
    gem_kind TEXT,
    gem_level INTEGER NOT NULL DEFAULT 0 CHECK(gem_level >= 0 AND gem_level <= 10),
    potential_active INTEGER NOT NULL DEFAULT 0 CHECK(potential_active IN (0, 1)),
    activated_war_epoch INTEGER,
    extension_charges INTEGER NOT NULL DEFAULT 0 CHECK(extension_charges >= 0),
    burn_active INTEGER NOT NULL DEFAULT 0 CHECK(burn_active IN (0, 1)),
    burn_war_epoch INTEGER,
    burn_renewal_charges INTEGER NOT NULL DEFAULT 0 CHECK(burn_renewal_charges >= 0),
    burn_withered_epoch INTEGER,
    enlightenment_json TEXT,
    tradable INTEGER NOT NULL DEFAULT 0 CHECK(tradable IN (0, 1)),
    location TEXT NOT NULL DEFAULT 'bag' CHECK(location IN ('equipped', 'bag', 'warehouse', 'market_listing', 'destroyed')),
    destroyed_epoch INTEGER,
    version INTEGER NOT NULL DEFAULT 1,
    updated_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_equipment_owner ON items_equipment(owner_char_id);
CREATE INDEX IF NOT EXISTS idx_equipment_potential ON items_equipment(potential_active, location);

CREATE TABLE IF NOT EXISTS inventory_stacks (
    owner_char_id INTEGER NOT NULL REFERENCES characters(char_id),
    item_kind TEXT NOT NULL CHECK(item_kind IN ('gem', 'enlightenment_stone', 'medicine')),
    item_key TEXT NOT NULL,
    grade_or_level TEXT NOT NULL,
    count INTEGER NOT NULL DEFAULT 0 CHECK(count >= 0),
    tradable INTEGER NOT NULL DEFAULT 0 CHECK(tradable IN (0, 1)),
    PRIMARY KEY (owner_char_id, item_kind, item_key, grade_or_level)
);

CREATE TABLE IF NOT EXISTS character_artifacts (
    item_id INTEGER PRIMARY KEY,
    owner_char_id INTEGER NOT NULL REFERENCES characters(char_id),
    artifact_id TEXT NOT NULL,
    grade TEXT NOT NULL CHECK(grade IN ('Wu', 'Ding', 'Bing', 'Yi', 'Jia', 'D', 'C', 'B', 'A', 'S')),
    charges INTEGER NOT NULL DEFAULT 0 CHECK(charges >= 0),
    max_charges INTEGER NOT NULL DEFAULT 30,
    equipped_slot INTEGER CHECK(equipped_slot IS NULL OR (equipped_slot >= 0 AND equipped_slot < 10)),
    locked_for_listing INTEGER NOT NULL DEFAULT 0 CHECK(locked_for_listing IN (0, 1)),
    consumed INTEGER NOT NULL DEFAULT 0 CHECK(consumed IN (0, 1)),
    tradable INTEGER NOT NULL DEFAULT 0 CHECK(tradable IN (0, 1)),
    version INTEGER NOT NULL DEFAULT 1,
    updated_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_artifacts_owner ON character_artifacts(owner_char_id);

CREATE TABLE IF NOT EXISTS character_pets (
    pet_id INTEGER PRIMARY KEY,
    owner_char_id INTEGER NOT NULL REFERENCES characters(char_id),
    archetype_id TEXT NOT NULL,
    name TEXT NOT NULL,
    role TEXT NOT NULL,
    grade TEXT NOT NULL CHECK(grade IN ('Wu', 'Ding', 'Bing', 'Yi', 'Jia', 'D', 'C', 'B', 'A', 'S')),
    aptitude INTEGER NOT NULL,
    traits_json TEXT NOT NULL DEFAULT '[]',
    loadout_slot INTEGER CHECK(loadout_slot IS NULL OR (loadout_slot >= 0 AND loadout_slot < 20)),
    locked_for_listing INTEGER NOT NULL DEFAULT 0 CHECK(locked_for_listing IN (0, 1)),
    tradable INTEGER NOT NULL DEFAULT 0 CHECK(tradable IN (0, 1)),
    version INTEGER NOT NULL DEFAULT 1,
    updated_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_pets_owner ON character_pets(owner_char_id);

CREATE TABLE IF NOT EXISTS guilds (
    guild_id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE,
    leader_char_id INTEGER NOT NULL REFERENCES characters(char_id),
    notice TEXT NOT NULL DEFAULT '',
    treasury_silver INTEGER NOT NULL DEFAULT 0 CHECK(treasury_silver >= 0),
    war_points INTEGER NOT NULL DEFAULT 0,
    version INTEGER NOT NULL DEFAULT 1,
    created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS guild_members (
    guild_id INTEGER NOT NULL REFERENCES guilds(guild_id),
    char_id INTEGER NOT NULL UNIQUE REFERENCES characters(char_id),
    rank TEXT NOT NULL CHECK(rank IN ('leader', 'vice_leader', 'elder', 'member')),
    joined_at INTEGER NOT NULL,
    PRIMARY KEY (guild_id, char_id)
);

CREATE TABLE IF NOT EXISTS map_territories (
    map_id TEXT PRIMARY KEY,
    owner_guild_id INTEGER REFERENCES guilds(guild_id),
    won_epoch INTEGER NOT NULL DEFAULT 0,
    updated_at INTEGER NOT NULL
);

-- DB-level Grade Bing+ (丙/乙/甲) trading redline: Wu(戊) and Ding(丁) forbidden!
CREATE TABLE IF NOT EXISTS market_listings (
    listing_id INTEGER PRIMARY KEY AUTOINCREMENT,
    seller_char_id INTEGER NOT NULL REFERENCES characters(char_id),
    item_type TEXT NOT NULL CHECK(item_type IN ('equipment', 'artifact', 'pet', 'stack', 'jade')),
    item_ref_id INTEGER NOT NULL,
    item_payload_json TEXT NOT NULL,
    grade TEXT NOT NULL CHECK(grade IN ('Bing', 'Yi', 'Jia', 'B', 'A', 'S')),
    price_silver INTEGER NOT NULL CHECK(price_silver > 0),
    status TEXT NOT NULL DEFAULT 'active' CHECK(status IN ('active', 'sold', 'cancelled', 'destroyed')),
    buyer_char_id INTEGER REFERENCES characters(char_id),
    version INTEGER NOT NULL DEFAULT 1,
    created_at INTEGER NOT NULL,
    settled_at INTEGER
);
CREATE INDEX IF NOT EXISTS idx_market_status_grade ON market_listings(status, grade);

CREATE TABLE IF NOT EXISTS war_epochs (
    war_epoch INTEGER PRIMARY KEY,
    stage TEXT NOT NULL CHECK(stage IN ('idle', 'signup', 'matching', 'fighting', 'settled')),
    started_at INTEGER NOT NULL,
    settled_at INTEGER
);

CREATE TABLE IF NOT EXISTS character_daily_quotas (
    char_id INTEGER NOT NULL REFERENCES characters(char_id),
    activity_id TEXT NOT NULL,
    reset_day INTEGER NOT NULL,
    used_today INTEGER NOT NULL DEFAULT 0 CHECK(used_today >= 0),
    banked_charges INTEGER NOT NULL DEFAULT 0 CHECK(banked_charges >= 0),
    PRIMARY KEY (char_id, activity_id)
);

CREATE TABLE IF NOT EXISTS battle_replays (
    battle_id INTEGER PRIMARY KEY,
    war_epoch INTEGER,
    map_id TEXT,
    winner_side TEXT,
    total_turns INTEGER NOT NULL,
    excitement_score INTEGER NOT NULL,
    final_digest_hex TEXT NOT NULL,
    replay_blob BLOB NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS audit_logs (
    log_id INTEGER PRIMARY KEY AUTOINCREMENT,
    action_type TEXT NOT NULL,
    actor_char_id INTEGER,
    target_char_id INTEGER,
    entity_id INTEGER,
    detail_json TEXT NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_audit_action_time ON audit_logs(action_type, created_at);
