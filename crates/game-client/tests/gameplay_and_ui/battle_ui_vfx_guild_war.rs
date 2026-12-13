use std::collections::BTreeSet;

use game_ai::{CombatProfile, TeamDecisionPlanner};
use game_client::{
    diagonal_formation_pos, render_battle_egui_frame, AssetCatalog, BattleClientState, CommandTab,
    ProceduralMeshCache, WgpuRenderer,
};
use game_core::{
    compute_character_base_stats, ArtifactInstance, ArtifactLoadout, BattleEngine, BattleInitState,
    BattleUnitInit,
};
use game_data::{ClassId, GameData, Grade};
use shared_proto::{
    ArtifactSlotSnapshot, BattleContext, BattleSide, ServerMsg, TurnCommand, UnitRef,
};

fn build_ten_slot_loadout(data: &GameData, base_id: u64, charges: u16) -> ArtifactLoadout {
    let ids = [
        ("art_pojun_sword", Grade::Jia),
        ("art_suohun_bell", Grade::Yi),
        ("art_taiqing_vase", Grade::Jia),
        ("art_liangyi_mirror", Grade::Yi),
        ("art_xuanhuang_bell", Grade::Yi),
        ("art_ganlin_chalice", Grade::Yi),
        ("art_hanyu_pendant", Grade::Yi),
        ("art_chengfeng_seal", Grade::Yi),
        ("art_cangqiong_drum", Grade::Yi),
        ("art_zhenyue_seal", Grade::Yi),
    ];
    let mut lo = ArtifactLoadout::new();
    for (idx, (aid, grade)) in ids.into_iter().enumerate() {
        let inst = ArtifactInstance::new(data, base_id + idx as u64, aid, grade, charges).unwrap();
        lo.equip(data, inst, idx).unwrap();
    }
    lo
}

fn loadout_to_snapshots(lo: &ArtifactLoadout, max_charges: u16) -> Vec<ArtifactSlotSnapshot> {
    let mut out = Vec::new();
    for slot in 0..10u8 {
        if let Some(inst) = lo.get(slot as usize) {
            out.push(ArtifactSlotSnapshot {
                item_id: inst.item_id,
                item_def_id: inst.artifact_id.clone(),
                artifact_id: inst.artifact_id.clone(),
                grade: inst.grade,
                charges: inst.charges,
                max_charges,
                equipped_slot: Some(slot),
                tradable: inst.grade.is_tradable(),
                container: shared_proto::ItemContainer::Equipped,
            });
        }
    }
    out
}

fn build_5v5_guild_war_engine(data: &GameData) -> (BattleEngine, ArtifactLoadout) {
    let roster_a = [
        (0, ClassId::Lingxu, "青龙·灵虚"),
        (1, ClassId::Tianjian, "青龙·剑主"),
        (2, ClassId::Tianjian, "青龙·破军"),
        (3, ClassId::Xuanlei, "青龙·玄雷"),
        (4, ClassId::Jishi, "青龙·济世"),
    ];
    let roster_b = [
        (0, ClassId::Lingxu, "白虎·灵虚"),
        (1, ClassId::Tianjian, "白虎·狂剑"),
        (2, ClassId::Xuanlei, "白虎·赤炎"),
        (3, ClassId::Xuanlei, "白虎·天雷"),
        (4, ClassId::Jishi, "白虎·玄医"),
    ];

    let mut units = Vec::with_capacity(10);
    let mut self_loadout = ArtifactLoadout::new();

    for (slot, cid, name) in roster_a {
        let mut stats = compute_character_base_stats(data, cid).unwrap();
        stats.patk = (stats.patk as f32 * 1.15) as u32;
        stats.matk = (stats.matk as f32 * 1.15) as u32;
        let cls = data.class(cid).unwrap();
        let lo = build_ten_slot_loadout(data, 100 + slot as u64 * 20, 6);
        if slot == 1 {
            self_loadout = lo.clone();
        }
        let mut u = BattleUnitInit::hero(
            UnitRef { side: BattleSide::TeamA, slot },
            name,
            cid,
            cls.hero_asset_id.clone(),
            stats,
        )
        .with_artifacts(lo);
        u.initial_rage = 120;
        units.push(u);
    }

    for (slot, cid, name) in roster_b {
        let stats = compute_character_base_stats(data, cid).unwrap();
        let cls = data.class(cid).unwrap();
        let lo = build_ten_slot_loadout(data, 500 + slot as u64 * 20, 6);
        let mut u = BattleUnitInit::hero(
            UnitRef { side: BattleSide::TeamB, slot },
            name,
            cid,
            cls.hero_asset_id.clone(),
            stats,
        )
        .with_artifacts(lo);
        u.initial_rage = 110;
        units.push(u);
    }

    let engine = BattleEngine::new(
        BattleInitState::new(
            4101,
            BattleContext::GuildWar {
                war_epoch: 1,
                map_id: "M06".into(),
            },
            2026041,
            units,
        ),
        data,
    )
    .expect("create 5v5 guild war battle engine");

    (engine, self_loadout)
}

