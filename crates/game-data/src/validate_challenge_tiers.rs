//! Startup invariant validator for `challenge_tiers.toml` (`XianTier` 1★ 戊- .. 7★ 甲+ ladder).
//!
//! Enforces strict monotonicity, Tiangan grade anchors (`戊-` 0-gem weakened, `甲` full Jia + Lv6 safe gems,
//! `甲+` full burn + Lv10 potential gems + burned Jia pet), zero direct equipment drop redline,
//! ultra-rare treasure multiplier hard cap (`<= 2.20x`), and complete coverage of all 7 dialogue challenges.

use std::collections::HashSet;

use crate::challenge_tier_schema::{
    ChallengeStar, DialogueChallengeKind, StarTierRuleSpec, MAX_CHALLENGE_RARE_TREASURE_MULT_BPS,
};
use crate::validate::DataValidationError;
use crate::{GameData, Grade};

const TABLE: &str = "challenge_tiers.toml";
const BPS_ONE: u32 = 10_000;

/// Validate `data.challenge_tiers` against all XianTier domain and economic redlines.
pub fn validate_challenge_tiers(
    data: &GameData,
    activity_ids: &HashSet<&str>,
    errors: &mut Vec<DataValidationError>,
) {
    let cfg = &data.challenge_tiers;
    if cfg.schema_version == 0 {
        errors.push(DataValidationError::new(TABLE, "schema_version must be >= 1"));
    }
    if cfg.allow_direct_equip_drop {
        errors.push(DataValidationError::new(
            TABLE,
            "allow_direct_equip_drop must remain false (Craft -> Identify economic redline)",
        ));
    }
    if cfg.rare_treasure_mult_cap_bps < BPS_ONE
        || cfg.rare_treasure_mult_cap_bps > MAX_CHALLENGE_RARE_TREASURE_MULT_BPS
    {
        errors.push(DataValidationError::new(
            TABLE,
            format!(
                "rare_treasure_mult_cap_bps must be within {}..={}, got {}",
                BPS_ONE, MAX_CHALLENGE_RARE_TREASURE_MULT_BPS, cfg.rare_treasure_mult_cap_bps
            ),
        ));
    }

    validate_tier_list(data, errors);
    validate_dialogue_bindings(data, activity_ids, errors);
}

fn validate_tier_list(data: &GameData, errors: &mut Vec<DataValidationError>) {
    let cfg = &data.challenge_tiers;
    let expected = ChallengeStar::all();
    if cfg.tiers.len() != expected.len() {
        errors.push(DataValidationError::new(
            TABLE,
            format!("Expected exactly {} star tiers, got {}", expected.len(), cfg.tiers.len()),
        ));
    }

    let mut seen = HashSet::new();
    for (idx, tier) in cfg.tiers.iter().enumerate() {
        if !seen.insert(tier.star) {
            errors.push(DataValidationError::new(
                TABLE,
                format!("Duplicate star tier {:?}", tier.star),
            ));
        }
        if let Some(&want) = expected.get(idx) {
            if tier.star != want {
                errors.push(DataValidationError::new(
                    TABLE,
                    format!("tiers[{idx}] must be {:?} in ascending order, got {:?}", want, tier.star),
                ));
            }
        }
        validate_single_tier(data, tier, errors);
        if idx > 0 {
            validate_monotonic_step(&cfg.tiers[idx - 1], tier, errors);
        }
    }
}

