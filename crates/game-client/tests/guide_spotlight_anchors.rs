//! Pure-Rust `egui 0.36` tests verifying XianGuide's declarative cross-panel UI anchor registry,
//! outer-HUD-to-inner-tab cascading, click-through spotlight painting, and multi-resolution clamping.

use std::path::Path;

use game_client::catalog::AssetCatalog;
use game_client::ui::egui_host::EguiHostState;
use game_client::ui::growth_panel::GrowthPanelState;
use game_client::ui::guide::{
    anchor_cascade_chain, apply_guide_server_msg, compute_spotlight_layout, register_ui_anchor,
    resolve_spotlight_target, rotate_guide_anchor_frame, show_guide_spotlight_overlay,
    snapshot_ui_anchors, GuideClientState, UiAnchorRegistry,
};
use game_client::ui::ui_growth::show_growth_window_with_catalog;
use game_client::ui::ui_skin::UiSkinCache;
use game_client::ui::ui_world_hud::{show_world_rust_hud_full, WorldHudContext, WorldHudUiState};
use game_data::{ClassId, GameData};
use shared_proto::{
    CharSnapshot, CombatStats, GuideProgressSnapshot, GuideServerMsg, HeroAppearance, ServerMsg,
    WireGuideMode,
};

fn load_cjk_host() -> EguiHostState {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let font_bytes = std::fs::read(root.join("web-client/fonts/xianmeng_cjk.otf")).unwrap();
    let mut host = EguiHostState::new();
    host.install_cjk_font(font_bytes).unwrap();
    host
}

fn sample_char_snap() -> CharSnapshot {
    CharSnapshot {
        char_id: 8801,
        name: "青莲锚点弟子".into(),
        class_id: ClassId::Tianjian,
        sect_chosen: false,
        hero_asset_id: "hero_plain".into(),
        appearance: HeroAppearance::default(),
        unlocked_skills: vec![],
        skill_points_total: 6,
        talents: vec![],
        stats: CombatStats::default(),
        map_id: "M01".into(),
        pos_x: 10,
        pos_y: 10,
        silver: 50_000,
        guild_id: None,
        guild_name: None,
        equipment: vec![],
        artifacts: vec![],
        pets: vec![],
        gems: vec![],
        medicines: vec![],
        spirit_anchor_jades: 0,
        burn_renewal_elixirs: 0,
        crafting_materials: vec![],
        pet_upgrade_pills: 0,
        pet_skill_books: vec![],
        inventory: Default::default(),
        daily_quotas: vec![],
        forge_sacrifice: Default::default(),
    }
}

#[test]
fn all_31_guide_steps_have_valid_cascade_chains_and_resolvable_anchors() {
    let data = GameData::load_embedded().unwrap();
    assert_eq!(data.newbie_guide.steps.len(), 31);

    // Populate base HUD + tracker fallback anchors
    let mut base_reg = UiAnchorRegistry::default();
    for id in [
        "hud.btn_stats",
        "hud.sect_hall",
        "hud.btn_spar",
        "hud.vigor_bar",
        "hud.btn_bag",
        "hud.btn_map",
        "hud.btn_pets",
        "hud.btn_party",
        "hud.btn_growth",
        "hud.btn_life",
        "hud.btn_social",
        "guide.tracker_cta",
        "guide.btn_graduation",
    ] {
        base_reg.current.insert(
            id.to_string(),
            egui::Rect::from_min_size(egui::pos2(100.0, 660.0), egui::vec2(52.0, 28.0)),
        );
    }

    for step in &data.newbie_guide.steps {
        let chain = anchor_cascade_chain(&step.ui_anchor_id);
        assert!(
            !chain.is_empty() && chain[0] == step.ui_anchor_id,
            "step {} anchor '{}' must be first entry of its cascade chain",
            step.id,
            step.ui_anchor_id
        );
        let resolved = resolve_spotlight_target(&base_reg, &step.ui_anchor_id);
        assert!(
            resolved.is_some(),
            "step {} anchor '{}' must resolve against base HUD/tracker anchors",
            step.id,
            step.ui_anchor_id
        );
        assert!(!resolved.unwrap().hint_zh.is_empty());
    }

    // Verify exact & cascaded resolution for XianBond and Daily Hub anchors
    for aid in ["npc_bond.btn_talk", "npc_bond.btn_gift", "npc_bond.btn_invite", "daily.btn_auto_nav", "guide.daily_nav_card"] {
        let mut exact_reg = base_reg.clone();
        exact_reg.current.insert(
            aid.to_string(),
            egui::Rect::from_min_size(egui::pos2(320.0, 240.0), egui::vec2(120.0, 28.0)),
        );
        let hit = resolve_spotlight_target(&exact_reg, aid).expect("exact anchor must resolve");
        assert_eq!(hit.resolved_anchor_id, aid);
        assert!(!hit.cascaded_via_parent);
    }
}

