-- Schema v4: XianEquip Five-Tier (戊/丁/丙/乙/甲) + Craft Materials + Equipment Appearance & Burn Persistence
-- Companion Rust migration (`db::migrate_v4`) handles idempotent legacy CHECK upgrades & appearance backfill.

CREATE TABLE IF NOT EXISTS character_materials (
    owner_char_id INTEGER NOT NULL REFERENCES characters(char_id),
    material_id TEXT NOT NULL,
    count INTEGER NOT NULL DEFAULT 0 CHECK(count >= 0),
    updated_at INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (owner_char_id, material_id)
);
CREATE INDEX IF NOT EXISTS idx_materials_owner ON character_materials(owner_char_id);
