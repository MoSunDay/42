//! Tests verifying AI 1-Ply lethal estimation, focus targeting, and NPC squad formation
//! accurately incorporate the 5 mutually balanced Party Effects (character-only, pet neutral).

use game_ai::{
    apply_party_formation_to_squad, recommended_npc_squad_formation, BattleFeatures, CombatProfile,
    LethalEstimator, StrategyConfig, TeamBlackboard, TeamDecisionPlanner,
};
use game_core::{
    compute_character_base_stats, BattleEngine, BattleInitState, BattleUnitInit,
};
use game_data::{ClassId, FormationPos, GameData, PartyEffectKind};
use shared_proto::{BattleContext, BattleSide, TurnCommand, UnitRef};

fn hero(
    data: &GameData,
    side: BattleSide,
    slot: u8,
    class_id: ClassId,
    pos: FormationPos,
    effect: PartyEffectKind,
) -> BattleUnitInit {
    let stats = compute_character_base_stats(data, class_id).unwrap();
    BattleUnitInit::hero(
        UnitRef { side, slot },
        format!("{class_id:?}#{slot}"),
        class_id,
        "hero_jianxiake",
        stats,
    )
    .with_formation(pos, effect)
}

#[test]
fn lethal_estimator_and_planner_exploit_offense_targets_over_damage_reduction_walls() {
    let data = GameData::load_embedded().unwrap();
    let actor = UnitRef { side: BattleSide::TeamA, slot: 0 };
    let target_dr = UnitRef { side: BattleSide::TeamB, slot: 0 };
    let target_bal = UnitRef { side: BattleSide::TeamB, slot: 1 };
    let target_off = UnitRef { side: BattleSide::TeamB, slot: 2 };

    let init = BattleInitState::new(
        101,
        BattleContext::PvpWild { map_id: "M06".into() },
        777,
        vec![
            hero(&data, BattleSide::TeamA, 0, ClassId::Tianjian, FormationPos::new(2, 1), PartyEffectKind::Offense),
            hero(&data, BattleSide::TeamB, 0, ClassId::Tianjian, FormationPos::new(0, 1), PartyEffectKind::DamageReduction),
            hero(&data, BattleSide::TeamB, 1, ClassId::Tianjian, FormationPos::new(2, 1), PartyEffectKind::Balanced),
            hero(&data, BattleSide::TeamB, 2, ClassId::Tianjian, FormationPos::new(4, 1), PartyEffectKind::Offense),
        ],
    );
    let engine = BattleEngine::new(init, &data).unwrap();
    let features = BattleFeatures::extract(&engine, &data, BattleSide::TeamA);
    let bb = TeamBlackboard::new();

    let est_dr = LethalEstimator::estimate_basic_attack(&engine, &features, &bb, actor, target_dr);
    let est_bal = LethalEstimator::estimate_basic_attack(&engine, &features, &bb, actor, target_bal);
    let est_off = LethalEstimator::estimate_basic_attack(&engine, &features, &bb, actor, target_off);

    assert!(
        est_off.expected_damage > est_bal.expected_damage
            && est_bal.expected_damage > est_dr.expected_damage,
        "expected Offense({}) > Balanced({}) > DamageReduction({})",
        est_off.expected_damage,
        est_bal.expected_damage,
        est_dr.expected_damage
    );

    // TeamDecisionPlanner with identical classes MUST pick the fragile Offense hero over DR/Balanced!
    let plan = TeamDecisionPlanner::decide_team_turn_with_strategy(
        &engine,
        &data,
        BattleSide::TeamA,
        &StrategyConfig::from_profile(CombatProfile::Balanced),
    );
    let chosen_target = match plan.decisions.iter().find(|(u, _)| *u == actor).map(|(_, d)| d.command.clone()) {
        Some(TurnCommand::BasicAttack { target })
        | Some(TurnCommand::UseSkill { target, .. })
        | Some(TurnCommand::UseArtifact { target, .. }) => Some(target),
        _ => None,
    };
    assert_eq!(
        chosen_target,
        Some(target_off),
        "AI should prioritize focusing the +15% dmg-taken Offense hero, got {:?}",
        plan.decisions
    );
}

#[test]
fn npc_squad_formation_helper_applies_presets_and_keeps_pets_neutral_on_owner_cell() {
    let data = GameData::load_embedded().unwrap();
    let classes = [
        ClassId::Lingxu,
        ClassId::Tianjian,
        ClassId::Xuanlei,
        ClassId::Jishi,
        ClassId::Tianjian,
    ];
    let (preset_id, effects) = recommended_npc_squad_formation(1, &classes);
    let mut raw = Vec::new();
    for (i, &cls) in classes.iter().enumerate() {
        raw.push(hero(
            &data,
            BattleSide::TeamB,
            i as u8,
            cls,
            FormationPos::default_for_slot(i as u8),
            PartyEffectKind::Balanced,
        ));
        let mut pet = BattleUnitInit::hero(
            UnitRef { side: BattleSide::TeamB, slot: i as u8 + 5 },
            format!("灵兽#{i}"),
            ClassId::Tianjian,
            "pet_linghu",
            compute_character_base_stats(&data, ClassId::Tianjian).unwrap(),
        );
        pet.is_pet = true;
        pet.class_id = None;
        raw.push(pet);
    }

    let dressed = apply_party_formation_to_squad(&raw, preset_id, &effects, &data);
    assert_eq!(dressed.len(), 10);
    for slot in 0..5u8 {
        let h = dressed.iter().find(|u| u.unit_ref.slot == slot).unwrap();
        let p = dressed.iter().find(|u| u.unit_ref.slot == slot + 5).unwrap();
        assert_eq!(h.party_effect, effects[slot as usize]);
        assert_eq!(p.party_effect, PartyEffectKind::Balanced, "pets must stay Balanced");
        assert_eq!(p.formation_pos, h.formation_pos, "pet must strictly follow owner cell");
    }
}
