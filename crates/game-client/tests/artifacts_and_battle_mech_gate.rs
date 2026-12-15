//! End-to-End Automated Gate for TODO 4.3:
//! 1. All 24 tactical artifacts -> 6 distinct physical motion archetypes + zero `TravelStyle::None`
//! 2. Summon elastic `0.15 -> 1.08 -> 1.0` entrance + luminous recall dissolve + 4-category medicine
//!    orbs & resisted orb shatter
//! 3. Engine-to-client closure for `UnitDefended`, Protector tether/sparks, `UnitDodged` afterimages,
//!    `UnitRetreated` turnaround smoke escape, and hovering golden lotus `BlessedRevive`.

use std::collections::HashSet;

use game_core::{BattleEngine, BattleInitState, BattleUnitInit};
use game_data::{ArtifactCategory, ClassId, GameData, Grade, MedicineCategory};
use shared_proto::{
    BattleContext, BattleEvent, BattleSide, BattleSnapshot, BattleUnitSnapshot, CombatStats,
    ServerMsg, TurnCommand, UnitRef,
};

use game_client::battle_scene::{
    compile_turn_choreography, flatten_sequence_events, medicine_category_visuals,
    AnimMotionCurve, BattleClientState,
};
use game_client::catalog::AssetCatalog;
use game_client::vfx_choreo::{
    classify_artifact_archetype, recipe_for_artifact, sample_artifact_kinematics,
    ActiveArtifactManifestation, ArtifactMotionArchetype, TravelStyle, ALL_24_ARTIFACT_IDS,
};

fn uref(side: BattleSide, slot: u8) -> UnitRef {
    UnitRef { side, slot }
}

fn make_unit_snap(side: BattleSide, slot: u8, name: &str, class_id: Option<ClassId>, asset: &str) -> BattleUnitSnapshot {
    BattleUnitSnapshot {
        unit_ref: uref(side, slot),
        name: name.into(),
        class_id,
        asset_id: asset.into(),
        hp: 3000,
        max_hp: 3000,
        mp: 900,
        max_mp: 900,
        rage: 100,
        max_rage: 150,
        shield: 0,
        alive: true,
        is_pet: slot >= 5,
        pet_meta: None, role_tag: None, linked_group: None, death_policy: shared_proto::DeathExitPolicy::StayCorpse,
        statuses: Vec::new(),
        medicines_used: 0,
        turn_medicines_taken: 0,
        summons_used: 0,
        formation_pos: game_data::FormationPos::default_for_slot(slot),
        party_effect: game_data::PartyEffectKind::Balanced,
        appearance: None,
        equipped_appearances: Vec::new(),
    }
}

