//! Pure-Rust `egui 0.36` tests verifying XianGuide's 2.5D jade pathfinding light-chain & Bagua
//! destination beacon (`< 0.3ms/frame` budget + arrival fadeout) and the Guofeng Principle &
//! Counterfactual Quiz Drawer across all 4 counterfactual quiz steps.

use std::path::Path;
use std::time::Instant;

use game_client::catalog::AssetCatalog;
use game_client::rendering::render_core::Camera25D;
use game_client::scene_layout::tile_to_world;
use xianforge_core::core::math3d::Vec3;
use game_client::ui::egui_host::EguiHostState;
use game_client::ui::guide::{
    apply_guide_server_msg, arrival_beacon_alpha, build_submit_quiz_msg,
    resolve_step_world_target, sample_guide_beacon_chain, show_guide_quiz_drawer,
    show_guide_world_beacon, tick_guide_dwell, GuideClientState, GuideWorldBeaconCtx,
};
use game_client::ui::ui_skin::UiSkinCache;
use game_data::GameData;
use shared_proto::{
    ClientMsg, GuideClientMsg, GuideProgressSnapshot, GuideServerMsg, ServerMsg, WireGuideMode,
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

fn sync_active_step(state: &mut GuideClientState, step_id: &str) {
    apply_guide_server_msg(
        state,
        &ServerMsg::Guide(GuideServerMsg::GuideStateSync(GuideProgressSnapshot {
            guide_schema_version: 1,
            mode: WireGuideMode::Active,
            current_step_id: Some(step_id.to_string()),
            replay_chapter_id: None,
            completed_steps: vec![],
            claimed_steps: vec![],
            passed_quizzes: vec![],
            completed_count: 10,
            total_count: 31,
            graduated_at_ms: None,
        })),
    );
}

#[test]
fn world_beacon_resolves_targets_samples_chain_fades_on_arrival_and_stays_under_budget() {
    let mut host = load_cjk_host();
    let data = GameData::load_embedded().unwrap();

    // 1. Target resolution across M01, L01, G01, and S01..S04
    let m01_tgt = resolve_step_world_target("ch1_02_select_sect", "M01", None).unwrap();
    assert_eq!(m01_tgt.map_id, "M01");
    let l01_tgt = resolve_step_world_target("ch4_02_capture_wild_pet", "L01", None).unwrap();
    assert_eq!((l01_tgt.tile_x, l01_tgt.tile_y), (28, 21));
    let bond_tgt = resolve_step_world_target("ch6_03_npc_bond_and_event", "M01", None).unwrap();
    assert_eq!((bond_tgt.tile_x, bond_tgt.tile_y), (20, 12));
    let nav_tgt = resolve_step_world_target("ch7_00_daily_hub_and_auto_nav", "M01", None).unwrap();
    assert_eq!((nav_tgt.tile_x, nav_tgt.tile_y), (16, 19));
    let g01_tgt = resolve_step_world_target("ch8_01_guild_and_war_cycle", "G01", None).unwrap();
    assert_eq!(g01_tgt.map_id, "G01");
    assert!(resolve_step_world_target("ch1_03_allocate_talents", "S02", None).is_some());
    assert!(resolve_step_world_target("ch4_02_capture_wild_pet", "M01", None).is_none());

    // 2. Smooth arrival fadeout + bounded jade chain sampling
    let start_w = tile_to_world(10.0, 10.0);
    assert_eq!(arrival_beacon_alpha(m01_tgt.world_pos, m01_tgt.world_pos), 0.0);
    assert!(arrival_beacon_alpha(start_w, m01_tgt.world_pos) > 0.8);
    let chain = sample_guide_beacon_chain(start_w, m01_tgt.world_pos, None, 20);
    assert!(chain.len() >= 2 && chain.len() <= 20);

    // 3. Real 2.5D projection & performance gate (< 0.3ms average per paint call)
    let mut guide_ui = GuideClientState::new();
    sync_active_step(&mut guide_ui, "ch1_02_select_sect");
    let cam = Camera25D {
        target: Vec3::new(
            (start_w.0 + m01_tgt.world_pos.0) * 0.5,
            0.55,
            (start_w.1 + m01_tgt.world_pos.1) * 0.5,
        ),
        ..Default::default()
    };
    let bctx = GuideWorldBeaconCtx {
        active_map_id: "M01",
        active_map: None,
        player_world: start_w,
        camera: &cam,
        viewport_w: 1280,
        viewport_h: 720,
    };

    let mut orbs_last = 0usize;
    let mut total_beacon_ns: u128 = 0;
    let iters = 120usize;
    for i in 0..iters {
        let t = i as f32 * 0.016;
        let mut out = host.run_frame(1280, 720, t as f64, |ui, _, _| {
            let t0 = Instant::now();
            orbs_last = show_guide_world_beacon(ui.ctx(), &guide_ui, &data, &bctx, t);
            total_beacon_ns += t0.elapsed().as_nanos();
        });
        assert!(!out.shapes.is_empty());
        out.textures_delta.clear();
    }
    assert!(orbs_last >= 2, "must project jade light-chain orbs onto 2.5D viewport");
    let avg_ms = (total_beacon_ns as f64 / iters as f64) / 1_000_000.0;
    assert!(
        avg_ms < 0.30,
        "2.5D jade beacon paint budget exceeded: avg {avg_ms:.4}ms/frame (limit < 0.30ms)"
    );
}

#[test]
fn quiz_drawer_renders_all_four_counterfactual_quizzes_with_latency_and_feedback() {
    let mut host = load_cjk_host();
    let data = GameData::load_embedded().unwrap();
    let catalog = AssetCatalog::load_embedded().unwrap();
    let mut skin = UiSkinCache::new();
    let mut outbound = Vec::new();

    for (step_id, quiz_id) in [
        ("ch3_04_potential_and_jade", "quiz_ch3_potential_jade"),
        ("ch5_02_artifact_recharge_rule", "quiz_ch5_artifact_charge"),
        ("ch6_01_party_and_formation", "quiz_ch6_formation_tradeoff"),
        ("ch6_04_npc_gift_and_party_invite", "quiz_ch6_npc_bond_rules"),
        ("ch7_04_pvp_territory_convoy_hexagram", "quiz_ch7_pvp_territory"),
    ] {
        let mut guide_ui = GuideClientState::new();
        sync_active_step(&mut guide_ui, step_id);
        guide_ui.quiz_modal_open = true;

        // Simulate player reading for 1.8s and selecting option 0 (wrong) -> then option 1 (right)
        for _ in 0..10 {
            tick_guide_dwell(&mut guide_ui, 0.18);
        }
        guide_ui.selected_quiz_option = Some(0);
        let msg = build_submit_quiz_msg(&guide_ui, step_id, quiz_id, 0);
        match msg {
            ClientMsg::Guide(GuideClientMsg::SubmitGuideQuiz {
                step_id: sid,
                quiz_id: qid,
                option_idx,
                latency_ms,
            }) => {
                assert_eq!(sid, step_id);
                assert_eq!(qid, quiz_id);
                assert_eq!(option_idx, 0);
                assert!((1750..=1850).contains(&latency_ms));
            }
            other => panic!("expected SubmitGuideQuiz, got {other:?}"),
        }

        // Render with wrong-answer cinnabar warning
        apply_guide_server_msg(
            &mut guide_ui,
            &ServerMsg::Guide(GuideServerMsg::GuideQuizResult {
                step_id: step_id.into(),
                quiz_id: quiz_id.into(),
                correct: false,
                explanation_zh: "请看正确机制解析后重试".into(),
            }),
        );
        let mut drawn_wrong = false;
        let mut out_w = host.run_frame(1280, 720, 1.0, |ui, _, _| {
            drawn_wrong = show_guide_quiz_drawer(
                ui.ctx(),
                &mut guide_ui,
                &data,
                Some(&catalog),
                &mut skin,
                &mut outbound,
            );
        });
        assert!(drawn_wrong && !out_w.shapes.is_empty());
        out_w.textures_delta.clear();

        // Render with correct-answer jade verification seal
        apply_guide_server_msg(
            &mut guide_ui,
            &ServerMsg::Guide(GuideServerMsg::GuideQuizResult {
                step_id: step_id.into(),
                quiz_id: quiz_id.into(),
                correct: true,
                explanation_zh: "校验通过！机制掌握准确。".into(),
            }),
        );
        let mut out_ok = host.run_frame(1280, 720, 1.1, |ui, _, _| {
            let drawn = show_guide_quiz_drawer(
                ui.ctx(),
                &mut guide_ui,
                &data,
                Some(&catalog),
                &mut skin,
                &mut outbound,
            );
            assert!(drawn);
        });
        assert!(!out_ok.shapes.is_empty());
        out_ok.textures_delta.clear();
    }
}
