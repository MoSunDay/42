//! AI training telemetry anonymization, PII redline, regret DPO pairing,
//! and DynaReason rule-KB / SFT compilation tests for `crates/xianguide`.

use serde_json::json;
use xianguide::telemetry::{
    anon_player_id, assign_split_bucket, build_dpo_pair_if_regretful, build_macro_decision_step,
    classify_regret_grade, compile_quiz_samples_from_spec, compile_rule_cards_from_spec,
    contains_forbidden_pii, CombatDecisionGrade, DataSourceKind, MacroStepInput,
};
use xianguide::{
    CompletionPredicate, GuideChapterSpec, GuideError, GuideSpec, GuideStepSpec,
    KnowledgeTripleSpec, QuizCardSpec,
};

fn minimal_spec_with_kb() -> GuideSpec {
    GuideSpec {
        schema_version: 1,
        chapters: vec![GuideChapterSpec {
            id: "ch3".into(),
            order: 3,
            title: "神兵百炼".into(),
            summary_zh: "装备与潜能".into(),
        }],
        starter_kits: vec![],
        steps: vec![GuideStepSpec {
            id: "ch3_04_potential_jade".into(),
            chapter_id: "ch3".into(),
            order: 4,
            prereq_step_ids: vec![],
            title: "宝石潜能与太虚定灵玉".into(),
            objective_zh: "理解安全宝石与潜能销毁红线".into(),
            why_it_matters_zh: "1~6 级宝石绝对安全；7~10 级潜能装帮战后销毁，可用太虚定灵玉顺延".into(),
            ui_anchor_id: "growth.gems".into(),
            quick_jump_target: Some("growth.gems".into()),
            predicates: vec![CompletionPredicate::QuizPassed {
                quiz_id: "quiz_potential_jade".into(),
            }],
            starter_kit_id: None,
            reward_silver: 0,
            reward_items: vec![],
            quiz_card: Some(QuizCardSpec {
                quiz_id: "quiz_potential_jade".into(),
                question_zh: "宝石升至 7 级后帮战结算如何处理？".into(),
                counterfactual_prompt_zh: "若对其使用甲品太虚定灵玉呢？".into(),
                options_zh: vec![
                    "永久保留".into(),
                    "帮战后销毁；使用太虚定灵玉可无限顺延".into(),
                ],
                correct_option_idx: 1,
                explanation_zh: "太虚定灵玉可将潜能销毁顺延至下次世界帮战结束".into(),
                canonical_cli_action: Some("xianmeng-cli jade extend --equip-id <id>".into()),
            }),
            ai_knowledge_triples: vec![
                KnowledgeTripleSpec {
                    rule_id: "rule_gem_safe_cap".into(),
                    domain: "equipment".into(),
                    subject: "gem_level_1_to_6".into(),
                    relation: "persistence".into(),
                    object: "permanent_safe".into(),
                    condition_expr: Some("gem_level <= 6".into()),
                    numeric_bound: Some("safe_max == 6".into()),
                },
                KnowledgeTripleSpec {
                    rule_id: "rule_gem_potential_destroy".into(),
                    domain: "equipment".into(),
                    subject: "gem_level_7_to_10".into(),
                    relation: "triggers_after_guild_war".into(),
                    object: "destroyed_unless_taixu_jade".into(),
                    condition_expr: Some("gem_level >= 7".into()),
                    numeric_bound: Some("bonus_pct in [12, 50]".into()),
                },
            ],
            referenced_map_ids: vec![],
            referenced_class_ids: vec![],
            referenced_activity_ids: vec![],
            referenced_artifact_ids: vec![],
            referenced_enlightenment_schools: vec![],
            referenced_formation_effects: vec![],
                referenced_npc_ids: vec![],
        }],
    }
}

