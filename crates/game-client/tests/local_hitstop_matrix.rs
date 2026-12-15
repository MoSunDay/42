//! Regression & physics gate for XianMotion TODO 3.1:
//! - Per-unit Local Hitstop (`UnitHitstopMap`): freezes attacker & victim only while bystanders,
//!   particles, shockwaves & camera advance smoothly
//! - Victim 45Hz high-frequency micro-vibration (`±0.035u` along strike axis, zero residual drift)
//! - Synchronized pause of victim `UnitHitFlash` decay & damage `FloatingCombatText` gravity
//! - 6-tier data-driven impact weight matrix (`24 / 44 / 28->46->82 / 58 / 72 / 95ms+180ms`)
//! - Accessibility presets (`Reduced` = 40% duration + 0 vibration, `Static` = 0ms)

use game_client::{
    classify_impact_tier, AssetCatalog, BattleClientState, CameraMotionPreset, ImpactTier,
    UnitHitstopMap, HIT_VIBRATION_BASE_AMP,
};
use game_data::{ClassId, FormationPos, GameData, PartyEffectKind};
use shared_proto::{
    BattleContext, BattleEvent, BattleSide, BattleSnapshot, BattleUnitSnapshot, ServerMsg, UnitRef,
};

fn u(side: BattleSide, slot: u8) -> UnitRef {
    UnitRef { side, slot }
}

fn make_unit(uref: UnitRef, name: &str, hp: u32, shield: u32) -> BattleUnitSnapshot {
    BattleUnitSnapshot {
        unit_ref: uref,
        is_pet: false,
        name: name.into(),
        class_id: Some(ClassId::Tianjian),
        asset_id: "hero_jianxiake".into(),
        hp,
        max_hp: hp.max(1000),
        mp: 400,
        max_mp: 400,
        rage: 40,
        max_rage: 100,
        shield,
        alive: true,
        summons_used: 0,
        medicines_used: 0,
        turn_medicines_taken: 0,
        statuses: Vec::new(),
        formation_pos: FormationPos::default_for_slot(uref.slot),
        party_effect: PartyEffectKind::Balanced,
        equipped_appearances: Vec::new(),
        appearance: None,
        pet_meta: None, role_tag: None, linked_group: None, death_policy: shared_proto::DeathExitPolicy::StayCorpse,
    }
}

#[test]
fn all_six_impact_tiers_classify_exact_ms_and_triple_combo_escalates() {
    // Tier 1: Basic attack (24ms)
    let basic = classify_impact_tier(None, 0, false, false, false, false);
    assert_eq!(basic.tier, ImpactTier::BasicAttack);
    assert!((basic.hitstop_sec - 0.024).abs() < 1e-5);

    // Tier 2: Heavy single-target skills (44ms)
    for sk in [
        "tianjian_pierce_star",
        "tianjian_antiheal_blade",
        "xuanlei_chiyang_lotus",
        "xuanlei_shield_breaker",
    ] {
        let heavy = classify_impact_tier(Some(sk), 0, false, false, false, false);
        assert_eq!(heavy.tier, ImpactTier::HeavySingle, "Skill {sk} should be HeavySingle");
        assert!((heavy.hitstop_sec - 0.044).abs() < 1e-5);
    }

    // Tier 3: Escalating multi-hit combo (28ms -> 46ms -> 82ms)
    let c0 = classify_impact_tier(Some("tianjian_triple_slash"), 0, true, false, false, false);
    let c1 = classify_impact_tier(Some("tianjian_triple_slash"), 1, true, false, false, false);
    let c2 = classify_impact_tier(Some("tianjian_triple_slash"), 2, true, false, false, false);
    assert!((c0.hitstop_sec - 0.028).abs() < 1e-5);
    assert!((c1.hitstop_sec - 0.046).abs() < 1e-5);
    assert!((c2.hitstop_sec - 0.082).abs() < 1e-5);
    assert!(c0.hitstop_sec < c1.hitstop_sec && c1.hitstop_sec < c2.hitstop_sec);

    // Tier 4: Shield break (58ms)
    let sb = classify_impact_tier(None, 0, false, false, true, false);
    assert_eq!(sb.tier, ImpactTier::ShieldBreak);
    assert!((sb.hitstop_sec - 0.058).abs() < 1e-5);

    // Tier 5: Critical hit (72ms)
    let crit = classify_impact_tier(None, 0, false, true, false, false);
    assert_eq!(crit.tier, ImpactTier::Crit);
    assert!((crit.hitstop_sec - 0.072).abs() < 1e-5);

    // Tier 6: Lethal KO finisher (95ms + 180ms slow-mo tail)
    let ko = classify_impact_tier(None, 0, false, true, false, true);
    assert_eq!(ko.tier, ImpactTier::KillFinisher);
    assert!((ko.hitstop_sec - 0.095).abs() < 1e-5);
    assert_eq!(ko.time_dilation, Some((0.25, 0.180)));
}

