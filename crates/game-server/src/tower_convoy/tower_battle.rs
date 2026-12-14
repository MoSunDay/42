//! Real-time BossScriptRuntime combat runner for 九重问道塔试炼 floors.

use game_ai::{
    build_tower_guardian_encounter_with_star, BossScriptRuntime, CombatProfile, StrategyConfig,
    TeamDecisionPlanner,
};
use game_core::{
    generate_pet, BattleEngine,
    BattleInitState, BattleUnitInit, DeterministicRng, SkillBuild,
};
use game_data::{ChallengeStar, ClassId, DialogueChallengeKind, GameData, Grade};
use xiantier::{stage_offset_bps, BPS_SCALE};
use shared_proto::{BattleContext, BattleSide, UnitRef};

use crate::auth::AuthCharService;
use crate::db::{Database, DbError};

pub(super) fn run_tower_floor_battle(
    db: &Database,
    data: &GameData,
    char_id: u64,
    floor: u8,
    star: ChallengeStar,
    seed: u64,
) -> Result<(bool, u16), DbError> {
    let snap = AuthCharService::build_char_snapshot(db, data, char_id)?;
    let mut rng = DeterministicRng::new(seed ^ char_id.wrapping_mul(0x70E0_1111));

    // Build player + 4 allied companions
    let mut player_units = Vec::with_capacity(5);
    let mut st0 = snap.stats;
    st0.hp = st0.hp.max(4600);
    st0.patk = st0.patk.max(1250);
    st0.matk = st0.matk.max(1250);
    st0.pdef = st0.pdef.max(880);
    st0.mdef = st0.mdef.max(880);
    st0.spd = st0.spd.max(640);
    let build0 = SkillBuild::validate_and_create(data, snap.class_id, &snap.talents)
        .unwrap_or_else(|_| SkillBuild::base_only(snap.class_id));
    let pet0 = generate_pet(data, 780_000, "pet_yunling", Grade::Yi, &mut rng).unwrap();
    let lead_apps = shared_proto::extract_equipped_appearances(&snap.equipment);
    let mut lead = BattleUnitInit::hero(
        UnitRef {
            side: BattleSide::TeamA,
            slot: 0,
        },
        snap.name.clone(),
        snap.class_id,
        snap.hero_asset_id.clone(),
        st0,
    )
    .with_build(build0)
    .with_pet_roster(vec![pet0])
    .with_equipped_appearances(lead_apps);
    lead.initial_rage = 80;
    player_units.push(lead);

    let mut helpers = game_core::build_solo_matched_helpers(data, &snap, st0, seed)
        .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;
    for h in &mut helpers {
        h.initial_rage = 80;
    }
    player_units.extend(helpers);

    let (enemy_units, boss_script_opt) = if floor.is_multiple_of(5) {
        let (u, sc) = build_tower_guardian_encounter_with_star(data, floor, star, BattleSide::TeamB, seed);
        (u, Some(sc))
    } else {
        let tier = ((floor.clamp(1, 50).saturating_sub(1) / 5) + 1).clamp(1, 10);
        let stage_bps = stage_offset_bps(data, DialogueChallengeKind::NineHeavensTower, tier, 10)
            .unwrap_or(BPS_SCALE);
        let mut enemies = Vec::new();
        for (i, cid) in [ClassId::Tianjian, ClassId::Xuanlei, ClassId::Jishi]
            .into_iter()
            .enumerate()
        {
            let unit_seed = seed ^ ((floor as u64) << 16) ^ ((i as u64 + 1) * 0x9E37_79B9);
            let u = game_core::assemble_tiered_npc_unit(
                data,
                UnitRef { side: BattleSide::TeamB, slot: i as u8 },
                format!("问道第{floor}层守卫{}", i + 1),
                cid,
                &[],
                &[],
                &[],
                star,
                stage_bps,
                unit_seed,
            )
            .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;
            enemies.push(u);
        }
        (enemies, None)
    };

    let mut all_units = player_units;
    all_units.extend(enemy_units);
    let init = BattleInitState::new(
        seed,
        BattleContext::PveActivity {
            activity_id: "nine_heavens_tower".into(),
            stage: floor,
        },
        seed,
        all_units,
    );
    let mut engine = BattleEngine::new(init, data)
        .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;
    let mut boss_rt = BossScriptRuntime::new();
    let p_strat = StrategyConfig::from_profile(CombatProfile::GuildWarAllIn);
    let e_strat = StrategyConfig::from_profile(CombatProfile::Balanced);

    let mut turns = 0u16;
    while !engine.is_finished() && turns < 40 {
        let p_plan = TeamDecisionPlanner::decide_team_turn_with_strategy(
            &engine,
            data,
            BattleSide::TeamA,
            &p_strat,
        );
        for (u, a) in p_plan.decisions {
            let _ = engine.submit_command(u, a.command);
        }
        let e_plan = match &boss_script_opt {
            Some(sc) => boss_rt.decide_boss_turn(&mut engine, data, BattleSide::TeamB, sc),
            None => TeamDecisionPlanner::decide_team_turn_with_strategy(
                &engine,
                data,
                BattleSide::TeamB,
                &e_strat,
            ),
        };
        for (u, a) in e_plan.decisions {
            let _ = engine.submit_command(u, a.command);
        }
        let res = engine
            .resolve_turn(data)
            .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;
        turns = res.turn;
        if res.finished {
            return Ok((res.winner == Some(BattleSide::TeamA), turns));
        }
    }
    Ok((false, turns))
}