#[test]
fn live_panels_cascade_from_world_hud_to_inner_growth_tab_and_stay_click_through() {
    let mut host = load_cjk_host();
    let data = GameData::load_embedded().unwrap();
    let catalog = AssetCatalog::load_embedded().unwrap();
    let mut skin = UiSkinCache::new();
    let char_snap = sample_char_snap();
    let mut world_hud = WorldHudUiState::default();
    let mut growth_panel = GrowthPanelState::new(data.clone());
    growth_panel.sync_char(char_snap.clone());
    let mut outbound: Vec<shared_proto::ClientMsg> = Vec::new();
    let mut hud_actions = Vec::new();

    let mut guide_ui = GuideClientState::new();
    apply_guide_server_msg(
        &mut guide_ui,
        &ServerMsg::Guide(GuideServerMsg::GuideStateSync(GuideProgressSnapshot {
            guide_schema_version: 1,
            mode: WireGuideMode::Active,
            current_step_id: Some("ch3_01_craft_and_identify".into()),
            replay_chapter_id: None,
            completed_steps: vec![],
            claimed_steps: vec![],
            passed_quizzes: vec![],
            completed_count: 8,
            total_count: 28,
            graduated_at_ms: None,
        })),
    );

    // Frame 1: Only World HUD is open -> `growth.tab_forge` cascades to outer `hud.btn_growth`!
    let mut resolved_closed = None;
    let mut out1 = host.run_frame(1280, 720, 1.0, |ui, _, _| {
        let wctx = WorldHudContext {
            char_snap: &char_snap,
            game_data: &data,
            active_map_id: "M01",
            active_map: None,
            player_tile: (10.0, 10.0),
            walk_dest_tile: None,
            peer_tiles: &[],
            party_member_count: 0,
            has_party_invite: false,
        };
        show_world_rust_hud_full(
            ui.ctx(),
            &mut world_hud,
            &wctx,
            Some(&catalog),
            &mut skin,
            None,
            &mut outbound,
            &mut hud_actions,
        );
        resolved_closed = show_guide_spotlight_overlay(ui.ctx(), &guide_ui, &data, 1.0);
        rotate_guide_anchor_frame(ui.ctx());
    });
    out1.textures_delta.clear();
    let t1 = resolved_closed.expect("must resolve outer HUD entry when Growth is closed");
    assert_eq!(t1.resolved_anchor_id, "hud.btn_growth");
    assert!(t1.cascaded_via_parent);

    // Frame 2: Player opens Growth panel -> spotlight smoothly snaps to exact `growth.tab_forge`!
    let mut growth_open = true;
    let mut resolved_open = None;
    let mut out2 = host.run_frame(1280, 720, 1.1, |ui, _, _| {
        show_growth_window_with_catalog(
            ui.ctx(),
            &mut growth_open,
            &mut growth_panel,
            Some(&catalog),
            &mut skin,
            None,
            &mut outbound,
        );
        resolved_open = show_guide_spotlight_overlay(ui.ctx(), &guide_ui, &data, 1.1);
        rotate_guide_anchor_frame(ui.ctx());
    });
    out2.textures_delta.clear();
    let t2 = resolved_open.expect("must resolve exact growth.tab_forge when Growth is open");
    assert_eq!(t2.resolved_anchor_id, "growth.tab_forge");
    assert!(!t2.cascaded_via_parent);

    // Frame 3: Spotlight painted by itself over empty canvas must NEVER steal pointer focus!
    let mut out3 = host.run_frame(1920, 1080, 1.2, |ui, _, _| {
        register_ui_anchor(
            ui.ctx(),
            "growth.tab_forge",
            egui::Rect::from_min_size(egui::pos2(400.0, 200.0), egui::vec2(120.0, 28.0)),
        );
        assert!(snapshot_ui_anchors(ui.ctx()).get("growth.tab_forge").is_some());
        let painted = show_guide_spotlight_overlay(ui.ctx(), &guide_ui, &data, 1.2);
        assert!(painted.is_some());
    });
    assert!(!out3.shapes.is_empty());
    assert!(
        !host.wants_pointer(),
        "spotlight overlay must be 100% click-through without stealing pointer input"
    );
    out3.textures_delta.clear();
}

#[test]
fn spotlight_bubble_clamps_cleanly_across_multiple_resolutions() {
    for (w, h) in [(1280.0, 720.0), (1920.0, 1080.0), (2560.0, 1440.0)] {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
        for target in [
            egui::Rect::from_min_size(egui::pos2(4.0, 4.0), egui::vec2(48.0, 28.0)),
            egui::Rect::from_min_size(egui::pos2(w - 56.0, h - 36.0), egui::vec2(48.0, 28.0)),
        ] {
            let layout = compute_spotlight_layout(screen, target, 0.75, 220.0);
            assert!(
                layout.bubble_rect.left() >= screen.left()
                    && layout.bubble_rect.right() <= screen.right()
                    && layout.bubble_rect.top() >= screen.top()
                    && layout.bubble_rect.bottom() <= screen.bottom(),
                "bubble {:?} escaped screen {:?}",
                layout.bubble_rect,
                screen
            );
        }
    }
}
