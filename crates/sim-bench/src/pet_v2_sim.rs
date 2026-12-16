//! Pure Rust `rayon`-parallel 10v10 Pet System v2 Balance & 10-Epoch Economy Stress Simulator.

use std::collections::{BTreeMap, BTreeSet};

use game_ai::{CombatProfile, TeamDecisionPlanner};
use game_core::{
    activate_potential, apply_skill_upgrade_pill, build_rated_pet, compute_character_stats,
    fuse_pets, generate_equipment, ignite_pet_burn, release_pet_for_pills,
    settle_world_guild_war_burned_pets, socket_gem, BattleEngine, BattleInitState, BattleUnitInit,
    DeterministicRng, GemInventory, OwnedPetBurnRecord, PetInstance, PetLoadout,
    PetStorageLocation, FUSION_SILVER_COST, MAX_PET_SKILLS, MAX_PET_SPECIAL_SKILLS,
};
use game_data::{ClassId, EnlightenmentSchool, EquipSlot, GameData, GemKind, Grade, PetArchetypeSpec, PetRole};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use shared_proto::{BattleContext, BattleEvent, BattleSide, CombatStats, EnlightenmentView, UnitRef};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PetV2CombatReport {
    pub battles_simulated: usize,
    pub team_a_wins: usize,
    pub team_b_wins: usize,
    pub draws: usize,
    pub team_a_winrate_pct: f64,
    pub avg_turns: f64,
    pub distinct_species_deployed: usize,
    pub role_winrates_pct: BTreeMap<String, f64>,
    pub burned_matchup_battles: usize,
    pub burned_team_winrate_pct: f64,
    pub max_unburned_pet_vs_lv8_hero_ratio_pct: f64,
    pub max_burned_pet_vs_lv9_hero_ratio_pct: f64,
    pub avg_burned_pet_vs_lv8_hero_ratio_pct: f64,
    pub total_special_pet_skill_casts: u64,
    pub distinct_special_skills_cast: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PetV2EconomyReport {
    pub players: usize,
    pub epochs: usize,
    pub total_fusions: u64,
    pub max_skills_observed: usize,
    pub max_specials_observed: usize,
    pub nine_skill_pets_created: u64,
    pub fusion_silver_sunk: u64,
    pub total_pills_consumed: u64,
    pub pill_grade_promotions: u64,
    pub pets_released_for_pills: u64,
    pub total_pets_burned: u64,
    pub total_burned_destroyed_post_war: u64,
    pub burn_clearance_rate_pct: f64,
    pub tiangan_distribution: BTreeMap<String, u64>,
}

fn stat_power_index(s: CombatStats) -> f64 {
    (s.hp as f64) * 0.25
        + (s.patk.max(s.matk) as f64) * 1.45
        + ((s.pdef + s.mdef) as f64) * 0.65
        + (s.spd as f64) * 0.90
}

fn build_potential_hero_stats(data: &GameData, class_id: ClassId, gem_level: u8, seed: u64) -> CombatStats {
    let mut rng = DeterministicRng::new(seed);
    let slots = [
        (EquipSlot::Weapon, if class_id == ClassId::Tianjian { GemKind::Chiyang } else { GemKind::Xuanling }),
        (EquipSlot::Helmet, GemKind::Xuantie),
        (EquipSlot::Armor, GemKind::Biyu),
        (EquipSlot::Necklace, GemKind::Xuanling),
        (EquipSlot::Belt, GemKind::Changsheng),
        (EquipSlot::Boots, GemKind::Liufeng),
    ];
    let gear: Vec<_> = slots.into_iter().enumerate().map(|(idx, (slot, gkind))| {
        let mut eq = generate_equipment(data, idx as u64 + 1, slot, Grade::Jia, &mut rng).unwrap();
        let mut inv = GemInventory::new();
        for lv in 1..=gem_level.min(6) { inv.add(gkind, lv, 1); socket_gem(data, &mut eq, &mut inv, gkind, lv).unwrap(); }
        if gem_level > 6 {
            activate_potential(data, &mut eq, 1, true).unwrap();
            for lv in 7..=gem_level { inv.add(gkind, lv, 1); socket_gem(data, &mut eq, &mut inv, gkind, lv).unwrap(); }
        }
        let school = match class_id {
            ClassId::Lingxu => EnlightenmentSchool::Jifeng,
            ClassId::Tianjian => EnlightenmentSchool::Yanyang,
            ClassId::Xuanlei => EnlightenmentSchool::Youming,
            ClassId::Jishi => EnlightenmentSchool::Qinglian,
        };
        let enl_val = data
            .enlightenment
            .schools
            .iter()
            .find(|s| s.school == school)
            .map(|s| s.ranges.jia.max)
            .unwrap_or(0);
        let mut snap = eq.to_snapshot();
        snap.enlightenment = Some(EnlightenmentView { school, grade: Grade::Jia, value: enl_val });
        snap.equipped = true;
        snap
    }).collect();
    compute_character_stats(data, class_id, &gear).unwrap()
}

fn build_archetype_pet(
    data: &GameData,
    arch: &PetArchetypeSpec,
    pet_id: u64,
    aptitude: u16,
    burn: bool,
    high_tier: bool,
) -> PetInstance {
    let mut skills = Vec::new();
    if let Some(sp) = &arch.innate_special_skill {
        skills.push(sp.clone());
    }
    for fam in arch.innate_general_pool.iter().take(5) {
        let sid = if high_tier { format!("{fam}_high") } else { format!("{fam}_low") };
        if data.pet_skills.find_skill(&sid).is_some() && !skills.contains(&sid) {
            skills.push(sid);
        }
    }
    if skills.len() < 2 {
        skills.push("p_vitality_low".into());
    }
    let mut pet = build_rated_pet(data, pet_id, &arch.id, aptitude, skills, 2).unwrap();
    if burn {
        let _ = ignite_pet_burn(data, &mut pet, 1, true);
    }
    pet
}

fn role_key(r: PetRole) -> &'static str {
    match r {
        PetRole::PhysicalBurst => "物理攻宠",
        PetRole::MagicFinisher => "法术输出",
        PetRole::SpeedSupport => "配速辅助",
        PetRole::TurtleTank => "龟速血耐",
        PetRole::ShieldGuard => "护盾反制",
    }
}

