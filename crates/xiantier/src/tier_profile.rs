//! Pure star-tier lookup, UI preview synthesis, and character-to-star readiness evaluation.

use game_data::{ChallengeStar, GameData, Grade, StarTierRuleSpec};
use shared_proto::{CharSnapshot, EquipSnapshot, PetSnapshot};

use crate::error::TierError;
use crate::ports::{CharLoadoutScore, PartyReadinessHint, TierPreviewCard};

/// Lookup the canonical declarative `StarTierRuleSpec` for `star`.
pub fn resolve_tier_spec(data: &GameData, star: ChallengeStar) -> Result<&StarTierRuleSpec, TierError> {
    data.challenge_tier(star)
        .ok_or(TierError::MissingTierSpec(star))
}

/// Pure summary of a character's live equipped gear, gem levels, burn/potential status, and best pet.
pub fn score_character_loadout(
    equipment: &[EquipSnapshot],
    pets: &[PetSnapshot],
) -> CharLoadoutScore {
    let equipped: Vec<&EquipSnapshot> = equipment
        .iter()
        .filter(|e| e.equipped && e.identified)
        .collect();
    let equipped_count = equipped.len().min(6) as u8;

    let (equip_rank_sum, gem_sum, burn_count, pot_count) = equipped.iter().fold(
        (0u32, 0u32, 0u32, 0u32),
        |(r_sum, g_sum, b_cnt, p_cnt), item| {
            let grade_rank = grade_numeric_rank(item.grade);
            (
                r_sum + grade_rank * 100,
                g_sum + (item.gem_level as u32) * 10,
                b_cnt + u32::from(item.burn_active),
                p_cnt + u32::from(item.potential_active),
            )
        },
    );

    let avg_equip_rank_x100 = equip_rank_sum / 6;
    let avg_gem_level_x10 = gem_sum / 6;
    let has_burn_gear = burn_count >= 3;
    let has_potential_gear = pot_count >= 3;

    let best_pet = pets
        .iter()
        .filter(|p| p.loadout_slot.is_some())
        .chain(pets.iter())
        .max_by_key(|p| (grade_numeric_rank(p.grade), u32::from(p.burn_active), p.rating_score));

    let best_pet_grade = best_pet.map(|p| p.grade);
    let has_burn_pet = best_pet.is_some_and(|p| p.burn_active);

    // Composite scale roughly aligned with 100..=760 across 1★ (戊-) .. 7★ (甲+).
    let equip_pts = avg_equip_rank_x100; // 0..500 (Wu=100..Jia=500 across 6 slots)
    let gem_pts = avg_gem_level_x10 * 2; // 0..200 (Lv0=0, Lv6=120, Lv10=200)
    let pet_pts = best_pet_grade.map_or(0, |g| grade_numeric_rank(g) * 20); // 0..100
    let burn_pts = u32::from(has_burn_gear) * 60
        + u32::from(has_potential_gear) * 60
        + u32::from(has_burn_pet) * 40;

    let composite_score = equip_pts + gem_pts + pet_pts + burn_pts;

    CharLoadoutScore {
        equipped_count,
        avg_equip_rank_x100,
        avg_gem_level_x10,
        has_burn_gear,
        has_potential_gear,
        best_pet_grade,
        has_burn_pet,
        composite_score,
    }
}

/// Pure benchmark composite score required to feel evenly matched (`Matched`) against `star`.
pub const fn target_benchmark_score(star: ChallengeStar) -> u32 {
    match star {
        ChallengeStar::Star1WuMinus => 80,
        ChallengeStar::Star2Wu => 160,
        ChallengeStar::Star3Ding => 290,
        ChallengeStar::Star4Bing => 420,
        ChallengeStar::Star5Yi => 560,
        ChallengeStar::Star6Jia => 700,
        ChallengeStar::Star7JiaPlus => 880,
    }
}

/// Compare a character's live loadout score against a candidate `ChallengeStar`.
pub const fn evaluate_party_readiness(
    loadout: CharLoadoutScore,
    star: ChallengeStar,
) -> PartyReadinessHint {
    let target = target_benchmark_score(star);
    let score = loadout.composite_score;
    if score >= target.saturating_add(120) {
        PartyReadinessHint::Easy
    } else if score.saturating_add(70) >= target {
        PartyReadinessHint::Matched
    } else if score.saturating_add(210) >= target {
        PartyReadinessHint::Challenging
    } else {
        PartyReadinessHint::Extreme
    }
}

/// Recommend the highest comfortable `ChallengeStar` (`Easy` or `Matched`) for a character snapshot.
pub fn recommend_star_for_char(char_snap: &CharSnapshot) -> ChallengeStar {
    let score = score_character_loadout(&char_snap.equipment, &char_snap.pets);
    recommend_star_for_score(score)
}

/// Pure score-to-star recommendation helper (used by Agent Fleet & UI defaults).
pub fn recommend_star_for_score(score: CharLoadoutScore) -> ChallengeStar {
    let mut best = ChallengeStar::Star1WuMinus;
    for star in ChallengeStar::all() {
        let hint = evaluate_party_readiness(score, star);
        if matches!(hint, PartyReadinessHint::Easy | PartyReadinessHint::Matched) {
            best = star;
        }
    }
    best
}

