//! Startup redline validator for the Pet Skill Catalog (`pet_skills_general.toml` + `pet_skills_special.toml`).
//!
//! Enforces:
//! - Hard limits: `max_skills_per_pet == 9`, `max_special_skills_per_pet == 2`
//! - 38 paired general skill families (Low + High = 76) and 10 special skills (total 86)
//! - Global ID & Chinese display name uniqueness with ZERO collision against:
//!   (a) classic Shenwu pet skill names, (b) hero class skills/passives/talents, (c) 24 tactical artifacts
//! - High-tier naming convention (`高阶·<low_name>`), active profile validity, non-empty semantic_tags/VFX
//! - Complete legacy migration coverage for all 15 v2.2 pet traits

use std::collections::HashSet;

use crate::pet_skill_schema::{PetSkillActiveProfile, PetSkillTrigger};
use crate::validate::DataValidationError;
use crate::GameData;

const TABLE: &str = "pet_skills.toml";

/// Banned Shenwu / classic turn-based pet skill names (zero verbatim name copying redline).
pub const SHENWU_BANNED_SKILL_NAMES: &[&str] = &[
    "必杀", "连击", "偷袭", "吸血", "强力", "夜战", "勇敢", "追击", "气势", "审判", "驱鬼",
    "冲击", "恐吓", "报复", "逆击", "精准", "强壮", "神佑复生", "保命", "鬼魂术", "防御",
    "幸运", "敏捷", "飞行", "反击", "反震", "隐身", "感知", "灵敏", "永恒", "再生", "冥思",
    "慧根", "盾气", "法术连击", "法术暴击", "灵蕴", "法术波动", "魔之心", "震慑", "神迹",
    "法术抵抗", "毒", "凝气", "恐怖", "雷动九天", "奔雷咒", "地狱烈火", "水攻", "落岩",
    "泰山压顶", "水漫金山", "剑气四射", "善恶有报", "力劈华山", "壁垒击破", "惊心一剑",
    "舍身一搏", "死亡缠绕", "业报轮回", "嗜血连击", "雷厉风行", "烽火连城",
    "高级必杀", "高级连击", "高级偷袭", "高级吸血", "高级强力", "高级神佑复生", "高级保命",
    "高级鬼魂术", "高级隐身", "高级感知", "高级法术连击", "高级法术暴击",
];

const LEGACY_V22_PET_TRAITS: &[&str] = &[
    "swift_feed",
    "blessed_revive_low",
    "blessed_revive_med",
    "stealth_opening",
    "iron_shell",
    "anti_crit",
    "magic_burst",
    "magic_crit",
    "perception",
    "double_strike",
    "phys_crit",
    "vampiric",
    "guardian_shield",
    "thorns_counter",
    "seal_resist",
];

fn err(msg: impl Into<String>) -> DataValidationError {
    DataValidationError {
        table: TABLE,
        message: msg.into(),
    }
}

