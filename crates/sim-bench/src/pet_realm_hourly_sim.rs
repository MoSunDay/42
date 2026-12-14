//! Pure-functional 2,000-battle Monte Carlo hourly Bing+ guardian boss simulator (`L01`).
//! Drives real `game-core::BattleEngine` + `game-ai` guardian AI & player capture policy.

use game_ai::{
    build_pet_realm_hourly_team_b, decide_pet_realm_guardian_turn, decide_player_pet_realm_turn,
    CaptureToolInventory, CombatProfile, PetRealmCapturePolicyConfig, PetRealmCaptureTelemetry,
    PetRealmGuardianFormation,
};
use game_core::{
    compute_character_base_stats, roll_guaranteed_bing_plus_pet, BattleEngine, BattleInitState,
    BattlePhase, BattleUnitInit, DeterministicRng, PetInstance, SkillBuild,
};
use game_data::{ClassId, GameData, Grade};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use shared_proto::{BattleContext, BattleEvent, BattleSide, TalentAllocation, UnitRef};

use crate::combat_sim::{build_geared_unit, GearTier};

const MAX_HOURLY_TURNS: u16 = 35;

/// Aggregated combat & capture breakdown row (by party size, wild grade, or guardian formation).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PetRealmBattleBreakdownRow {
    pub label: String,
    pub battles: usize,
    pub player_wins: usize,
    pub winrate_pct: f64,
    pub avg_turns: f64,
    pub capture_attempt_pct: f64,
    pub captured_and_won_pct: f64,
    pub accidental_wild_kill_pct: f64,
}

/// Aggregated report across 2,000 formed-squad + control bare-squad hourly Bing+ battles.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PetRealmHourlyBattleBenchReport {
    pub geared_battles: usize,
    pub bare_battles: usize,
    pub geared_winrate_pct: f64,
    pub bare_winrate_pct: f64,
    pub geared_avg_turns: f64,
    pub geared_capture_attempt_pct: f64,
    pub geared_captured_and_won_pct: f64,
    pub geared_accidental_wild_kill_pct: f64,
    pub escrow_integrity_violations: usize,
    pub non_bing_plus_hourly_leaks: usize,
    pub avg_tools_spent_per_battle: f64,
    pub by_party_size: Vec<PetRealmBattleBreakdownRow>,
    pub by_wild_grade: Vec<PetRealmBattleBreakdownRow>,
    pub by_formation: Vec<PetRealmBattleBreakdownRow>,
}

fn default_class_talents(cid: ClassId) -> &'static [(&'static str, u8)] {
    match cid {
        ClassId::Tianjian => &[("tj_single_focus", 3), ("tj_execute_fury", 2)],
        ClassId::Xuanlei => &[("xl_single_burst", 3), ("xl_aoe_focus", 2)],
        ClassId::Jishi => &[("js_group_heal", 3), ("js_single_heal", 2)],
        ClassId::Lingxu => &[("lx_seal_artifact", 2), ("lx_speed_mastery", 3)],
    }
}

fn squad_classes_for_party(party_size: usize, seed: u64) -> Vec<ClassId> {
    match party_size {
        1 => vec![if seed.is_multiple_of(2) { ClassId::Tianjian } else { ClassId::Xuanlei }],
        3 => vec![ClassId::Tianjian, ClassId::Xuanlei, ClassId::Jishi],
        _ => vec![
            ClassId::Lingxu,
            ClassId::Tianjian,
            ClassId::Xuanlei,
            ClassId::Jishi,
            if seed.is_multiple_of(2) { ClassId::Tianjian } else { ClassId::Xuanlei },
        ],
    }
}

fn build_pet_realm_player_squad(
    data: &GameData,
    party_size: usize,
    formed: bool,
    seed: u64,
) -> Vec<BattleUnitInit> {
    let classes = squad_classes_for_party(party_size, seed);
    let mut rng = DeterministicRng::new(seed ^ 0x4C01_500D);
    let mut out = Vec::with_capacity(classes.len());
    for (slot, cid) in classes.into_iter().enumerate() {
        let unit_seed = seed ^ ((slot as u64 + 1).wrapping_mul(0x9E37_79B9));
        if formed {
            let mut hero = build_geared_unit(
                data,
                BattleSide::TeamA,
                slot as u8,
                cid,
                GearTier::SafeLv6,
                unit_seed,
            );
            let allocs: Vec<TalentAllocation> = default_class_talents(cid)
                .iter()
                .map(|&(id, rank)| TalentAllocation { talent_id: id.into(), rank })
                .collect();
            if let Ok(build) = SkillBuild::validate_and_create(data, cid, &allocs) {
                hero = hero.with_build(build);
            }
            if let Ok(pet) = roll_guaranteed_bing_plus_pet(data, 50_000 + slot as u64, &mut rng) {
                hero = hero.with_pet_roster(vec![pet]);
            }
            hero.initial_rage = 45;
            out.push(hero);
        } else {
            let cls = data.class(cid).expect("valid class");
            let base = compute_character_base_stats(data, cid).expect("base stats");
            let mut hero = BattleUnitInit::hero(
                UnitRef { side: BattleSide::TeamA, slot: slot as u8 },
                format!("低配修士_{slot}"),
                cid,
                cls.hero_asset_id.clone(),
                base,
            )
            .with_build(SkillBuild::base_only(cid));
            hero.initial_rage = 20;
            out.push(hero);
        }
    }
    out
}

