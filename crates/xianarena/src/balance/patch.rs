//! Declarative in-memory numerical balance patch overlay (`BalancePatch`) for `GameData`.
//!
//! Clones production `GameData` without modifying any disk TOML table, applies typed
//! multiplicative/additive/absolute overrides across equipment, affixes, gems, potential tiers,
//! enlightenment, hero/pet skills, artifacts, and pet multipliers, and runs `validate_game_data`
//! to report any redline alerts cleanly.

use std::fs;
use std::path::Path;

use game_data::{
    validate_game_data, EnlightenmentSchool, EquipSlot, GameData, GemKind, Grade,
    GradeStatRanges, IntRange,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum PatchError {
    #[error("I/O error loading balance patch: {0}")]
    Io(#[from] std::io::Error),
    #[error("TOML parse error in balance patch: {0}")]
    Toml(#[from] toml::de::Error),
    #[error("JSON parse error in balance patch: {0}")]
    Json(#[from] serde_json::Error),
    #[error("patch target not found: {0}")]
    TargetNotFound(String),
    #[error("strict redline validation failed: {0:?}")]
    RedlineRejected(Vec<String>),
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BalancePatch {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub equipment_slots: Vec<EquipSlotPatch>,
    #[serde(default)]
    pub affixes: Vec<AffixPatch>,
    #[serde(default)]
    pub gems: Vec<GemPatch>,
    #[serde(default)]
    pub potential_levels: Vec<PotentialLevelPatch>,
    #[serde(default)]
    pub enlightenments: Vec<EnlightenmentPatch>,
    #[serde(default)]
    pub hero_skills: Vec<SkillPatch>,
    #[serde(default)]
    pub pet_skills: Vec<SkillPatch>,
    #[serde(default)]
    pub artifacts: Vec<ArtifactPatch>,
    #[serde(default)]
    pub pets: Vec<PetRolePatch>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EquipSlotPatch {
    pub slot: EquipSlot,
    #[serde(default)]
    pub grade: Option<Grade>,
    #[serde(default)]
    pub primary_mult: Option<f32>,
    #[serde(default)]
    pub primary_add: Option<i32>,
    #[serde(default)]
    pub secondary_mult: Option<f32>,
    #[serde(default)]
    pub secondary_add: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AffixPatch {
    pub affix_id: String,
    #[serde(default)]
    pub grade: Option<Grade>,
    #[serde(default)]
    pub mult: Option<f32>,
    #[serde(default)]
    pub add: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GemPatch {
    pub kind: GemKind,
    #[serde(default)]
    pub value_per_level: Option<u32>,
    #[serde(default)]
    pub value_mult: Option<f32>,
    #[serde(default)]
    pub value_add: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PotentialLevelPatch {
    pub gem_level: u8,
    pub extra_main_stat_pct: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnlightenmentPatch {
    pub school: EnlightenmentSchool,
    #[serde(default)]
    pub range_mult: Option<f32>,
    #[serde(default)]
    pub resonance_2_val: Option<u32>,
    #[serde(default)]
    pub resonance_4_val: Option<u32>,
    #[serde(default)]
    pub resonance_6_val: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillPatch {
    pub skill_id: String,
    #[serde(default)]
    pub power_pct: Option<f32>,
    #[serde(default)]
    pub power_mult: Option<f32>,
    #[serde(default)]
    pub mp_cost: Option<u32>,
    #[serde(default)]
    pub speed_factor: Option<f32>,
    #[serde(default)]
    pub ignore_def_pct: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArtifactPatch {
    pub artifact_id: String,
    #[serde(default)]
    pub rage_cost: Option<u16>,
    #[serde(default)]
    pub power_pct: Option<f32>,
    #[serde(default)]
    pub power_mult: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PetRolePatch {
    pub archetype_id: String,
    #[serde(default)]
    pub hp_mult: Option<f32>,
    #[serde(default)]
    pub mp_mult: Option<f32>,
    #[serde(default)]
    pub patk_mult: Option<f32>,
    #[serde(default)]
    pub pdef_mult: Option<f32>,
    #[serde(default)]
    pub matk_mult: Option<f32>,
    #[serde(default)]
    pub mdef_mult: Option<f32>,
    #[serde(default)]
    pub spd_mult: Option<f32>,
}

/// Patched in-memory `GameData` accompanied by applied diff log & redline validation audit.
#[derive(Debug, Clone)]
pub struct PatchedGameData {
    pub patch_id: String,
    pub patch_name: String,
    pub data: GameData,
    pub changes_applied: Vec<String>,
    pub redlines_passed: bool,
    pub redline_warnings: Vec<String>,
}

fn scale_int_range(r: &mut IntRange, mult: Option<f32>, add: Option<i32>) {
    let m = mult.unwrap_or(1.0);
    let a = add.unwrap_or(0);
    let new_min = ((r.min as f32 * m).round() as i64 + a as i64).max(1) as u32;
    let new_max = ((r.max as f32 * m).round() as i64 + a as i64).max(new_min as i64) as u32;
    r.min = new_min;
    r.max = new_max;
}

fn scale_grade_ranges(
    ranges: &mut GradeStatRanges,
    grade: Option<Grade>,
    mult: Option<f32>,
    add: Option<i32>,
) {
    match grade {
        Some(Grade::Wu) => {
            let mut r = ranges.wu_range();
            scale_int_range(&mut r, mult, add);
            ranges.wu = Some(r);
        }
        Some(Grade::Ding) => scale_int_range(&mut ranges.ding, mult, add),
        Some(Grade::Bing) => scale_int_range(&mut ranges.bing, mult, add),
        Some(Grade::Yi) => scale_int_range(&mut ranges.yi, mult, add),
        Some(Grade::Jia) => scale_int_range(&mut ranges.jia, mult, add),
        None => {
            if let Some(ref mut w) = ranges.wu {
                scale_int_range(w, mult, add);
            }
            scale_int_range(&mut ranges.ding, mult, add);
            scale_int_range(&mut ranges.bing, mult, add);
            scale_int_range(&mut ranges.yi, mult, add);
            scale_int_range(&mut ranges.jia, mult, add);
        }
    }
}

/// Load a `BalancePatch` from a `.toml` or `.json` file on disk.
pub fn load_patch_from_file(path: &Path) -> Result<BalancePatch, PatchError> {
    let raw = fs::read_to_string(path)?;
    let is_json = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("json"));
    if is_json {
        Ok(serde_json::from_str(&raw)?)
    } else {
        Ok(toml::from_str(&raw)?)
    }
}

/// Clone `base` `GameData`, apply all overrides in `patch`, and run `validate_game_data`.
/// When `strict_redlines == true`, any validation error returns `Err(PatchError::RedlineRejected)`.
pub fn apply_balance_patch(
    base: &GameData,
    patch: &BalancePatch,
    strict_redlines: bool,
) -> Result<PatchedGameData, PatchError> {
    let mut data = base.clone();
    let mut changes = Vec::new();

    // 1. Equipment slots
    for ep in &patch.equipment_slots {
        let slot_spec = data
            .equipment
            .slots
            .iter_mut()
            .find(|s| s.slot == ep.slot)
            .ok_or_else(|| PatchError::TargetNotFound(format!("equip_slot:{:?}", ep.slot)))?;
        if ep.primary_mult.is_some() || ep.primary_add.is_some() {
            scale_grade_ranges(
                &mut slot_spec.primary_ranges,
                ep.grade,
                ep.primary_mult,
                ep.primary_add,
            );
            changes.push(format!(
                "equip.{:?}.primary(grade={:?}): mult={:?} add={:?}",
                ep.slot, ep.grade, ep.primary_mult, ep.primary_add
            ));
        }
        if ep.secondary_mult.is_some() || ep.secondary_add.is_some() {
            scale_grade_ranges(
                &mut slot_spec.secondary_ranges,
                ep.grade,
                ep.secondary_mult,
                ep.secondary_add,
            );
            changes.push(format!(
                "equip.{:?}.secondary(grade={:?}): mult={:?} add={:?}",
                ep.slot, ep.grade, ep.secondary_mult, ep.secondary_add
            ));
        }
    }

    // 2. Random sub-affixes
    for ap in &patch.affixes {
        let afx = data
            .equipment
            .affix_pool
            .iter_mut()
            .find(|a| a.id == ap.affix_id)
            .ok_or_else(|| PatchError::TargetNotFound(format!("affix:{}", ap.affix_id)))?;
        scale_grade_ranges(&mut afx.ranges, ap.grade, ap.mult, ap.add);
        changes.push(format!(
            "affix.{}(grade={:?}): mult={:?} add={:?}",
            ap.affix_id, ap.grade, ap.mult, ap.add
        ));
    }

    // 3. Gems
    for gp in &patch.gems {
        let gem = data
            .gems
            .gems
            .iter_mut()
            .find(|g| g.kind == gp.kind)
            .ok_or_else(|| PatchError::TargetNotFound(format!("gem:{:?}", gp.kind)))?;
        let before = gem.value_per_level;
        let mut next = gp.value_per_level.unwrap_or(before) as f32;
        if let Some(m) = gp.value_mult {
            next *= m;
        }
        if let Some(a) = gp.value_add {
            next += a as f32;
        }
        gem.value_per_level = next.round().max(1.0) as u32;
        changes.push(format!(
            "gem.{:?}.value_per_level: {} -> {}",
            gp.kind, before, gem.value_per_level
        ));
    }

    // 4. Potential Lv7..=10 bonus %
    for pp in &patch.potential_levels {
        let row = data
            .gems
            .potential_bonus_pct_by_level
            .iter_mut()
            .find(|p| p.gem_level == pp.gem_level)
            .ok_or_else(|| {
                PatchError::TargetNotFound(format!("potential_level:{}", pp.gem_level))
            })?;
        let before = row.extra_main_stat_pct;
        row.extra_main_stat_pct = pp.extra_main_stat_pct.max(0.0);
        changes.push(format!(
            "potential.lv{}.extra_main_stat_pct: {:.1}% -> {:.1}%",
            pp.gem_level, before, row.extra_main_stat_pct
        ));
    }

    // 5. Enlightenment schools & 2/4/6 resonance
    for enp in &patch.enlightenments {
        let sch = data
            .enlightenment
            .schools
            .iter_mut()
            .find(|s| s.school == enp.school)
            .ok_or_else(|| {
                PatchError::TargetNotFound(format!("enlightenment:{:?}", enp.school))
            })?;
        if let Some(m) = enp.range_mult {
            scale_grade_ranges(&mut sch.ranges, None, Some(m), None);
            changes.push(format!("enlightenment.{:?}.ranges: *={:.3}", enp.school, m));
        }
        for (pieces, opt_val) in [
            (2u8, enp.resonance_2_val),
            (4u8, enp.resonance_4_val),
            (6u8, enp.resonance_6_val),
        ] {
            if let Some(v) = opt_val {
                if let Some(res) = sch.resonances.iter_mut().find(|r| r.pieces == pieces) {
                    let before = res.bonus_value;
                    res.bonus_value = v;
                    changes.push(format!(
                        "enlightenment.{:?}.res_{}pc: {} -> {}",
                        enp.school, pieces, before, v
                    ));
                }
            }
        }
    }

    // 6. Hero skills
    for sp in &patch.hero_skills {
        let sk = data
            .classes
            .classes
            .iter_mut()
            .flat_map(|c| c.skills.iter_mut())
            .find(|s| s.id == sp.skill_id)
            .ok_or_else(|| PatchError::TargetNotFound(format!("hero_skill:{}", sp.skill_id)))?;
        let before_pow = sk.power_pct;
        if let Some(p) = sp.power_pct {
            sk.power_pct = p.max(0.0);
        }
        if let Some(m) = sp.power_mult {
            sk.power_pct = (sk.power_pct * m).max(0.0);
        }
        if let Some(mp) = sp.mp_cost {
            sk.mp_cost = mp;
        }
        if let Some(sf) = sp.speed_factor {
            sk.speed_factor = sf.max(0.1);
        }
        if let Some(ig) = sp.ignore_def_pct {
            sk.ignore_def_pct = ig.clamp(0.0, 100.0);
        }
        changes.push(format!(
            "hero_skill.{}: power {:.1}%->{:.1}%, mp={}, spd={:.2}, ign={:.1}%",
            sp.skill_id, before_pow, sk.power_pct, sk.mp_cost, sk.speed_factor, sk.ignore_def_pct
        ));
    }

    // 7. Pet active skills
    for sp in &patch.pet_skills {
        let sk = data
            .pets
            .archetypes
            .iter_mut()
            .flat_map(|p| p.active_skills.iter_mut())
            .find(|s| s.id == sp.skill_id)
            .ok_or_else(|| PatchError::TargetNotFound(format!("pet_skill:{}", sp.skill_id)))?;
        let before_pow = sk.power_pct;
        if let Some(p) = sp.power_pct {
            sk.power_pct = p.max(0.0);
        }
        if let Some(m) = sp.power_mult {
            sk.power_pct = (sk.power_pct * m).max(0.0);
        }
        if let Some(mp) = sp.mp_cost {
            sk.mp_cost = mp;
        }
        if let Some(sf) = sp.speed_factor {
            sk.speed_factor = sf.max(0.1);
        }
        if let Some(ig) = sp.ignore_def_pct {
            sk.ignore_def_pct = ig.clamp(0.0, 100.0);
        }
        changes.push(format!(
            "pet_skill.{}: power {:.1}%->{:.1}%, mp={}, spd={:.2}",
            sp.skill_id, before_pow, sk.power_pct, sk.mp_cost, sk.speed_factor
        ));
    }

    // 8. Tactical artifacts
    for ap in &patch.artifacts {
        let art = data
            .artifacts
            .artifacts
            .iter_mut()
            .find(|a| a.id == ap.artifact_id)
            .ok_or_else(|| PatchError::TargetNotFound(format!("artifact:{}", ap.artifact_id)))?;
        let before_rage = art.rage_cost;
        let before_pow = art.power_pct;
        if let Some(r) = ap.rage_cost {
            art.rage_cost = r;
        }
        if let Some(p) = ap.power_pct {
            art.power_pct = p.max(0.0);
        }
        if let Some(m) = ap.power_mult {
            art.power_pct = (art.power_pct * m).max(0.0);
        }
        changes.push(format!(
            "artifact.{}: rage {}->{}, power {:.1}%->{:.1}%",
            ap.artifact_id, before_rage, art.rage_cost, before_pow, art.power_pct
        ));
    }

    // 9. Summon pet role multipliers
    for pp in &patch.pets {
        let arch = data
            .pets
            .archetypes
            .iter_mut()
            .find(|p| p.id == pp.archetype_id)
            .ok_or_else(|| PatchError::TargetNotFound(format!("pet:{}", pp.archetype_id)))?;
        if let Some(m) = pp.hp_mult {
            arch.role_multipliers.hp *= m;
        }
        if let Some(m) = pp.mp_mult {
            arch.role_multipliers.mp *= m;
        }
        if let Some(m) = pp.patk_mult {
            arch.role_multipliers.patk *= m;
        }
        if let Some(m) = pp.pdef_mult {
            arch.role_multipliers.pdef *= m;
        }
        if let Some(m) = pp.matk_mult {
            arch.role_multipliers.matk *= m;
        }
        if let Some(m) = pp.mdef_mult {
            arch.role_multipliers.mdef *= m;
        }
        if let Some(m) = pp.spd_mult {
            arch.role_multipliers.spd *= m;
        }
        changes.push(format!(
            "pet.{}.role_multipliers updated (hp={:.2}, patk={:.2}, matk={:.2}, spd={:.2})",
            pp.archetype_id,
            arch.role_multipliers.hp,
            arch.role_multipliers.patk,
            arch.role_multipliers.matk,
            arch.role_multipliers.spd
        ));
    }

    let (redlines_passed, redline_warnings) = match validate_game_data(&data) {
        Ok(()) => (true, Vec::new()),
        Err(errs) => (
            false,
            errs.into_iter()
                .map(|e| format!("[{}] {}", e.table, e.message))
                .collect(),
        ),
    };

    if strict_redlines && !redlines_passed {
        return Err(PatchError::RedlineRejected(redline_warnings));
    }

    Ok(PatchedGameData {
        patch_id: patch.id.clone(),
        patch_name: patch.name.clone(),
        data,
        changes_applied: changes,
        redlines_passed,
        redline_warnings,
    })
}
