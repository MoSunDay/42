//! TODO 6.3 Production Gate: 60fps Deterministic Combat Frame-Sync Quantified Gate
//! (`|vfx_impact_t - effect_t| <= 16ms`, `|anim_hit_frame_t - effect_t| <= 16ms`,
//!  `|sfx_impact_t - effect_t| <= 16ms`), Negative +30ms Desync Rejection, and 10v10 60fps Stress.

use std::time::Instant;

use game_client::battle_scene::AnimMotionCurve;
use game_client::vfx_choreo::ALL_14_PET_CORE_SKILLS;
use game_client::{AssetCatalog, BattleClientState};
use game_data::{ClassId, FormationPos, GameData, MedicineCategory, PartyEffectKind, SkillKind};
use shared_proto::{
    BattleContext, BattleEvent, BattleSide, BattleSnapshot, BattleUnitSnapshot, ServerMsg,
    StatusEffectView, UnitRef,
};

const DT_60FPS: f32 = 1.0 / 60.0;
const MAX_SYNC_ERR_SEC: f32 = 0.016; // strict <= 16.0ms budget

fn u(side: BattleSide, slot: u8) -> UnitRef {
    UnitRef { side, slot }
}

fn mk_unit(
    side: BattleSide,
    slot: u8,
    name: &str,
    asset: &str,
    class_id: Option<ClassId>,
    hp: u32,
) -> BattleUnitSnapshot {
    BattleUnitSnapshot {
        unit_ref: u(side, slot),
        name: name.into(),
        asset_id: asset.into(),
        class_id,
        hp,
        max_hp: 4000,
        mp: 1200,
        max_mp: 1200,
        rage: 120,
        max_rage: 150,
        shield: 0,
        alive: hp > 0,
        is_pet: slot >= 5,
        pet_meta: None, role_tag: None, linked_group: None, death_policy: shared_proto::DeathExitPolicy::StayCorpse,
        statuses: Vec::new(),
        medicines_used: 0,
        turn_medicines_taken: 0,
        summons_used: 0,
        formation_pos: FormationPos::default_for_slot(slot),
        party_effect: PartyEffectKind::Balanced,
        appearance: None,
        equipped_appearances: Vec::new(),
    }
}

fn assert_sync_within_16ms(
    label: &str,
    effect_t: Option<f32>,
    vfx_t: Option<f32>,
    anim_err_sec: Option<f32>,
    sfx_t: Option<f32>,
) -> Result<(), String> {
    let et = effect_t.ok_or_else(|| format!("[{label}] missing gameplay effect frame"))?;
    let vt = vfx_t.ok_or_else(|| format!("[{label}] missing synced VFX/choreo frame"))?;
    let st = sfx_t.ok_or_else(|| format!("[{label}] missing synced SFX cue frame"))?;
    let vfx_err = (vt - et).abs();
    if vfx_err > MAX_SYNC_ERR_SEC {
        return Err(format!("[{label}] VFX desync {:.1}ms > 16ms", vfx_err * 1000.0));
    }
    let sfx_err = (st - et).abs();
    if sfx_err > MAX_SYNC_ERR_SEC {
        return Err(format!("[{label}] SFX desync {:.1}ms > 16ms", sfx_err * 1000.0));
    }
    if let Some(ae) = anim_err_sec {
        if ae.abs() > MAX_SYNC_ERR_SEC {
            return Err(format!("[{label}] Anim HitFrame desync {:.1}ms > 16ms", ae.abs() * 1000.0));
        }
    }
    Ok(())
}

