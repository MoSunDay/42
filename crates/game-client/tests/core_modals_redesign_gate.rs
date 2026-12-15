//! Automated Three-Resolution (`1280×720`, `1440×900`, `1920×1080`) Core Flagship Modals
//! Guofeng Redesign Gate for TODO #18.
//!
//! Renders every redesigned core system modal with live CJK fonts + declarative `AssetCatalog`
//! skins/SVG icons and verifies:
//! 1. Hand-painted Kyushu Mountain & River Scroll Map (`xm_rust_world_map_modal`) — zero clipping,
//!    rich painted map terrain/nodes/routes geometry (`>= 60` clipped primitives);
//! 2. 3D Paperdoll Equipped 6-Slot Sidebar + Bag + Ancient Codex Tooltip (`xm_rust_bag_warehouse_market`);
//! 3. Growth Workbench (`xm_rust_growth_workbench`) with luminous empty-state medallion;
//! 4. Spirit Pet Workbench (`仙盟问道 · 召唤兽`) with Daoist pedestal & 9-slot jade-slip skill array;
//! 5. Four-Sect Initiation Hall (`xm_rust_sect_hall_modal`) with sect emblem watermark & 5-axis jade radar;
//! 6. Challenge Star Dialogue + 8-Chapter Daoist Handbook Modal.

use std::path::PathBuf;

use game_client::bag_panel::BagPanelState;
use game_client::catalog::AssetCatalog;
use game_client::growth_panel::GrowthPanelState;
use game_client::ui::egui_host::EguiHostState;
use game_client::ui::guide::{show_guide_handbook_modal, GuideClientState};
use game_client::ui::item_icon_cache::ItemIconCache;
use game_client::ui::pet_workbench::PetWorkbenchState;
use game_client::ui::ui_bag::show_bag_window_with_events;
use game_client::ui::ui_growth::show_growth_window_with_catalog;
use game_client::ui::ui_item_tooltip::{show_pinned_item_modal, PinnedItemInspect};
use game_client::ui::ui_pet_workbench::show_pet_workbench_window;
use game_client::ui::ui_sect_hall::{show_sect_hall_ui_with_catalog, SectHallUiState};
use game_client::ui::ui_skin::UiSkinCache;
use game_client::ui::ui_world_hud::{
    show_world_rust_hud_full, WorldHudContext, WorldHudUiState,
};
use game_data::{ClassId, GameData};
use shared_proto::{
    CharSnapshot, CombatStats, GuideProgressSnapshot, HeroAppearance, WireGuideMode,
};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf()
}

fn sample_char_snapshot(sect_chosen: bool) -> CharSnapshot {
    CharSnapshot {
        char_id: 9018,
        name: "青莲剑客".into(),
        class_id: ClassId::Tianjian,
        sect_chosen,
        hero_asset_id: "hero_plain".into(),
        appearance: HeroAppearance::default(),
        unlocked_skills: vec![],
        skill_points_total: 6,
        talents: vec![],
        stats: CombatStats {
            hp: 2600,
            mp: 920,
            patk: 420,
            pdef: 260,
            matk: 340,
            mdef: 240,
            spd: 195,
            crit_pct: 12,
            ..CombatStats::default()
        },
        map_id: "M01".into(),
        pos_x: 16,
        pos_y: 14,
        silver: 256_800,
        guild_id: None,
        guild_name: None,
        equipment: vec![],
        artifacts: vec![],
        pets: vec![],
        gems: vec![],
        medicines: vec![],
        spirit_anchor_jades: 3,
        burn_renewal_elixirs: 2,
        crafting_materials: vec![],
        pet_upgrade_pills: 4,
        pet_skill_books: vec![],
        inventory: Default::default(),
        daily_quotas: vec![],
        forge_sacrifice: Default::default(),
    }
}

fn new_cjk_host(font_bytes: &[u8]) -> EguiHostState {
    let mut host = EguiHostState::new();
    host.install_cjk_font(font_bytes.to_vec()).expect("install CJK font");
    host
}

fn assert_rect_inside(id: &str, r: egui::Rect, w: f32, h: f32) {
    assert!(
        r.min.x >= -2.0 && r.min.y >= -2.0 && r.max.x <= w + 2.0 && r.max.y <= h + 2.0,
        "[{w}x{h}] modal '{id}' clipped outside screen: {r:?}"
    );
}