fn validate_single_tier(
    data: &GameData,
    t: &StarTierRuleSpec,
    errors: &mut Vec<DataValidationError>,
) {
    let safe_gem = data.gems.max_safe_level;
    let max_gem = data.gems.max_potential_level;
    let max_pet_skills = data.pet_skills.max_skills_per_pet as u8;
    let max_pet_specials = data.pet_skills.max_special_skills_per_pet as u8;
    let cap_rare = data.challenge_tiers.rare_treasure_mult_cap_bps;

    if t.label.trim().is_empty() || t.subtitle.trim().is_empty() {
        errors.push(DataValidationError::new(
            TABLE,
            format!("{:?}: label and subtitle must not be empty", t.star),
        ));
    }
    if t.equip_grade != t.star.base_grade() {
        errors.push(DataValidationError::new(
            TABLE,
            format!("{:?}: equip_grade {:?} must match base_grade {:?}", t.star, t.equip_grade, t.star.base_grade()),
        ));
    }
    if t.pet_grade != t.star.base_grade() {
        errors.push(DataValidationError::new(
            TABLE,
            format!("{:?}: pet_grade {:?} must match base_grade {:?}", t.star, t.pet_grade, t.star.base_grade()),
        ));
    }
    if t.gem_level > max_gem {
        errors.push(DataValidationError::new(
            TABLE,
            format!("{:?}: gem_level {} exceeds max_potential_level {}", t.star, t.gem_level, max_gem),
        ));
    }
    let expected_potential = t.gem_level > safe_gem;
    if t.potential_active != expected_potential {
        errors.push(DataValidationError::new(
            TABLE,
            format!(
                "{:?}: potential_active ({}) must equal (gem_level {} > max_safe_level {})",
                t.star, t.potential_active, t.gem_level, safe_gem
            ),
        ));
    }
    if t.enlightenment_pieces > 6 {
        errors.push(DataValidationError::new(
            TABLE,
            format!("{:?}: enlightenment_pieces {} exceeds 6 equip slots", t.star, t.enlightenment_pieces),
        ));
    }
    if t.pet_min_skills == 0
        || t.pet_min_skills > t.pet_max_skills
        || t.pet_max_skills > max_pet_skills
        || t.pet_special_skills > max_pet_specials
        || t.pet_high_skills.saturating_add(t.pet_special_skills) > t.pet_max_skills
    {
        errors.push(DataValidationError::new(
            TABLE,
            format!(
                "{:?}: invalid pet skill counts min={} max={} high={} special={}",
                t.star, t.pet_min_skills, t.pet_max_skills, t.pet_high_skills, t.pet_special_skills
            ),
        ));
    }
    if t.artifact_slots > 10 {
        errors.push(DataValidationError::new(
            TABLE,
            format!("{:?}: artifact_slots {} exceeds 10-slot cap", t.star, t.artifact_slots),
        ));
    }
    if t.rare_treasure_mult_bps > cap_rare {
        errors.push(DataValidationError::new(
            TABLE,
            format!(
                "{:?}: rare_treasure_mult_bps {} exceeds cap {}",
                t.star, t.rare_treasure_mult_bps, cap_rare
            ),
        ));
    }
    if t.silver_mult_bps == 0 || t.material_qty_mult_bps == 0 || t.vigor_mult_bps == 0 {
        errors.push(DataValidationError::new(
            TABLE,
            format!("{:?}: reward & vigor multipliers must be > 0", t.star),
        ));
    }

    validate_star_anchors(t, safe_gem, max_gem, errors);
}

fn validate_star_anchors(
    t: &StarTierRuleSpec,
    safe_gem: u8,
    max_gem: u8,
    errors: &mut Vec<DataValidationError>,
) {
    match t.star {
        ChallengeStar::Star1WuMinus => {
            if t.gem_level != 0 {
                errors.push(DataValidationError::new(
                    TABLE,
                    format!("1★ 戊- must enforce 0 gems, got gem_level={}", t.gem_level),
                ));
            }
            if t.equip_scale_bps >= BPS_ONE || t.base_stat_scale_bps >= BPS_ONE {
                errors.push(DataValidationError::new(
                    TABLE,
                    "1★ 戊- must weaken Wu baseline (equip_scale_bps & base_stat_scale_bps < 10000)",
                ));
            }
            if t.equip_burn_active || t.pet_burn_active || t.potential_active || t.enlightenment_pieces != 0 {
                errors.push(DataValidationError::new(
                    TABLE,
                    "1★ 戊- must disable burn, potential, and enlightenment",
                ));
            }
        }
        ChallengeStar::Star6Jia => {
            if t.gem_level != safe_gem || t.equip_burn_active || t.pet_burn_active || t.potential_active {
                errors.push(DataValidationError::new(
                    TABLE,
                    format!("6★ 甲 must be non-burn Jia tier with full safe gems (Lv{safe_gem})"),
                ));
            }
        }
        ChallengeStar::Star7JiaPlus => {
            if t.gem_level != max_gem || !t.potential_active || !t.equip_burn_active || !t.pet_burn_active {
                errors.push(DataValidationError::new(
                    TABLE,
                    format!("7★ 甲+ must enable equip_burn, pet_burn, potential_active, and max Lv{max_gem} gems"),
                ));
            }
        }
        _ => {
            if t.equip_burn_active || t.pet_burn_active || t.potential_active || t.gem_level > safe_gem {
                errors.push(DataValidationError::new(
                    TABLE,
                    format!("{:?} must remain non-burn within safe gem levels <= {safe_gem}", t.star),
                ));
            }
        }
    }
}