#[test]
fn telemetry_anonymization_pii_guard_dpo_and_dynareason_compilation() {
    let spec = minimal_spec_with_kb();
    let anon_a = anon_player_id("unit-test-salt", 42);
    let anon_b = anon_player_id("unit-test-salt", 42);
    assert_eq!(anon_a, anon_b);
    assert_eq!(anon_a.len(), 64);
    assert_eq!(assign_split_bucket(&anon_a), assign_split_bucket(&anon_b));

    let clean_step = build_macro_decision_step(MacroStepInput {
        game_data_sha256: "sha-v1".into(),
        anon_player_id: anon_a.clone(),
        source_kind: DataSourceKind::HumanOrganic,
        guide_step_id: "ch3_04_potential_jade".into(),
        obs_snapshot: json!({"silver": 100000, "sect_chosen": true}),
        legal_action_space: vec!["opt_0".into(), "opt_1".into()],
        chosen_action: json!({"option_idx": 1}),
        decision_latency_ms: 4200,
        hint_opened: true,
        post_obs_delta: json!({"quiz_passed": true}),
        shaped_reward: 1.0,
        timestamp_ms: 10_000,
    })
    .expect("clean macro step");
    assert_eq!(clean_step.guide_step_id, "ch3_04_potential_jade");

    assert!(contains_forbidden_pii("{\"session_token\":\"tok\"}"));
    let bad_step = build_macro_decision_step(MacroStepInput {
        game_data_sha256: "sha-v1".into(),
        anon_player_id: anon_a,
        source_kind: DataSourceKind::HumanOrganic,
        guide_step_id: "ch3_04_potential_jade".into(),
        obs_snapshot: json!({"password": "leaked"}),
        legal_action_space: vec![],
        chosen_action: json!({}),
        decision_latency_ms: 100,
        hint_opened: false,
        post_obs_delta: json!({}),
        shaped_reward: 0.0,
        timestamp_ms: 10_000,
    });
    assert!(matches!(bad_step, Err(GuideError::TelemetryInvariant(_))));

    assert_eq!(classify_regret_grade(-0.5), CombatDecisionGrade::Optimal);
    assert_eq!(classify_regret_grade(-2.5), CombatDecisionGrade::Good);
    assert_eq!(classify_regret_grade(-5.0), CombatDecisionGrade::Mistake);
    assert_eq!(classify_regret_grade(-11.2), CombatDecisionGrade::Blunder);
    assert!(build_dpo_pair_if_regretful(json!("seal"), json!("attack"), -2.0, "ok").is_none());
    let dpo = build_dpo_pair_if_regretful(json!("cleanse"), json!("attack"), -9.5, "未解封致崩盘")
        .expect("blunder produces DPO pair");
    assert_eq!(dpo.chosen_oracle_action, json!("cleanse"));

    let cards = compile_rule_cards_from_spec(&spec, "sha-v1");
    assert_eq!(cards.len(), 2);
    assert_eq!(cards[0].rule_id, "rule_gem_potential_destroy");
    let samples = compile_quiz_samples_from_spec(&spec, "sha-v1");
    assert_eq!(samples.len(), 1);
    assert!(samples[0].canonical_answer_zh.contains("太虚定灵玉"));
}

#[test]
fn embedded_game_data_newbie_guide_integrates_directly_with_xianguide() {
    let data = game_data::GameData::load_embedded().expect("embedded game data");
    let state = xianguide::init_guide_state(&data.newbie_guide, xianguide::GuideMode::Active, 1_000)
        .expect("init embedded guide");
    assert_eq!(state.current_step_id.as_deref(), Some("ch1_01_world_hud"));

    let cards = compile_rule_cards_from_spec(&data.newbie_guide, "embedded-sha");
    assert!(cards.len() >= 10, "expected >= 10 rule cards, got {}", cards.len());

    let samples = compile_quiz_samples_from_spec(&data.newbie_guide, "embedded-sha");
    assert_eq!(samples.len(), 5, "expected 5 counterfactual quiz SFT samples (incl. quiz_ch6_npc_bond_rules)");
}
