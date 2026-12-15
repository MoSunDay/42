//! Verification Gate for TODO 4.2:
//! - All 15 non-attack / control / support / stance class skills have bespoke conduction travel & ritual climax
//! - Zero thin-air `TravelStyle::None` popping on Jishi buffs & zero duplicate `StatusApplied`/`StatusCleansed`/`Revived` VFX
//! - Strict `<= 16ms` lockstep synchronization between effect application and Phase-3 ritual climax
//! - Complete `ActionSkipped` feedback coverage (`dazed_interrupted`, `target_stealthed`, `chaos_no_target`, etc.) + headless GPU proof.

use game_client::{
    recipe_for_skill, resolve_action_skipped_feedback, AssetCatalog, BattleClientState, Camera25D,
    ProceduralMeshCache, SkillVfxChoreographer, TravelStyle, WgpuRenderer,
    ALL_NON_ATTACK_RITUAL_SKILLS,
};
use game_data::{ClassId, GameData, SkillKind};
use shared_proto::{
    BattleContext, BattleEvent, BattleSide, BattleSnapshot, BattleUnitSnapshot, ServerMsg,
    StatusEffectView, UnitRef,
};
use xianforge_core::core::math3d::Vec3;

fn mk_unit(side: BattleSide, slot: u8, asset_id: &str, class_id: ClassId, hp: u32) -> BattleUnitSnapshot {
    BattleUnitSnapshot {
        unit_ref: UnitRef { side, slot },
        is_pet: false,
        name: format!("{asset_id}#{slot}"),
        class_id: Some(class_id),
        asset_id: asset_id.to_string(),
        hp,
        max_hp: 1000,
        mp: 300,
        max_mp: 300,
        rage: 80,
        max_rage: 150,
        shield: 0,
        alive: hp > 0,
        summons_used: 0,
        medicines_used: 0,
        turn_medicines_taken: 0,
        statuses: Vec::new(),
        formation_pos: Default::default(),
        party_effect: Default::default(),
        equipped_appearances: Vec::new(),
        appearance: None,
        pet_meta: None, role_tag: None, linked_group: None, death_policy: shared_proto::DeathExitPolicy::StayCorpse,
    }
}

#[test]
fn all_15_non_attack_skills_have_bespoke_conduction_rituals_and_zero_thin_air_buff_pop() {
    assert_eq!(ALL_NON_ATTACK_RITUAL_SKILLS.len(), 15);

    // 1. Every targeted non-attack skill MUST have active Travel conduction (zero `TravelStyle::None`!)
    let targeted_skills = [
        ("lingxu_fengshen_seal", SkillKind::Seal),
        ("lingxu_suomai_seal", SkillKind::Seal),
        ("lingxu_mishen_chaos", SkillKind::Seal),
        ("lingxu_shigu_mark", SkillKind::Debuff),
        ("lingxu_chengxin_cleanse", SkillKind::Cleanse),
        ("jishi_spring_rain", SkillKind::Heal),
        ("jishi_revive_dew", SkillKind::Revive),
        ("jishi_shield_heal", SkillKind::Heal),
        ("jishi_lotus_cleanse", SkillKind::Cleanse),
        ("jishi_panshi_buff", SkillKind::Buff),
        ("jishi_qiming_buff", SkillKind::Buff),
        ("jishi_phys_ward", SkillKind::Buff),
    ];
    for (sid, kind) in targeted_skills {
        let rec = recipe_for_skill(sid, "vfx_heal_aura", kind);
        assert!(
            !matches!(rec.travel, TravelStyle::None),
            "{sid} must have active caster->target travel conduction, got TravelStyle::None"
        );
    }
    let spring = recipe_for_skill("jishi_spring_rain", "vfx_heal_aura", SkillKind::Heal);
    assert!((spring.aoe_stagger_sec - 0.085).abs() < 1e-4, "spring rain must stagger allies by 85ms");

    // 2. Verify bespoke ritual stage counts & distinct meshes across Lingxu, Jishi & Stance rituals
    let caster = [1.8, 0.0, 1.5];
    let targets = [[-1.6, 0.0, -1.4], [-2.2, 0.0, -0.8]];

    let mut ch = SkillVfxChoreographer::new();
    assert!(ch.spawn_ritual_travel("lingxu_fengshen_seal", caster, &targets[..1], &[0.0], 0.28));
    assert_eq!(ch.active_stage_count(), 3, "fengshen_seal must launch 3 flying talisman ribbons");
    assert!(ch.spawn_ritual_impact("lingxu_fengshen_seal", targets[0], 0));
    assert_eq!(ch.active_stage_count(), 3 + 5, "fengshen_seal impact must add 4 chains + snapping bagua");

    ch.clear();
    assert!(ch.spawn_ritual_travel("lingxu_suomai_seal", caster, &targets[..1], &[0.0], 0.25));
    assert!(ch.spawn_ritual_impact("lingxu_suomai_seal", targets[0], 0));
    assert_eq!(ch.active_stage_count(), 3, "suomai_seal: ground frost wave + rising pillar + frost crack");

    ch.clear();
    assert!(ch.spawn_ritual_travel("jishi_panshi_buff", caster, &targets, &[0.0, 0.055], 0.24));
    assert!(ch.active_stage_count() >= 5, "panshi_buff must emit mother array + ground wave + orb to each ally");

    // Self-stance rituals: cangfeng (inward sword cyclone), counter_guard (3 orbiting swords), spirit_focus (dual halos)
    for (stance_id, min_stages) in [
        ("tianjian_cangfeng_strike", 2usize),
        ("tianjian_counter_guard", 3),
        ("xuanlei_spirit_focus", 2),
    ] {
        ch.clear();
        assert!(ch.spawn_ritual_impact(stance_id, caster, 0));
        assert!(ch.active_stage_count() >= min_stages, "{stance_id} spawned too few ritual stages");
    }

    // Headless WGPU render check for `lingxu_fengshen_seal` 4-chain lock + `jishi_revive_dew` lotus pillar!
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    ch.clear();
    ch.spawn_ritual_impact("lingxu_fengshen_seal", [0.0, 0.0, 0.0], 0);
    ch.spawn_ritual_impact("jishi_revive_dew", [0.0, 0.0, 0.0], 0);
    ch.tick(0.10);
    let mut draws = Vec::new();
    ch.append_draws(&catalog, &mut draws);
    assert!(draws.len() >= 7);
    let mut cache = ProceduralMeshCache::new();
    let mut renderer = WgpuRenderer::new_headless().expect("headless wgpu");
    let cam = Camera25D {
        target: Vec3::new(0.0, 0.65, 0.0), half_height: 1.5, yaw_deg: 25.0, pitch_deg: 28.0,
        roll_deg: 0.0, distance: 14.0, outline_px: 1.2, vignette_strength: 0.0,
    };
    let frame = renderer
        .render_scene_offscreen(&catalog, &mut cache, 160, 160, &cam, 0.10, [0.02, 0.03, 0.06, 1.0], &draws)
        .expect("render ritual climax");
    assert!(frame.non_bg_pixels > 800, "Ritual VFX climax must render brightly on WGPU");
}

