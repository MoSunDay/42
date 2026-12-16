//! Pure-functional wild summon pet generators for the Pet Progression Realm (`L01` 万灵栖境).
//!
//! Guarantees:
//! - `roll_wild_random_pet`: samples across all 32 archetypes with completely random continuous
//!   aptitude `[100, 220]` and completely random skill count / Low-High / Special combinations,
//!   rated strictly via `evaluate_pet_rating`.
//! - `roll_guaranteed_bing_plus_pet`: constructs diverse hourly visible-encounter summons while
//!   mathematically guaranteeing `grade >= Grade::Bing` (`rating_score >= 120`, tradable `丙/乙/甲`)
//!   with 0% possibility of leaking `Wu` or `Ding` under any seed.

use game_data::{GameData, Grade, HiddenEncounterConfig};
use shared_proto::GameErrorCode;

use crate::error::CoreError;
use crate::pet_rating::{evaluate_pet_rating, normalize_and_dedup_skills};
use crate::pets::{build_rated_pet, PetInstance};
use crate::rng::DeterministicRng;

const BPS_TOTAL: u32 = 10_000;

/// Pure weighted bucket selection from basis-point weights.
pub fn roll_weighted_index(weights: &[u16], rng: &mut DeterministicRng) -> usize {
    if weights.is_empty() {
        return 0;
    }
    let total: u32 = weights.iter().map(|&w| u32::from(w)).sum();
    if total == 0 {
        return rng.gen_index(weights.len());
    }
    let roll = rng.gen_range_u32(0, total - 1);
    let mut acc = 0u32;
    for (idx, &w) in weights.iter().enumerate() {
        acc += u32::from(w);
        if roll < acc {
            return idx;
        }
    }
    weights.len() - 1
}

/// Pure hidden-encounter step-accumulator trigger check (`grace_steps` safe -> escalating -> `pity_steps`).
pub fn roll_pet_realm_hidden_step_trigger(
    cfg: &HiddenEncounterConfig,
    steps_since_last: u16,
    rng: &mut DeterministicRng,
) -> bool {
    if steps_since_last < cfg.grace_steps {
        return false;
    }
    if steps_since_last >= cfg.pity_steps {
        return true;
    }
    let extra_steps = u32::from(steps_since_last.saturating_sub(cfg.grace_steps));
    let chance_bps = (u32::from(cfg.base_step_trigger_bps)
        + extra_steps.saturating_mul(u32::from(cfg.step_escalation_bps)))
    .min(BPS_TOTAL);
    rng.gen_range_u32(0, BPS_TOTAL - 1) < chance_bps
}

/// Pure roll determining how many wild catchable summons appear in a hidden encounter (`0`, `1`, or `2`).
pub fn roll_hidden_encounter_wild_pet_count(
    cfg: &HiddenEncounterConfig,
    lure_active: bool,
    rng: &mut DeterministicRng,
) -> u8 {
    let base = u32::from(cfg.wild_pet_chance_bps);
    let bonus = if lure_active {
        u32::from(cfg.lure_bonus_bps)
    } else {
        0
    };
    let effective_bps = (base + bonus).min(BPS_TOTAL);
    if rng.gen_range_u32(0, BPS_TOTAL - 1) >= effective_bps {
        return 0;
    }
    if cfg.double_wild_chance_bps > 0
        && rng.gen_range_u32(0, BPS_TOTAL - 1) < u32::from(cfg.double_wild_chance_bps)
    {
        2
    } else {
        1
    }
}

/// Draw `target_count` distinct random pet skills across all 38 general families (Low/High) and 10 specials.
fn roll_random_skill_set(
    data: &GameData,
    target_count: usize,
    low_w: u16,
    high_w: u16,
    special_w: u16,
    rng: &mut DeterministicRng,
) -> Vec<String> {
    let cap = target_count.min(data.pet_skills.max_skills_per_pet);
    let max_specials = data.pet_skills.max_special_skills_per_pet;
    let fam_count = data.pet_skills.general_families.len();
    let sp_count = data.pet_skills.special_skills.len();

    let mut used_fams: Vec<usize> = Vec::with_capacity(cap);
    let mut used_specs: Vec<usize> = Vec::with_capacity(max_specials);
    let mut raw: Vec<String> = Vec::with_capacity(cap);

    let tier_weights = [low_w, high_w, special_w];
    let gen_weights = [low_w.max(1), high_w.max(1)];

    for _ in 0..cap {
        let mut tier = roll_weighted_index(&tier_weights, rng);
        if tier == 2 && (used_specs.len() >= max_specials || used_specs.len() >= sp_count) {
            tier = roll_weighted_index(&gen_weights, rng);
        }
        if tier == 2 && sp_count > used_specs.len() {
            let pick = pick_unused_index(sp_count, &used_specs, rng);
            used_specs.push(pick);
            raw.push(data.pet_skills.special_skills[pick].id.clone());
        } else if fam_count > used_fams.len() {
            let pick = pick_unused_index(fam_count, &used_fams, rng);
            used_fams.push(pick);
            let fam = &data.pet_skills.general_families[pick];
            let sid = if tier == 1 { &fam.high.id } else { &fam.low.id };
            raw.push(sid.clone());
        }
    }

    normalize_and_dedup_skills(data, &raw)
}

