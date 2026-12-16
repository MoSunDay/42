//! Comprehensive tests for:
//! - Automatic 3-turn Heavy Injury (`anti_heal`) upon reviving any downed unit via skill, medicine, or artifact
//! - Non-stacking & resettable semantics (`不叠加, 可重置`)
//! - Uniform 70% medical/healing reduction (`× 0.30`) across skill, medicine, artifact, and wounded-corpse revive

use game_core::{
    apply_medicine, compute_character_base_stats, ArtifactInstance, BattleEngine,
    BattleInitState, BattleUnitInit, DeterministicRng, MedicineTargetState, StatusEffect,
    ANTI_HEAL_REDUCTION_PCT, REVIVE_ANTI_HEAL_TURNS,
};
use game_data::{ClassId, GameData, Grade};
use shared_proto::{BattleContext, BattleEvent, BattleSide, TurnCommand, UnitRef};

fn uref(side: BattleSide, slot: u8) -> UnitRef {
    UnitRef { side, slot }
}

fn mk_hero(data: &GameData, side: BattleSide, slot: u8, cls: ClassId, name: &str) -> BattleUnitInit {
    let mut stats = compute_character_base_stats(data, cls).unwrap();
    stats.hp = 10_000;
    stats.mp = 5_000;
    BattleUnitInit::hero(
        uref(side, slot),
        name,
        cls,
        data.class(cls).unwrap().hero_asset_id.clone(),
        stats,
    )
}

#[test]
fn revive_via_medicine_applies_3t_anti_heal_and_cuts_subsequent_medicine_heal_by_70_pct() {
    let data = GameData::load_embedded().unwrap();
    let mut rng = DeterministicRng::new(2026_1216);
    let actor = uref(BattleSide::TeamA, 5);
    let target_ref = uref(BattleSide::TeamA, 0);

    let mut fallen = MedicineTargetState::new(target_ref, 10_000, 3_000);
    fallen.alive = false;
    fallen.hp = 0;

    // 1. Clean corpse revived by 太初复生丹 -> full 1400 HP + 3-turn anti_heal applied!
    let rev = apply_medicine(&data, actor, &mut fallen, "med_revive_s", &mut rng).unwrap();
    assert!(rev.revived && fallen.alive && fallen.hp == 1400);
    let ah: Vec<_> = fallen.statuses.iter().filter(|s| s.key == "anti_heal").collect();
    assert_eq!(ah.len(), 1);
    assert_eq!(ah[0].remaining_turns, REVIVE_ANTI_HEAL_TURNS);
    assert_eq!(ah[0].value, ANTI_HEAL_REDUCTION_PCT);
    assert!(rev.events.iter().any(|e| matches!(
        e,
        BattleEvent::StatusApplied { status_key, turns, resisted: false, .. }
            if status_key == "anti_heal" && *turns == 3
    )));

    // 2. Feeding 赤芝续脉膏 (base 1800) to the freshly revived hero -> -70% = 540 HP!
    let heal = apply_medicine(&data, actor, &mut fallen, "med_heal_a", &mut rng).unwrap();
    assert_eq!(heal.actual_delta, 540, "medicine heal under anti_heal must be 30% of 1800 = 540");
    assert_eq!(fallen.hp, 1940);

    // 3. Tick remaining_turns to 1, die again, revive again -> wounded revive HP = 30% (420), turns reset to 3, non-stacking!
    fallen.tracker.on_turn_end();
    fallen.statuses[0].remaining_turns = 1;
    fallen.alive = false;
    fallen.hp = 0;
    let rev2 = apply_medicine(&data, actor, &mut fallen, "med_revive_s", &mut rng).unwrap();
    assert!(rev2.revived && fallen.alive);
    assert_eq!(fallen.hp, 420, "reviving a wounded corpse must also cut revive HP by 70% (1400 * 0.30 = 420)");
    let ah2: Vec<_> = fallen.statuses.iter().filter(|s| s.key == "anti_heal").collect();
    assert_eq!(ah2.len(), 1, "anti_heal must NEVER stack");
    assert_eq!(ah2[0].remaining_turns, 3, "re-reviving must reset anti_heal duration to 3 turns");

    // 4. CleanseDebuff medicine removes anti_heal so subsequent heals work at 100%!
    fallen.tracker.on_turn_end();
    let cl = apply_medicine(&data, actor, &mut fallen, "med_cleanse_debuff_a", &mut rng).unwrap();
    assert!(cl.removed_statuses.iter().any(|k| k == "anti_heal"));
    assert!(fallen.statuses.iter().all(|s| s.key != "anti_heal"));
    let heal_clean = apply_medicine(&data, actor, &mut fallen, "med_heal_a", &mut rng).unwrap();
    assert_eq!(heal_clean.actual_delta, 1800, "after cleansing anti_heal, full 1800 HP restored");
}