#[test]
fn non_attack_rituals_deduplicate_status_vfx_and_sync_climax_within_one_frame() {
    let data = GameData::load_embedded().expect("data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let a0 = UnitRef { side: BattleSide::TeamA, slot: 0 };
    let a1 = UnitRef { side: BattleSide::TeamA, slot: 1 };
    let a2 = UnitRef { side: BattleSide::TeamA, slot: 2 };
    let b0 = UnitRef { side: BattleSide::TeamB, slot: 0 };

    let mut client = BattleClientState::new(data, catalog, a0, ClassId::Lingxu);
    let mut poisoned_a1 = mk_unit(BattleSide::TeamA, 1, "hero_jianxiake", ClassId::Tianjian, 500);
    poisoned_a1.statuses.push(StatusEffectView { key: "burn".into(), remaining_turns: 2, value: 0 });
    let snap = BattleSnapshot {
        battle_id: 402,
        context: BattleContext::PveActivity { activity_id: "test".into(), stage: 1 },
        turn: 2,
        turn_deadline_secs: 99,
        seed: 42,
        units: vec![
            mk_unit(BattleSide::TeamA, 0, "hero_lingxugong", ClassId::Lingxu, 1000),
            poisoned_a1,
            mk_unit(BattleSide::TeamA, 2, "hero_xuancaie", ClassId::Jishi, 0), // dead ally for revive!
            mk_unit(BattleSide::TeamB, 0, "hero_longtaizi", ClassId::Xuanlei, 1000),
        ],
        encounter_summary: None,
    };
    client.apply_server_msg(ServerMsg::BattleStart(snap.clone()));

    let events = vec![
        // 1. Seal ritual -> must NOT double-pop `active_vfx`, and must lock impact climax to status frame!
        BattleEvent::SkillCast { actor: a0, skill_id: "lingxu_fengshen_seal".into(), mp_spent: 30 },
        BattleEvent::StatusApplied { actor: a0, target: b0, status_key: "seal_magic".into(), turns: 2, resisted: false },
        // 2. Cleanse ritual -> strips `burn`, spawns dissipation + RingBurst peel-away, zero double active_vfx!
        BattleEvent::SkillCast { actor: a0, skill_id: "jishi_lotus_cleanse".into(), mp_spent: 25 },
        BattleEvent::StatusCleansed { actor: a0, target: a1, removed_keys: vec!["burn".into()] },
        // 3. Revive ritual -> volumetric pillar + dual lotus synchronized on exact Revived frame, zero duplicate!
        BattleEvent::SkillCast { actor: a0, skill_id: "jishi_revive_dew".into(), mp_spent: 45 },
        BattleEvent::Revived { actor: a0, target: a2, hp_restored: 480 },
    ];
    client.apply_server_msg(ServerMsg::TurnResolution {
        battle_id: 402,
        turn: 1,
        events,
        snapshot: snap,
    });

    let mut seal_synced = false;
    let mut cleanse_synced = false;
    let mut revive_synced = false;
    let mut prev_b0_sealed = false;
    let mut prev_a1_burned = true;
    let mut prev_a2_alive = false;

    for _ in 0..420 {
        let prev_spawned = client.choreographer.total_spawned();
        client.tick(1.0 / 60.0);
        // Zero duplicate legacy `active_vfx` pop during cast-covered status/cleanse/revive!
        assert!(
            client.active_vfx.is_empty(),
            "Cast-covered StatusApplied/Cleansed/Revived must NOT double-pop legacy active_vfx: {:?}",
            client.active_vfx.iter().map(|v| &v.vfx_asset_id).collect::<Vec<_>>()
        );
        let b0_sealed = client.unit_snapshot(b0).unwrap().statuses.iter().any(|s| s.key == "seal_magic");
        if b0_sealed && !prev_b0_sealed {
            assert!(client.choreographer.total_spawned() > prev_spawned && client.choreographer.active_phase_counts().impact > 0);
            seal_synced = true;
        }
        prev_b0_sealed = b0_sealed;

        let a1_burned = client.unit_snapshot(a1).unwrap().statuses.iter().any(|s| s.key == "burn");
        if !a1_burned && prev_a1_burned {
            assert!(client.choreographer.total_spawned() > prev_spawned);
            cleanse_synced = true;
        }
        prev_a1_burned = a1_burned;

        let a2_alive = client.unit_snapshot(a2).unwrap().alive;
        if a2_alive && !prev_a2_alive {
            assert!(client.choreographer.total_spawned() > prev_spawned && client.particle_pool.active_count() > 0);
            revive_synced = true;
        }
        prev_a2_alive = a2_alive;

        if !client.is_playing_events() {
            break;
        }
    }
    assert!(seal_synced && cleanse_synced && revive_synced, "All 3 non-attack rituals must lock climax to effect frame");
}

#[test]
fn action_skipped_covers_all_engine_reasons_with_chinese_feedback_and_micro_fx() {
    for reason in [
        "resting",
        "sealed_both",
        "sealed_magic",
        "sealed_artifact",
        "sealed_medicine",
        "dazed_interrupted",
        "target_stealthed",
        "chaos_no_target",
        "insufficient_mp",
        "insufficient_rage",
        "artifact_out_of_charges",
        "undying_wraith_unhealable",
        "no_dead_ally_to_revive",
        "cannot_retreat_in_pvp",
        "skill_on_cooldown:sp_dragon_rend",
    ] {
        let (label, _, _, _) = resolve_action_skipped_feedback(reason);
        assert_ne!(label, "行动受阻", "ActionSkipped reason '{reason}' fell through to generic fallback!");
    }

    let data = GameData::load_embedded().expect("data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let a0 = UnitRef { side: BattleSide::TeamA, slot: 0 };
    let mut client = BattleClientState::new(data, catalog, a0, ClassId::Tianjian);
    let snap = BattleSnapshot {
        battle_id: 403,
        context: BattleContext::PveActivity { activity_id: "test".into(), stage: 1 },
        turn: 2,
        turn_deadline_secs: 99,
        seed: 43,
        units: vec![mk_unit(BattleSide::TeamA, 0, "hero_jianxiake", ClassId::Tianjian, 1000)],
        encounter_summary: None,
    };
    client.apply_server_msg(ServerMsg::BattleStart(snap.clone()));
    let events = vec![
        BattleEvent::ActionSkipped { actor: a0, reason: "dazed_interrupted".into() },
        BattleEvent::ActionSkipped { actor: a0, reason: "target_stealthed".into() },
        BattleEvent::ActionSkipped { actor: a0, reason: "chaos_no_target".into() },
    ];
    client.apply_server_msg(ServerMsg::TurnResolution { battle_id: 403, turn: 1, events, snapshot: snap });

    let mut seen_labels = Vec::new();
    let mut saw_particles = false;
    for _ in 0..220 {
        client.tick(1.0 / 60.0);
        if client.particle_pool.active_count() > 0 {
            saw_particles = true;
        }
        for ft in &client.floating_texts {
            if !seen_labels.contains(&ft.text) {
                seen_labels.push(ft.text.clone());
            }
        }
        if !client.is_playing_events() {
            break;
        }
    }
    assert!(saw_particles, "ActionSkipped must emit micro-ripple particles");
    assert!(seen_labels.iter().any(|s| s.contains("眩晕打断")), "missing dazed_interrupted float: {seen_labels:?}");
    assert!(seen_labels.iter().any(|s| s.contains("目标隐身")), "missing target_stealthed float: {seen_labels:?}");
    assert!(seen_labels.iter().any(|s| s.contains("混乱失焦")), "missing chaos_no_target float: {seen_labels:?}");
}
