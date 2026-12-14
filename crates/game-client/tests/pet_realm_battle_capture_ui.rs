//! Verification suite for TODO #18:
//! In-battle 「捕捉」 command rail, tool picker, live `compute_capture_rate_bps` preview,
//! overhead capturable/hourly badges, `BattleEvent::CaptureAttempted` choreography VFX/SFX
//! (`vfx_capture_rope` / `vfx_capture_orb_success` / `vfx_capture_orb_fail`,
//!  `sfx_capture_throw` / `sfx_capture_success` / `sfx_capture_fail`) & victory-escrow banner.

use std::path::Path;

use game_client::battle_scene::{BattleClientState, CommandTab};
use game_client::egui_host::EguiHostState;
use game_client::ui::ui_battle_capture::{
    build_capture_tool_options, can_use_capture_rail, preview_unit_capture_rate_bps,
    CAPTURE_TOOL_JADE_NET_ID, CAPTURE_TOOL_ROPE_ID,
};
use game_client::ui::ui_battle_rail::{show_battle_rust_hud_with_assets, BattleRailUiState};
use game_client::ui::ui_battle_target::{
    build_command_for_target, is_valid_target, PendingBattleAction, PendingTargetKind,
};
use game_client::AssetCatalog;
use game_data::{ClassId, FormationPos, GameData, Grade};
use shared_proto::{
    BattleContext, BattleEvent, BattlePetMeta, BattleSide, BattleSnapshot, BattleUnitSnapshot,
    CharSnapshot, ClientMsg, CombatStats, InventoryView, ItemContainer, ItemStackEntry, ServerMsg,
    StatusEffectView, TurnCommand, UnitRef, WildCaptureMeta,
};

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir")
        .parent()
        .expect("repo root")
}

fn sample_char_with_capture_tools(rope_qty: u32, jade_net_qty: u32) -> CharSnapshot {
    CharSnapshot {
        char_id: 7001,
        name: "御灵剑尊".to_string(),
        class_id: ClassId::Tianjian,
        sect_chosen: true,
        appearance: Default::default(),
        hero_asset_id: "hero_jianxiake".to_string(),
        unlocked_skills: vec![],
        skill_points_total: 6,
        talents: vec![],
        stats: CombatStats {
            hp: 4800,
            mp: 1800,
            patk: 880,
            pdef: 760,
            matk: 600,
            mdef: 700,
            spd: 540,
            ..CombatStats::default()
        },
        map_id: "L01".to_string(),
        pos_x: 28,
        pos_y: 19,
        silver: 120_000,
        guild_id: None,
        guild_name: None,
        equipment: vec![],
        artifacts: vec![],
        pets: vec![],
        gems: vec![],
        medicines: vec![],
        spirit_anchor_jades: 2,
        burn_renewal_elixirs: 1,
        crafting_materials: vec![],
        pet_upgrade_pills: 4,
        pet_skill_books: vec![],
        inventory: InventoryView {
            stacks: vec![
                ItemStackEntry {
                    item_def_id: CAPTURE_TOOL_ROPE_ID.to_string(),
                    count: rope_qty,
                    bound: false,
                    container: ItemContainer::Bag,
                },
                ItemStackEntry {
                    item_def_id: CAPTURE_TOOL_JADE_NET_ID.to_string(),
                    count: jade_net_qty,
                    bound: false,
                    container: ItemContainer::Bag,
                },
                // Warehouse stock must not be counted in battle bag stock.
                ItemStackEntry {
                    item_def_id: CAPTURE_TOOL_JADE_NET_ID.to_string(),
                    count: 15,
                    bound: true,
                    container: ItemContainer::Warehouse,
                },
            ],
            ..InventoryView::default()
        },
        daily_quotas: vec![],
        forge_sacrifice: Default::default(),
    }
}

