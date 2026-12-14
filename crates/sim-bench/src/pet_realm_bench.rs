//! Pure-functional Pet Progression Realm (`L01` 万灵栖境) Monte Carlo simulator entrypoint:
//! - 10,000 hidden walking encounters (step curve, 32-archetype uniformity, aptitude/skill/grade)
//! - 2,000 hourly guaranteed Bing+ guardian battles + bare-squad challenge control
//! - 10-epoch 1,000-player pet economy steady-state & gate evaluation

use std::collections::BTreeMap;

use game_core::{
    roll_hidden_encounter_wild_pet_count, roll_pet_realm_hidden_step_trigger, roll_wild_random_pet,
    DeterministicRng,
};
use game_data::{GameData, Grade, PetSkillTier};
use serde::{Deserialize, Serialize};

pub use crate::pet_realm_economy::{
    run_pet_realm_10_epoch_economy_sim, PetRealmEconomyEpoch, PetRealmEconomyReport,
};
pub use crate::pet_realm_report::{evaluate_pet_realm_gates, format_pet_realm_bench_markdown};
pub use crate::pet_realm_hourly_sim::{
    run_hourly_guardian_battle_sim, PetRealmBattleBreakdownRow, PetRealmHourlyBattleBenchReport,
};

/// Statistical summary of 10,000 hidden walking encounters in `L01`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PetRealmHiddenBenchReport {
    pub encounters_simulated: usize,
    pub avg_steps_per_encounter: f64,
    pub min_steps_observed: u16,
    pub max_steps_observed: u16,
    pub baseline_wild_encounter_rate_pct: f64,
    pub lured_wild_encounter_rate_pct: f64,
    pub double_wild_rate_among_wild_pct: f64,
    pub total_wild_pets_rolled: usize,
    pub distinct_archetypes_seen: usize,
    pub archetype_min_count: usize,
    pub archetype_max_count: usize,
    pub archetype_cv_pct: f64,
    pub min_aptitude_observed: u16,
    pub max_aptitude_observed: u16,
    pub avg_aptitude: f64,
    pub skill_count_distribution: BTreeMap<usize, usize>,
    pub low_skill_share_pct: f64,
    pub high_skill_share_pct: f64,
    pub special_skill_share_pct: f64,
    pub grade_distribution: BTreeMap<String, usize>,
    pub natural_bing_plus_rate_pct: f64,
    pub high_skill_seed_rate_pct: f64,
    pub avg_encounters_per_high_skill_seed: f64,
}

/// Complete reproducible calibration report for Pet Progression Realm (`L01`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PetRealmFullBenchReport {
    pub seed: u64,
    pub hidden_10k: PetRealmHiddenBenchReport,
    pub hourly_battles: PetRealmHourlyBattleBenchReport,
    pub economy_10_epoch: PetRealmEconomyReport,
    pub gate_failures: Vec<String>,
    pub all_gates_passed: bool,
}