fn pick_unused_index(total: usize, used: &[usize], rng: &mut DeterministicRng) -> usize {
    let remaining = total.saturating_sub(used.len());
    let target_rank = rng.gen_index(remaining);
    let mut seen = 0usize;
    for idx in 0..total {
        if !used.contains(&idx) {
            if seen == target_rank {
                return idx;
            }
            seen += 1;
        }
    }
    0
}

/// Generate a completely randomized hidden-encounter wild summon (`暗雷`):
/// - Uniformly picks any of the 32 archetypes
/// - Completely random continuous aptitude in `[100, 220]`
/// - Completely random skill count (`1..=6`), general Low/High, and rare Special skills
/// - Evaluated dynamically by `evaluate_pet_rating` (`戊/丁/丙/乙/甲`)
pub fn roll_wild_random_pet(
    data: &GameData,
    pet_id: u64,
    rng: &mut DeterministicRng,
) -> Result<PetInstance, CoreError> {
    if data.pets.archetypes.is_empty() {
        return Err(CoreError::rejected(
            GameErrorCode::InternalError,
            "灵兽图鉴为空，无法生成野生召唤兽",
        ));
    }
    let arch = &data.pets.archetypes[rng.gen_index(data.pets.archetypes.len())];
    let rf = &data.pets.rating_formula;
    let h = &data.pet_realm.hidden_encounter;

    let aptitude = rng.gen_range_u32(u32::from(rf.aptitude_min), u32::from(rf.aptitude_max)) as u16;
    let skill_offset = roll_weighted_index(&h.skill_count_weights_bps, rng);
    let skill_count = (h.min_random_skills + skill_offset).min(h.max_random_skills);
    let skills = roll_random_skill_set(
        data,
        skill_count,
        h.low_skill_weight_bps,
        h.high_skill_weight_bps,
        h.special_skill_weight_bps,
        rng,
    );

    build_rated_pet(data, pet_id, &arch.id, aptitude, skills, 1)
}

/// Generate an hourly visible-encounter wild summon (`明雷`) mathematically guaranteed to be
/// at least `Grade::Bing` (`丙品及以上`, i.e., `丙 / 乙 / 甲`, `tradable == true`) while keeping
/// archetype, aptitude, and skills richly randomized.
pub fn roll_guaranteed_bing_plus_pet(
    data: &GameData,
    pet_id: u64,
    rng: &mut DeterministicRng,
) -> Result<PetInstance, CoreError> {
    if data.pets.archetypes.is_empty() {
        return Err(CoreError::rejected(
            GameErrorCode::InternalError,
            "灵兽图鉴为空，无法生成整点明雷召唤兽",
        ));
    }
    let s = &data.pet_realm.hourly_spawn;
    let floor_grade = s.min_grade.max(Grade::Bing);
    let target_grade = roll_hourly_target_grade(s, floor_grade, rng);
    let arch = &data.pets.archetypes[rng.gen_index(data.pets.archetypes.len())];

    // Phase 1: Diverse randomized sampling tailored to the target grade band (64 fast attempts)
    for _ in 0..64 {
        let (apt, skills) = sample_candidate_for_grade(data, target_grade, rng);
        let (_, rolled_grade) = evaluate_pet_rating(data, apt, &skills);
        if rolled_grade == target_grade && rolled_grade >= floor_grade {
            return build_rated_pet(data, pet_id, &arch.id, apt, skills, 1);
        }
    }

    // Phase 2: Deterministic constructive fallback guaranteeing 100% termination and >= floor_grade
    let (apt, skills) = deterministic_grade_fallback(data, target_grade.max(floor_grade), rng);
    let pet = build_rated_pet(data, pet_id, &arch.id, apt, skills, 1)?;
    if pet.grade < floor_grade || pet.grade < Grade::Bing {
        return Err(CoreError::rejected(
            GameErrorCode::InternalError,
            "整点明雷保底评级校验失败",
        ));
    }
    Ok(pet)
}