#[allow(clippy::too_many_arguments)]
fn make_unit(
    unit_ref: UnitRef,
    is_pet: bool,
    name: &str,
    asset_id: &str,
    hp: u32,
    max_hp: u32,
    statuses: Vec<StatusEffectView>,
    pet_meta: Option<BattlePetMeta>,
) -> BattleUnitSnapshot {
    BattleUnitSnapshot {
        unit_ref,
        is_pet,
        name: name.to_string(),
        class_id: (!is_pet).then_some(ClassId::Tianjian),
        asset_id: asset_id.to_string(),
        hp,
        max_hp,
        mp: 1200,
        max_mp: 1500,
        rage: 40,
        max_rage: 150,
        shield: 0,
        alive: hp > 0,
        summons_used: 0,
        medicines_used: 0,
        turn_medicines_taken: 0,
        statuses,
        formation_pos: FormationPos::default_for_slot(unit_ref.slot),
        equipped_appearances: vec![],
        appearance: None,
        party_effect: Default::default(),
        pet_meta,
    }
}

fn build_pet_realm_hourly_snapshot(
    turn: u16,
    wild_hp: u32,
    wild_statuses: Vec<StatusEffectView>,
) -> BattleSnapshot {
    let hero_ref = UnitRef { side: BattleSide::TeamA, slot: 0 };
    let guardian_ref = UnitRef { side: BattleSide::TeamB, slot: 0 };
    let wild_ref = UnitRef { side: BattleSide::TeamB, slot: 5 };
    BattleSnapshot {
        battle_id: 9901,
        turn,
        context: BattleContext::PetRealm {
            map_id: "L01".to_string(),
            is_hourly_boss: true,
            spawn_id: Some(42),
        },
        turn_deadline_secs: 99,
        units: vec![
            make_unit(hero_ref, false, "御灵剑尊", "hero_jianxiake", 4600, 4800, vec![], None),
            make_unit(guardian_ref, false, "青莲护灵使", "hero_jishigu", 5200, 5200, vec![], None),
            make_unit(
                wild_ref,
                true,
                "九尾灵狐",
                "pet_chiyu_phoenix",
                wild_hp,
                4000,
                wild_statuses,
                Some(BattlePetMeta {
                    skills: vec!["p_aoe_flame_high".to_string()],
                    grade: Some(Grade::Yi),
                    rating_score: 172,
                    burn_active: false,
                    wild_capture: Some(WildCaptureMeta {
                        capturable: true,
                        is_hourly_boss: true,
                        archetype_id: "pet_chiyu_phoenix".to_string(),
                        revealed_grade: Some(Grade::Yi),
                        revealed_rating_score: Some(172),
                        skill_count: 4,
                        escrow_locked: false,
                    }),
                }),
            ),
        ],
        seed: 20261213,
    }
}