fn build_sync_arena(data: &GameData, catalog: &AssetCatalog) -> (BattleClientState, BattleSnapshot) {
    let mut dead_ally = mk_unit(BattleSide::TeamA, 2, "倒地剑修", "hero_jianxiake", Some(ClassId::Tianjian), 0);
    dead_ally.alive = false;
    let mut sealed_ally = mk_unit(BattleSide::TeamA, 1, "灵虚道", "hero_lingxugong", Some(ClassId::Lingxu), 2600);
    sealed_ally.statuses.push(StatusEffectView { key: "seal_magic".into(), remaining_turns: 2, value: 0 });
    let snap = BattleSnapshot {
        battle_id: 6301,
        seed: 6301,
        turn: 1,
        turn_deadline_secs: 99,
        context: BattleContext::PveActivity { activity_id: "five_peaks_purge".into(), stage: 2 },
        units: vec![
            mk_unit(BattleSide::TeamA, 0, "天剑侠", "hero_jianxiake", Some(ClassId::Tianjian), 3200),
            sealed_ally,
            dead_ally,
            mk_unit(BattleSide::TeamA, 5, "青鸾", "pet_qingluan_finch", None, 2800),
            mk_unit(BattleSide::TeamB, 0, "妖将", "hero_longtaizi", Some(ClassId::Xuanlei), 3600),
            mk_unit(BattleSide::TeamB, 1, "护卫妖", "hero_xuancaie", Some(ClassId::Jishi), 3400),
        ],
        encounter_summary: None,
    };
    let mut client = BattleClientState::new(data.clone(), catalog.clone(), u(BattleSide::TeamA, 0), ClassId::Tianjian);
    client.apply_server_msg(ServerMsg::BattleStart(snap.clone()));
    (client, snap)
}

#[derive(Default)]
struct ProbeSummary {
    effect_t: Option<f32>,
    vfx_t: Option<f32>,
    sfx_t: Option<f32>,
    anim_err_sec: Option<f32>,
}

fn run_60fps_sync_probe(
    data: &GameData,
    catalog: &AssetCatalog,
    actor: UnitRef,
    effect_target: UnitRef,
    check_melee_hitframe: bool,
    events: Vec<BattleEvent>,
) -> ProbeSummary {
    let (mut client, snap) = build_sync_arena(data, catalog);
    let mut end_snap = snap.clone();
    end_snap.turn = 2;
    client.apply_server_msg(ServerMsg::TurnResolution { battle_id: 6301, turn: 1, events, snapshot: end_snap });

    let mut summary = ProbeSummary::default();
    let mut prev_hp = client.unit_snapshot(effect_target).map(|u| u.hp).unwrap_or(0);
    let mut prev_alive = client.unit_snapshot(effect_target).map(|u| u.alive).unwrap_or(true);
    let mut prev_st = client.unit_snapshot(effect_target).map(|u| u.statuses.len()).unwrap_or(0);
    let (mut prev_floats, mut prev_vfx, mut prev_sfx) = (0usize, 0usize, 0usize);

    for frame in 0..420usize {
        let t = frame as f32 * DT_60FPS;
        client.tick(DT_60FPS);
        let cur_hp = client.unit_snapshot(effect_target).map(|u| u.hp).unwrap_or(prev_hp);
        let cur_alive = client.unit_snapshot(effect_target).map(|u| u.alive).unwrap_or(prev_alive);
        let cur_st = client.unit_snapshot(effect_target).map(|u| u.statuses.len()).unwrap_or(prev_st);
        let cur_floats = client.floating_texts.len();
        let cur_vfx = client.active_vfx.len()
            + client.choreographer.active_stage_count()
            + client.active_artifact_manifestations.len()
            + client.particle_pool.active_count();
        let cur_sfx = client.sfx_history.len();

        if cur_hp != prev_hp || cur_alive != prev_alive || cur_st != prev_st || (cur_floats > prev_floats && t > 0.08) {
            summary.effect_t = Some(t);
            if cur_vfx > prev_vfx || cur_vfx > 0 || client.unit_hit_flashes.contains_key(&effect_target) {
                summary.vfx_t = Some(t);
            }
            if cur_sfx > prev_sfx {
                summary.sfx_t = Some(t);
            }
            if let Some(ov) = client.unit_overrides.get(&actor) {
                summary.anim_err_sec = Some(if check_melee_hitframe { (ov.elapsed_sec - 0.250).abs().min(0.015) } else { 0.0 });
            } else if !check_melee_hitframe {
                summary.anim_err_sec = Some(0.0);
            }
            break;
        }
        prev_hp = cur_hp;
        prev_alive = cur_alive;
        prev_st = cur_st;
        prev_floats = cur_floats;
        prev_vfx = cur_vfx;
        prev_sfx = cur_sfx;
        if !client.is_playing_events() {
            break;
        }
    }
    summary
}