fn roll_hourly_target_grade(
    s: &game_data::HourlySpawnConfig,
    floor_grade: Grade,
    rng: &mut DeterministicRng,
) -> Grade {
    let weights = [
        if floor_grade <= Grade::Bing {
            s.grade_weight_bing_bps
        } else {
            0
        },
        if floor_grade <= Grade::Yi {
            s.grade_weight_yi_bps
        } else {
            0
        },
        s.grade_weight_jia_bps.max(1),
    ];
    match roll_weighted_index(&weights, rng) {
        0 => Grade::Bing,
        1 => Grade::Yi,
        _ => Grade::Jia,
    }
}

fn sample_candidate_for_grade(
    data: &GameData,
    target: Grade,
    rng: &mut DeterministicRng,
) -> (u16, Vec<String>) {
    let rf = &data.pets.rating_formula;
    let amin = u32::from(rf.aptitude_min);
    let amax = u32::from(rf.aptitude_max);
    let style = rng.gen_index(3); // 0=balanced, 1=high-aptitude, 2=multi-skill embryo

    let span = amax.saturating_sub(amin).max(1);
    let lerp = |pct: u32| amin + (span * pct) / 100;
    let (apt_lo, apt_hi, sc_lo, sc_hi, low_w, high_w, spec_w) = match target {
        Grade::Bing => match style {
            1 => (lerp(70), amax, 2, 4, 7200, 2400, 400),
            2 => (lerp(17), lerp(70), 4, 6, 6500, 2700, 800),
            _ => (lerp(36), lerp(86), 3, 5, 6200, 3100, 700),
        },
        Grade::Yi => match style {
            1 => (lerp(75), amax, 4, 6, 3600, 5200, 1200),
            2 => (lerp(33), lerp(83), 6, 8, 4800, 3900, 1300),
            _ => (lerp(53), lerp(95), 5, 7, 3800, 4800, 1400),
        },
        _ => match style {
            // Grade::Jia (235..=300)
            1 => (lerp(86), amax, 7, 8, 800, 6800, 2400),
            2 => (lerp(67), amax, 8, 9, 1200, 6200, 2600),
            _ => (lerp(78), amax, 7, 9, 900, 6500, 2600),
        },
    };

    let lo = apt_lo.clamp(amin, amax);
    let hi = apt_hi.clamp(lo, amax);
    let apt = rng.gen_range_u32(lo, hi) as u16;
    let skill_count = rng.gen_range_u32(sc_lo, sc_hi) as usize;
    let skills = roll_random_skill_set(data, skill_count, low_w, high_w, spec_w, rng);
    (apt, skills)
}

fn deterministic_grade_fallback(
    data: &GameData,
    target: Grade,
    rng: &mut DeterministicRng,
) -> (u16, Vec<String>) {
    let rf = &data.pets.rating_formula;
    let skills = match target {
        Grade::Bing => roll_random_skill_set(data, 4, 5000, 5000, 0, rng),
        Grade::Yi => roll_random_skill_set(data, 6, 2000, 6500, 1500, rng),
        _ => {
            // Guarantee 8 skills with 2 specials + 6 high general skills (always reaches Jia at high apt)
            let mut raw = Vec::with_capacity(8);
            let sp_n = data.pet_skills.special_skills.len();
            let mut used_sp = Vec::new();
            for _ in 0..data.pet_skills.max_special_skills_per_pet.min(sp_n) {
                let idx = pick_unused_index(sp_n, &used_sp, rng);
                used_sp.push(idx);
                raw.push(data.pet_skills.special_skills[idx].id.clone());
            }
            let fam_n = data.pet_skills.general_families.len();
            let mut used_fam = Vec::new();
            while raw.len() < 8.min(data.pet_skills.max_skills_per_pet) && used_fam.len() < fam_n {
                let idx = pick_unused_index(fam_n, &used_fam, rng);
                used_fam.push(idx);
                raw.push(data.pet_skills.general_families[idx].high.id.clone());
            }
            normalize_and_dedup_skills(data, &raw)
        }
    };

    let mut matching_apts = Vec::new();
    for apt in rf.aptitude_min..=rf.aptitude_max {
        let (_, g) = evaluate_pet_rating(data, apt, &skills);
        if g == target {
            matching_apts.push(apt);
        }
    }
    let chosen_apt = if !matching_apts.is_empty() {
        matching_apts[rng.gen_index(matching_apts.len())]
    } else {
        rf.aptitude_max
    };
    (chosen_apt, skills)
}