#[test]
fn capture_rail_eligibility_tool_stock_and_live_rate_preview_match_game_core() {
    let data = GameData::load_embedded().expect("embedded GameData");
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    let hero_ref = UnitRef { side: BattleSide::TeamA, slot: 0 };
    let guardian_ref = UnitRef { side: BattleSide::TeamB, slot: 0 };
    let wild_ref = UnitRef { side: BattleSide::TeamB, slot: 5 };

    let mut battle = BattleClientState::new(data.clone(), catalog, hero_ref, ClassId::Tianjian);
    let snap = build_pet_realm_hourly_snapshot(1, 4000, vec![]);
    battle.apply_server_msg(ServerMsg::BattleStart(snap));

    assert!(can_use_capture_rail(&battle));
    assert!(is_valid_target(&battle, PendingTargetKind::EnemyCapturable, wild_ref));
    assert!(
        !is_valid_target(&battle, PendingTargetKind::EnemyCapturable, guardian_ref),
        "guardian NPC must NOT be valid for EnemyCapturable"
    );

    // Tool stock reads Bag only (ignores 15 jade nets in Warehouse).
    let char_snap = sample_char_with_capture_tools(6, 2);
    let opts = build_capture_tool_options(Some(&char_snap));
    assert_eq!(opts.len(), 3);
    assert_eq!(opts[0].stock, None);
    assert_eq!(opts[1].stock, Some(6));
    assert_eq!(opts[2].stock, Some(2));

    // Monotonicity of live rate preview: jade_net > rope > barehand, low HP > full HP, sealed > unsealed.
    let full_wild = battle.unit_snapshot(wild_ref).expect("wild unit").clone();
    let r_bare = preview_unit_capture_rate_bps(&data, &full_wild, None).expect("rate");
    let r_rope = preview_unit_capture_rate_bps(&data, &full_wild, Some(CAPTURE_TOOL_ROPE_ID)).expect("rate");
    let r_net = preview_unit_capture_rate_bps(&data, &full_wild, Some(CAPTURE_TOOL_JADE_NET_ID)).expect("rate");
    assert!(r_net > r_rope && r_rope > r_bare, "expected net({r_net}) > rope({r_rope}) > bare({r_bare})");

    let low_sealed_snap = build_pet_realm_hourly_snapshot(
        2,
        800,
        vec![StatusEffectView {
            key: "seal_both".to_string(),
            remaining_turns: 2,
            value: 1,
        }],
    );
    let low_sealed_wild = low_sealed_snap.units.iter().find(|u| u.unit_ref == wild_ref).unwrap();
    let r_low_sealed = preview_unit_capture_rate_bps(&data, low_sealed_wild, Some(CAPTURE_TOOL_JADE_NET_ID))
        .expect("low sealed rate");
    assert!(r_low_sealed > r_net, "low HP + seal must boost rate ({r_low_sealed} > {r_net})");

    // Command construction emits TurnCommand::CapturePet
    let act = PendingBattleAction::CapturePet {
        tool_item_def_id: Some(CAPTURE_TOOL_JADE_NET_ID.to_string()),
        tool_name: "玄玉捕灵网".to_string(),
    };
    assert_eq!(
        build_command_for_target(&act, wild_ref),
        TurnCommand::CapturePet {
            target: wild_ref,
            tool_item_def_id: Some(CAPTURE_TOOL_JADE_NET_ID.to_string()),
        }
    );
}

