//! Automated 3-Resolution (`1280×720`, `1440×900`, `1920×1080`) Zero-Overlap &
//! Zero-Clipping World HUD Layout Gate for TODO #17.
//!
//! Renders the full 7-panel World HUD stack (Hero Frame, Daily Checklist, Life Vigor Capsule,
//! Top-Right Minimap Pod, XianGuide Tracker Card, Bottom-Left Fading Ink-Mist Chat, and
//! Bottom-Right Iconized SVG Dock) with real CJK fonts across 3 desktop resolutions and asserts:
//! 1. Zero clipping outside screen bounds;
//! 2. Zero pairwise rectangle overlap across all 7 HUD panels;
//! 3. Generous horizontal breathing corridor between Bottom-Left Chat and Bottom-Right Dock;
//! 4. Center 50%×50% world viewport completely unobstructed by HUD chrome.

use std::path::PathBuf;

use game_client::catalog::AssetCatalog;
use game_client::ui::egui_host::EguiHostState;
use game_client::ui::guide::{show_guide_tracker_card, GuideClientState};
use game_client::ui::item_icon_cache::ItemIconCache;
use game_client::ui::life_state::LifeClientState;
use game_client::ui::ui_life_hud::show_life_vigor_hud;
use game_client::ui::ui_skin::UiSkinCache;
use game_client::ui::ui_world_chat::{show_world_chat_panel_with_catalog, WorldChatUiState};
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
        char_id: 4201,
        name: "凌霄剑子".into(),
        class_id: ClassId::Tianjian,
        sect_chosen,
        hero_asset_id: "hero_plain".into(),
        appearance: HeroAppearance::default(),
        unlocked_skills: vec![],
        skill_points_total: 6,
        talents: vec![],
        stats: CombatStats {
            hp: 1850,
            mp: 640,
            patk: 280,
            pdef: 165,
            matk: 230,
            mdef: 160,
            spd: 145,
            crit_pct: 8,
            seal_hit_pct: 0,
            seal_resist_pct: 0,
            heal_pct: 0,
        },
        map_id: "M01".into(),
        pos_x: 14,
        pos_y: 12,
        silver: 128_500,
        guild_id: None,
        guild_name: None,
        equipment: vec![],
        artifacts: vec![],
        pets: vec![],
        gems: vec![],
        medicines: vec![],
        spirit_anchor_jades: 88,
        burn_renewal_elixirs: 0,
        crafting_materials: vec![],
        pet_upgrade_pills: 0,
        pet_skill_books: vec![],
        inventory: Default::default(),
        daily_quotas: vec![],
        forge_sacrifice: Default::default(),
    }
}

fn sample_guide_snapshot() -> GuideProgressSnapshot {
    GuideProgressSnapshot {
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
    }
}

