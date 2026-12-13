-- 《仙盟斩道》 组队与自由阵法持久化 Schema (v2)
-- 保存角色作为队长时的常用 5 槽自由布阵坐标与 5 效组队效果偏好

CREATE TABLE IF NOT EXISTS character_formation_presets (
    char_id     INTEGER PRIMARY KEY REFERENCES characters(char_id) ON DELETE CASCADE,
    slots_json  TEXT NOT NULL,
    updated_at  INTEGER NOT NULL
);