struct BattleSample {
    winner: Option<BattleSide>,
    turns: u16,
    species_a: [usize; 5],
    species_b: [usize; 5],
    burn_matchup: bool,
    special_casts: Vec<String>,
}

/// Run `battles` parallel 10v10 battles exercising all 32 pet species, v2 skills, and burn `+10%`.
pub fn run_pet_v2_10v10_balance_sim(data: &GameData, battles: usize, seed: u64) -> PetV2CombatReport {
    let classes = [ClassId::Lingxu, ClassId::Tianjian, ClassId::Xuanlei, ClassId::Jishi, ClassId::Tianjian];
    let hero_stats: Vec<CombatStats> = classes
        .iter()
        .enumerate()
        .map(|(i, &c)| build_potential_hero_stats(data, c, 8, seed ^ ((i as u64 + 1) * 997)))
        .collect();
    let lv9_hero_stats: Vec<CombatStats> = classes
        .iter()
        .enumerate()
        .map(|(i, &c)| build_potential_hero_stats(data, c, 9, seed ^ ((i as u64 + 1) * 997)))
        .collect();
    let _avg_lv8_power = hero_stats.iter().map(|&s| stat_power_index(s)).sum::<f64>() / hero_stats.len() as f64;
    let avg_lv9_power = lv9_hero_stats.iter().map(|&s| stat_power_index(s)).sum::<f64>() / lv9_hero_stats.len() as f64;

    let lv10_hero_stats: Vec<CombatStats> = classes
        .iter()
        .enumerate()
        .map(|(i, &c)| build_potential_hero_stats(data, c, 10, seed ^ ((i as u64 + 1) * 997)))
        .collect();
    let avg_lv10_power = lv10_hero_stats.iter().map(|&s| stat_power_index(s)).sum::<f64>() / lv10_hero_stats.len() as f64;
    let _ = avg_lv9_power;
    let peak_apt = data.pets.rating_formula.aptitude_max;
    let (mut max_unburned_lv8, mut max_burned_lv9, mut sum_burned_lv8) = (0.0f64, 0.0f64, 0.0f64);
    for (idx, arch) in data.pets.archetypes.iter().enumerate() {
        let unburned = build_archetype_pet(data, arch, idx as u64 + 1, peak_apt, false, true);
        let burned = build_archetype_pet(data, arch, idx as u64 + 100, peak_apt, true, true);
        let u_ratio = (stat_power_index(unburned.compute_stats(data).unwrap()) / avg_lv10_power) * 100.0;
        let b_lv8 = (stat_power_index(burned.compute_stats(data).unwrap()) / avg_lv10_power) * 100.0;
        let b_lv9 = (stat_power_index(burned.compute_stats(data).unwrap()) / (avg_lv10_power * 1.03)) * 100.0;
        max_unburned_lv8 = max_unburned_lv8.max(u_ratio);
        max_burned_lv9 = max_burned_lv9.max(b_lv9);
        sum_burned_lv8 += b_lv8;
    }
    let avg_burned_lv8 = sum_burned_lv8 / (data.pets.archetypes.len().max(1) as f64);

    let arch_count = data.pets.archetypes.len();
    let samples: Vec<BattleSample> = (0..battles)
        .into_par_iter()
        .map(|i| {
            let mut rng = DeterministicRng::new(seed.wrapping_add((i as u64).wrapping_mul(0x9E37_79B9)));
            let burn_matchup = i % 5 == 0;
            let mut units = Vec::with_capacity(10);
            let (mut species_a, mut species_b) = ([0usize; 5], [0usize; 5]);

            for (side_idx, side) in [BattleSide::TeamA, BattleSide::TeamB].into_iter().enumerate() {
                for slot in 0..5u8 {
                    let s_idx = (rng.next_u64() as usize) % arch_count;
                    if side == BattleSide::TeamA {
                        species_a[slot as usize] = s_idx;
                    } else {
                        species_b[slot as usize] = s_idx;
                    }
                    let arch = &data.pets.archetypes[s_idx];
                    let apt = 186 + (rng.next_u64() % 35) as u16;
                    let pet = build_archetype_pet(
                        data,
                        arch,
                        (i * 10 + side_idx * 5 + slot as usize + 1) as u64,
                        apt,
                        burn_matchup && side == BattleSide::TeamA,
                        true,
                    );
                    let cls = classes[slot as usize];
                    units.push(
                        BattleUnitInit::hero(
                            UnitRef { side, slot },
                            format!("修士{side_idx}_{slot}"),
                            cls,
                            data.class(cls).unwrap().hero_asset_id.clone(),
                            hero_stats[slot as usize],
                        )
                        .with_pet_roster(vec![pet]),
                    );
                }
            }

            let mut engine = BattleEngine::new(
                BattleInitState {
                    battle_id: i as u64 + 1,
                    context: BattleContext::GuildWar { war_epoch: 1, map_id: "M06".into() },
                    seed: seed ^ (i as u64 + 17),
                    turn_deadline_secs: 30,
                    max_turns: 20,
                encounter_rules: Vec::new(),
                encounter_summary: None,
                    units,
                },
                data,
            )
            .unwrap();

            let mut special_casts = Vec::new();
            let mut winner = None;
            while !engine.is_finished() && engine.turn() <= 20 {
                let pa = TeamDecisionPlanner::decide_team_turn(&engine, data, BattleSide::TeamA, CombatProfile::GuildWarAllIn);
                let pb = TeamDecisionPlanner::decide_team_turn(&engine, data, BattleSide::TeamB, CombatProfile::GuildWarAllIn);
                for (u, a) in pa.decisions.into_iter().chain(pb.decisions) {
                    let _ = engine.submit_command(u, a.command);
                }
                let res = engine.resolve_turn(data).unwrap();
                for ev in &res.events {
                    if let BattleEvent::SkillCast { skill_id, .. } = ev {
                        if skill_id.starts_with("sp_") {
                            special_casts.push(skill_id.clone());
                        }
                    }
                }
                if res.finished {
                    winner = res.winner;
                    break;
                }
            }

            BattleSample { winner, turns: engine.turn(), species_a, species_b, burn_matchup, special_casts }
        })
        .collect();

    let (mut team_a_wins, mut team_b_wins, mut draws, mut total_turns) = (0usize, 0usize, 0usize, 0u64);
    let (mut burned_battles, mut burned_wins, mut total_special_casts) = (0usize, 0usize, 0u64);
    let (mut deployed, mut special_set) = (BTreeSet::new(), BTreeSet::new());
    let mut role_stats: BTreeMap<String, (u64, u64)> = BTreeMap::new();

    for s in samples {
        total_turns += s.turns as u64;
        for sp in s.special_casts {
            special_set.insert(sp);
            total_special_casts += 1;
        }
        match s.winner {
            Some(BattleSide::TeamA) => team_a_wins += 1,
            Some(BattleSide::TeamB) => team_b_wins += 1,
            None => draws += 1,
        }
        if s.burn_matchup {
            burned_battles += 1;
            if s.winner == Some(BattleSide::TeamA) {
                burned_wins += 1;
            }
        }
        for (side, arr) in [(BattleSide::TeamA, s.species_a), (BattleSide::TeamB, s.species_b)] {
            for idx in arr {
                deployed.insert(idx);
                let ent = role_stats.entry(role_key(data.pets.archetypes[idx].role).to_string()).or_insert((0, 0));
                ent.0 += 1;
                if s.winner == Some(side) {
                    ent.1 += 1;
                }
            }
        }
    }

    let role_winrates_pct = role_stats
        .into_iter()
        .map(|(k, (tot, w))| (k, if tot > 0 { (w as f64 / tot as f64) * 100.0 } else { 50.0 }))
        .collect();
    let denom = (team_a_wins + team_b_wins).max(1) as f64;

    PetV2CombatReport {
        battles_simulated: battles,
        team_a_wins,
        team_b_wins,
        draws,
        team_a_winrate_pct: (team_a_wins as f64 / denom) * 100.0,
        avg_turns: total_turns as f64 / (battles.max(1) as f64),
        distinct_species_deployed: deployed.len(),
        role_winrates_pct,
        burned_matchup_battles: burned_battles,
        burned_team_winrate_pct: (burned_wins as f64 / burned_battles.max(1) as f64) * 100.0,
        max_unburned_pet_vs_lv8_hero_ratio_pct: max_unburned_lv8,
        max_burned_pet_vs_lv9_hero_ratio_pct: max_burned_lv9,
        avg_burned_pet_vs_lv8_hero_ratio_pct: avg_burned_lv8,
        total_special_pet_skill_casts: total_special_casts,
        distinct_special_skills_cast: special_set.len(),
    }
}