/// Build an immutable UI/CLI `TierPreviewCard` for one star option from declarative `GameData`.
pub fn build_tier_preview_card(
    data: &GameData,
    star: ChallengeStar,
    loadout: CharLoadoutScore,
) -> Result<TierPreviewCard, TierError> {
    let spec = resolve_tier_spec(data, star)?;
    let equip_summary = format_equip_summary(spec);
    let gem_summary = format_gem_summary(spec);
    let pet_summary = format_pet_summary(spec);
    let extra_roll_summary = format_extra_roll_summary(spec);

    Ok(TierPreviewCard {
        star,
        tiangan_badge: star.zh_badge().to_string(),
        label: spec.label.clone(),
        subtitle: spec.subtitle.clone(),
        equip_grade: spec.equip_grade,
        equip_summary,
        gem_level: spec.gem_level,
        gem_summary,
        burn_active: spec.equip_burn_active || spec.pet_burn_active,
        potential_active: spec.potential_active,
        pet_grade: spec.pet_grade,
        pet_summary,
        artifact_slots: spec.artifact_slots,
        silver_mult_bps: spec.silver_mult_bps,
        material_qty_mult_bps: spec.material_qty_mult_bps,
        extra_roll_summary,
        rare_treasure_mult_bps: spec.rare_treasure_mult_bps,
        vigor_mult_bps: spec.vigor_mult_bps,
        readiness: evaluate_party_readiness(loadout, star),
    })
}

/// Build the full ordered `1★ 戊-` .. `7★ 甲+` preview card list for UI dialogue panels.
pub fn build_all_tier_preview_cards(
    data: &GameData,
    loadout: CharLoadoutScore,
) -> Result<Vec<TierPreviewCard>, TierError> {
    ChallengeStar::all()
        .into_iter()
        .map(|star| build_tier_preview_card(data, star, loadout))
        .collect()
}

const fn grade_numeric_rank(grade: Grade) -> u32 {
    match grade {
        Grade::Wu => 1,
        Grade::Ding => 2,
        Grade::Bing => 3,
        Grade::Yi => 4,
        Grade::Jia => 5,
    }
}

fn format_equip_summary(spec: &StarTierRuleSpec) -> String {
    if spec.equip_burn_active {
        format!("全套{}燃烧 (+10%)", spec.equip_grade.zh_title())
    } else if spec.equip_scale_bps < 10_000 {
        let pct = spec.equip_scale_bps / 100;
        format!("{}微弱 ({pct}%)", spec.equip_grade.zh_title())
    } else if spec.enlightenment_pieces > 0 {
        format!(
            "全套{} · {}件点化",
            spec.equip_grade.zh_title(),
            spec.enlightenment_pieces
        )
    } else {
        format!("全套{}", spec.equip_grade.zh_title())
    }
}

fn format_gem_summary(spec: &StarTierRuleSpec) -> String {
    if spec.gem_level == 0 {
        "0 宝石".to_string()
    } else if spec.potential_active {
        format!("{} 级满宝石（潜能激活 +50%）", spec.gem_level)
    } else if spec.gem_level == 6 {
        "6 级满安全宝石".to_string()
    } else {
        format!("{} 级常规宝石", spec.gem_level)
    }
}

fn format_pet_summary(spec: &StarTierRuleSpec) -> String {
    if spec.pet_burn_active {
        format!(
            "{}燃魂燃烧 (+10% · {}技/{}特技)",
            spec.pet_grade.zh_title(),
            spec.pet_max_skills,
            spec.pet_special_skills
        )
    } else if spec.pet_aptitude_scale_bps < 10_000 {
        format!(
            "{}弱化灵兽 ({}~{}低技)",
            spec.pet_grade.zh_title(),
            spec.pet_min_skills,
            spec.pet_max_skills
        )
    } else if spec.pet_special_skills > 0 {
        format!(
            "{}召唤兽 ({}~{}技含{}特技)",
            spec.pet_grade.zh_title(),
            spec.pet_min_skills,
            spec.pet_max_skills,
            spec.pet_special_skills
        )
    } else {
        format!(
            "{}召唤兽 ({}~{}技)",
            spec.pet_grade.zh_title(),
            spec.pet_min_skills,
            spec.pet_max_skills
        )
    }
}

fn format_extra_roll_summary(spec: &StarTierRuleSpec) -> String {
    let shift_pct = spec.high_grade_weight_shift_bps / 100;
    let chance_pct = spec.extra_roll_chance_bps / 100;
    match (spec.extra_roll_guaranteed, chance_pct, shift_pct) {
        (g, c, s) if g > 0 && c > 0 => format!("必 +{g} 掷骰（+{c}% 额外）· 高品权重 +{s}%"),
        (g, 0, s) if g > 0 => format!("必 +{g} 掷骰 · 高品权重 +{s}%"),
        (0, c, s) if c > 0 => format!("+{c}% 附加掷骰 · 高品权重 +{s}%"),
        (0, 0, s) if s > 0 => format!("高品权重 +{s}%"),
        _ => "标准掉落池".to_string(),
    }
}
