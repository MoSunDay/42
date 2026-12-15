//! Pure-functional unit + headless `wgpu` visual gate verifying:
//! 1. Battle command rail hides while targeting (`pending_action.is_some()`), switches cursor styles per action,
//!    and restores cleanly on cancel.
//! 2. Battle command rail shifts leftward from the extreme right edge (`battle_rail_right_inset`).
//! 3. Overhauled 2.5D Guofeng Battle Sanctuary renders cleanly across M01 / M02 / M06 / M09 with hornless Longtaizi.

use std::path::PathBuf;

use game_client::battle_scene::BattleClientState;
use game_client::ui::egui_host::EguiHostState;
use game_client::ui::ui_battle_cursor::{
    action_target_verb, battle_cursor_kind_str, battle_cursor_style_for_action, BattleCursorStyle,
};
use game_client::ui::ui_battle_rail::{
    battle_rail_right_inset, show_battle_rust_hud_with_assets, BattleRailUiState,
};
use game_client::ui::ui_battle_target::{PendingBattleAction, PendingTargetKind};
use game_client::{
    append_battle_arena_draws, diagonal_formation_pos, map_theme, AssetCatalog, Camera25D,
    ProceduralMeshCache, SceneDrawRequest, WgpuRenderer,
};
use game_data::{ClassId, GameData, Grade};
use shared_proto::{
    BattleContext, BattleSide, BattleSnapshot, BattleUnitSnapshot, ServerMsg, UnitRef,
};
use xianforge_core::{compose_character_with_equipment, parse_yaml, resolve_builtin_appearance, PaperDollTier};