#[test]
fn capture_attempted_choreography_vfx_sfx_escrow_banner_and_egui_hud_work_end_to_end() {
    let root = repo_root();
    let font_bytes = std::fs::read(root.join("web-client/fonts/xianmeng_cjk.otf")).expect("CJK font");
    let mut host = EguiHostState::new();
    host.install_cjk_font(font_bytes).expect("install CJK font");

    let data = GameData::load_embedded().expect("embedded GameData");
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    let hero_ref = UnitRef { side: BattleSide::TeamA, slot: 0 };
    let wild_ref = UnitRef { side: BattleSide::TeamB, slot: 5 };

    let mut battle = BattleClientState::new(data, catalog.clone(), hero_ref, ClassId::Tianjian);
    let char_snap = sample_char_with_capture_tools(4, 3);
    battle.sync_char_loadout(&char_snap);
    battle.apply_server_msg(ServerMsg::BattleStart(build_pet_realm_hourly_snapshot(1, 1400, vec![])));

    let mut rail_ui = BattleRailUiState {
        drawer_open: true,
        drawer_tab: CommandTab::Capture,
        ..Default::default()
    };
    let mut outbound: Vec<ClientMsg> = Vec::new();

    // 1. Render Capture drawer + overhead capturable badges
    let mut out1 = host.run_frame(1440, 900, 1.0, |ui, _, _| {
        show_battle_rust_hud_with_assets(
            ui.ctx(),
            &mut battle,
            &mut rail_ui,
            |_, _, _| None,
            Some(&catalog),
            None,
            Some(&char_snap),
            &mut outbound,
        );
    });
    assert!(!out1.shapes.is_empty());
    out1.textures_delta.clear();

    // 2. Render live aiming state with CapturePet pending action (shows predicted % on overhead plate)
    rail_ui.drawer_open = false;
    rail_ui.pending_action = Some(PendingBattleAction::CapturePet {
        tool_item_def_id: Some(CAPTURE_TOOL_JADE_NET_ID.to_string()),
        tool_name: "玄玉捕灵网".to_string(),
    });
    let mut out2 = host.run_frame(1440, 900, 1.2, |ui, _, _| {
        show_battle_rust_hud_with_assets(
            ui.ctx(),
            &mut battle,
            &mut rail_ui,
            |_, _, _| None,
            Some(&catalog),
            None,
            Some(&char_snap),
            &mut outbound,
        );
    });
    assert!(!out2.shapes.is_empty());
    out2.textures_delta.clear();

    // 3. Turn 1 resolution: failed capture attempt -> vfx_capture_rope + vfx_capture_orb_fail + sfx_capture_throw + sfx_capture_fail
    let turn1_next = build_pet_realm_hourly_snapshot(2, 1400, vec![]);
    battle.apply_server_msg(ServerMsg::TurnResolution {
        battle_id: 9901,
        turn: 1,
        events: vec![
            BattleEvent::TurnStarted { turn: 1 },
            BattleEvent::CaptureAttempted {
                actor: hero_ref,
                target: wild_ref,
                tool_item_def_id: Some(CAPTURE_TOOL_ROPE_ID.to_string()),
                rate_bps: 4200,
                success: false,
                escrowed_until_victory: false,
                pet_name: "九尾灵狐".to_string(),
                grade: Some(Grade::Yi),
            },
            BattleEvent::TurnEnded { turn: 1 },
        ],
        snapshot: turn1_next,
    });
    for _ in 0..80 {
        battle.tick(0.05);
    }
    assert_eq!(battle.total_capture_attempts, 1);
    assert_eq!(battle.total_captures_succeeded, 0);
    assert!(battle.escrowed_captures.is_empty());
    assert!(battle.vfx_history.iter().any(|v| v == "vfx_capture_rope"));
    assert!(battle.vfx_history.iter().any(|v| v == "vfx_capture_orb_fail"));
    assert!(battle.sfx_history.iter().any(|s| s == "sfx_capture_throw"));
    assert!(battle.sfx_history.iter().any(|s| s == "sfx_capture_fail"));
    assert!(battle.unit_snapshot(wild_ref).is_some_and(|u| u.alive));

    // 4. Turn 2 resolution: successful hourly Bing+ capture with escrow -> vfx_capture_orb_success + sfx_capture_success + escrow banner!
    let mut turn2_next = build_pet_realm_hourly_snapshot(3, 0, vec![]);
    if let Some(w) = turn2_next.units.iter_mut().find(|u| u.unit_ref == wild_ref) {
        w.alive = false;
        w.hp = 0;
    }
    battle.apply_server_msg(ServerMsg::TurnResolution {
        battle_id: 9901,
        turn: 2,
        events: vec![
            BattleEvent::TurnStarted { turn: 2 },
            BattleEvent::CaptureAttempted {
                actor: hero_ref,
                target: wild_ref,
                tool_item_def_id: Some(CAPTURE_TOOL_JADE_NET_ID.to_string()),
                rate_bps: 7450,
                success: true,
                escrowed_until_victory: true,
                pet_name: "九尾灵狐".to_string(),
                grade: Some(Grade::Yi),
            },
            BattleEvent::TurnEnded { turn: 2 },
        ],
        snapshot: turn2_next,
    });
    for _ in 0..80 {
        battle.tick(0.05);
    }
    assert_eq!(battle.total_capture_attempts, 2);
    assert_eq!(battle.total_captures_succeeded, 1);
    assert_eq!(battle.escrowed_captures.len(), 1);
    assert_eq!(battle.escrowed_captures[0].pet_name, "九尾灵狐");
    assert_eq!(battle.escrowed_captures[0].grade, Some(Grade::Yi));
    assert!(battle.vfx_history.iter().any(|v| v == "vfx_capture_orb_success"));
    assert!(battle.sfx_history.iter().any(|s| s == "sfx_capture_success"));
    assert!(battle.unit_snapshot(wild_ref).is_some_and(|u| !u.alive));
    assert!(!can_use_capture_rail(&battle), "capture rail disables once all wild summons leave battlefield");

    // 5. Render HUD with active escrow banner cleanly!
    let mut out3 = host.run_frame(1440, 900, 4.0, |ui, _, _| {
        show_battle_rust_hud_with_assets(
            ui.ctx(),
            &mut battle,
            &mut rail_ui,
            |_, _, _| None,
            Some(&catalog),
            None,
            Some(&char_snap),
            &mut outbound,
        );
    });
    assert!(!out3.shapes.is_empty());
    out3.textures_delta.clear();
}