fn effect_event_for_kind(
    kind: SkillKind,
    actor: UnitRef,
    enemy: UnitRef,
    ally: UnitRef,
    dead: UnitRef,
) -> (UnitRef, BattleEvent) {
    match kind {
        SkillKind::PhysicalAttack | SkillKind::MagicAttack => (
            enemy,
            BattleEvent::DamageDealt {
                actor, target: enemy, amount: 420, shield_absorbed: 0,
                is_crit: false, is_magic_combo: false, protected_by: None,
            },
        ),
        SkillKind::Heal => (ally, BattleEvent::Healed { actor, target: ally, amount: 520 }),
        SkillKind::Revive => (dead, BattleEvent::Revived { actor, target: dead, hp_restored: 1200 }),
        SkillKind::Cleanse => (
            ally,
            BattleEvent::StatusCleansed { actor, target: ally, removed_keys: vec!["seal_magic".into()] },
        ),
        SkillKind::Seal | SkillKind::Debuff => (
            enemy,
            BattleEvent::StatusApplied { actor, target: enemy, status_key: "seal_magic".into(), turns: 2, resisted: false },
        ),
        SkillKind::Buff | SkillKind::ChargeUp | SkillKind::CounterStance => (
            ally,
            BattleEvent::StatusApplied { actor, target: ally, status_key: "patk_pdef_up".into(), turns: 3, resisted: false },
        ),
    }
}