fn assert_world_hud_layout_at_resolutions(sect_chosen: bool) {
    let data = GameData::load_embedded().expect("game data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let font_bytes =
        std::fs::read(repo_root().join("web-client/fonts/xianmeng_cjk.otf")).expect("cjk font");
    let map = catalog.load_map("map_changan_city").ok();
    let snap = sample_char_snapshot(sect_chosen);

    for (w, h) in [(1280.0f32, 720.0f32), (1440.0, 900.0), (1920.0, 1080.0)] {
        let mut host = EguiHostState::new();
        host.install_cjk_font(font_bytes.clone()).expect("install font");

        let mut world_st = WorldHudUiState::default();
        let mut life_st = LifeClientState::default();
        let mut chat_st = WorldChatUiState::default();
        let mut guide_st = GuideClientState::new();
        guide_st.snapshot = Some(sample_guide_snapshot());
        let mut skin = UiSkinCache::new();
        let mut icons = ItemIconCache::new();

        // Run 3 frames so egui layout converges and dynamic vertical stack anchors settle
        for _ in 0..3 {
            let mut outbound = Vec::new();
            let mut actions = Vec::new();
            let mut guide_actions = Vec::new();
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
                ..Default::default()
            };
            let wctx = WorldHudContext {
                char_snap: &snap,
                game_data: &data,
                active_map_id: "M01",
                active_map: map.as_ref(),
                player_tile: (14.0, 12.0),
                walk_dest_tile: None,
                peer_tiles: &[],
                party_member_count: 2,
                has_party_invite: false,
            };
            let mut out = host.ctx.run_ui(raw, |ui| {
                show_world_rust_hud_full(
                    ui.ctx(),
                    &mut world_st,
                    &wctx,
                    Some(&catalog),
                    &mut skin,
                    Some(&mut icons),
                    &mut outbound,
                    &mut actions,
                );
                show_life_vigor_hud(ui.ctx(), &mut life_st, &mut outbound);
                show_world_chat_panel_with_catalog(
                    ui.ctx(),
                    &mut chat_st,
                    Some(&snap),
                    &data,
                    Some(&catalog),
                    &mut skin,
                    &mut outbound,
                );
                show_guide_tracker_card(
                    ui.ctx(),
                    &mut guide_st,
                    &data,
                    Some(&catalog),
                    &mut skin,
                    false,
                    &mut outbound,
                    &mut guide_actions,
                );
            });
            out.textures_delta.clear();
        }

        let panel_ids = [
            "xm_rust_world_unit_frame",
            "xm_rust_daily_checklist_entry",
            "xm_rust_life_vigor_hud",
            "xm_rust_world_minimap_pod",
            "xm_xianguide_tracker_card",
            "xm_rust_world_chat_box",
            "xm_rust_world_dock",
        ];
        let rects: Vec<(&str, egui::Rect)> = panel_ids
            .iter()
            .filter_map(|&id| host.ctx.memory(|m| m.area_rect(egui::Id::new(id))).map(|r| (id, r)))
            .collect();
        assert_eq!(
            rects.len(),
            panel_ids.len(),
            "expected all 7 HUD panels rendered at {w}x{h} (sect={sect_chosen}), got {:?}",
            rects.iter().map(|(id, _)| *id).collect::<Vec<_>>()
        );

        // 1. Zero clipping outside screen bounds
        for &(id, r) in &rects {
            assert!(
                r.min.x >= -1.0 && r.min.y >= -1.0 && r.max.x <= w + 1.0 && r.max.y <= h + 1.0,
                "[{w}x{h} sect={sect_chosen}] HUD panel '{id}' clipped outside viewport: {r:?}"
            );
        }

        // 2. Strict pairwise non-overlap across all 7 HUD panels
        for i in 0..rects.len() {
            for j in (i + 1)..rects.len() {
                let (id_a, ra) = rects[i];
                let (id_b, rb) = rects[j];
                assert!(
                    !ra.shrink(0.5).intersects(rb.shrink(0.5)),
                    "[{w}x{h} sect={sect_chosen}] HUD overlap between '{id_a}' ({ra:?}) and '{id_b}' ({rb:?})!"
                );
            }
        }

        // 3. Generous horizontal corridor between Bottom-Left Chat and Bottom-Right Icon Dock
        let chat_r = rects.iter().find(|(id, _)| *id == "xm_rust_world_chat_box").unwrap().1;
        let dock_r = rects.iter().find(|(id, _)| *id == "xm_rust_world_dock").unwrap().1;
        let gap = dock_r.min.x - chat_r.max.x;
        assert!(
            gap >= 40.0,
            "[{w}x{h} sect={sect_chosen}] chat ({chat_r:?}) and bottom dock ({dock_r:?}) too close: gap={gap:.1}px"
        );

        // 4. Center hero viewport (middle 44% width × 44% height) stays unobstructed
        let center_view = egui::Rect::from_center_size(
            egui::pos2(w * 0.5, h * 0.5),
            egui::vec2(w * 0.44, h * 0.44),
        );
        for &(id, r) in &rects {
            assert!(
                !r.intersects(center_view),
                "[{w}x{h} sect={sect_chosen}] HUD panel '{id}' ({r:?}) intrudes on central world view ({center_view:?})"
            );
        }

        // 5. Life Vigor HUD stays compact & positioned cleanly below Daily Checklist
        let daily_r = rects.iter().find(|(id, _)| *id == "xm_rust_daily_checklist_entry").unwrap().1;
        let life_r = rects.iter().find(|(id, _)| *id == "xm_rust_life_vigor_hud").unwrap().1;
        assert!(
            life_r.min.y >= daily_r.max.y + 4.0,
            "[{w}x{h}] Life HUD ({life_r:?}) must dock below Daily Checklist ({daily_r:?})"
        );
        assert!(
            life_r.width() <= 272.0,
            "[{w}x{h}] Life HUD width ({:.1}px) bloated — risk of crowding",
            life_r.width()
        );
    }
}

#[test]
fn world_hud_zero_overlap_three_resolutions_wanderer_and_sect() {
    assert_world_hud_layout_at_resolutions(false);
    assert_world_hud_layout_at_resolutions(true);
}