fn setup_client_battle() -> BattleClientState {
    let data = GameData::load_embedded().expect("game data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let mut client = BattleClientState::new(data, catalog, uref(BattleSide::TeamA, 0), ClassId::Tianjian);
    let snap = BattleSnapshot {
        battle_id: 4301,
        seed: 4301,
        context: BattleContext::PveActivity { activity_id: "five_peaks_purge".into(), stage: 2 },
        turn: 2,
        turn_deadline_secs: 99,
        units: vec![
            make_unit_snap(BattleSide::TeamA, 0, "天剑侠", Some(ClassId::Tianjian), "hero_jianxiake"),
            make_unit_snap(BattleSide::TeamA, 1, "济世仙", Some(ClassId::Jishi), "hero_miaoyinxian"),
            make_unit_snap(BattleSide::TeamA, 5, "青鸾灵禽", None, "pet_qingluan_bird"),
            make_unit_snap(BattleSide::TeamB, 0, "妖将", Some(ClassId::Xuanlei), "hero_xuanlei"),
            make_unit_snap(BattleSide::TeamB, 5, "灵狐", None, "pet_jiuwei_fox"),
        ],
        encounter_summary: None,
    };
    client.apply_server_msg(ServerMsg::BattleStart(snap));
    client
}

#[test]
fn all_24_artifacts_cover_6_distinct_physical_motion_archetypes_with_zero_static_travel() {
    let data = GameData::load_embedded().expect("game data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    assert_eq!(data.artifacts.artifacts.len(), 24);

    let mut seen_archetypes = HashSet::new();
    let caster = [1.8, 0.0, 1.5];
    let target = [-1.8, 0.0, -1.5];

    for spec in &data.artifacts.artifacts {
        assert!(
            ALL_24_ARTIFACT_IDS.contains(&spec.id.as_str()),
            "artifact {} missing from ALL_24_ARTIFACT_IDS",
            spec.id
        );
        let arch = classify_artifact_archetype(&spec.id);
        seen_archetypes.insert(arch);

        // Zero `TravelStyle::None` across all 24 tactical artifacts!
        let recipe = recipe_for_artifact(&spec.id);
        assert!(
            !matches!(recipe.travel, TravelStyle::None),
            "artifact {} must not have TravelStyle::None",
            spec.id
        );

        // Verify finite kinematics and valid draws across entire normalized timeline
        let mut man = ActiveArtifactManifestation::new(
            &spec.id, &spec.asset_id, spec.max_grade, spec.category, caster, Some(target), false,
        );
        for step in 0..=10 {
            man.elapsed_sec = man.duration_sec * (step as f32 / 10.0);
            let p = man.sample_pose();
            assert!(p.pos.iter().all(|v| v.is_finite()) && p.yaw_deg.is_finite() && p.pitch_deg.is_finite() && p.roll_deg.is_finite());
            let mut draws = Vec::new();
            man.append_draws(&catalog, &mut draws);
            if catalog.has_visual(&spec.asset_id) {
                assert!(draws.len() >= 2, "artifact {} should emit model + halo/archetype fx", spec.id);
            }
        }
    }
    assert_eq!(seen_archetypes.len(), 6, "all 6 artifact physical motion archetypes must be covered");

    // 1. Bell: high-frequency tolling roll oscillation + 3 descending sonic rings, zero 360° top spin
    let bell_mid = sample_artifact_kinematics("art_xuanhuang_bell", [1.8, 0.95, 1.5], [0.6, 2.15, 0.5], target, -135.0, true, 0.36);
    assert!((bell_mid.yaw_deg - (-135.0)).abs() < 1e-3, "Bell must not mechanically spin 360°");
    let bell_max_roll = (30..75).map(|i| {
        sample_artifact_kinematics("art_xuanhuang_bell", [1.8, 0.95, 1.5], [0.6, 2.15, 0.5], target, -135.0, true, i as f32 / 100.0).roll_deg.abs()
    }).fold(0.0f32, f32::max);
    assert!(bell_max_roll > 15.0, "Bell must visibly toll-swing, max_roll={bell_max_roll}");

    // 2. Mirror: locks facing camp with downward beam tilt + prism & 3-fan light curtain
    let mirror_spec = data.artifact("art_liangyi_mirror").unwrap();
    let mut mirror_man = ActiveArtifactManifestation::new(
        &mirror_spec.id, &mirror_spec.asset_id, Grade::Jia, ArtifactCategory::MajorTactic, caster, Some(target), false,
    );
    mirror_man.elapsed_sec = mirror_man.duration_sec * 0.50;
    let mut m_draws = Vec::new();
    mirror_man.append_draws(&catalog, &mut m_draws);
    assert!(mirror_man.sample_pose().pitch_deg >= 16.0);
    assert!(m_draws.iter().any(|d| d.asset_id == "__vfx_fx__:barrier:prism"));
    assert_eq!(m_draws.iter().filter(|d| d.asset_id == "__vfx_fx__:slash:wave").count(), 3);

    // 3. Vessel: tilts 45° pouring cascading elixir/starry stream!
    let vessel_pose = sample_artifact_kinematics("art_taiqing_vase", [1.8, 0.95, 1.5], [0.6, 2.15, 0.5], target, -135.0, true, 0.50);
    assert!(vessel_pose.pitch_deg >= 42.0, "Vessel must tilt ~45° to pour, got {}", vessel_pose.pitch_deg);

    // 4. Drum: two rhythmic squash-pulse strikes with phantom drumsticks!
    let drum_b1 = sample_artifact_kinematics("art_jinglei_drum", [1.8, 0.95, 1.5], [1.8, 1.85, 1.5], target, -135.0, false, 0.37);
    let drum_b2 = sample_artifact_kinematics("art_jinglei_drum", [1.8, 0.95, 1.5], [1.8, 1.85, 1.5], target, -135.0, false, 0.59);
    assert!(drum_b1.scale_xyz[0] > 1.12 && drum_b2.scale_xyz[0] > 1.12, "Drum must squash-thump twice");

    // 5. OffensiveWeapon: coils backward then dives straight into target!
    let wep_coil = sample_artifact_kinematics("art_pojun_sword", [1.8, 0.95, 1.5], [1.8, 1.85, 1.5], target, -135.0, false, 0.25);
    let wep_hit = sample_artifact_kinematics("art_pojun_sword", [1.8, 0.95, 1.5], [1.8, 1.85, 1.5], target, -135.0, false, 0.55);
    let dist_coil = ((wep_coil.pos[0] - target[0]).powi(2) + (wep_coil.pos[2] - target[2]).powi(2)).sqrt();
    let dist_hit = ((wep_hit.pos[0] - target[0]).powi(2) + (wep_hit.pos[2] - target[2]).powi(2)).sqrt();
    assert!(dist_hit < 0.35 && dist_coil > dist_hit + 3.0, "OffensiveWeapon must lunge right into target");

    // 6. BannerSealFan: Seal slams vertically; Fan sweeps wide lateral arc!
    let seal_top = sample_artifact_kinematics("art_zhenyue_seal", [1.8, 0.95, 1.5], [1.8, 1.85, 1.5], target, -135.0, false, 0.34);
    let seal_slam = sample_artifact_kinematics("art_zhenyue_seal", [1.8, 0.95, 1.5], [1.8, 1.85, 1.5], target, -135.0, false, 0.52);
    assert!(seal_top.pos[1] > 2.20 && seal_slam.pos[1] < 0.72, "Seal must vertically stamp slam");
    let fan_a = sample_artifact_kinematics("art_songfeng_fan", [1.8, 0.95, 1.5], [1.8, 1.85, 1.5], target, -135.0, false, 0.24);
    let fan_b = sample_artifact_kinematics("art_songfeng_fan", [1.8, 0.95, 1.5], [1.8, 1.85, 1.5], target, -135.0, false, 0.72);
    assert!((fan_b.yaw_deg - fan_a.yaw_deg).abs() > 85.0, "Fan must sweep wide lateral arc");
    assert_eq!(classify_artifact_archetype("art_songfeng_fan"), ArtifactMotionArchetype::BannerSealFan);
}

#[test]
fn summon_elastic_pop_in_recall_dissolve_and_4_category_medicines_with_shatter() {
    let mut client = setup_client_battle();
    let a0 = uref(BattleSide::TeamA, 0);
    let a1 = uref(BattleSide::TeamA, 1);
    let pet_a = uref(BattleSide::TeamA, 5);

    // 1. Recall + Summon grouped into ONE sequence with strict zero-event-loss!
    let recall_summon_events = vec![
        BattleEvent::PetRecalled { owner: a0, pet_unit: pet_a, pet_name: "青鸾灵禽".into() },
        BattleEvent::PetSummoned { owner: a0, pet_unit: pet_a, pet_name: "玄甲灵龟".into(), summons_used: 2 },
    ];
    let compiled = compile_turn_choreography(&recall_summon_events, &client.data);
    assert_eq!(compiled.len(), 1, "PetRecalled + PetSummoned by same owner fuse into 1 sequence");
    assert_eq!(flatten_sequence_events(&compiled).len(), recall_summon_events.len());

    let next_snap = client.snapshot.clone().unwrap();
    client.apply_server_msg(ServerMsg::TurnResolution {
        battle_id: 4301, turn: 2, events: recall_summon_events, snapshot: next_snap.clone(),
    });
    // Windup emits recall dissolve immediately
    client.tick(0.05);
    assert!(client.particle_pool.active_count() >= 20, "PetRecalled must emit upward dissolve particles");
    assert!(client.floating_texts.iter().any(|f| f.text.contains("化光召回")));

    // Advance into Summon impact beat & track elastic `0.15 -> 1.08 -> 1.0` scale curve!
    let mut saw_small = false;
    let mut max_pop_scale = 0.0f32;
    for _ in 0..90 {
        client.tick(0.016);
        let sy = client.unit_squash.scale_for(pet_a)[1];
        if sy < 0.45 {
            saw_small = true;
        }
        if saw_small {
            max_pop_scale = max_pop_scale.max(sy);
        }
    }
    assert!(saw_small, "Summoned pet must begin elastic entrance near 0.15 scale");
    assert!(max_pop_scale >= 1.05, "Summoned pet must elastic overshoot past 1.05, peak={max_pop_scale}");
    assert!((client.unit_squash.scale_for(pet_a)[1] - 1.0).abs() < 0.02, "Pet scale must settle to 1.0");

    // 2. All 4 MedicineCategory visuals have distinct primary colors & themes + Resisted shatter!
    let cats = [
        MedicineCategory::HealHp,
        MedicineCategory::RestoreMp,
        MedicineCategory::CleanseSeal,
        MedicineCategory::CleanseDebuff,
    ];
    let mut themes = HashSet::new();
    let mut core_vfx_set = HashSet::new();
    for cat in cats {
        let (_pri, _sec, _orb, theme, core_vfx) = medicine_category_visuals(cat);
        themes.insert(theme);
        core_vfx_set.insert(core_vfx);
        let evs = vec![BattleEvent::MedicineApplied {
            actor: a0, target: a1, medicine_id: "med_hp_large".into(), category: cat,
            battle_count: 1, turn_count: 1, reduction_pct: 0, effective_value: 400, succeeded: true,
        }];
        client.apply_server_msg(ServerMsg::TurnResolution {
            battle_id: 4301, turn: 3, events: evs, snapshot: next_snap.clone(),
        });
        let mut saw_orb_travel = false;
        for _ in 0..85 {
            client.tick(0.016);
            if client.choreographer.active_phase_counts().travel > 0 {
                saw_orb_travel = true;
            }
        }
        assert!(saw_orb_travel, "Medicine {cat:?} must launch parabolic flying orb during Approach");
    }
    assert_eq!(themes.len(), 4, "all 4 medicine categories must have distinct color themes");
    assert_eq!(core_vfx_set.len(), 4, "all 4 medicine categories must have distinct core VFX");

    // 3. MedicineResisted triggers shattering shards + shield_break SFX!
    client.sfx_history.clear();
    client.apply_server_msg(ServerMsg::TurnResolution {
        battle_id: 4301, turn: 4,
        events: vec![BattleEvent::MedicineResisted {
            actor: a0, target: a1, medicine_id: "med_hp_large".into(),
            turn_count: 6, reduction_pct: 100, fully_negated: true,
        }],
        snapshot: next_snap,
    });
    let mut saw_shatter_particles = false;
    for _ in 0..80 {
        client.tick(0.016);
        if client.particle_pool.active_count() >= 15 {
            saw_shatter_particles = true;
        }
    }
    assert!(saw_shatter_particles, "MedicineResisted must burst into rebounding shatter shards");
    assert!(client.sfx_history.iter().any(|s| s == "sfx_medicine_resist"));
}

#[test]
fn defend_protect_dodge_retreat_and_blessed_revive_full_engine_to_client_closure() {
    let data = GameData::load_embedded().expect("game data");
    let a0 = uref(BattleSide::TeamA, 0);
    let a1 = uref(BattleSide::TeamA, 1);
    let b0 = uref(BattleSide::TeamB, 0);

    // 1. Real game-core engine emits UnitDefended & PVE UnitRetreated deterministically
    let stats = CombatStats { hp: 3000, mp: 800, patk: 650, pdef: 300, matk: 500, mdef: 300, spd: 500, ..Default::default() };
    let init = BattleInitState::new(
        4301,
        BattleContext::PveActivity { activity_id: "five_peaks_purge".into(), stage: 1 },
        4301,
        vec![
            BattleUnitInit::hero(a0, "天剑侠", ClassId::Tianjian, "hero_jianxiake", stats),
            BattleUnitInit::hero(b0, "妖将", ClassId::Xuanlei, "hero_xuanlei", stats),
        ],
    );
    let mut eng = BattleEngine::new(init, &data).unwrap();
    eng.submit_command(a0, TurnCommand::Defend).unwrap();
    eng.submit_command(b0, TurnCommand::Retreat).unwrap();
    let res = eng.resolve_turn(&data).unwrap();
    assert!(res.events.iter().any(|e| matches!(e, BattleEvent::UnitDefended { unit } if *unit == a0)));
    assert!(res.events.iter().any(|e| matches!(e, BattleEvent::UnitRetreated { actor, side } if *actor == b0 && *side == BattleSide::TeamB)));

    // 2. Real game-core engine emits UnitDodged when a `p_agile_evade_high` target dodges!
    let mut saw_engine_dodge = false;
    for seed in 1..=60u64 {
        let atk = BattleUnitInit::pet(uref(BattleSide::TeamA, 5), "攻宠", "pet_cangyuan_chi", stats);
        let evader = BattleUnitInit::pet(uref(BattleSide::TeamB, 5), "轻身宠", "pet_jiuwei_fox", stats)
            .with_pet_skills(vec!["p_agile_evade_high".into()]);
        let mut e = BattleEngine::new(
            BattleInitState::new(seed, BattleContext::GuildWar { war_epoch: 1, map_id: "M06".into() }, seed, vec![atk, evader]),
            &data,
        ).unwrap();
        e.submit_command(uref(BattleSide::TeamA, 5), TurnCommand::BasicAttack { target: uref(BattleSide::TeamB, 5) }).unwrap();
        e.submit_command(uref(BattleSide::TeamB, 5), TurnCommand::Defend).unwrap();
        let r = e.resolve_turn(&data).unwrap();
        if r.events.iter().any(|ev| matches!(ev, BattleEvent::UnitDodged { actor, target } if *actor == uref(BattleSide::TeamA, 5) && *target == uref(BattleSide::TeamB, 5))) {
            saw_engine_dodge = true;
            break;
        }
    }
    assert!(saw_engine_dodge, "p_agile_evade_high must emit BattleEvent::UnitDodged deterministically");

    // 3. Full client choreography & visual playback closure (zero event loss!)
    let mut client = setup_client_battle();
    let raw_events = vec![
        BattleEvent::TurnStarted { turn: 2 },
        BattleEvent::UnitDefended { unit: a0 },
        BattleEvent::DamageDealt { actor: b0, target: a1, amount: 180, shield_absorbed: 0, is_crit: false, is_magic_combo: false, protected_by: Some(a1) },
        BattleEvent::DamageDealt { actor: b0, target: a0, amount: 180, shield_absorbed: 0, is_crit: false, is_magic_combo: false, protected_by: Some(a1) },
        BattleEvent::Revived { actor: a0, target: a0, hp_restored: 1200 },
        BattleEvent::UnitDodged { actor: a0, target: b0 },
        BattleEvent::UnitRetreated { actor: b0, side: BattleSide::TeamB },
        BattleEvent::TurnEnded { turn: 2 },
    ];
    let compiled = compile_turn_choreography(&raw_events, &client.data);
    assert_eq!(flatten_sequence_events(&compiled).len(), raw_events.len(), "zero event loss across all new events");

    let snap = client.snapshot.clone().unwrap();
    client.apply_server_msg(ServerMsg::TurnResolution {
        battle_id: 4301, turn: 2, events: raw_events, snapshot: snap,
    });

    let (mut saw_defend, mut saw_prot_spark, mut saw_blessed, mut saw_dodge_ghosts, mut saw_retreat_turn) =
        (false, false, false, false, false);
    for _ in 0..420 {
        client.tick(0.020);
        if client.defending_units.contains(&a0) {
            saw_defend = true;
        }
        if client.floating_texts.iter().any(|f| f.text.contains("挺身护盾")) {
            saw_prot_spark = true;
        }
        if client.floating_texts.iter().any(|f| f.text.contains("神佑复生")) {
            saw_blessed = true;
        }
        if client.impact_fx.active_afterimage_count() >= 2
            && client.floating_texts.iter().any(|f| f.text.contains("闪避"))
        {
            saw_dodge_ghosts = true;
        }
        if let Some(ov) = client.unit_overrides.get(&b0) {
            if ov.curve == AnimMotionCurve::RetreatDash && ov.yaw_offset_deg >= 175.0 {
                saw_retreat_turn = true;
            }
        }
    }
    assert!(saw_defend, "UnitDefended must engage defending_units & guard stance");
    assert!(saw_prot_spark, "Protector share must emit guard sparks & '挺身护盾!' feedback");
    assert!(saw_blessed, "BlessedRevive must emit hovering lotus & '✦ 神佑复生' flourish");
    assert!(saw_dodge_ghosts, "UnitDodged must emit >= 2 immediate cyan afterimage ghosts");
    assert!(saw_retreat_turn, "UnitRetreated must spin 180° with RetreatDash outward sprint");
}
