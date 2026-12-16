//! Golden JSON Schema & strict PII/secret redline contract tests for all three XianGuide AI
//! training data modalities (`MacroDecisionStep`, `CombatTutorialRecord`, `TypedRuleCard`,
//! `GuideReasoningSample`).

use game_data::GameData;
use serde_json::json;
use xianguide::telemetry::{
    anon_player_id, assign_split_bucket, build_combat_tutorial_record, build_macro_decision_step,
    compile_quiz_samples_from_spec, compile_rule_cards_from_spec, compute_game_data_sha256,
    contains_forbidden_pii, export_all_golden_schemas, scrub_pii_from_json,
    validate_combat_json_contract, validate_macro_json_contract, validate_reasoning_sample,
    validate_reasoning_sample_json_contract, validate_rule_card, validate_rule_card_json_contract,
    CombatDecisionGrade, CombatTutorialInput, DataSourceKind, MacroStepInput,
};

#[test]
fn golden_schemas_and_all_three_modalities_validate_cleanly() {
    let data = GameData::load_embedded().expect("embedded GameData");
    let fp1 = compute_game_data_sha256(&data);
    let fp2 = compute_game_data_sha256(&data);
    assert_eq!(fp1.len(), 64);
    assert_eq!(fp1, fp2, "game_data_sha256 must be deterministic");

    let bundle = export_all_golden_schemas();
    assert!(bundle["schemas"]["macro_decision_step"]["required"].is_array());
    assert!(bundle["schemas"]["combat_tutorial_record"]["required"].is_array());
    assert!(bundle["schemas"]["typed_rule_card"]["required"].is_array());
    assert!(bundle["schemas"]["guide_reasoning_sample"]["required"].is_array());

    let anon = anon_player_id("salt-golden-v1", 9001);
    assert_eq!(anon.len(), 64);
    assert_eq!(assign_split_bucket(&anon), assign_split_bucket(&anon));

    // Modality A: MacroDecisionStep
    let macro_step = build_macro_decision_step(MacroStepInput {
        game_data_sha256: fp1.clone(),
        anon_player_id: anon.clone(),
        source_kind: DataSourceKind::HumanOrganic,
        guide_step_id: "ch3_03_gem_synth_socket".into(),
        obs_snapshot: json!({
            "sect": "tianjian",
            "vigor": 140,
            "silver": 88000,
            "equip_count": 1,
            "pet_count": 1,
            "artifact_slots": 2
        }),
        legal_action_space: vec!["synth_gem".into(), "socket_gem".into()],
        chosen_action: json!({"op": "socket_gem", "gem_kind": "xuantie", "level": 2}),
        decision_latency_ms: 1450,
        hint_opened: true,
        post_obs_delta: json!({"pdef_delta": 22}),
        shaped_reward: 1.0,
        timestamp_ms: 1_797_180_000_000,
    })
    .expect("valid MacroDecisionStep");
    let macro_json = serde_json::to_value(&macro_step).unwrap();
    validate_macro_json_contract(&macro_json).expect("Modality A Golden contract");

    // Modality B: CombatTutorialRecord (TOKENIZER_SCHEMA_VERSION = 1 + DPO pair on blunder)
    let combat_rec = build_combat_tutorial_record(CombatTutorialInput {
        game_data_sha256: fp1.clone(),
        anon_player_id: anon,
        source_kind: DataSourceKind::AgentFleetPersona,
        battle_kind: "guide_drill".into(),
        drill_id: Some("drill_graduation_5v5".into()),
        turn: 3,
        obs_tensors: json!({"hero_hp_pct": [0.85, 0.72], "rage": [120, 60]}),
        legal_mask: vec![true, true, true, false],
        player_action: json!({"kind": "use_medicine", "same_turn_idx": 3}),
        oracle_action: json!({"kind": "use_artifact", "artifact_id": "art_taiqing_vase"}),
        oracle_policy_pi: vec![0.05, 0.85, 0.10, 0.0],
        oracle_value_v: 0.62,
        regret_delta_v_pct: -9.5,
        attribution_zh: "同回合第 3 药触发 -25% 抗药衰减，法器全体净化显著更优。".into(),
    })
    .expect("valid CombatTutorialRecord");
    assert_eq!(combat_rec.decision_grade, CombatDecisionGrade::Blunder);
    assert!(combat_rec.dpo_pair.is_some());
    let combat_json = serde_json::to_value(&combat_rec).unwrap();
    validate_combat_json_contract(&combat_json).expect("Modality B Golden contract");

    // Modality C: DynaReason TypedRuleCards + CoT SFT Reasoning Samples
    let rules = compile_rule_cards_from_spec(&data.newbie_guide, &fp1);
    assert!(rules.len() >= 10);
    for card in &rules {
        validate_rule_card(card).expect("valid TypedRuleCard");
        validate_rule_card_json_contract(&serde_json::to_value(card).unwrap())
            .expect("Modality C RuleCard Golden contract");
    }

    let samples = compile_quiz_samples_from_spec(&data.newbie_guide, &fp1);
    assert_eq!(samples.len(), 5);
    for s in &samples {
        validate_reasoning_sample(s).expect("valid GuideReasoningSample");
        validate_reasoning_sample_json_contract(&serde_json::to_value(s).unwrap())
            .expect("Modality C ReasoningSample Golden contract");
    }
}

