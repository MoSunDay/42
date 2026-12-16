//! Pure-Rust `egui 0.36` tests verifying XianGuide's graduation AI Coach win-probability curve
//! modal (`coach_modal.rs`) and 8-chapter × 28-step Handbook / Replay / Veteran-Skip modal
//! (`handbook_modal.rs`).

use std::path::Path;

use game_client::catalog::AssetCatalog;
use game_client::ui::egui_host::EguiHostState;
use game_client::ui::guide::{
    apply_guide_server_msg, build_confirmed_skip_msg, build_replay_chapter_msg,
    classify_step_status, coach_grade_style, compute_handbook_chapter_summaries,
    infer_review_chapter_for_turn, show_guide_coach_modal, show_guide_handbook_modal,
    GuideClientState,
};
use game_client::ui::ui_skin::UiSkinCache;
use game_data::GameData;
use shared_proto::{
    ClientMsg, GuideBattleCoachSummary, GuideClientMsg, GuideCoachTurnSummary,
    GuideProgressSnapshot, GuideServerMsg, ServerMsg, WireGuideDecisionGrade, WireGuideMode,
    WireGuideStepStatus,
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

fn sample_coach_report() -> GuideBattleCoachSummary {
    GuideBattleCoachSummary {
        battle_id: 880802,
        drill_id: "drill_graduation_5v5".into(),
        won: true,
        overall_accuracy_bps: 8450,
        blunder_count: 1,
        turns: vec![
            GuideCoachTurnSummary {
                turn: 1,
                win_prob_before_bps: 5000,
                win_prob_after_bps: 5900,
                regret_delta_bps: 0,
                grade: WireGuideDecisionGrade::Optimal,
                player_action_zh: "一速集火标记并破甲敌方主输出".into(),
                oracle_action_zh: "一速集火标记并破甲敌方主输出".into(),
                attribution_zh: "开局阵法速度先手压制，建立胜率优势。".into(),
            },
            GuideCoachTurnSummary {
                turn: 2,
                win_prob_before_bps: 5900,
                win_prob_after_bps: 6300,
                regret_delta_bps: -120,
                grade: WireGuideDecisionGrade::Good,
                player_action_zh: "配速灵兽喂解封丹稳住治疗".into(),
                oracle_action_zh: "配速灵兽解封并预留战意".into(),
                attribution_zh: "灵兽配速解封稳健，轻微战意节奏差。".into(),
            },
            GuideCoachTurnSummary {
                turn: 3,
                win_prob_before_bps: 6300,
                win_prob_after_bps: 5400,
                regret_delta_bps: -680,
                grade: WireGuideDecisionGrade::Mistake,
                player_action_zh: "同回合连续使用第 3 颗回血丹药".into(),
                oracle_action_zh: "开启太清净露瓶法器全体净化".into(),
                attribution_zh: "同回合第 3 药触发 -25% 抗药衰减且浪费药次。".into(),
            },
            GuideCoachTurnSummary {
                turn: 4,
                win_prob_before_bps: 5400,
                win_prob_after_bps: 4300,
                regret_delta_bps: -1450,
                grade: WireGuideDecisionGrade::Blunder,
                player_action_zh: "普攻前排肉盾宠".into(),
                oracle_action_zh: "全队集火标记收割敌方残血核心".into(),
                attribution_zh: "未响应集火标记导致敌方主输出复活反打。".into(),
            },
            GuideCoachTurnSummary {
                turn: 5,
                win_prob_before_bps: 4300,
                win_prob_after_bps: 9800,
                regret_delta_bps: 0,
                grade: WireGuideDecisionGrade::Optimal,
                player_action_zh: "满战意两仪玄光镜减伤后爆发终结".into(),
                oracle_action_zh: "满战意两仪玄光镜减伤后爆发终结".into(),
                attribution_zh: "精准把握战意法器窗口，一举锁定 5v5 毕业胜局！".into(),
            },
        ],
        summary_zh: "整体节奏优异！注意规避同回合连续堆药与漏跟集火标记即可稳胜高阶帮战。".into(),
    }
}

#[test]
fn graduation_coach_modal_renders_curve_all_four_grades_and_infers_review_chapters() {
    let mut host = load_cjk_host();
    let catalog = AssetCatalog::load_embedded().unwrap();
    let mut skin = UiSkinCache::new();
    let mut outbound = Vec::new();
    let mut guide_ui = GuideClientState::new();

    let report = sample_coach_report();
    assert_eq!(infer_review_chapter_for_turn(&report.turns[1]).0, "ch4");
    assert_eq!(infer_review_chapter_for_turn(&report.turns[2]).0, "ch5");
    assert_eq!(infer_review_chapter_for_turn(&report.turns[3]).0, "ch6");
    for g in [
        WireGuideDecisionGrade::Optimal,
        WireGuideDecisionGrade::Good,
        WireGuideDecisionGrade::Mistake,
        WireGuideDecisionGrade::Blunder,
    ] {
        assert!(!coach_grade_style(g).1.is_empty());
    }

    apply_guide_server_msg(
        &mut guide_ui,
        &ServerMsg::Guide(GuideServerMsg::GuideCoachReport(report)),
    );
    assert!(guide_ui.coach_modal_open, "receiving coach report must auto-open coach modal");

    for turn_idx in 0..5 {
        guide_ui.selected_coach_turn_idx = turn_idx;
        let mut drawn = false;
        let mut out = host.run_frame(1280, 720, 1.0 + turn_idx as f64 * 0.1, |ui, _, _| {
            drawn = show_guide_coach_modal(
                ui.ctx(),
                &mut guide_ui,
                Some(&catalog),
                &mut skin,
                &mut outbound,
            );
        });
        assert!(drawn && !out.shapes.is_empty(), "coach modal must render for turn {turn_idx}");
        out.textures_delta.clear();
    }
}

#[test]
fn handbook_modal_covers_all_8_chapters_31_steps_replay_and_two_step_veteran_skip() {
    let mut host = load_cjk_host();
    let data = GameData::load_embedded().unwrap();
    let catalog = AssetCatalog::load_embedded().unwrap();
    let mut skin = UiSkinCache::new();
    let mut outbound = Vec::new();
    let mut guide_ui = GuideClientState::new();

    let snap = GuideProgressSnapshot {
        guide_schema_version: 1,
        mode: WireGuideMode::Active,
        current_step_id: Some("ch2_02_learn_life_skill".into()),
        replay_chapter_id: None,
        completed_steps: vec![
            "ch1_01_world_hud".into(),
            "ch1_02_select_sect".into(),
            "ch1_03_allocate_talents".into(),
            "ch1_04_first_spar".into(),
            "ch2_01_vigor_loop".into(),
        ],
        claimed_steps: vec![
            "ch1_01_world_hud".into(),
            "ch1_02_select_sect".into(),
            "ch1_03_allocate_talents".into(),
            "ch1_04_first_spar".into(),
        ],
        passed_quizzes: vec![],
        completed_count: 5,
        total_count: 31,
        graduated_at_ms: None,
    };

    let chapters = compute_handbook_chapter_summaries(&data, &snap);
    assert_eq!(chapters.len(), 8);
    assert_eq!(chapters.iter().map(|c| c.total_steps).sum::<usize>(), 31);
    assert!(chapters[0].is_completed);
    assert_eq!((chapters[1].completed_steps, chapters[1].total_steps), (1, 4));

    let step_by_id = |id: &str| data.newbie_guide.steps.iter().find(|s| s.id == id).unwrap();
    assert_eq!(classify_step_status(step_by_id("ch1_01_world_hud"), &snap), WireGuideStepStatus::Claimed);
    assert_eq!(classify_step_status(step_by_id("ch2_01_vigor_loop"), &snap), WireGuideStepStatus::CompletedUnclaimed);
    assert_eq!(classify_step_status(step_by_id("ch2_02_learn_life_skill"), &snap), WireGuideStepStatus::Unlocked);
    assert_eq!(classify_step_status(step_by_id("ch8_02_graduation_trial"), &snap), WireGuideStepStatus::Locked);

    assert_eq!(
        build_replay_chapter_msg("ch1"),
        ClientMsg::Guide(GuideClientMsg::ReplayGuideChapter {
            chapter_id: "ch1".into(),
        })
    );
    assert_eq!(
        build_confirmed_skip_msg(),
        ClientMsg::Guide(GuideClientMsg::SkipNewbieGuide { confirmed: true })
    );

    apply_guide_server_msg(
        &mut guide_ui,
        &ServerMsg::Guide(GuideServerMsg::GuideStateSync(snap)),
    );
    guide_ui.handbook_open = true;

    for (chap_idx, armed) in [(0usize, false), (1, true), (7, false)] {
        guide_ui.selected_handbook_chapter_idx = chap_idx;
        guide_ui.skip_confirm_armed = armed;
        let mut drawn = false;
        let mut out = host.run_frame(1280, 720, 2.0 + chap_idx as f64 * 0.1, |ui, _, _| {
            drawn = show_guide_handbook_modal(
                ui.ctx(),
                &mut guide_ui,
                &data,
                Some(&catalog),
                &mut skin,
                &mut outbound,
            );
        });
        assert!(drawn && !out.shapes.is_empty(), "handbook must render cleanly for ch idx {chap_idx}");
        out.textures_delta.clear();
    }
}
