//! Pure-Rust `egui 0.36` tests for XianGuide client state, non-blocking "青莲引路" tracker card,
//! dwell/hint telemetry reporting, quick-jump routing, and removal of duplicate `ui_sect_hall` banner.

use std::path::Path;

use game_client::catalog::AssetCatalog;
use game_client::ui::egui_host::EguiHostState;
use game_client::ui::guide::{
    apply_guide_server_msg, build_ack_tip_msg, resolve_principle_card, resolve_quick_jump_action,
    show_guide_tracker_card, tick_guide_dwell, GuideClientState, GuideUiAction,
};
use game_client::ui::ui_sect_hall::{show_sect_hall_ui_with_catalog, SectHallUiState};
use game_client::ui::ui_skin::UiSkinCache;
use game_data::{ClassId, GameData};
use shared_proto::{
    CharSnapshot, ClientMsg, CombatStats, GuideClientMsg, GuideProgressSnapshot, GuideServerMsg,
    HeroAppearance, ServerMsg, WireGuideMode,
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

fn sample_wanderer_snap() -> CharSnapshot {
    CharSnapshot {
        char_id: 4201,
        name: "素衣散修".into(),
        class_id: ClassId::Tianjian,
        sect_chosen: false,
        hero_asset_id: "hero_plain".into(),
        appearance: HeroAppearance::default(),
        unlocked_skills: vec![],
        skill_points_total: 6,
        talents: vec![],
        stats: CombatStats {
            hp: 1800,
            mp: 600,
            patk: 260,
            pdef: 150,
            matk: 220,
            mdef: 150,
            spd: 140,
            crit_pct: 5,
            seal_hit_pct: 0,
            seal_resist_pct: 0,
            heal_pct: 0,
        },
        map_id: "M01".into(),
        pos_x: 10,
        pos_y: 10,
        silver: 100_000,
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

fn active_guide_snapshot(step_id: &str, completed: Vec<&str>, claimed: Vec<&str>) -> GuideProgressSnapshot {
    GuideProgressSnapshot {
        guide_schema_version: 1,
        mode: WireGuideMode::Active,
        current_step_id: Some(step_id.to_string()),
        replay_chapter_id: None,
        completed_steps: completed.into_iter().map(str::to_string).collect(),
        claimed_steps: claimed.into_iter().map(str::to_string).collect(),
        passed_quizzes: vec![],
        completed_count: 1,
        total_count: 31,
        graduated_at_ms: None,
    }
}

#[test]
fn xianguide_tracker_replaces_isolated_sect_banner_and_tracks_dwell_and_hint() {
    let mut host = load_cjk_host();
    let data = GameData::load_embedded().unwrap();
    let catalog = AssetCatalog::load_embedded().unwrap();
    let mut skin = UiSkinCache::new();

    let mut guide_ui = GuideClientState::new();
    let snap = active_guide_snapshot("ch1_02_select_sect", vec!["ch1_01_world_hud"], vec!["ch1_01_world_hud"]);
    apply_guide_server_msg(&mut guide_ui, &ServerMsg::Guide(GuideServerMsg::GuideStateSync(snap)));

    // Accumulate dwell time across 10 frames (1.6s) and open principle hint
    for _ in 0..10 {
        tick_guide_dwell(&mut guide_ui, 0.16);
    }
    guide_ui.principle_drawer_open = true;
    guide_ui.hint_opened_for_step = true;

    let ack = build_ack_tip_msg(&guide_ui, "ch1_02_select_sect");
    match ack {
        ClientMsg::Guide(GuideClientMsg::AckTutorialTip {
            step_id,
            dwell_ms,
            hint_opened,
        }) => {
            assert_eq!(step_id, "ch1_02_select_sect");
            assert!((1550..=1650).contains(&dwell_ms), "expected ~1600ms dwell, got {dwell_ms}");
            assert!(hint_opened);
        }
        other => panic!("expected AckTutorialTip, got {other:?}"),
    }

    // Delegated `ui_sect_hall` emits ZERO duplicate standalone banner shapes when modal is closed
    let char_snap = sample_wanderer_snap();
    let mut sect_ui = SectHallUiState {
        delegated_to_xianguide: true,
        ..SectHallUiState::default()
    };
    let mut outbound = Vec::new();
    let mut actions = Vec::new();

    let mut out_sect_only = host.run_frame(1280, 720, 1.0, |ui, _, _| {
        show_sect_hall_ui_with_catalog(
            ui.ctx(),
            &mut sect_ui,
            Some(&catalog),
            &mut skin,
            Some(&char_snap),
            &data,
            false,
            &mut outbound,
        );
    });
    assert!(
        out_sect_only.shapes.is_empty(),
        "delegated ui_sect_hall must not render duplicate standalone banner"
    );
    out_sect_only.textures_delta.clear();

    // Active "青莲引路" tracker renders cleanly in world mode, collapsed mode, and battle-compact mode
    for (collapsed, in_battle) in [(false, false), (true, false), (false, true)] {
        guide_ui.collapsed = collapsed;
        let mut out = host.run_frame(1280, 720, 1.1, |ui, _, _| {
            show_guide_tracker_card(
                ui.ctx(),
                &mut guide_ui,
                &data,
                Some(&catalog),
                &mut skin,
                in_battle,
                &mut outbound,
                &mut actions,
            );
        });
        assert!(!out.shapes.is_empty(), "tracker must render for collapsed={collapsed}, in_battle={in_battle}");
        out.textures_delta.clear();
    }
}

#[test]
fn quick_jump_routing_and_principle_cards_cover_all_eight_chapters() {
    let data = GameData::load_embedded().unwrap();

    // Verify all 28 steps have a grounded principle card AND a concrete quick-jump action
    for step in &data.newbie_guide.steps {
        assert!(
            resolve_principle_card(&data, &step.id).is_some(),
            "every guide step must have a grounded principle card: missing {}",
            step.id
        );
        assert!(
            resolve_quick_jump_action(step).is_some(),
            "every guide step must resolve a concrete quick-jump action: missing {}",
            step.id
        );
    }

    let step_by_id = |id: &str| data.newbie_guide.steps.iter().find(|s| s.id == id).unwrap();
    // Verify semantic quick-jump actions across key chapters
    assert_eq!(
        resolve_quick_jump_action(step_by_id("ch1_02_select_sect")),
        Some(GuideUiAction::OpenSectHallModal)
    );
    assert_eq!(
        resolve_quick_jump_action(step_by_id("ch3_01_craft_and_identify")),
        Some(GuideUiAction::OpenPanel("growth:forge".into()))
    );
    assert_eq!(
        resolve_quick_jump_action(step_by_id("ch4_01_enter_pet_realm")),
        Some(GuideUiAction::TeleportMap("L01".into()))
    );
    assert_eq!(
        resolve_quick_jump_action(step_by_id("ch5_03_medicine_resistance_drill")),
        Some(GuideUiAction::StartDrill("drill_artifact_med".into()))
    );
    assert_eq!(
        resolve_quick_jump_action(step_by_id("ch3_04_potential_and_jade")),
        Some(GuideUiAction::OpenQuizDrawer("ch3_04_potential_and_jade".into()))
    );
    assert_eq!(
        resolve_quick_jump_action(step_by_id("ch6_03_npc_bond_and_event")),
        Some(GuideUiAction::OpenNpcRoster)
    );
    assert_eq!(
        resolve_quick_jump_action(step_by_id("ch6_04_npc_gift_and_party_invite")),
        Some(GuideUiAction::OpenNpcRoster)
    );
    assert_eq!(
        resolve_quick_jump_action(step_by_id("ch7_00_daily_hub_and_auto_nav")),
        Some(GuideUiAction::OpenDailyChecklist)
    );
    assert_eq!(data.newbie_guide.steps.len(), 31);
}

#[test]
fn optional_banner_skipped_and_graduated_modes_render_cleanly() {
    let mut host = load_cjk_host();
    let data = GameData::load_embedded().unwrap();
    let catalog = AssetCatalog::load_embedded().unwrap();
    let mut skin = UiSkinCache::new();
    let mut guide_ui = GuideClientState::new();
    let mut outbound = Vec::new();
    let mut actions = Vec::new();

    for mode in [
        WireGuideMode::OptionalBanner,
        WireGuideMode::Skipped,
        WireGuideMode::Graduated,
    ] {
        let snap = GuideProgressSnapshot {
            guide_schema_version: 1,
            mode,
            current_step_id: None,
            replay_chapter_id: None,
            completed_steps: vec![],
            claimed_steps: vec![],
            passed_quizzes: vec![],
            completed_count: if mode == WireGuideMode::Graduated { 31 } else { 5 },
            total_count: 31,
            graduated_at_ms: (mode == WireGuideMode::Graduated).then_some(1_700_000_000_000),
        };
        apply_guide_server_msg(&mut guide_ui, &ServerMsg::Guide(GuideServerMsg::GuideStateSync(snap)));
        let mut out = host.run_frame(1280, 720, 1.2, |ui, _, _| {
            show_guide_tracker_card(
                ui.ctx(),
                &mut guide_ui,
                &data,
                Some(&catalog),
                &mut skin,
                false,
                &mut outbound,
                &mut actions,
            );
        });
        assert!(!out.shapes.is_empty(), "mode {mode:?} must render non-empty egui shapes");
        out.textures_delta.clear();
    }
}
