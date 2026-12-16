use game_client::ui::daily_checklist::{
    build_daily_auto_nav_action, build_daily_checklist, show_daily_checklist_window_ex,
    DailyChecklistFilter, DailyUiAction,
};
use game_client::ui::guide::{
    resolve_daily_auto_nav_target, resolve_newbie_step_auto_nav_target,
    resolve_npc_auto_nav_target, show_guide_tracker_card_with_daily, AutoNavArrivalKind,
    GuideClientState, GuideUiAction, RightGuideTab,
};
use game_client::ui::ui_skin::UiSkinCache;
use game_data::{ClassId, GameData};
use shared_proto::{
    CharSnapshot, CombatStats, ForgeSacrificeSnapshot, GuideProgressSnapshot, InventoryView,
    WireGuideMode,
};

fn test_char() -> CharSnapshot {
    CharSnapshot {
        char_id: 42,
        name: "云霄测试".into(),
        class_id: ClassId::Tianjian,
        sect_chosen: true,
        hero_asset_id: "hero_plain_male".into(),
        appearance: Default::default(),
        unlocked_skills: vec![],
        skill_points_total: 0,
        talents: vec![],
        stats: CombatStats::default(),
        map_id: "M02".into(),
        pos_x: 10,
        pos_y: 10,
        silver: 5000,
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
        inventory: InventoryView::default(),
        forge_sacrifice: ForgeSacrificeSnapshot::default(),
        daily_quotas: vec![],
    }
}

#[test]
fn every_daily_activity_has_guide_metadata_and_auto_navigation_target() {
    let data = GameData::load_embedded().unwrap();
    let snap = test_char();
    let summary = build_daily_checklist(&data, &snap);
    assert_eq!(summary.total_activities, 7);

    for row in &summary.rows {
        let g = row
            .guide
            .as_ref()
            .unwrap_or_else(|| panic!("daily {} missing guide", row.activity_id));
        assert!(g.steps.len() >= 3);
        assert!(row.guide_npc_name.is_some());
        let nav = resolve_daily_auto_nav_target(&data, &row.activity_id)
            .expect("daily auto nav target");
        assert_eq!(nav.map_id, g.target_map_id);
        assert_eq!((nav.tile_x, nav.tile_y), (g.target_x, g.target_y));
        assert!(nav.npc_id.is_some());

        let act = build_daily_auto_nav_action(row).expect("daily auto nav UI action");
        assert!(matches!(act, DailyUiAction::AutoNavigateDaily { .. }));
    }

    // Newbie steps (incl. XianBond ch6_03/ch6_04 & ch7_00) & any of the 63 NPCs resolve clean auto-nav targets
    for sid in ["ch6_03_npc_bond_and_event", "ch6_04_npc_gift_and_party_invite", "ch7_00_daily_hub_and_auto_nav", "ch7_01_nine_heavens_tower"] {
        let step_nav = resolve_newbie_step_auto_nav_target(&data, sid)
            .unwrap_or_else(|| panic!("newbie step nav missing for {sid}"));
        assert_eq!(step_nav.map_id, "M01");
        assert!(step_nav.npc_id.is_some());
    }

    let npc_nav = resolve_npc_auto_nav_target(&data, "npc_m05_tide_knight").expect("npc nav");
    assert_eq!(npc_nav.map_id, "M05");
    assert!(matches!(npc_nav.arrival, AutoNavArrivalKind::OpenNpcBondModal { .. }));
}

