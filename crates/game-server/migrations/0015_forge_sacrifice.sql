-- Schema v15: Persistent Equipment Forge Sacrifice Pool (`打造祭炼池`).
-- Stores exact counts of sacrificed Bing (丙), Yi (乙), and Jia (甲) equipment per character.
-- Conversion: 1 Bing = 1, 1 Yi = 5 (5 Bing = 1 Yi), 1 Jia = 25 (5 Yi = 1 Jia), max 4 Jia = 100.

CREATE TABLE IF NOT EXISTS character_forge_sacrifice (
    char_id    INTEGER PRIMARY KEY,
    bing_count INTEGER NOT NULL DEFAULT 0 CHECK (bing_count >= 0),
    yi_count   INTEGER NOT NULL DEFAULT 0 CHECK (yi_count >= 0),
    jia_count  INTEGER NOT NULL DEFAULT 0 CHECK (jia_count >= 0),
    updated_at INTEGER NOT NULL
);