#[test]
fn local_hitstop_freezes_only_combatants_vibrates_victim_and_pauses_flash_and_float() {
    let data = GameData::load_embedded().expect("game data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let attacker = u(BattleSide::TeamA, 0);
    let bystander = u(BattleSide::TeamA, 1);
    let victim = u(BattleSide::TeamB, 0);

    let snap = BattleSnapshot {
        battle_id: 3101,
        context: BattleContext::PveActivity { activity_id: "hitstop".into(), stage: 1 },
        turn: 1,
        turn_deadline_secs: 99,
        seed: 31,
        units: vec![
            make_unit(attacker, "天剑攻手", 2600, 0),
            make_unit(bystander, "旁观队友", 2600, 0),
            make_unit(victim, "受击敌将", 2600, 0),
        ],
        encounter_summary: None,
    };
    let mut client = BattleClientState::new(data, catalog, attacker, ClassId::Tianjian);
    client.apply_server_msg(ServerMsg::BattleStart(snap.clone()));
    client.apply_server_msg(ServerMsg::TurnResolution {
        battle_id: 3101,
        turn: 1,
        events: vec![
            BattleEvent::SkillCast {
                actor: attacker,
                skill_id: "tianjian_pierce_star".into(),
                mp_spent: 55,
            },
            BattleEvent::DamageDealt {
                actor: attacker,
                target: victim,
                amount: 680,
                shield_absorbed: 0,
                is_crit: true,
                is_magic_combo: false,
                protected_by: None,
            },
        ],
        snapshot: snap,
    });

    // Step until exact crit impact freezes attacker + victim (72ms)
    let mut hit_triggered = false;
    for _ in 0..120 {
        client.tick(0.016);
        if client.unit_hitstops.is_frozen(victim) {
            hit_triggered = true;
            break;
        }
    }
    assert!(hit_triggered, "Crit impact must freeze victim in UnitHitstopMap");
    assert!(client.unit_hitstops.is_frozen(attacker), "Attacker must also freeze at blade peak");
    assert!(!client.unit_hitstops.is_frozen(bystander), "Uninvolved bystander must NOT freeze");

    let bys_snap = client.unit_snapshot(bystander).unwrap().clone();
    let vic_snap = client.unit_snapshot(victim).unwrap().clone();
    let (_, bys_t0) = client.desired_unit_anim(&bys_snap, client.battle_clock_sec());
    let (_, vic_t0) = client.desired_unit_anim(&vic_snap, client.battle_clock_sec());
    let att_ov_t0 = client.unit_overrides.get(&attacker).map(|o| o.elapsed_sec).unwrap_or(0.0);
    let flash_t0 = client.unit_hit_flashes.get(&victim).expect("victim flash").elapsed_sec;
    let float_y0 = client
        .floating_texts
        .iter()
        .find(|f| f.target_unit == Some(victim))
        .expect("victim damage float")
        .world_pos[1];
    let clock_t0 = client.battle_clock_sec();
    assert!(client.particle_pool.active_count() > 0, "Crit must spawn directed burst sparks");

    // Advance 45ms in 5ms micro-steps (strictly inside 72ms local hitstop!)
    let mut min_vx = 0.0f32;
    let mut max_vx = 0.0f32;
    for _ in 0..9 {
        client.tick(0.005);
        let vibe = client.unit_hitstops.vibration_offset(victim);
        min_vx = min_vx.min(vibe[0]);
        max_vx = max_vx.max(vibe[0]);
    }
    let (_, bys_t1) = client.desired_unit_anim(&bys_snap, client.battle_clock_sec());
    let (_, vic_t1) = client.desired_unit_anim(&vic_snap, client.battle_clock_sec());
    let att_ov_t1 = client.unit_overrides.get(&attacker).map(|o| o.elapsed_sec).unwrap_or(0.0);
    let flash_t1 = client.unit_hit_flashes.get(&victim).expect("victim flash").elapsed_sec;
    let float_y1 = client
        .floating_texts
        .iter()
        .find(|f| f.target_unit == Some(victim))
        .expect("victim damage float")
        .world_pos[1];

    // 1. Only attacker & victim skeletal timelines stay frozen; bystander & battle_clock advance!
    assert!((vic_t1 - vic_t0).abs() < 1e-5, "Victim skeletal anim must stay frozen during hitstop");
    assert!((att_ov_t1 - att_ov_t0).abs() < 1e-5, "Attacker blade peak must stay frozen");
    assert!(bys_t1 - bys_t0 >= 0.040, "Uninvolved bystander must keep breathing smoothly");
    assert!(client.battle_clock_sec() - clock_t0 >= 0.040, "Global battle clock must keep advancing");

    // 2. Victim flash & floating damage text pause cleanly during victim's hitstop!
    assert!((flash_t1 - flash_t0).abs() < 1e-5, "Victim hit flash must pause decay during hitstop");
    assert!((float_y1 - float_y0).abs() < 1e-5, "Victim damage float must pause drop during hitstop");

    // 3. Victim exhibits high-frequency 45Hz bidirectional shudder along strike axis!
    assert!(
        max_vx > 0.012 && min_vx < -0.012,
        "Victim must oscillate bidirectionally at 45Hz during hitstop (min={min_vx:.4}, max={max_vx:.4})"
    );

    // 4. Advance past 72ms -> vibration snaps to exact [0, 0, 0] (zero drift) & flash/float resume!
    for _ in 0..8 {
        client.tick(0.012);
    }
    assert!(!client.unit_hitstops.is_frozen(victim));
    assert_eq!(
        client.unit_hitstops.vibration_offset(victim),
        [0.0, 0.0, 0.0],
        "Victim vibration must snap to exact zero with zero coordinate drift after hitstop"
    );
    let flash_after = client.unit_hit_flashes.get(&victim).map(|f| f.elapsed_sec).unwrap_or(1.0);
    assert!(flash_after > flash_t1 + 0.01, "Victim flash must resume decay after hitstop");
}

#[test]
fn triple_slash_escalates_28_46_82ms_and_accessibility_scales_reduced_static() {
    // 1. Accessibility preset matrix on UnitHitstopMap
    let attacker = u(BattleSide::TeamA, 0);
    let victim = u(BattleSide::TeamB, 0);

    let mut reduced = UnitHitstopMap::default();
    reduced.trigger_pair(
        CameraMotionPreset::Reduced,
        Some(attacker),
        victim,
        [1.0, 0.0],
        0.072,
        HIT_VIBRATION_BASE_AMP,
    );
    assert!(
        (reduced.remaining_for(victim) - 0.072 * 0.40).abs() < 1e-4,
        "Reduced preset must scale hitstop to 40%"
    );
    reduced.tick(0.005);
    assert_eq!(
        reduced.vibration_offset(victim),
        [0.0, 0.0, 0.0],
        "Reduced preset must strictly disable victim micro-vibration"
    );

    let mut stat = UnitHitstopMap::default();
    stat.trigger_pair(
        CameraMotionPreset::Static,
        Some(attacker),
        victim,
        [1.0, 0.0],
        0.095,
        HIT_VIBRATION_BASE_AMP,
    );
    assert_eq!(stat.active_count(), 0, "Static preset must zero hitstop completely");

    // 2. Live 3-hit tianjian_triple_slash escalates 28ms -> 46ms -> 82ms ("轻 -> 重 -> 爆")
    let data = GameData::load_embedded().expect("game data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let snap = BattleSnapshot {
        battle_id: 3102,
        context: BattleContext::PveActivity { activity_id: "combo".into(), stage: 1 },
        turn: 1,
        turn_deadline_secs: 99,
        seed: 32,
        units: vec![make_unit(attacker, "剑尊", 3000, 0), make_unit(victim, "木桩", 4000, 0)],
        encounter_summary: None,
    };
    let mut client = BattleClientState::new(data, catalog, attacker, ClassId::Tianjian);
    client.apply_server_msg(ServerMsg::BattleStart(snap.clone()));
    client.apply_server_msg(ServerMsg::TurnResolution {
        battle_id: 3102,
        turn: 1,
        events: vec![
            BattleEvent::SkillCast {
                actor: attacker,
                skill_id: "tianjian_triple_slash".into(),
                mp_spent: 45,
            },
            BattleEvent::DamageDealt { actor: attacker, target: victim, amount: 260, shield_absorbed: 0, is_crit: false, is_magic_combo: false, protected_by: None },
            BattleEvent::DamageDealt { actor: attacker, target: victim, amount: 310, shield_absorbed: 0, is_crit: false, is_magic_combo: false, protected_by: None },
            BattleEvent::DamageDealt { actor: attacker, target: victim, amount: 420, shield_absorbed: 0, is_crit: false, is_magic_combo: false, protected_by: None },
        ],
        snapshot: snap,
    });

    let mut prev_hp = 4000u32;
    let mut hit_durations = Vec::new();
    for _ in 0..320 {
        client.tick(0.010);
        let cur_hp = client.unit_snapshot(victim).unwrap().hp;
        if cur_hp < prev_hp {
            hit_durations.push(client.unit_hitstops.remaining_for(victim));
            prev_hp = cur_hp;
        }
    }
    assert_eq!(hit_durations.len(), 3, "All 3 hits of triple slash must land");
    assert!(
        hit_durations[0] < hit_durations[1] && hit_durations[1] < hit_durations[2],
        "Triple slash must escalate Light -> Heavy -> Finisher hitstop, got {hit_durations:?}"
    );
    assert!(hit_durations[0] >= 0.024 && hit_durations[0] <= 0.030);
    assert!(hit_durations[1] >= 0.042 && hit_durations[1] <= 0.048);
    assert!(hit_durations[2] >= 0.078 && hit_durations[2] <= 0.085);
}