#[test]
fn pii_and_secret_redlines_reject_leaks_and_scrubber_strips_sensitive_keys() {
    let forbidden_payloads = [
        r#"{"username":"alice_real"}"#,
        r#"{"password":"super_secret_123"}"#,
        r#"{"session_token":"tok_abc987"}"#,
        r#"{"header":"Bearer eyJhbGciOiJIUzI1NiJ9"}"#,
        r#"{"host":"192.168.31.159:8091"}"#,
        r#"{"local":"http://127.0.0.1:8080"}"#,
        r#"{"db":"postgres://admin:pass@db/prod"}"#,
        r#"{"pem":"-----BEGIN PRIVATE KEY-----"}"#,
    ];
    for p in forbidden_payloads {
        assert!(
            contains_forbidden_pii(p),
            "PII/secret scanner MUST flag forbidden marker in: {p}"
        );
    }

    // Macro builder rejects polluted observation payload
    let anon = anon_player_id("salt-pii-test", 42);
    let bad_macro = build_macro_decision_step(MacroStepInput {
        game_data_sha256: "a".repeat(64),
        anon_player_id: anon.clone(),
        source_kind: DataSourceKind::HumanOrganic,
        guide_step_id: "ch1_02_select_sect".into(),
        obs_snapshot: json!({"note": "logged in from 192.168.31.159"}),
        legal_action_space: vec!["select_sect".into()],
        chosen_action: json!({"sect": "lingxu"}),
        decision_latency_ms: 900,
        hint_opened: false,
        post_obs_delta: json!({}),
        shaped_reward: 0.5,
        timestamp_ms: 1_797_180_000_000,
    });
    assert!(bad_macro.is_err(), "LAN IP in obs_snapshot must be rejected");

    // Combat builder rejects invalid probability simplex & out-of-range value
    let bad_combat = build_combat_tutorial_record(CombatTutorialInput {
        game_data_sha256: "a".repeat(64),
        anon_player_id: anon,
        source_kind: DataSourceKind::OracleSynthetic,
        battle_kind: "guide_drill".into(),
        drill_id: Some("drill_first_spar".into()),
        turn: 1,
        obs_tensors: json!({}),
        legal_mask: vec![true, true],
        player_action: json!({"op": "attack"}),
        oracle_action: json!({"op": "attack"}),
        oracle_policy_pi: vec![0.8, 0.8],
        oracle_value_v: 0.5,
        regret_delta_v_pct: 0.0,
        attribution_zh: "ok".into(),
    });
    assert!(bad_combat.is_err(), "non-simplex oracle_policy_pi must be rejected");

    // Pure JSON scrubber strips sensitive keys recursively while preserving gameplay tensors
    let dirty = json!({
        "sect": "xuanlei",
        "username": "leak_me",
        "nested": {
            "silver": 50000,
            "session_token": "tok_secret",
            "client_ip": "192.168.1.9"
        }
    });
    let cleaned = scrub_pii_from_json(&dirty);
    let clean_str = serde_json::to_string(&cleaned).unwrap();
    assert!(!contains_forbidden_pii(&clean_str));
    assert_eq!(cleaned["sect"], "xuanlei");
    assert_eq!(cleaned["nested"]["silver"], 50000);
    assert!(cleaned.get("username").is_none());
    assert!(cleaned["nested"].get("session_token").is_none());
}