#[test]
fn ten_slot_artifact_dock_disables_zero_charge_in_pvp_and_animates_charge_minus_one() {
    let data = GameData::load_embedded().unwrap();
    let catalog = AssetCatalog::load_embedded().unwrap();
    let (mut engine, self_lo) = build_5v5_guild_war_engine(&data);
    // Drain slot 9 to 0 charges to verify strict 0-charge PVP disabling in the UI dock!
    let mut snaps = loadout_to_snapshots(&self_lo, data.artifacts.max_charges);
    snaps[9].charges = 0;

    let self_ref = UnitRef {
        side: BattleSide::TeamA,
        slot: 1,
    };
    let mut client = BattleClientState::new(data.clone(), catalog, self_ref, ClassId::Tianjian);
    client.set_equipped_artifacts(snaps);
    client.apply_server_msg(ServerMsg::BattleStart(engine.snapshot()));

    // 1. Verify diagonal 45-degree 5v5 formation places TeamA opposite TeamB
    let (pos_a, yaw_a) = diagonal_formation_pos(UnitRef { side: BattleSide::TeamA, slot: 2 });
    let (pos_b, yaw_b) = diagonal_formation_pos(UnitRef { side: BattleSide::TeamB, slot: 2 });
    assert!(pos_a[0] > 0.0 && pos_a[2] > 0.0 && yaw_a < 0.0);
    assert!(pos_b[0] < 0.0 && pos_b[2] < 0.0 && yaw_b > 0.0);

    // 2. Verify 6 default unlocked core skills & 99s turn countdown
    assert_eq!(client.skill_buttons().len(), 6);
    assert!(client.skill_buttons().iter().all(|s| s.enabled));
    assert!((client.turn_countdown_secs - 99.0).abs() < 0.1);
    client.tick(2.5);
    assert!((client.turn_countdown_secs - 96.5).abs() < 0.1);

    // 3. Verify 10-slot artifact dock: slot 9 (0 charges) MUST be disabled in PVP, slot 0 (6 charges) enabled!
    let dock = client.artifact_dock_buttons();
    assert_eq!(dock.len(), 10);
    assert!(dock[0].enabled && dock[0].charges == 6);
    assert!(!dock[9].enabled && dock[9].charges == 0);
    assert!(dock[9]
        .disabled_reason
        .as_deref()
        .unwrap()
        .contains("充能为 0"));

    // Submitting 0-charge artifact or Retreat in PVP Guild War is rejected cleanly by client UI
    assert!(client
        .submit_command(
            TurnCommand::UseArtifact {
                artifact_slot: 9,
                target: UnitRef { side: BattleSide::TeamB, slot: 0 },
            },
            None
        )
        .is_err());
    assert!(client.submit_command(TurnCommand::Retreat, None).is_err());

    // 4. Cast slot 0 (破军双锋剑) in PVP Guild War -> verify live PVP charge -1 animation & dock count 6 -> 5!
    let cmd = client
        .submit_command(
            TurnCommand::UseArtifact {
                artifact_slot: 0,
                target: UnitRef { side: BattleSide::TeamB, slot: 0 },
            },
            None,
        )
        .expect("cast 6-charge artifact in GuildWar");
    assert!(matches!(cmd, shared_proto::ClientMsg::SubmitTurnCommand { .. }));

    let plan_a = TeamDecisionPlanner::decide_team_turn(
        &engine,
        &data,
        BattleSide::TeamA,
        CombatProfile::GuildWarAllIn,
    );
    for (u, d) in plan_a.decisions {
        let cmd = if u == self_ref {
            TurnCommand::UseArtifact {
                artifact_slot: 0,
                target: UnitRef { side: BattleSide::TeamB, slot: 0 },
            }
        } else {
            d.command
        };
        let _ = engine.submit_command(u, cmd);
    }
    let plan_b = TeamDecisionPlanner::decide_team_turn(
        &engine,
        &data,
        BattleSide::TeamB,
        CombatProfile::GuildWarAllIn,
    );
    for (u, d) in plan_b.decisions {
        let _ = engine.submit_command(u, d.command);
    }
    let res = engine.resolve_turn(&data).expect("resolve turn");
    client.apply_server_msg(ServerMsg::TurnResolution {
        battle_id: 4101,
        turn: res.turn,
        events: res.events,
        snapshot: res.snapshot,
    });

    // Tick sequentially through MengHuan/ShenWu-paced playback and verify `-1` animation triggers & charges drop 6 -> 5
    let mut saw_minus_one_anim = false;
    for _ in 0..900 {
        client.tick(0.05);
        let d = client.artifact_dock_buttons();
        if d[0].charge_anim.is_some_and(|(delta, _)| delta == -1) {
            saw_minus_one_anim = true;
        }
        if !client.is_playing_events() {
            break;
        }
    }
    assert!(!client.is_playing_events(), "Playback queue must finish without deadlock");
    assert!(saw_minus_one_anim, "PVP artifact cast must trigger live -1 charge badge animation");
    assert_eq!(
        client.artifact_dock_buttons()[0].charges,
        5,
        "Equipped artifact dock must decrement live from 6 -> 5 after PVP cast"
    );
}