/// Run deterministic 10,000-encounter hidden walking & wild summon distribution simulation.
pub fn run_hidden_encounter_10k_sim(
    data: &GameData,
    encounters: usize,
    seed: u64,
) -> PetRealmHiddenBenchReport {
    let cfg = &data.pet_realm.hidden_encounter;
    let mut rng = DeterministicRng::new(seed);

    let (mut total_steps, mut min_steps, mut max_steps) = (0u64, u16::MAX, 0u16);
    let (mut baseline_wild_enc, mut lured_wild_enc, mut double_wild_enc) = (0usize, 0usize, 0usize);
    let (mut total_wild_pets, mut next_pet_id) = (0usize, 1u64);

    let mut archetype_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut skill_count_distribution: BTreeMap<usize, usize> = BTreeMap::new();
    let mut grade_distribution: BTreeMap<String, usize> = BTreeMap::new();
    let (mut min_apt, mut max_apt, mut apt_sum) = (u16::MAX, 0u16, 0u64);
    let (mut low_sk, mut high_sk, mut spec_sk) = (0usize, 0usize, 0usize);
    let (mut bing_plus_cnt, mut high_skill_seeds) = (0usize, 0usize);

    for _ in 0..encounters {
        let mut steps = 0u16;
        loop {
            steps = steps.saturating_add(1);
            if roll_pet_realm_hidden_step_trigger(cfg, steps, &mut rng) || steps >= cfg.pity_steps {
                break;
            }
        }
        total_steps += u64::from(steps);
        min_steps = min_steps.min(steps);
        max_steps = max_steps.max(steps);

        let base_cnt = roll_hidden_encounter_wild_pet_count(cfg, false, &mut rng);
        if roll_hidden_encounter_wild_pet_count(cfg, true, &mut rng) > 0 {
            lured_wild_enc += 1;
        }
        if base_cnt == 0 {
            continue;
        }
        baseline_wild_enc += 1;
        if base_cnt >= 2 {
            double_wild_enc += 1;
        }
        for _ in 0..base_cnt {
            let pet = roll_wild_random_pet(data, next_pet_id, &mut rng).expect("valid wild pet");
            next_pet_id += 1;
            total_wild_pets += 1;
            *archetype_counts.entry(pet.archetype_id.clone()).or_insert(0) += 1;
            min_apt = min_apt.min(pet.aptitude);
            max_apt = max_apt.max(pet.aptitude);
            apt_sum += u64::from(pet.aptitude);
            *skill_count_distribution.entry(pet.skills.len()).or_insert(0) += 1;
            *grade_distribution.entry(pet.grade.zh_title().to_string()).or_insert(0) += 1;
            if pet.grade >= Grade::Bing {
                bing_plus_cnt += 1;
            }
            let mut has_special = false;
            for sid in &pet.skills {
                if let Some(entry) = data.pet_skills.find_skill(sid) {
                    match entry.tier {
                        PetSkillTier::Low => low_sk += 1,
                        PetSkillTier::High => high_sk += 1,
                        PetSkillTier::Special => {
                            spec_sk += 1;
                            has_special = true;
                        }
                    }
                }
            }
            if pet.skills.len() >= 4 || has_special {
                high_skill_seeds += 1;
            }
        }
    }

    let enc_f = encounters.max(1) as f64;
    let wild_f = total_wild_pets.max(1) as f64;
    let total_sk = (low_sk + high_sk + spec_sk).max(1) as f64;
    let arch_vals: Vec<f64> = archetype_counts.values().map(|&v| v as f64).collect();
    let arch_mean = if arch_vals.is_empty() {
        0.0
    } else {
        arch_vals.iter().sum::<f64>() / arch_vals.len() as f64
    };
    let arch_var = if arch_vals.is_empty() {
        0.0
    } else {
        arch_vals.iter().map(|v| (v - arch_mean).powi(2)).sum::<f64>() / arch_vals.len() as f64
    };

    PetRealmHiddenBenchReport {
        encounters_simulated: encounters,
        avg_steps_per_encounter: total_steps as f64 / enc_f,
        min_steps_observed: if min_steps == u16::MAX { 0 } else { min_steps },
        max_steps_observed: max_steps,
        baseline_wild_encounter_rate_pct: (baseline_wild_enc as f64 / enc_f) * 100.0,
        lured_wild_encounter_rate_pct: (lured_wild_enc as f64 / enc_f) * 100.0,
        double_wild_rate_among_wild_pct: (double_wild_enc as f64 / baseline_wild_enc.max(1) as f64)
            * 100.0,
        total_wild_pets_rolled: total_wild_pets,
        distinct_archetypes_seen: archetype_counts.len(),
        archetype_min_count: archetype_counts.values().copied().min().unwrap_or(0),
        archetype_max_count: archetype_counts.values().copied().max().unwrap_or(0),
        archetype_cv_pct: if arch_mean > 0.0 {
            (arch_var.sqrt() / arch_mean) * 100.0
        } else {
            0.0
        },
        min_aptitude_observed: if min_apt == u16::MAX { 0 } else { min_apt },
        max_aptitude_observed: max_apt,
        avg_aptitude: apt_sum as f64 / wild_f,
        skill_count_distribution,
        low_skill_share_pct: (low_sk as f64 / total_sk) * 100.0,
        high_skill_share_pct: (high_sk as f64 / total_sk) * 100.0,
        special_skill_share_pct: (spec_sk as f64 / total_sk) * 100.0,
        grade_distribution,
        natural_bing_plus_rate_pct: (bing_plus_cnt as f64 / wild_f) * 100.0,
        high_skill_seed_rate_pct: (high_skill_seeds as f64 / wild_f) * 100.0,
        avg_encounters_per_high_skill_seed: if high_skill_seeds > 0 {
            enc_f / high_skill_seeds as f64
        } else {
            enc_f
        },
    }
}

/// Run the full Pet Progression Realm calibration suite (10k hidden + 2k hourly + 10-epoch economy).
pub fn run_pet_realm_full_benchmark(
    data: &GameData,
    hidden_encounters: usize,
    geared_battles: usize,
    bare_battles: usize,
    active_players: usize,
    epochs: usize,
    seed: u64,
) -> PetRealmFullBenchReport {
    let hidden_10k = run_hidden_encounter_10k_sim(data, hidden_encounters, seed ^ 0x1001);
    let hourly_battles =
        run_hourly_guardian_battle_sim(data, geared_battles, bare_battles, seed ^ 0x2002);
    let economy_10_epoch = run_pet_realm_10_epoch_economy_sim(
        data,
        &hidden_10k,
        &hourly_battles,
        active_players,
        epochs,
        seed ^ 0x3003,
    );
    let gate_failures =
        evaluate_pet_realm_gates(data, &hidden_10k, &hourly_battles, &economy_10_epoch);
    let all_gates_passed = gate_failures.is_empty();

    PetRealmFullBenchReport {
        seed,
        hidden_10k,
        hourly_battles,
        economy_10_epoch,
        gate_failures,
        all_gates_passed,
    }
}
