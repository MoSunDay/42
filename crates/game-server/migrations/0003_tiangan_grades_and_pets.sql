-- 《仙盟斩道》 天干品阶（甲/乙/丙/丁/戊）与宠物系统 v2 持久化迁移 (v3)
-- 1. 角色新增化灵丹余额、低级灵诀书包表
-- 2. character_pets 扩展 9 技结构化字段、三维综合评分、代数血统与世界级帮战燃魂/销毁归档字段
-- 3. 存量历史品阶字符串幂等迁移至天干五阶 (Wu/Ding/Bing/Yi/Jia)

ALTER TABLE characters
    ADD COLUMN pet_upgrade_pills INTEGER NOT NULL DEFAULT 0 CHECK(pet_upgrade_pills >= 0);

ALTER TABLE character_pets
    ADD COLUMN skills_json TEXT NOT NULL DEFAULT '[]';
ALTER TABLE character_pets
    ADD COLUMN rating_score INTEGER NOT NULL DEFAULT 0 CHECK(rating_score >= 0 AND rating_score <= 300);
ALTER TABLE character_pets
    ADD COLUMN generation INTEGER NOT NULL DEFAULT 1 CHECK(generation >= 1);
ALTER TABLE character_pets
    ADD COLUMN lineage_json TEXT;
ALTER TABLE character_pets
    ADD COLUMN burn_active INTEGER NOT NULL DEFAULT 0 CHECK(burn_active IN (0, 1));
ALTER TABLE character_pets
    ADD COLUMN burn_war_epoch INTEGER;
ALTER TABLE character_pets
    ADD COLUMN destroyed_epoch INTEGER;

CREATE INDEX IF NOT EXISTS idx_pets_burn_active
    ON character_pets(burn_active, destroyed_epoch);

CREATE TABLE IF NOT EXISTS character_pet_books (
    char_id    INTEGER NOT NULL REFERENCES characters(char_id) ON DELETE CASCADE,
    skill_id   TEXT NOT NULL,
    count      INTEGER NOT NULL DEFAULT 0 CHECK(count >= 0),
    PRIMARY KEY (char_id, skill_id)
);

-- 幂等归一化历史 D/C/B/A/S -> Wu/Ding/Bing/Yi/Jia
UPDATE items_equipment SET grade = CASE grade
    WHEN 'D' THEN 'Wu' WHEN 'C' THEN 'Ding' WHEN 'B' THEN 'Bing' WHEN 'A' THEN 'Yi' WHEN 'S' THEN 'Jia' ELSE grade END
WHERE grade IN ('D', 'C', 'B', 'A', 'S');

UPDATE character_artifacts SET grade = CASE grade
    WHEN 'D' THEN 'Wu' WHEN 'C' THEN 'Ding' WHEN 'B' THEN 'Bing' WHEN 'A' THEN 'Yi' WHEN 'S' THEN 'Jia' ELSE grade END
WHERE grade IN ('D', 'C', 'B', 'A', 'S');

UPDATE character_pets SET grade = CASE grade
    WHEN 'D' THEN 'Wu' WHEN 'C' THEN 'Ding' WHEN 'B' THEN 'Bing' WHEN 'A' THEN 'Yi' WHEN 'S' THEN 'Jia' ELSE grade END
WHERE grade IN ('D', 'C', 'B', 'A', 'S');

UPDATE market_listings SET grade = CASE grade
    WHEN 'B' THEN 'Bing' WHEN 'A' THEN 'Yi' WHEN 'S' THEN 'Jia' ELSE grade END
WHERE grade IN ('B', 'A', 'S');