fn validate_monotonic_step(
    prev: &StarTierRuleSpec,
    curr: &StarTierRuleSpec,
    errors: &mut Vec<DataValidationError>,
) {
    if curr.gem_level <= prev.gem_level {
        errors.push(DataValidationError::new(
            TABLE,
            format!("gem_level must strictly increase from {:?} ({}) to {:?} ({})", prev.star, prev.gem_level, curr.star, curr.gem_level),
        ));
    }
    if curr.silver_mult_bps <= prev.silver_mult_bps {
        errors.push(DataValidationError::new(
            TABLE,
            format!("silver_mult_bps must strictly increase from {:?} ({}) to {:?} ({})", prev.star, prev.silver_mult_bps, curr.star, curr.silver_mult_bps),
        ));
    }
    if curr.material_qty_mult_bps <= prev.material_qty_mult_bps {
        errors.push(DataValidationError::new(
            TABLE,
            format!("material_qty_mult_bps must strictly increase from {:?} ({}) to {:?} ({})", prev.star, prev.material_qty_mult_bps, curr.star, curr.material_qty_mult_bps),
        ));
    }
    if curr.rare_treasure_mult_bps <= prev.rare_treasure_mult_bps {
        errors.push(DataValidationError::new(
            TABLE,
            format!("rare_treasure_mult_bps must strictly increase from {:?} ({}) to {:?} ({})", prev.star, prev.rare_treasure_mult_bps, curr.star, curr.rare_treasure_mult_bps),
        ));
    }
    if curr.vigor_mult_bps <= prev.vigor_mult_bps {
        errors.push(DataValidationError::new(
            TABLE,
            format!("vigor_mult_bps must strictly increase from {:?} ({}) to {:?} ({})", prev.star, prev.vigor_mult_bps, curr.star, curr.vigor_mult_bps),
        ));
    }
    if curr.artifact_slots < prev.artifact_slots
        || curr.initial_rage < prev.initial_rage
        || curr.ai_aggressiveness_bps < prev.ai_aggressiveness_bps
        || curr.enlightenment_pieces < prev.enlightenment_pieces
    {
        errors.push(DataValidationError::new(
            TABLE,
            format!("combat pressure fields must be non-decreasing from {:?} to {:?}", prev.star, curr.star),
        ));
    }
}

fn validate_dialogue_bindings(
    data: &GameData,
    activity_ids: &HashSet<&str>,
    errors: &mut Vec<DataValidationError>,
) {
    let bindings = &data.challenge_tiers.bindings;
    let mut seen_kinds = HashSet::new();
    for b in bindings {
        if !seen_kinds.insert(b.kind) {
            errors.push(DataValidationError::new(
                TABLE,
                format!("Duplicate dialogue challenge binding for {:?}", b.kind),
            ));
        }
        if b.display_name.trim().is_empty() || b.npc_greeting.trim().is_empty() {
            errors.push(DataValidationError::new(
                TABLE,
                format!("Binding {:?} must have non-empty display_name and npc_greeting", b.kind),
            ));
        }
        if b.min_star > b.default_star || b.default_star > b.max_star {
            errors.push(DataValidationError::new(
                TABLE,
                format!(
                    "Binding {:?} star bounds invalid: min={:?}, default={:?}, max={:?}",
                    b.kind, b.min_star, b.default_star, b.max_star
                ),
            ));
        }
        let valid_activity = activity_ids.contains(b.activity_id.as_str())
            || (b.kind == DialogueChallengeKind::PetRealmHourlyBoss
                && b.activity_id == "pet_realm_hourly_boss"
                && !data.pet_realm.hourly_boss_loot_table_id.is_empty());
        if !valid_activity {
            errors.push(DataValidationError::new(
                TABLE,
                format!("Binding {:?} references unknown activity_id '{}'", b.kind, b.activity_id),
            ));
        }
        if b.kind == DialogueChallengeKind::PetRealmHourlyBoss
            && b.preserve_pet_min_grade.is_none_or(|g| g < Grade::Bing)
        {
            errors.push(DataValidationError::new(
                TABLE,
                "PetRealmHourlyBoss binding must preserve_pet_min_grade >= Bing",
            ));
        }
    }

    for kind in DialogueChallengeKind::all() {
        if !seen_kinds.contains(&kind) {
            errors.push(DataValidationError::new(
                TABLE,
                format!("Missing mandatory dialogue challenge binding for {:?}", kind),
            ));
        }
    }
}