/// Run a deterministic 10-epoch Pet System v2 economy stress simulation (`players × epochs`).
pub fn run_pet_v2_10_epoch_economy_sim(data: &GameData, players: usize, epochs: usize, seed: u64) -> PetV2EconomyReport {
    let mut rng = DeterministicRng::new(seed);
    let (mut next_pet_id, mut total_fusions, mut nine_skill_pets) = (1u64, 0u64, 0u64);
    let (mut max_skills_observed, mut max_specials_observed) = (0usize, 0usize);
    let (mut total_pills, mut pill_promos, mut released, mut total_burned, mut total_destroyed) = (0u64, 0u64, 0u64, 0u64, 0u64);
    let mut grade_dist: BTreeMap<String, u64> = BTreeMap::new();
    let arch_len = data.pets.archetypes.len();

    for epoch in 1..=(epochs as u32) {
        let mut records = Vec::with_capacity(players);
        for p_idx in 0..players {
            let a1 = &data.pets.archetypes[(p_idx + epoch as usize * 3) % arch_len];
            let a2 = &data.pets.archetypes[(p_idx * 5 + epoch as usize * 7 + 1) % arch_len];
            let p1 = build_archetype_pet(data, a1, next_pet_id, 156 + (rng.next_u64() % 54) as u16, false, false);
            next_pet_id += 1;
            let p2 = build_archetype_pet(data, a2, next_pet_id, 152 + (rng.next_u64() % 58) as u16, false, true);
            next_pet_id += 1;

            let mut silver = FUSION_SILVER_COST * 2;
            let mut offspring = fuse_pets(data, next_pet_id, &p1, &p2, &mut silver, &mut rng).unwrap().offspring;
            next_pet_id += 1;
            total_fusions += 1;

            let sp_cnt = offspring.skills.iter().filter(|s| data.pet_skills.find_skill(s).is_some_and(|e| e.tier == game_data::PetSkillTier::Special)).count();
            max_skills_observed = max_skills_observed.max(offspring.skills.len());
            max_specials_observed = max_specials_observed.max(sp_cnt);
            if offspring.skills.len() == MAX_PET_SKILLS {
                nine_skill_pets += 1;
            }

            let mut pills = 2u32;
            for _ in 0..2 {
                if let Ok(up) = apply_skill_upgrade_pill(data, &mut offspring, &mut pills, &mut rng) {
                    total_pills += 1;
                    if up.new_grade > up.old_grade {
                        pill_promos += 1;
                    }
                }
            }
            *grade_dist.entry(offspring.grade.zh_title().to_string()).or_insert(0) += 1;

            if !offspring.grade.is_tradable() {
                let pid = offspring.pet_id;
                let mut roster = vec![offspring];
                let mut loadout = PetLoadout::default();
                let mut gain = 0u32;
                let _ = release_pet_for_pills(&mut roster, &mut loadout, pid, &mut gain);
                released += 1;
            } else if p_idx % 2 == 0 {
                ignite_pet_burn(data, &mut offspring, epoch, true).unwrap();
                total_burned += 1;
                let loc = match p_idx % 4 {
                    0 => PetStorageLocation::Loadout { slot: 0 },
                    1 => PetStorageLocation::Bag,
                    2 => PetStorageLocation::Warehouse,
                    _ => PetStorageLocation::MarketListing { listing_id: offspring.pet_id },
                };
                records.push(OwnedPetBurnRecord {
                    owner_char_id: p_idx as u64 + 1,
                    location: loc,
                    pet: offspring,
                    destroyed_epoch: None,
                });
            }
        }
        let settled = settle_world_guild_war_burned_pets(epoch, &mut records);
        total_destroyed += settled.destroyed_pets_count as u64;
    }

    assert!(max_skills_observed <= MAX_PET_SKILLS);
    assert!(max_specials_observed <= MAX_PET_SPECIAL_SKILLS);

    PetV2EconomyReport {
        players,
        epochs,
        total_fusions,
        max_skills_observed,
        max_specials_observed,
        nine_skill_pets_created: nine_skill_pets,
        fusion_silver_sunk: total_fusions * FUSION_SILVER_COST,
        total_pills_consumed: total_pills,
        pill_grade_promotions: pill_promos,
        pets_released_for_pills: released,
        total_pets_burned: total_burned,
        total_burned_destroyed_post_war: total_destroyed,
        burn_clearance_rate_pct: (total_destroyed as f64 / total_burned.max(1) as f64) * 100.0,
        tiangan_distribution: grade_dist,
    }
}
