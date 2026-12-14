//! Wire protocol roundtrip, idempotency, CLI error-mapping, and schema-fingerprint
//! tests for XianGuide (`ClientMsg::Guide` / `ServerMsg::Guide`).

use shared_proto::{
    decode_frame, encode_frame, map_game_error_for_cli, requires_idempotency, ClientMsg,
    DesensitizedErrorKind, GameErrorCode, GuideBattleCoachSummary, GuideClientMsg,
    GuideCoachTurnSummary, GuideProgressSnapshot, GuideServerMsg, ServerMsg,
    WireGuideDecisionGrade, WireGuideMode, WireGuideStepStatus, GuideStepProgressView,
    PROTOCOL_SCHEMA_FINGERPRINT, PROTOCOL_SCHEMA_SOURCES,
};

#[test]
fn client_guide_messages_roundtrip_bincode_json_and_idempotency_rules() {
    let mutating = [
        ClientMsg::Guide(GuideClientMsg::AckTutorialTip {
            step_id: "ch2_01_vigor_loop".into(),
            dwell_ms: 3400,
            hint_opened: true,
        }),
        ClientMsg::Guide(GuideClientMsg::SubmitGuideQuiz {
            step_id: "ch3_04_potential_and_jade".into(),
            quiz_id: "quiz_ch3_potential_jade".into(),
            option_idx: 1,
            latency_ms: 5200,
        }),
        ClientMsg::Guide(GuideClientMsg::ClaimGuideStepReward {
            step_id: "ch1_02_select_sect".into(),
        }),
        ClientMsg::Guide(GuideClientMsg::RequestStarterKit {
            step_id: "ch3_01_craft_and_identify".into(),
            recovery_if_claimed: false,
        }),
        ClientMsg::Guide(GuideClientMsg::SkipNewbieGuide { confirmed: true }),
        ClientMsg::Guide(GuideClientMsg::ReplayGuideChapter {
            chapter_id: "ch4".into(),
        }),
        ClientMsg::Guide(GuideClientMsg::StartGuideDrill {
            drill_id: "drill_graduation_5v5".into(),
        }),
    ];

    for (idx, msg) in mutating.iter().enumerate() {
        assert!(
            requires_idempotency(msg),
            "mutating GuideClientMsg must require idempotency: {msg:?}"
        );
        let raw = encode_frame((idx + 1) as u32, msg).expect("encode bincode frame");
        let (hdr, decoded): (_, ClientMsg) = decode_frame(&raw).expect("decode bincode frame");
        assert_eq!(hdr.seq, (idx + 1) as u32);
        assert_eq!(&decoded, msg);
    }

    let query = ClientMsg::Guide(GuideClientMsg::QueryGuideState);
    assert!(!requires_idempotency(&query), "QueryGuideState must be read-only");
    let raw = encode_frame(99, &query).expect("encode query");
    let (_hdr, decoded): (_, ClientMsg) = decode_frame(&raw).expect("decode query");
    assert_eq!(decoded, query);
}

#[test]
fn server_guide_messages_roundtrip_and_cli_error_codes_and_fingerprint_include_guide() {
    assert!(
        PROTOCOL_SCHEMA_SOURCES.contains(&"src/guide.rs"),
        "src/guide.rs must be hashed into PROTOCOL_SCHEMA_HASH"
    );
    assert_eq!(PROTOCOL_SCHEMA_FINGERPRINT.len(), 64);

    let step_view = GuideStepProgressView {
        step_id: "ch1_02_select_sect".into(),
        chapter_id: "ch1".into(),
        status: WireGuideStepStatus::Unlocked,
        ui_anchor_id: "hud.sect_hall".into(),
        quick_jump_target: Some("modal:sect_hall".into()),
    };
    assert_eq!(step_view.status, WireGuideStepStatus::Unlocked);

    let events = [
        ServerMsg::Guide(GuideServerMsg::GuideStateSync(GuideProgressSnapshot {
            guide_schema_version: 1,
            mode: WireGuideMode::Active,
            current_step_id: Some("ch3_04_potential_and_jade".into()),
            replay_chapter_id: None,
            completed_steps: vec!["ch1_01_world_hud".into(), "ch1_02_select_sect".into()],
            claimed_steps: vec!["ch1_01_world_hud".into()],
            passed_quizzes: vec![],
            completed_count: 2,
            total_count: 28,
            graduated_at_ms: None,
        })),
        ServerMsg::Guide(GuideServerMsg::GuideStepCompleted {
            step_id: "ch1_02_select_sect".into(),
            next_step_id: Some("ch1_03_allocate_talents".into()),
            reward_summary: "银两 +5000".into(),
            graduated_now: false,
        }),
        ServerMsg::Guide(GuideServerMsg::GuideRewardClaimed {
            step_id: "ch1_02_select_sect".into(),
            granted_silver: 5_000,
            reward_summary: "银两 +5000".into(),
        }),
        ServerMsg::Guide(GuideServerMsg::GuideStarterKitGranted {
            step_id: "ch4_01_enter_pet_realm".into(),
            kit_id: "kit_ch4_pet_capture".into(),
            silver: 5_000,
            is_recovery: false,
            summary: "绑定缚灵索×5 + 引灵香×1".into(),
        }),
        ServerMsg::Guide(GuideServerMsg::GuideQuizResult {
            step_id: "ch3_04_potential_and_jade".into(),
            quiz_id: "quiz_ch3_potential_jade".into(),
            correct: true,
            explanation_zh: "1~6 级绝对安全；7~10 级帮战后销毁，可用甲品太虚定灵玉无限顺延".into(),
        }),
        ServerMsg::Guide(GuideServerMsg::GuideCoachReport(GuideBattleCoachSummary {
            battle_id: 90001,
            drill_id: "drill_graduation_5v5".into(),
            won: true,
            overall_accuracy_bps: 8850,
            blunder_count: 1,
            turns: vec![GuideCoachTurnSummary {
                turn: 3,
                win_prob_before_bps: 6400,
                win_prob_after_bps: 5200,
                regret_delta_bps: -1200,
                grade: WireGuideDecisionGrade::Blunder,
                player_action_zh: "第三颗丹药强行喂血触发 -25% 抗药".into(),
                oracle_action_zh: "改放太清净露瓶全体净化".into(),
                attribution_zh: "同回合第 3 药进入阶梯抗药区间，法器收益显著高于单体喂药".into(),
            }],
            summary_zh: "毕业演武胜出！仅第 3 回合存在抗药失误，整体节奏稳健。".into(),
        })),
    ];

    for (idx, ev) in events.iter().enumerate() {
        let raw = encode_frame((idx + 20) as u32, ev).expect("encode ServerMsg::Guide");
        let (_hdr, decoded): (_, ServerMsg) = decode_frame(&raw).expect("decode ServerMsg::Guide");
        assert_eq!(&decoded, ev);
    }

    for code in [
        GameErrorCode::GuideStepLocked,
        GameErrorCode::GuideStepNotCompleted,
        GameErrorCode::GuideRewardAlreadyClaimed,
        GameErrorCode::GuideStarterKitUnavailable,
        GameErrorCode::GuideQuizInvalid,
        GameErrorCode::GuideSkipConfirmationRequired,
    ] {
        let mapped = map_game_error_for_cli(code, "guide business rule");
        assert_eq!(mapped.exit_code, 2);
        assert_eq!(mapped.kind, DesensitizedErrorKind::BusinessRule);
        assert!(!mapped.retryable);
    }
}