#[test]
fn full_5v5_guild_war_battle_plays_vfx_renders_on_wgpu_and_reaches_settlement_cleanly() {
    let data = GameData::load_embedded().unwrap();
    let catalog = AssetCatalog::load_embedded().unwrap();
    let (mut engine, self_lo) = build_5v5_guild_war_engine(&data);
    let self_ref = UnitRef {
        side: BattleSide::TeamA,
        slot: 1,
    };

    let mut client = BattleClientState::new(data.clone(), catalog, self_ref, ClassId::Tianjian);
    client.set_equipped_artifacts(loadout_to_snapshots(&self_lo, data.artifacts.max_charges));
    client.apply_server_msg(ServerMsg::BattleStart(engine.snapshot()));

    let mut renderer = WgpuRenderer::new_headless().expect("wgpu renderer");
    let mut mesh_cache = ProceduralMeshCache::new();
    let egui_ctx = egui::Context::default();
    let mut rendered_gpu_battle_frame = false;

    let mut final_winner = None;
    for _round in 0..45 {
        if engine.is_finished() {
            break;
        }
        for side in [BattleSide::TeamA, BattleSide::TeamB] {
            let plan = TeamDecisionPlanner::decide_team_turn(
                &engine,
                &data,
                side,
                CombatProfile::GuildWarAllIn,
            );
            for (u, d) in plan.decisions {
                let _ = engine.submit_command(u, d.command);
            }
        }
        let res = engine.resolve_turn(&data).expect("resolve guild war turn");
        if res.winner.is_some() {
            final_winner = res.winner;
        }
        client.apply_server_msg(ServerMsg::TurnResolution {
            battle_id: 4101,
            turn: res.turn,
            events: res.events,
            snapshot: res.snapshot,
        });

        // Tick MengHuan/ShenWu-paced event playback smoothly step-by-step
        for step in 0..900 {
            client.tick(0.05);
            // Mid-turn when live procedural VFX are active, render a real 2.5D GPU frame + egui HUD!
            if !rendered_gpu_battle_frame && !client.active_vfx.is_empty() {
                let (cam, draws) = client.build_25d_battle_draws(step as f32 * 0.05);
                assert!(draws.len() >= 11, "Expected 10 heroes + banner + active VFX");
                let frame = renderer
                    .render_scene_offscreen(
                        &client.catalog,
                        &mut mesh_cache,
                        384,
                        256,
                        &cam,
                        step as f32 * 0.05,
                        [0.05, 0.07, 0.13, 1.0],
                        &draws,
                    )
                    .expect("render 5v5 diagonal guild war battlefield + VFX on GPU");
                assert!(
                    frame.non_bg_pixels > 8000,
                    "5v5 battlefield GPU frame too sparse: {}",
                    frame.non_bg_pixels
                );
                let mut out = Vec::new();
                client.active_tab = CommandTab::Artifacts;
                assert!(render_battle_egui_frame(&egui_ctx, &mut client, &mut out) > 0);
                client.active_tab = CommandTab::Skills;
                assert!(render_battle_egui_frame(&egui_ctx, &mut client, &mut out) > 0);
                client.active_tab = CommandTab::QuickActions;
                assert!(render_battle_egui_frame(&egui_ctx, &mut client, &mut out) > 0);
                rendered_gpu_battle_frame = true;
            }
            if !client.is_playing_events() {
                break;
            }
        }
        assert!(!client.is_playing_events(), "Turn playback must never deadlock");
    }

    assert!(engine.is_finished(), "5v5 Guild War battle must conclude cleanly");
    assert!(rendered_gpu_battle_frame, "Must render active 5v5 GPU battle frame with VFX");

    client.apply_server_msg(ServerMsg::BattleEnd {
        battle_id: 4101,
        winner: final_winner,
        rewards_summary: vec![
            "帮战领地积分 +30".into(),
            "苍莽剑冢占领权进度提升".into(),
        ],
    });

    let rep = client
        .settlement
        .as_ref()
        .expect("BattleSettlementView must populate at battle end");
    assert!(rep.total_turns >= 2);
    assert!(rep.total_damage_events >= 10);
    assert!(rep.total_artifacts_cast >= 1, "Expected tactical artifacts cast during 5v5 Guild War");
    assert_eq!(
        rep.total_pvp_charges_consumed, rep.total_artifacts_cast,
        "Every GuildWar artifact cast must consume 1 PVP charge"
    );

    let unique_vfx: BTreeSet<&str> = client.vfx_history.iter().map(|s| s.as_str()).collect();
    assert!(
        unique_vfx.len() >= 3,
        "Expected multiple distinct xianforge VFX played across 4 classes & artifacts, got {:?}",
        unique_vfx
    );
    assert!(!client.sfx_history.is_empty());

    // Verify settlement report renders cleanly in egui
    let mut out = Vec::new();
    assert!(render_battle_egui_frame(&egui_ctx, &mut client, &mut out) > 0);
}
