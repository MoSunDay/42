//! Unified pure skill resolver bridging Class skills, Pet System v2 (`data.pet_skills`),
//! and legacy starter pet skills (`data.pet_skill`).

use game_data::{GameData, SkillKind, SkillSpec};

/// Resolve [`SkillKind`] for any class skill, Pet v2 general/special skill, or legacy pet skill.
pub fn resolve_any_skill_kind(data: &GameData, skill_id: &str) -> Option<SkillKind> {
    if let Some(sk) = data.skill(skill_id) {
        return Some(sk.kind);
    }
    if let Some(v2) = data.pet_skills.find_skill(skill_id) {
        return v2.active.map(|a| a.kind);
    }
    data.pet_skill(skill_id).map(|ps| ps.kind)
}

/// Resolve localized Chinese display name for any class skill, Pet v2 skill, or legacy pet skill.
pub fn resolve_any_skill_name(data: &GameData, skill_id: &str) -> Option<String> {
    if let Some(sk) = data.skill(skill_id) {
        return Some(sk.name.clone());
    }
    if let Some(v2) = data.pet_skills.find_skill(skill_id) {
        return Some(v2.name.to_string());
    }
    data.pet_skill(skill_id).map(|ps| ps.name.clone())
}

/// Resolve an owned [`SkillSpec`] for targeting/pre-aim previews across class + Pet v2 + legacy pet skills.
pub fn resolve_any_skill_spec(data: &GameData, skill_id: &str) -> Option<SkillSpec> {
    if let Some(sk) = data.skill(skill_id) {
        return Some(sk.clone());
    }
    if let Some(v2) = data.pet_skills.find_skill(skill_id) {
        let act = v2.active?;
        return Some(SkillSpec {
            id: v2.id.to_string(),
            name: v2.name.to_string(),
            kind: act.kind,
            target: act.target,
            max_targets: act.max_targets,
            mp_cost: act.mp_cost,
            power_pct: act.power_pct,
            hits: act.hits,
            speed_factor: act.speed_factor,
            rest_after_use: false,
            ignore_def_pct: act.ignore_def_pct,
            status_effect: act.status_effect.clone(),
            status_turns: act.status_turns,
            required_talent: None,
            vfx_asset_id: v2.vfx_asset_id.to_string(),
            description: v2.description.to_string(),
        });
    }
    data.pet_skill(skill_id).map(|ps| ps.to_skill_spec())
}