pub fn validate_pet_skills(data: &GameData, errors: &mut Vec<DataValidationError>) {
    let book = &data.pet_skills;

    // 1. Structural hard caps
    if book.max_skills_per_pet != 9 {
        errors.push(err(format!(
            "max_skills_per_pet must be 9, got {}",
            book.max_skills_per_pet
        )));
    }
    if book.max_special_skills_per_pet != 2 {
        errors.push(err(format!(
            "max_special_skills_per_pet must be 2, got {}",
            book.max_special_skills_per_pet
        )));
    }
    if book.general_families.len() < 38 {
        errors.push(err(format!(
            "expected >= 38 general skill families, got {}",
            book.general_families.len()
        )));
    }
    if book.special_skills.len() < 10 {
        errors.push(err(format!(
            "expected >= 10 special pet skills, got {}",
            book.special_skills.len()
        )));
    }

    // 2. Collect forbidden collision names (Shenwu + class skills/passives/talents + artifacts)
    let shenwu_banned: HashSet<&str> = SHENWU_BANNED_SKILL_NAMES.iter().copied().collect();
    let mut existing_game_names: HashSet<&str> = HashSet::new();
    for cls in &data.classes.classes {
        existing_game_names.insert(cls.passive.name.as_str());
        for s in &cls.skills {
            existing_game_names.insert(s.name.as_str());
        }
        for t in &cls.talents {
            existing_game_names.insert(t.name.as_str());
        }
    }
    for art in &data.artifacts.artifacts {
        existing_game_names.insert(art.name.as_str());
    }

    // 3. Validate all general skill families (Low <-> High pairs)
    let mut seen_families = HashSet::new();
    let mut seen_ids = HashSet::new();
    let mut seen_names = HashSet::new();
    let mut covered_legacy = HashSet::new();

    for fam in &book.general_families {
        if fam.family_id.trim().is_empty() || !seen_families.insert(fam.family_id.as_str()) {
            errors.push(err(format!("invalid or duplicate family_id '{}'", fam.family_id)));
        }
        if fam.semantic_tags.is_empty() {
            errors.push(err(format!("family '{}' missing semantic_tags", fam.family_id)));
        }
        if fam.vfx_asset_id.trim().is_empty() {
            errors.push(err(format!("family '{}' missing vfx_asset_id", fam.family_id)));
        }

        let expected_high_name = format!("高阶·{}", fam.low.name);
        if fam.high.name != expected_high_name {
            errors.push(err(format!(
                "family '{}' high skill name '{}' must match '{}'",
                fam.family_id, fam.high.name, expected_high_name
            )));
        }

        for (label, spec) in [("low", &fam.low), ("high", &fam.high)] {
            check_skill_identity(
                &spec.id,
                &spec.name,
                &spec.description,
                &mut seen_ids,
                &mut seen_names,
                &shenwu_banned,
                &existing_game_names,
                errors,
            );
            check_trigger_active(
                &spec.id,
                fam.trigger,
                spec.active.as_ref(),
                label,
                errors,
            );
        }

        // Strict progression: high tier should not be weaker than low tier when using active power
        if let (Some(la), Some(ha)) = (&fam.low.active, &fam.high.active) {
            if ha.power_pct < la.power_pct || ha.max_targets < la.max_targets {
                errors.push(err(format!(
                    "family '{}' high active spell must be >= low active spell in power/targets",
                    fam.family_id
                )));
            }
        }

        for lt in &fam.legacy_traits {
            if !covered_legacy.insert(lt.as_str()) {
                errors.push(err(format!("duplicate legacy trait mapping '{}'", lt)));
            }
        }
    }

    // 4. Validate all special skills
    for sp in &book.special_skills {
        if sp.semantic_tags.is_empty() {
            errors.push(err(format!("special skill '{}' missing semantic_tags", sp.id)));
        }
        if sp.vfx_asset_id.trim().is_empty() {
            errors.push(err(format!("special skill '{}' missing vfx_asset_id", sp.id)));
        }
        check_skill_identity(
            &sp.id,
            &sp.name,
            &sp.description,
            &mut seen_ids,
            &mut seen_names,
            &shenwu_banned,
            &existing_game_names,
            errors,
        );
        check_trigger_active(&sp.id, sp.trigger, sp.active.as_ref(), "special", errors);
    }

    // 5. Ensure all 15 v2.2 legacy traits are losslessly mapped
    for &legacy in LEGACY_V22_PET_TRAITS {
        if !covered_legacy.contains(legacy) {
            errors.push(err(format!(
                "v2.2 legacy pet trait '{}' is not mapped to any general skill family",
                legacy
            )));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn check_skill_identity<'a>(
    id: &'a str,
    name: &'a str,
    description: &str,
    seen_ids: &mut HashSet<&'a str>,
    seen_names: &mut HashSet<&'a str>,
    shenwu_banned: &HashSet<&str>,
    existing_game_names: &HashSet<&str>,
    errors: &mut Vec<DataValidationError>,
) {
    if id.trim().is_empty() || !seen_ids.insert(id) {
        errors.push(err(format!("invalid or duplicate pet skill id '{}'", id)));
    }
    if name.trim().is_empty() || !seen_names.insert(name) {
        errors.push(err(format!("invalid or duplicate pet skill name '{}'", name)));
    }
    if description.trim().is_empty() {
        errors.push(err(format!("pet skill '{}' missing description", id)));
    }
    let stripped = name.strip_prefix("高阶·").unwrap_or(name);
    if shenwu_banned.contains(name) || shenwu_banned.contains(stripped) {
        errors.push(err(format!(
            "pet skill '{}' name '{}' violates zero-overlap Shenwu naming redline",
            id, name
        )));
    }
    if existing_game_names.contains(name) || existing_game_names.contains(stripped) {
        errors.push(err(format!(
            "pet skill '{}' name '{}' collides with existing class skill/talent/artifact name",
            id, name
        )));
    }
}

fn check_trigger_active(
    id: &str,
    trigger: PetSkillTrigger,
    active: Option<&PetSkillActiveProfile>,
    tier_label: &str,
    errors: &mut Vec<DataValidationError>,
) {
    match (trigger, active) {
        (PetSkillTrigger::Active, None) => {
            errors.push(err(format!(
                "active pet skill '{}' ({tier_label}) must define an [active] profile",
                id
            )));
        }
        (PetSkillTrigger::Active, Some(a)) => {
            if a.mp_cost == 0 || a.max_targets == 0 || a.hits == 0 || a.speed_factor <= 0.0 {
                errors.push(err(format!(
                    "active pet skill '{}' ({tier_label}) has invalid mp/targets/hits/speed",
                    id
                )));
            }
        }
        (_, Some(_)) => {
            errors.push(err(format!(
                "non-active pet skill '{}' ({tier_label}) must not define an [active] profile",
                id
            )));
        }
        _ => {}
    }
}