fn make_test_battle() -> (AssetCatalog, BattleClientState) {
    let data = GameData::load_embedded().expect("game data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let self_ref = UnitRef { side: BattleSide::TeamA, slot: 0 };
    let mut battle = BattleClientState::new(data, catalog.clone(), self_ref, ClassId::Tianjian);
    battle.apply_server_msg(ServerMsg::BattleStart(BattleSnapshot {
        battle_id: 99,
        turn: 1,
        seed: 13,
        turn_deadline_secs: 99,
        context: BattleContext::PveActivity { activity_id: "dao_sparring".into(), stage: 1 },
        units: vec![
            BattleUnitSnapshot {
                unit_ref: self_ref,
                name: "龙太子".into(),
                is_pet: false,
                class_id: Some(ClassId::Tianjian),
                asset_id: "hero_longtaizi".into(),
                appearance: None,
                equipped_appearances: vec![],
                pet_meta: None, role_tag: None, linked_group: None, death_policy: shared_proto::DeathExitPolicy::StayCorpse,
                hp: 4500, max_hp: 4500, mp: 1800, max_mp: 1800,
                rage: 80, max_rage: 150, shield: 0, alive: true,
                summons_used: 0, medicines_used: 0, turn_medicines_taken: 0,
                statuses: vec![],
                formation_pos: Default::default(),
                party_effect: Default::default(),
            },
            BattleUnitSnapshot {
                unit_ref: UnitRef { side: BattleSide::TeamB, slot: 0 },
                name: "演武弟子".into(),
                is_pet: false,
                class_id: Some(ClassId::Lingxu),
                asset_id: "hero_lingxugong".into(),
                appearance: None,
                equipped_appearances: vec![],
                pet_meta: None, role_tag: None, linked_group: None, death_policy: shared_proto::DeathExitPolicy::StayCorpse,
                hp: 4200, max_hp: 4200, mp: 1500, max_mp: 1500,
                rage: 30, max_rage: 150, shield: 0, alive: true,
                summons_used: 0, medicines_used: 0, turn_medicines_taken: 0,
                statuses: vec![],
                formation_pos: Default::default(),
                party_effect: Default::default(),
            },
        ],
        encounter_summary: None,
    }));
    (catalog, battle)
}

fn save_ppm(path: &PathBuf, w: u32, h: u32, rgba: &[u8]) {
    if let Some(p) = path.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    let mut out = format!("P6
{w} {h}
255
").into_bytes();
    for px in rgba.as_chunks::<4>().0 {
        out.extend_from_slice(&px[..3]);
    }
    std::fs::write(path, out).expect("write ppm");
}

#[test]
fn battle_rail_shifts_leftward_hides_while_targeting_and_switches_cursors() {
    // 1. Leftward inset check across 1280p & 1920p (clearly inset from far-right edge)
    let inset_720 = battle_rail_right_inset(1280.0);
    let inset_1080 = battle_rail_right_inset(1920.0);
    assert!((120.0..=180.0).contains(&inset_720), "1280p inset should shift leftward, got {inset_720}");
    assert!((180.0..=220.0).contains(&inset_1080), "1920p inset should shift leftward, got {inset_1080}");

    // 2. Cursor style mapping for every battle action kind
    let cases = [
        (None, BattleCursorStyle::Default, "default"),
        (Some(PendingBattleAction::BasicAttack), BattleCursorStyle::Attack, "battle_attack"),
        (
            Some(PendingBattleAction::UseSkill {
                skill_id: "tianjian_frost_blades".into(),
                skill_name: "霜刃斩".into(),
                target_kind: PendingTargetKind::EnemyAlive,
            }),
            BattleCursorStyle::Skill,
            "battle_skill",
        ),
        (
            Some(PendingBattleAction::UseMedicine {
                medicine_id: "med_hp_1".into(),
                name: "金创丹".into(),
                target_kind: PendingTargetKind::AllyAlive,
            }),
            BattleCursorStyle::Medicine,
            "battle_medicine",
        ),
        (
            Some(PendingBattleAction::UseArtifact {
                slot_idx: 0,
                name: "破军剑".into(),
                target_kind: PendingTargetKind::EnemyAlive,
            }),
            BattleCursorStyle::Artifact,
            "battle_artifact",
        ),
        (Some(PendingBattleAction::ProtectAlly), BattleCursorStyle::Protect, "battle_protect"),
        (
            Some(PendingBattleAction::CapturePet {
                tool_item_def_id: None,
                tool_name: "捕灵索".into(),
            }),
            BattleCursorStyle::Capture,
            "battle_capture",
        ),
    ];
    for (act, expected_style, expected_kind) in &cases {
        assert_eq!(battle_cursor_style_for_action(act.as_ref()), *expected_style);
        assert_eq!(battle_cursor_kind_str(act.as_ref()), *expected_kind);
        if let Some(a) = act {
            assert!(!action_target_verb(a).is_empty());
        }
    }

    // 3. Verify mh_battle_rail hides during targeting & reappears upon cancel
    let (_catalog, mut battle) = make_test_battle();
    let mut host = EguiHostState::new();
    let mut rail = BattleRailUiState::default();
    let mut outbound = Vec::new();
    host.push_pointer_move(420.0, 260.0);

    let mut out_idle = host.run_frame(1280, 720, 1.0, |ui, _, _| {
        show_battle_rust_hud_with_assets(ui.ctx(), &mut battle, &mut rail, |_, _, _| None, None, None, None, &mut outbound);
    });
    out_idle.textures_delta.clear();
    let mut out_idle2 = host.run_frame(1280, 720, 1.05, |ui, _, _| {
        show_battle_rust_hud_with_assets(ui.ctx(), &mut battle, &mut rail, |_, _, _| None, None, None, None, &mut outbound);
    });
    let idle_shapes = out_idle2.shapes.len();
    out_idle2.textures_delta.clear();
    let rail_id = egui::Id::new("mh_battle_rail");
    let rail_visible = |h: &EguiHostState| -> bool {
        h.ctx.memory(|m| m.areas().visible_layer_ids().iter().any(|l| l.id == rail_id))
    };
    assert!(rail_visible(&host), "command rail must be visible when not targeting");
    let idle_rail_rect = host.ctx.memory(|m| m.area_rect(rail_id));
    assert!(idle_rail_rect.is_some(), "command rail rect must be recorded when not targeting");
    let r = idle_rail_rect.unwrap();
    assert!(
        r.max.x < 1280.0 - 120.0,
        "command rail must sit clearly leftward from right edge, got rect {r:?}"
    );

    // Enter BasicAttack targeting -> rail disappears and targeting cursor renders!
    rail.begin_basic_attack_targeting(&mut battle);
    host.push_pointer_move(420.0, 260.0);
    let mut out_aim = host.run_frame(1280, 720, 1.1, |ui, _, _| {
        show_battle_rust_hud_with_assets(ui.ctx(), &mut battle, &mut rail, |_, _, _| None, None, None, None, &mut outbound);
    });
    let aim_shapes = out_aim.shapes.len();
    out_aim.textures_delta.clear();
    assert!(!rail_visible(&host), "command rail must hide while aiming BasicAttack");
    assert!(aim_shapes > 0 && aim_shapes < idle_shapes, "targeting frame must hide command rail (idle={idle_shapes}, aim={aim_shapes})");

    // Switch to Skill & Medicine targeting -> rail stays hidden
    rail.pending_action = Some(PendingBattleAction::UseSkill {
        skill_id: "tianjian_frost_blades".into(),
        skill_name: "霜刃斩".into(),
        target_kind: PendingTargetKind::EnemyAlive,
    });
    host.push_pointer_move(460.0, 280.0);
    let mut out_skill = host.run_frame(1280, 720, 1.15, |ui, _, _| {
        show_battle_rust_hud_with_assets(ui.ctx(), &mut battle, &mut rail, |_, _, _| None, None, None, None, &mut outbound);
    });
    out_skill.textures_delta.clear();
    assert!(!rail_visible(&host), "command rail must stay hidden while aiming Skill");

    rail.pending_action = Some(PendingBattleAction::UseMedicine {
        medicine_id: "med_hp_1".into(),
        name: "金创丹".into(),
        target_kind: PendingTargetKind::AllyAlive,
    });
    host.push_pointer_move(520.0, 300.0);
    let mut out_med = host.run_frame(1280, 720, 1.2, |ui, _, _| {
        show_battle_rust_hud_with_assets(ui.ctx(), &mut battle, &mut rail, |_, _, _| None, None, None, None, &mut outbound);
    });
    out_med.textures_delta.clear();
    assert!(!rail_visible(&host), "command rail must stay hidden while aiming Medicine");

    // Cancel targeting -> rail immediately returns on next frame
    assert!(rail.cancel_pending_action(&mut battle));
    assert!(rail.pending_action.is_none());
    let mut out_back = host.run_frame(1280, 720, 1.25, |ui, _, _| {
        show_battle_rust_hud_with_assets(ui.ctx(), &mut battle, &mut rail, |_, _, _| None, None, None, None, &mut outbound);
    });
    out_back.textures_delta.clear();
    assert!(rail_visible(&host), "command rail must reappear immediately after cancel");
}

#[test]
fn wgpu_renders_upgraded_guofeng_battle_sanctuaries_across_biomes() {
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let mut mesh_cache = ProceduralMeshCache::new();
    let mut renderer = WgpuRenderer::new_headless().expect("headless wgpu");
    let cam = Camera25D::battle_turn_based();

    // Pre-compose hornless Longtaizi wearing warlord helmet + Xuancaie wearing bamboo hat to verify in-battle look!
    let lt_bp = parse_yaml(include_str!("../../../assets/characters/hero_longtaizi.yaml")).unwrap();
    let xc_bp = parse_yaml(include_str!("../../../assets/characters/hero_xuancaie.yaml")).unwrap();
    let helm = resolve_builtin_appearance("app_helmet_xuantie_helm", PaperDollTier::Yi, false).unwrap();
    let hat = resolve_builtin_appearance("app_helmet_mozhu_hat", PaperDollTier::Yi, false).unwrap();
    mesh_cache.insert_composed_model("__lt_helm", compose_character_with_equipment(&lt_bp, &[helm]).unwrap());
    mesh_cache.insert_composed_model("__xc_hat", compose_character_with_equipment(&xc_bp, &[hat]).unwrap());

    let dump_dir = std::env::var("XIANMENG_DUMP_BATTLE_POLISH").ok().map(PathBuf::from);
    for (map_id, fname) in [("M01", "after_battle_m01.ppm"), ("M06", "after_battle_m06.ppm"), ("M02", "after_battle_m02.ppm"), ("M09", "after_battle_m09.ppm")] {
        let (_, _, clear_col) = map_theme(map_id);
        let mut draws = Vec::new();
        append_battle_arena_draws(&mut draws, &catalog, map_id, 0.8);
        let units = [
            (UnitRef { side: BattleSide::TeamA, slot: 0 }, "__lt_helm", false),
            (UnitRef { side: BattleSide::TeamA, slot: 1 }, "__xc_hat", false),
            (UnitRef { side: BattleSide::TeamA, slot: 2 }, "hero_lingxugong", false),
            (UnitRef { side: BattleSide::TeamA, slot: 5 }, "pet_paopao", true),
            (UnitRef { side: BattleSide::TeamB, slot: 0 }, "boss_star_mansion", false),
            (UnitRef { side: BattleSide::TeamB, slot: 1 }, "hero_jianxiake_xuanwu", false),
            (UnitRef { side: BattleSide::TeamB, slot: 2 }, "hero_longtaizi", false),
            (UnitRef { side: BattleSide::TeamB, slot: 5 }, "pet_linghu", true),
        ];
        for (uref, aid, is_pet) in units {
            let (pos, yaw) = diagonal_formation_pos(uref);
            let mut r = SceneDrawRequest::new(aid, pos);
            r.yaw_deg = yaw;
            r.scale = if is_pet { 0.86 } else { 1.04 };
            r.time_sec = 0.8;
            if uref == (UnitRef { side: BattleSide::TeamB, slot: 0 }) {
                r.grade_highlight = Some(Grade::Jia);
            }
            draws.push(r);
        }
        let frame = renderer
            .render_scene_offscreen(&catalog, &mut mesh_cache, 1280, 720, &cam, 0.8, clear_col, &draws)
            .expect("render upgraded battle sanctuary");
        assert!(frame.non_bg_pixels > 280_000, "{map_id} battle frame should be richly filled");
        if let Some(ref dir) = dump_dir {
            save_ppm(&dir.join(fname), 1280, 720, &frame.rgba);
        }
    }
}