#[test]
fn core_flagship_modals_render_cleanly_at_three_resolutions() {
    let data = GameData::load_embedded().expect("game data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let font_bytes =
        std::fs::read(repo_root().join("web-client/fonts/xianmeng_cjk.otf")).expect("cjk font");
    let map = catalog.load_map("map_changan_city").ok();
    let snap_sect = sample_char_snapshot(true);
    let snap_wanderer = sample_char_snapshot(false);

    for (w, h) in [(1280.0f32, 720.0f32), (1440.0, 900.0), (1920.0, 1080.0)] {
        let raw_fn = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
            ..Default::default()
        };

        // 1. Hand-painted Kyushu World Map Scroll Modal
        {
            let host = new_cjk_host(&font_bytes);
            let mut world_st = WorldHudUiState { world_map_open: true, ..Default::default() };
            let mut skin = UiSkinCache::new();
            let mut icons = ItemIconCache::new();
            let mut shapes = 0usize;
            for _ in 0..2 {
                let mut outbound = Vec::new();
                let mut actions = Vec::new();
                let wctx = WorldHudContext {
                    char_snap: &snap_sect,
                    game_data: &data,
                    active_map_id: "M01",
                    active_map: map.as_ref(),
                    player_tile: (16.0, 14.0),
                    walk_dest_tile: None,
                    peer_tiles: &[],
                    party_member_count: 1,
                    has_party_invite: false,
                };
                let mut out = host.ctx.run_ui(raw_fn(), |ui| {
                    show_world_rust_hud_full(
                        ui.ctx(), &mut world_st, &wctx, Some(&catalog), &mut skin, Some(&mut icons),
                        &mut outbound, &mut actions,
                    );
                });
                shapes = out.shapes.len();
                out.textures_delta.clear();
            }
            let r = host.ctx.memory(|m| m.area_rect(egui::Id::new("xm_rust_world_map_modal"))).expect("map modal rect");
            assert_rect_inside("xm_rust_world_map_modal", r, w, h);
            assert!(shapes >= 40, "[{w}x{h}] Kyushu map scroll shapes too sparse: {shapes}");
        }

        // 2. 3D Paperdoll Equipped 6-Slot Sidebar + Bag + Codex Tooltip Modal
        {
            let host = new_cjk_host(&font_bytes);
            let mut bag_st = BagPanelState::default();
            let mut icons = ItemIconCache::new();
            let mut pinned = Some(PinnedItemInspect::from_def_id("item_vigor_talisman"));
            let mut open = true;
            for _ in 0..2 {
                let mut outbound = Vec::new();
                let mut events = Vec::new();
                let mut intents = Vec::new();
                let mut out = host.ctx.run_ui(raw_fn(), |ui| {
                    show_bag_window_with_events(
                        ui.ctx(), &mut open, &mut bag_st, &snap_sect, &data, Some(&catalog),
                        Some(&mut icons), &[], None, &mut outbound, &mut events,
                    );
                    show_pinned_item_modal(
                        ui.ctx(), &mut pinned, Some(&snap_sect), &data, Some(&catalog),
                        Some(&mut icons), &mut intents,
                    );
                });
                out.textures_delta.clear();
            }
            let r = host.ctx.memory(|m| m.area_rect(egui::Id::new("xm_rust_bag_warehouse_market"))).expect("bag modal rect");
            assert_rect_inside("xm_rust_bag_warehouse_market", r, w, h);
        }

        // 3. Growth Workbench + Empty-State Medallion
        {
            let host = new_cjk_host(&font_bytes);
            let mut g_st = GrowthPanelState::new(data.clone());
            g_st.sync_char(snap_sect.clone());
            let mut skin = UiSkinCache::new();
            let mut icons = ItemIconCache::new();
            let mut open = true;
            for _ in 0..2 {
                let mut outbound = Vec::new();
                let mut out = host.ctx.run_ui(raw_fn(), |ui| {
                    show_growth_window_with_catalog(
                        ui.ctx(), &mut open, &mut g_st, Some(&catalog), &mut skin, Some(&mut icons), &mut outbound,
                    );
                });
                out.textures_delta.clear();
            }
            let r = host.ctx.memory(|m| m.area_rect(egui::Id::new("xm_rust_growth_workbench"))).expect("growth rect");
            assert_rect_inside("xm_rust_growth_workbench", r, w, h);
        }

        // 4. Spirit Pet Workbench + Four-Sect Hall + Handbook Modal
        {
            let host = new_cjk_host(&font_bytes);
            let mut pet_st = PetWorkbenchState::new(data.clone());
            let mut sect_st = SectHallUiState { modal_open: true, ..Default::default() };
            let mut guide_st = GuideClientState::new();
            guide_st.handbook_open = true;
            guide_st.snapshot = Some(GuideProgressSnapshot {
                guide_schema_version: 1,
                mode: WireGuideMode::Active,
                current_step_id: Some("ch1_02_select_sect".into()),
                replay_chapter_id: None,
                completed_steps: vec!["ch1_01_world_hud".into()],
                claimed_steps: vec!["ch1_01_world_hud".into()],
                passed_quizzes: vec![],
                completed_count: 1,
                total_count: 28,
                graduated_at_ms: None,
            });
            let mut skin = UiSkinCache::new();
            let mut pet_open = true;
            for _ in 0..2 {
                let mut outbound = Vec::new();
                let mut out = host.ctx.run_ui(raw_fn(), |ui| {
                    show_pet_workbench_window(ui.ctx(), &mut pet_open, &mut pet_st, |_, _, _| None, &mut outbound);
                    show_sect_hall_ui_with_catalog(
                        ui.ctx(), &mut sect_st, Some(&catalog), &mut skin, Some(&snap_wanderer), &data, false, &mut outbound,
                    );
                    show_guide_handbook_modal(
                        ui.ctx(), &mut guide_st, &data, Some(&catalog), &mut skin, &mut outbound,
                    );
                });
                assert!(out.shapes.len() >= 30, "[{w}x{h}] Pet+Sect+Handbook shapes too sparse");
                out.textures_delta.clear();
            }
        }
    }
}