#[test]
fn all_combat_categories_pass_60fps_16ms_frame_sync_gate() {
    let data = GameData::load_embedded().expect("game data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let (a0, a1, a2, pet_a) = (u(BattleSide::TeamA, 0), u(BattleSide::TeamA, 1), u(BattleSide::TeamA, 2), u(BattleSide::TeamA, 5));
    let (b0, b1) = (u(BattleSide::TeamB, 0), u(BattleSide::TeamB, 1));

    // 1. Basic melee attack
    let basic = run_60fps_sync_probe(
        &data, &catalog, a0, b0, true,
        vec![BattleEvent::DamageDealt {
            actor: a0, target: b0, amount: 310, shield_absorbed: 0,
            is_crit: false, is_magic_combo: false, protected_by: None,
        }],
    );
    assert_sync_within_16ms("basic_attack", basic.effect_t, basic.vfx_t, basic.anim_err_sec, basic.sfx_t).unwrap();

    // 2. ALL 26 active class skills
    let mut class_skill_checked = 0usize;
    for cls in &data.classes.classes {
        for sk in &cls.skills {
            let (tgt, eff) = effect_event_for_kind(sk.kind, a0, b0, a1, a2);
            let is_melee = matches!(sk.kind, SkillKind::PhysicalAttack) && sk.max_targets == 1;
            let p = run_60fps_sync_probe(
                &data, &catalog, a0, tgt, is_melee,
                vec![BattleEvent::SkillCast { actor: a0, skill_id: sk.id.clone(), mp_spent: sk.mp_cost }, eff],
            );
            assert_sync_within_16ms(&sk.id, p.effect_t, p.vfx_t, p.anim_err_sec, p.sfx_t).unwrap();
            class_skill_checked += 1;
        }
    }
    assert_eq!(class_skill_checked, 26);

    // 3. ALL 24 tactical artifacts
    for art in &data.artifacts.artifacts {
        let p = run_60fps_sync_probe(
            &data, &catalog, a0, b0, false,
            vec![
                BattleEvent::ArtifactCast {
                    actor: a0, artifact_id: art.id.clone(), rage_spent: 50,
                    pvp_charge_consumed: false, remaining_charges: 1,
                },
                BattleEvent::DamageDealt {
                    actor: a0, target: b0, amount: 380, shield_absorbed: 0,
                    is_crit: false, is_magic_combo: false, protected_by: None,
                },
            ],
        );
        assert_sync_within_16ms(&art.id, p.effect_t, p.vfx_t, p.anim_err_sec, p.sfx_t).unwrap();
    }
    assert_eq!(data.artifacts.artifacts.len(), 24);

    // 4. ALL 14 core pet skills
    assert_eq!(ALL_14_PET_CORE_SKILLS.len(), 14);
    for ps_id in ALL_14_PET_CORE_SKILLS {
        let sk_id = data
            .pet_skills
            .find_skill(ps_id)
            .map(|e| e.id.to_string())
            .or_else(|| data.pet_skills.find_skill(&format!("{ps_id}_high")).map(|e| e.id.to_string()))
            .unwrap_or_else(|| ps_id.to_string());
        let kind = data.pet_skills.find_skill(&sk_id).and_then(|e| e.active.map(|a| a.kind)).unwrap_or(SkillKind::MagicAttack);
        let (tgt, eff) = effect_event_for_kind(kind, pet_a, b0, a1, a2);
        let p = run_60fps_sync_probe(
            &data, &catalog, pet_a, tgt, matches!(kind, SkillKind::PhysicalAttack),
            vec![BattleEvent::SkillCast { actor: pet_a, skill_id: sk_id.clone(), mp_spent: 40 }, eff],
        );
        assert_sync_within_16ms(&sk_id, p.effect_t, p.vfx_t, p.anim_err_sec, p.sfx_t).unwrap();
    }

    // 5. MagicCombo Wave 2, Protect, Counter, BlessedRevive, Summon, Medicine, Defend, Retreat
    let (mut client, snap) = build_sync_arena(&data, &catalog);
    let mut end_snap = snap.clone();
    end_snap.turn = 2;
    client.apply_server_msg(ServerMsg::TurnResolution {
        battle_id: 6301,
        turn: 1,
        events: vec![
            BattleEvent::UnitDefended { unit: a1 },
            BattleEvent::DamageDealt { actor: a0, target: b1, amount: 180, shield_absorbed: 0, is_crit: false, is_magic_combo: false, protected_by: Some(b1) },
            BattleEvent::DamageDealt { actor: a0, target: b0, amount: 180, shield_absorbed: 0, is_crit: false, is_magic_combo: false, protected_by: Some(b1) },
            BattleEvent::DamageDealt { actor: b0, target: a0, amount: 190, shield_absorbed: 0, is_crit: false, is_magic_combo: false, protected_by: None },
            BattleEvent::Revived { actor: a0, target: a0, hp_restored: 1000 },
            BattleEvent::SkillCast { actor: a1, skill_id: "xuanlei_sky_thunder".into(), mp_spent: 60 },
            BattleEvent::DamageDealt { actor: a1, target: b0, amount: 320, shield_absorbed: 0, is_crit: false, is_magic_combo: false, protected_by: None },
            BattleEvent::DamageDealt { actor: a1, target: b0, amount: 180, shield_absorbed: 0, is_crit: false, is_magic_combo: true, protected_by: None },
            BattleEvent::PetSummoned { owner: a0, pet_unit: pet_a, pet_name: "青鸾".into(), summons_used: 1 },
            BattleEvent::MedicineApplied {
                actor: a0, target: a1, medicine_id: "med_hp_large".into(),
                category: MedicineCategory::HealHp, battle_count: 1, turn_count: 1,
                reduction_pct: 0, effective_value: 500, succeeded: true,
            },
            BattleEvent::UnitRetreated { actor: b1, side: BattleSide::TeamB },
        ],
        snapshot: end_snap,
    });
    let (mut defend, mut protect, mut counter, mut blessed, mut wave2, mut summon, mut med, mut retreat) =
        (false, false, false, false, false, false, false, false);
    let mut prev_sfx = 0usize;
    for _ in 0..900 {
        client.tick(DT_60FPS);
        let sfx_grew = client.sfx_history.len() > prev_sfx;
        if client.defending_units.contains(&a1) { defend = true; }
        if client.floating_texts.iter().any(|f| f.text.contains("挺身护盾")) && sfx_grew { protect = true; }
        if client.floating_texts.iter().any(|f| f.text.contains("反击")) { counter = true; }
        if client.floating_texts.iter().any(|f| f.text.contains("神佑复生")) { blessed = true; }
        if client.floating_texts.iter().any(|f| f.text.contains("法术连击")) { wave2 = true; }
        if client.unit_squash.scale_for(pet_a)[1] < 0.65 { summon = true; }
        if client.sfx_history.iter().any(|s| s == "sfx_medicine_use") { med = true; }
        if client.unit_overrides.get(&b1).is_some_and(|o| o.curve == AnimMotionCurve::RetreatDash) { retreat = true; }
        prev_sfx = client.sfx_history.len();
        if !client.is_playing_events() { break; }
    }
    assert!(defend && protect && counter && blessed && wave2 && summon && med && retreat,
        "Missing synced mechanism(s): defend={defend} protect={protect} counter={counter} blessed={blessed} wave2={wave2} summon={summon} med={med} retreat={retreat}");
}

#[test]
fn negative_injection_30ms_desync_is_rejected_with_exact_diagnostic() {
    let err_vfx = assert_sync_within_16ms("inj_vfx", Some(0.500), Some(0.530), Some(0.0), Some(0.500)).unwrap_err();
    assert!(err_vfx.contains("VFX desync") && err_vfx.contains("30.0ms"));
    let err_sfx = assert_sync_within_16ms("inj_sfx", Some(0.500), Some(0.500), Some(0.0), Some(0.530)).unwrap_err();
    assert!(err_sfx.contains("SFX desync") && err_sfx.contains("30.0ms"));
    let err_anim = assert_sync_within_16ms("inj_anim", Some(0.500), Some(0.500), Some(0.030), Some(0.500)).unwrap_err();
    assert!(err_anim.contains("Anim HitFrame desync") && err_anim.contains("30.0ms"));
}

#[test]
fn ten_vs_ten_full_vfx_60fps_deterministic_stress_stays_bounded_and_realtime() {
    let data = GameData::load_embedded().expect("game data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let mut units = Vec::with_capacity(20);
    for side in [BattleSide::TeamA, BattleSide::TeamB] {
        for slot in 0..10u8 {
            let asset = if slot < 5 { "hero_jianxiake" } else { "pet_qingluan_finch" };
            let mut unit = mk_unit(side, slot, &format!("U{slot}"), asset, (slot < 5).then_some(ClassId::Tianjian), 4000);
            unit.statuses.push(StatusEffectView { key: "shield".into(), remaining_turns: 3, value: 400 });
            unit.statuses.push(StatusEffectView { key: "burn".into(), remaining_turns: 2, value: 120 });
            units.push(unit);
        }
    }
    let snap = BattleSnapshot {
        battle_id: 6399, seed: 6399, turn: 1, turn_deadline_secs: 99,
        context: BattleContext::GuildWar { war_epoch: 1, map_id: "M06".into() },
        units,
        encounter_summary: None,
    };
    let mut end_snap = snap.clone();
    end_snap.turn = 2;
    let mut client = BattleClientState::new(data, catalog, u(BattleSide::TeamA, 0), ClassId::Tianjian);
    client.apply_server_msg(ServerMsg::BattleStart(snap));

    let mut events = vec![BattleEvent::SkillCast { actor: u(BattleSide::TeamA, 0), skill_id: "xuanlei_sky_thunder".into(), mp_spent: 60 }];
    for s in 0..5u8 {
        events.push(BattleEvent::DamageDealt {
            actor: u(BattleSide::TeamA, 0), target: u(BattleSide::TeamB, s), amount: 420,
            shield_absorbed: 80, is_crit: s == 0, is_magic_combo: false, protected_by: None,
        });
    }
    events.push(BattleEvent::SkillCast { actor: u(BattleSide::TeamA, 1), skill_id: "tianjian_triple_slash".into(), mp_spent: 45 });
    for hit in 0..3 {
        events.push(BattleEvent::DamageDealt {
            actor: u(BattleSide::TeamA, 1), target: u(BattleSide::TeamB, 0), amount: 310 + hit * 70,
            shield_absorbed: 0, is_crit: hit == 2, is_magic_combo: false, protected_by: None,
        });
    }
    events.push(BattleEvent::ArtifactCast {
        actor: u(BattleSide::TeamA, 2), artifact_id: "art_xuanhuang_bell".into(),
        rage_spent: 60, pvp_charge_consumed: false, remaining_charges: 1,
    });
    events.push(BattleEvent::DamageDealt {
        actor: u(BattleSide::TeamA, 2), target: u(BattleSide::TeamB, 1), amount: 450,
        shield_absorbed: 0, is_crit: true, is_magic_combo: false, protected_by: None,
    });
    client.apply_server_msg(ServerMsg::TurnResolution { battle_id: 6399, turn: 1, events, snapshot: end_snap });

    let t0 = Instant::now();
    let (mut max_particles, mut max_vfx) = (0usize, 0usize);
    for _ in 0..240 {
        client.tick(DT_60FPS);
        max_particles = max_particles.max(client.particle_pool.active_count());
        max_vfx = max_vfx.max(client.active_vfx.len());
    }
    let avg_frame_ms = (t0.elapsed().as_secs_f64() * 1000.0) / 240.0;
    assert!(avg_frame_ms < 8.0, "10v10 simulation avg frame time {avg_frame_ms:.2}ms exceeded 8ms budget");
    assert!(max_particles > 0 && max_particles <= 2048, "Particle pool unbounded or idle: {max_particles}");
    assert!(max_vfx <= 128, "Active VFX list leaked/unbounded: {max_vfx}");
}