#[derive(Debug, Clone)]
struct HourlyBattleSample {
    party_size: usize,
    wild_grade: Grade,
    formation: PetRealmGuardianFormation,
    player_won: bool,
    turns: u16,
    tried_capture: bool,
    captured_and_won: bool,
    accidental_wild_kill: bool,
    escrow_violation: bool,
    non_bing_leak: bool,
    tools_spent: usize,
}

fn simulate_single_hourly_battle(
    data: &GameData,
    idx: usize,
    formed: bool,
    seed: u64,
) -> HourlyBattleSample {
    let battle_seed = seed ^ ((idx as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let mut rng = DeterministicRng::new(battle_seed);
    let party_sizes = [1usize, 3, 5];
    let party_size = party_sizes[idx % party_sizes.len()];
    let formation = PetRealmGuardianFormation::ALL[(idx / 3) % PetRealmGuardianFormation::ALL.len()];
    let boss_pet: PetInstance =
        roll_guaranteed_bing_plus_pet(data, 900_000 + idx as u64, &mut rng)
            .expect("guaranteed Bing+ hourly summon");
    let wild_grade = boss_pet.grade;
    let non_bing_leak = wild_grade < Grade::Bing;

    let mut units = build_pet_realm_player_squad(data, party_size, formed, battle_seed ^ 0x1111);
    let team_b =
        build_pet_realm_hourly_team_b(data, formation, party_size, boss_pet, battle_seed ^ 0x2222)
            .expect("hourly guardian squad");
    let wild_ref = team_b.wild_pet_slot;
    units.extend(team_b.units);

    let mut engine = BattleEngine::new(
        BattleInitState::new(
            100_000 + idx as u64,
            BattleContext::PetRealm {
                map_id: data.pet_realm.map_id.clone(),
                is_hourly_boss: true,
                spawn_id: Some(idx as u64 + 1),
            },
            battle_seed ^ 0x3333,
            units,
        ),
        data,
    )
    .expect("hourly battle engine");

    let cfg = PetRealmCapturePolicyConfig::default();
    let mut inv = if formed {
        CaptureToolInventory::new(10, 6, 5)
    } else {
        CaptureToolInventory::new(3, 0, 5)
    };
    let mut telemetry = PetRealmCaptureTelemetry::new();
    let (mut tried_capture, mut wild_captured, mut wild_killed) = (false, false, false);

    for _ in 0..MAX_HOURLY_TURNS {
        if engine.is_finished() {
            break;
        }
        let plan_a = decide_player_pet_realm_turn(
            &engine, data, BattleSide::TeamA, CombatProfile::Balanced, &inv, &cfg,
        );
        for (uref, dec) in plan_a.decisions {
            let _ = engine.submit_command(uref, dec.command);
        }
        let plan_b = decide_pet_realm_guardian_turn(&engine, data, BattleSide::TeamB, &telemetry);
        for (uref, dec) in plan_b.decisions {
            let _ = engine.submit_command(uref, dec.command);
        }
        let prev_tools = engine.capture_tools_consumed().len();
        let res = engine.resolve_turn(data).expect("resolve hourly turn");
        telemetry.observe_turn(BattleSide::TeamB, res.turn, &res.events);
        for spent in &engine.capture_tools_consumed()[prev_tools..] {
            if spent.item_def_id == "item_pet_capture_jade_net" {
                inv.jade_net_count = inv.jade_net_count.saturating_sub(1);
            } else if spent.item_def_id == "item_pet_capture_rope" {
                inv.rope_count = inv.rope_count.saturating_sub(1);
            }
        }
        for ev in &res.events {
            if let BattleEvent::CaptureAttempted { target, success, .. } = ev {
                if *target == wild_ref {
                    tried_capture = true;
                    if *success {
                        wild_captured = true;
                    }
                }
            }
        }
        if !wild_captured && engine.unit(wild_ref).is_some_and(|u| !u.alive) {
            wild_killed = true;
        }
    }

    let winner = match engine.phase() {
        BattlePhase::Finished { winner } => winner,
        _ => None,
    };
    let player_won = winner == Some(BattleSide::TeamA);
    let effective = engine.effective_captured_pets();
    let escrow_violation = !player_won && !effective.is_empty();
    let captured_and_won = player_won && !effective.is_empty();

    HourlyBattleSample {
        party_size,
        wild_grade,
        formation,
        player_won,
        turns: engine.turn(),
        tried_capture,
        captured_and_won,
        accidental_wild_kill: wild_killed,
        escrow_violation,
        non_bing_leak,
        tools_spent: engine.capture_tools_consumed().len(),
    }
}

fn aggregate_rows(label: impl Into<String>, rows: &[&HourlyBattleSample]) -> PetRealmBattleBreakdownRow {
    let battles = rows.len();
    let d = battles.max(1) as f64;
    let wins = rows.iter().filter(|s| s.player_won).count();
    let turns: u64 = rows.iter().map(|s| u64::from(s.turns)).sum();
    let tries = rows.iter().filter(|s| s.tried_capture).count();
    let cap_win = rows.iter().filter(|s| s.captured_and_won).count();
    let kills = rows.iter().filter(|s| s.accidental_wild_kill).count();
    PetRealmBattleBreakdownRow {
        label: label.into(),
        battles,
        player_wins: wins,
        winrate_pct: (wins as f64 / d) * 100.0,
        avg_turns: turns as f64 / d,
        capture_attempt_pct: (tries as f64 / d) * 100.0,
        captured_and_won_pct: (cap_win as f64 / d) * 100.0,
        accidental_wild_kill_pct: (kills as f64 / d) * 100.0,
    }
}

/// Run parallel Monte Carlo hourly Bing+ guardian boss simulations for formed vs bare squads.
pub fn run_hourly_guardian_battle_sim(
    data: &GameData,
    geared_battles: usize,
    bare_battles: usize,
    seed: u64,
) -> PetRealmHourlyBattleBenchReport {
    let geared: Vec<HourlyBattleSample> = (0..geared_battles)
        .into_par_iter()
        .map(|i| simulate_single_hourly_battle(data, i, true, seed))
        .collect();
    let bare: Vec<HourlyBattleSample> = (0..bare_battles)
        .into_par_iter()
        .map(|i| simulate_single_hourly_battle(data, i, false, seed ^ 0xBA4E_0001))
        .collect();

    let all_g: Vec<&HourlyBattleSample> = geared.iter().collect();
    let g_sum = aggregate_rows("成型队总计", &all_g);
    let bare_wins = bare.iter().filter(|s| s.player_won).count();
    let bare_winrate_pct = (bare_wins as f64 / bare_battles.max(1) as f64) * 100.0;

    let by_party_size = [1usize, 3, 5]
        .into_iter()
        .map(|ps| {
            let sub: Vec<&HourlyBattleSample> = geared.iter().filter(|s| s.party_size == ps).collect();
            aggregate_rows(format!("{ps}人成型队"), &sub)
        })
        .collect();
    let by_wild_grade = [Grade::Bing, Grade::Yi, Grade::Jia]
        .into_iter()
        .map(|gr| {
            let sub: Vec<&HourlyBattleSample> = geared.iter().filter(|s| s.wild_grade == gr).collect();
            aggregate_rows(format!("{}明雷", gr.zh_title()), &sub)
        })
        .collect();
    let by_formation = PetRealmGuardianFormation::ALL
        .into_iter()
        .map(|fm| {
            let sub: Vec<&HourlyBattleSample> = geared.iter().filter(|s| s.formation == fm).collect();
            aggregate_rows(fm.display_name(), &sub)
        })
        .collect();

    let escrow_violations = geared.iter().chain(bare.iter()).filter(|s| s.escrow_violation).count();
    let non_bing_leaks = geared.iter().chain(bare.iter()).filter(|s| s.non_bing_leak).count();
    let total_tools: usize = geared.iter().map(|s| s.tools_spent).sum();

    PetRealmHourlyBattleBenchReport {
        geared_battles,
        bare_battles,
        geared_winrate_pct: g_sum.winrate_pct,
        bare_winrate_pct,
        geared_avg_turns: g_sum.avg_turns,
        geared_capture_attempt_pct: g_sum.capture_attempt_pct,
        geared_captured_and_won_pct: g_sum.captured_and_won_pct,
        geared_accidental_wild_kill_pct: g_sum.accidental_wild_kill_pct,
        escrow_integrity_violations: escrow_violations,
        non_bing_plus_hourly_leaks: non_bing_leaks,
        avg_tools_spent_per_battle: total_tools as f64 / geared_battles.max(1) as f64,
        by_party_size,
        by_wild_grade,
        by_formation,
    }
}