#[test]
fn revive_via_skill_and_artifact_enforces_3t_expiry_non_stacking_reset_and_70_pct_cut() {
    let data = GameData::load_embedded().unwrap();
    let a0 = uref(BattleSide::TeamA, 0);
    let a1 = uref(BattleSide::TeamA, 1);
    let a2 = uref(BattleSide::TeamA, 2);
    let b0 = uref(BattleSide::TeamB, 0);

    let mut js = mk_hero(&data, BattleSide::TeamA, 0, ClassId::Jishi, "济世");
    js.stats.spd = 900;
    let mut art_hero = mk_hero(&data, BattleSide::TeamA, 1, ClassId::Lingxu, "灵虚");
    art_hero.stats.spd = 850;
    art_hero.initial_rage = 150;
    art_hero.artifacts.equip(&data, ArtifactInstance::new(&data, 1, "art_fanhun_talisman", Grade::Jia, 10).unwrap(), 0).unwrap();
    art_hero.artifacts.equip(&data, ArtifactInstance::new(&data, 2, "art_ganlin_chalice", Grade::Jia, 10).unwrap(), 1).unwrap();

    let mut fallen = mk_hero(&data, BattleSide::TeamA, 2, ClassId::Tianjian, "倒地剑客");
    fallen.stats.spd = 500;
    fallen.initial_hp = Some(0);

    let dummy = mk_hero(&data, BattleSide::TeamB, 0, ClassId::Jishi, "木桩");

    let mut eng = BattleEngine::new(
        BattleInitState::new(
            777,
            BattleContext::PvpWild { map_id: "M08".into() },
            2026_1216,
            vec![js, art_hero, fallen, dummy],
        ),
        &data,
    )
    .unwrap();

    // Turn 1: Artifact single_revive_pct revives fallen a2 -> gets 3T anti_heal (ticks to 2 at EOT)
    eng.submit_command(a0, TurnCommand::Defend).unwrap();
    eng.submit_command(a1, TurnCommand::UseArtifact { artifact_slot: 0, target: a2 }).unwrap();
    eng.submit_command(b0, TurnCommand::Defend).unwrap();
    let r1 = eng.resolve_turn(&data).unwrap();
    assert!(r1.events.iter().any(|e| matches!(e, BattleEvent::Revived { target, .. } if *target == a2)));
    assert!(r1.events.iter().any(|e| matches!(
        e,
        BattleEvent::StatusApplied { target, status_key, turns, .. }
            if *target == a2 && status_key == "anti_heal" && *turns == 3
    )));
    assert_eq!(
        eng.unit(a2).unwrap().statuses.iter().find(|s| s.key == "anti_heal").map(|s| s.remaining_turns),
        Some(2)
    );

    // Turn 2: Artifact group_heal_pct (art_ganlin_chalice = 25% max HP = 2500) heals a2 -> -70% = 750 HP!
    eng.unit_mut(a1).unwrap().rage = 150;
    eng.unit_mut(a2).unwrap().hp = 1000;
    eng.submit_command(a0, TurnCommand::Defend).unwrap();
    eng.submit_command(a1, TurnCommand::UseArtifact { artifact_slot: 1, target: a2 }).unwrap();
    eng.submit_command(a2, TurnCommand::Defend).unwrap();
    eng.submit_command(b0, TurnCommand::Defend).unwrap();
    let r2 = eng.resolve_turn(&data).unwrap();
    let art_heal_wounded = r2.events.iter().find_map(|e| match e {
        BattleEvent::Healed { target, amount, .. } if *target == a2 => Some(*amount),
        _ => None,
    }).unwrap();
    assert_eq!(art_heal_wounded, 750, "artifact heal under anti_heal must be 30% of 2500 = 750");
    assert_eq!(
        eng.unit(a2).unwrap().statuses.iter().find(|s| s.key == "anti_heal").map(|s| s.remaining_turns),
        Some(1)
    );

    // Turn 3: Still active (remaining_turns == 1), then expires at EOT of Turn 3!
    eng.submit_command(a0, TurnCommand::Defend).unwrap();
    eng.submit_command(a1, TurnCommand::Defend).unwrap();
    eng.submit_command(a2, TurnCommand::Defend).unwrap();
    eng.submit_command(b0, TurnCommand::Defend).unwrap();
    let _ = eng.resolve_turn(&data).unwrap();
    assert!(
        eng.unit(a2).unwrap().statuses.iter().all(|s| s.key != "anti_heal"),
        "revive anti_heal must expire after 3 turns"
    );

    // Turn 4: Without anti_heal, artifact group_heal_pct restores full 3000 HP!
    eng.unit_mut(a1).unwrap().rage = 150;
    eng.unit_mut(a2).unwrap().hp = 1000;
    eng.submit_command(a0, TurnCommand::Defend).unwrap();
    eng.submit_command(a1, TurnCommand::UseArtifact { artifact_slot: 1, target: a2 }).unwrap();
    eng.submit_command(a2, TurnCommand::Defend).unwrap();
    eng.submit_command(b0, TurnCommand::Defend).unwrap();
    let r4 = eng.resolve_turn(&data).unwrap();
    let art_heal_clean = r4.events.iter().find_map(|e| match e {
        BattleEvent::Healed { target, amount, .. } if *target == a2 => Some(*amount),
        _ => None,
    }).unwrap();
    assert_eq!(art_heal_clean, 2500, "after 3-turn expiry, artifact heal returns to 100%");

    // Verify resettable non-stacking when pre-existing 1-turn anti_heal is revived by skill
    eng.unit_mut(a2).unwrap().alive = false;
    eng.unit_mut(a2).unwrap().hp = 0;
    eng.unit_mut(a2).unwrap().statuses = vec![StatusEffect::new("anti_heal", 1, 70)];
    eng.submit_command(a0, TurnCommand::UseSkill { skill_id: "jishi_revive_dew".into(), target: a2 }).unwrap();
    eng.submit_command(a1, TurnCommand::Defend).unwrap();
    eng.submit_command(b0, TurnCommand::Defend).unwrap();
    let _ = eng.resolve_turn(&data).unwrap();
    let ah_after: Vec<_> = eng.unit(a2).unwrap().statuses.iter().filter(|s| s.key == "anti_heal").collect();
    assert_eq!(ah_after.len(), 1, "anti_heal must never duplicate");
    assert_eq!(ah_after[0].remaining_turns, 2, "reset to 3 turns on revive, ticks to 2 at EOT");
}