#[test]
fn daily_hub_and_right_character_guide_render_cleanly_across_all_modes() {
    let data = GameData::load_embedded().unwrap();
    let snap = test_char();
    let ctx = egui::Context::default();
    let mut defs = egui::FontDefinitions::default();
    let prop = defs.families.get(&egui::FontFamily::Proportional).cloned().unwrap_or_default();
    defs.families.insert(egui::FontFamily::Name("numeric".into()), prop.clone());
    defs.families.insert(egui::FontFamily::Name("calligraphy".into()), prop);
    ctx.set_fonts(defs);
    let mut skin = UiSkinCache::new();

    // 1. Render upgraded Daily Hub across all 4 filters
    let mut open = true;
    let mut selected = Some("star_mansions".to_string());
    let mut outbound = Vec::new();
    let mut daily_actions = Vec::new();
    for mut filter in [
        DailyChecklistFilter::PendingOnly,
        DailyChecklistFilter::All,
        DailyChecklistFilter::SafeOnly,
        DailyChecklistFilter::PvpOnly,
    ] {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1280.0, 720.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            show_daily_checklist_window_ex(
                ui.ctx(),
                &mut open,
                &mut filter,
                &mut selected,
                Some("star_mansions"),
                (3, 10),
                &data,
                &snap,
                "M01",
                None,
                &mut skin,
                &mut outbound,
                &mut daily_actions,
            );
        });
        assert!(!out.shapes.is_empty(), "Daily Hub must paint shapes for filter {filter:?}");
        out.textures_delta.clear();
    }

    // 2. Right-side Character Guide renders daily guide even when newbie guide is Graduated or Skipped!
    for mode in [WireGuideMode::Active, WireGuideMode::Graduated, WireGuideMode::Skipped] {
        let mut guide_ui = GuideClientState::new();
        guide_ui.snapshot = Some(GuideProgressSnapshot {
            mode,
            current_step_id: if mode == WireGuideMode::Active {
                Some("ch1_01_world_hud".into())
            } else {
                None
            },
            completed_steps: vec![],
            claimed_steps: vec![],
            completed_count: 0,
            total_count: 28,
            replay_chapter_id: None,
            guide_schema_version: 1,
            passed_quizzes: vec![],
            graduated_at_ms: None,
        });
        if mode == WireGuideMode::Active {
            guide_ui.daily_tracker.active_tab = RightGuideTab::DailyGuide;
            guide_ui.daily_tracker.user_chose_tab = true;
        }
        let mut actions: Vec<GuideUiAction> = Vec::new();
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1280.0, 720.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            show_guide_tracker_card_with_daily(
                ui.ctx(),
                &mut guide_ui,
                &data,
                Some(&snap),
                (4, 10),
                None,
                &mut skin,
                false,
                &mut outbound,
                &mut actions,
            );
        });
        assert!(!out.shapes.is_empty(), "Right guide card must render in mode {mode:?}");
        out.textures_delta.clear();
    }
}

#[test]
fn clicking_right_character_guide_info_emits_auto_navigate_action() {
    let data = GameData::load_embedded().unwrap();
    let snap = test_char();
    let ctx = egui::Context::default();
    let mut defs = egui::FontDefinitions::default();
    let prop = defs.families.get(&egui::FontFamily::Proportional).cloned().unwrap_or_default();
    defs.families.insert(egui::FontFamily::Name("numeric".into()), prop.clone());
    defs.families.insert(egui::FontFamily::Name("calligraphy".into()), prop);
    ctx.set_fonts(defs);

    let mut skin = UiSkinCache::new();
    let mut guide_ui = GuideClientState::new();
    guide_ui.daily_tracker.active_tab = RightGuideTab::DailyGuide;
    guide_ui.daily_tracker.user_chose_tab = true;
    guide_ui.daily_tracker.pinned_activity_id = Some("star_mansions".to_string());
    let mut outbound = Vec::new();
    let mut actions = Vec::new();

    // Warmup 2 frames so egui::Area RIGHT_TOP anchor settles its final measured screen rect
    for _ in 0..2 {
        let raw_w = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1280.0, 720.0))),
            ..Default::default()
        };
        let mut out_w = ctx.run_ui(raw_w, |ui| {
            show_guide_tracker_card_with_daily(
                ui.ctx(),
                &mut guide_ui,
                &data,
                Some(&snap),
                (2, 10),
                None,
                &mut skin,
                false,
                &mut outbound,
                &mut actions,
            );
            game_client::ui::guide::rotate_guide_anchor_frame(ui.ctx());
        });
        out_w.textures_delta.clear();
    }

    // Frame 2+3: click inside the primary daily guidance info block on the right-side tracker
    let anchors = game_client::ui::guide::snapshot_ui_anchors(&ctx);
    let card_rect = anchors
        .get("guide.daily_nav_card")
        .expect("guide.daily_nav_card anchor must be registered");
    let click_pos = card_rect.center();
    for pressed in [true, false] {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1280.0, 720.0))),
            events: vec![
                egui::Event::PointerMoved(click_pos),
                egui::Event::PointerButton {
                    pos: click_pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            show_guide_tracker_card_with_daily(
                ui.ctx(),
                &mut guide_ui,
                &data,
                Some(&snap),
                (2, 10),
                None,
                &mut skin,
                false,
                &mut outbound,
                &mut actions,
            );
        });
        out.textures_delta.clear();
    }

    let nav = actions.iter().find_map(|a| match a {
        GuideUiAction::AutoNavigate(t) => Some(t),
        _ => None,
    });
    let nav = nav.expect("clicking right-side daily guide info must emit GuideUiAction::AutoNavigate");
    assert_eq!(nav.activity_id.as_deref(), Some("star_mansions"));
    assert_eq!(nav.map_id, "M01");
    assert_eq!((nav.tile_x, nav.tile_y), (29, 19));
    assert_eq!(nav.npc_id.as_deref(), Some("npc_m01_star_astrologer"));
}
