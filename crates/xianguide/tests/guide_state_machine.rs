//! Comprehensive isolation, DAG, out-of-order backfill, idempotency, quiz, skip/replay,
//! and starter-kit anti-arbitrage tests for `crates/xianguide`.

use shared_proto::GameErrorCode;
use xianguide::{
    chapter_progress, claim_step_reward, error_code, evaluate_domain_event, init_guide_state,
    parse_guide_spec_toml, replay_chapter, request_starter_kit, skip_guide, step_status,
    submit_quiz_answer, validate_guide_spec, CompletionPredicate, GuideChapterSpec,
    GuideDomainEvent, GuideError, GuideItemGrant, GuideMode, GuideSpec, GuideStepSpec,
    KnowledgeTripleSpec, QuizCardSpec, StarterKitSpec, StepStatus,
};

fn sample_spec() -> GuideSpec {
    GuideSpec {
        schema_version: 1,
        chapters: vec![
            GuideChapterSpec {
                id: "ch1".into(),
                order: 1,
                title: "破境立身".into(),
                summary_zh: "择宗与天赋".into(),
            },
            GuideChapterSpec {
                id: "ch3".into(),
                order: 3,
                title: "神兵百炼".into(),
                summary_zh: "装备与潜能".into(),
            },
        ],
        starter_kits: vec![StarterKitSpec {
            id: "kit_forge_intro".into(),
            label_zh: "神兵练习包".into(),
            silver: 15_000,
            items: vec![GuideItemGrant {
                item_def_id: "mat_qingqiu_wood".into(),
                count: 2,
                bound: true,
            }],
            recovery_items: vec![GuideItemGrant {
                item_def_id: "mat_training_stub".into(),
                count: 1,
                bound: true,
            }],
        }],
        steps: vec![
            GuideStepSpec {
                id: "ch1_01_sect".into(),
                chapter_id: "ch1".into(),
                order: 1,
                prereq_step_ids: vec![],
                title: "拜入门派".into(),
                objective_zh: "从四大门派中选择其一".into(),
                why_it_matters_zh: "门派决定被动、6 核心技能与 6 点天赋路线".into(),
                ui_anchor_id: "hud.sect_hall".into(),
                quick_jump_target: Some("sect_hall".into()),
                predicates: vec![CompletionPredicate::SectSelected],
                starter_kit_id: None,
                reward_silver: 5_000,
                reward_items: vec![],
                quiz_card: None,
                ai_knowledge_triples: vec![KnowledgeTripleSpec {
                    rule_id: "rule_sect_talents".into(),
                    domain: "sect".into(),
                    subject: "select_sect".into(),
                    relation: "unlocks".into(),
                    object: "6_talent_points".into(),
                    condition_expr: Some("sect_chosen == false".into()),
                    numeric_bound: Some("points == 6".into()),
                }],
                referenced_map_ids: vec![],
                referenced_class_ids: vec![],
                referenced_activity_ids: vec![],
                referenced_artifact_ids: vec![],
                referenced_enlightenment_schools: vec![],
                referenced_formation_effects: vec![],
                referenced_npc_ids: vec![],
            },
            GuideStepSpec {
                id: "ch1_02_talents".into(),
                chapter_id: "ch1".into(),
                order: 2,
                prereq_step_ids: vec!["ch1_01_sect".into()],
                title: "分配天赋".into(),
                objective_zh: "分配至少 1 点门派天赋".into(),
                why_it_matters_zh: "天赋可改变核心输出、控制或辅助流派".into(),
                ui_anchor_id: "growth.talents".into(),
                quick_jump_target: Some("growth.talents".into()),
                predicates: vec![CompletionPredicate::TalentsAllocated { min_points: 1 }],
                starter_kit_id: None,
                reward_silver: 3_000,
                reward_items: vec![],
                quiz_card: None,
                ai_knowledge_triples: vec![],
                referenced_map_ids: vec![],
                referenced_class_ids: vec![],
                referenced_activity_ids: vec![],
                referenced_artifact_ids: vec![],
                referenced_enlightenment_schools: vec![],
                referenced_formation_effects: vec![],
                referenced_npc_ids: vec![],
            },
            GuideStepSpec {
                id: "ch3_01_potential_quiz".into(),
                chapter_id: "ch3".into(),
                order: 1,
                prereq_step_ids: vec!["ch1_02_talents".into()],
                title: "宝石潜能与太虚定灵玉".into(),
                objective_zh: "答对潜能销毁与定灵玉反事实测验".into(),
                why_it_matters_zh: "1~6 级宝石绝对安全；7~10 级激活潜能，世界帮战结算销毁，可用甲品太虚定灵玉顺延".into(),
                ui_anchor_id: "growth.gems".into(),
                quick_jump_target: Some("growth.gems".into()),
                predicates: vec![CompletionPredicate::QuizPassed {
                    quiz_id: "quiz_potential_jade".into(),
                }],
                starter_kit_id: Some("kit_forge_intro".into()),
                reward_silver: 8_000,
                reward_items: vec![GuideItemGrant {
                    item_def_id: "gem_chiyang_lv1".into(),
                    count: 1,
                    bound: true,
                }],
                quiz_card: Some(QuizCardSpec {
                    quiz_id: "quiz_potential_jade".into(),
                    question_zh: "宝石升至 7 级激活潜能后，世界帮战结算会发生什么？".into(),
                    counterfactual_prompt_zh: "若对其使用甲品太虚定灵玉，结果会如何变化？".into(),
                    options_zh: vec![
                        "永久保留无副作用".into(),
                        "帮战后销毁；使用太虚定灵玉可顺延至下一次帮战结束（可无限续期）".into(),
                        "仅降低 1 级宝石等级".into(),
                    ],
                    correct_option_idx: 1,
                    explanation_zh: "1~6 级绝对安全；7~10 级潜能装帮战后销毁，持有太虚定灵玉可无限次顺延".into(),
                    canonical_cli_action: Some("xianmeng-cli jade extend --equip-id <id>".into()),
                }),
                ai_knowledge_triples: vec![KnowledgeTripleSpec {
                    rule_id: "rule_gem_potential_destroy".into(),
                    domain: "equipment".into(),
                    subject: "gem_level_7_to_10".into(),
                    relation: "triggers_after_guild_war".into(),
                    object: "equipment_destroyed_unless_anchored_by_taixu_jade".into(),
                    condition_expr: Some("gem_level >= 7".into()),
                    numeric_bound: Some("safe_max == 6".into()),
                }],
                referenced_map_ids: vec![],
                referenced_class_ids: vec![],
                referenced_activity_ids: vec![],
                referenced_artifact_ids: vec![],
                referenced_enlightenment_schools: vec![],
                referenced_formation_effects: vec![],
                referenced_npc_ids: vec![],
            },
        ],
    }
}

#[test]
fn dag_validation_rejects_cycles_missing_prereqs_and_unbound_kits() {
    let valid = sample_spec();
    validate_guide_spec(&valid).expect("sample spec must be valid");

    // TOML round-trip
    let raw = toml::to_string(&valid).expect("serialize toml");
    let parsed = parse_guide_spec_toml(&raw).expect("parse toml");
    assert_eq!(parsed, valid);

    // Cycle detection
    let mut cyclic = valid.clone();
    cyclic.steps[0].prereq_step_ids = vec!["ch3_01_potential_quiz".into()];
    let err = validate_guide_spec(&cyclic).unwrap_err();
    assert!(matches!(err, GuideError::SpecInvariant(_)));
    assert_eq!(error_code(&err), GameErrorCode::InternalError);

    // Missing prereq
    let mut missing = valid.clone();
    missing.steps[1].prereq_step_ids = vec!["nonexistent_step".into()];
    assert!(matches!(
        validate_guide_spec(&missing),
        Err(GuideError::SpecInvariant(_))
    ));

    // Anti-arbitrage: starter kit item must be bound=true
    let mut unbound = valid;
    unbound.starter_kits[0].items[0].bound = false;
    assert!(matches!(
        validate_guide_spec(&unbound),
        Err(GuideError::SpecInvariant(_))
    ));
}

#[test]
fn out_of_order_completion_backfills_and_rewards_are_idempotent() {
    let spec = sample_spec();
    let s0 = init_guide_state(&spec, GuideMode::Active, 1_000).expect("init");
    assert_eq!(s0.current_step_id.as_deref(), Some("ch1_01_sect"));
    assert_eq!(step_status(&spec, &s0, "ch1_02_talents"), StepStatus::Locked);

    // Player allocates talents BEFORE selecting sect (out-of-order!)
    let o1 = evaluate_domain_event(
        &spec,
        &s0,
        &GuideDomainEvent::TalentsAllocated { points_spent: 2 },
        2_000,
    )
    .expect("pre-satisfy");
    assert_eq!(o1.pre_satisfied_steps, vec!["ch1_02_talents"]);
    assert!(o1.newly_completed_steps.is_empty());
    assert_eq!(
        step_status(&spec, &o1.next_state, "ch1_02_talents"),
        StepStatus::Locked
    );

    // Now player selects sect -> ch1_01_sect completes AND ch1_02_talents auto-backfills!
    let o2 = evaluate_domain_event(
        &spec,
        &o1.next_state,
        &GuideDomainEvent::SectSelected {
            class_id: "tianjian".into(),
        },
        3_000,
    )
    .expect("cascade backfill");
    assert_eq!(
        o2.newly_completed_steps,
        vec!["ch1_01_sect", "ch1_02_talents"]
    );
    assert_eq!(o2.unlocked_steps, vec!["ch3_01_potential_quiz"]);
    assert_eq!(chapter_progress(&spec, &o2.next_state, "ch1"), (2, 2));

    // Deterministic replay produces identical state
    let r1 = evaluate_domain_event(
        &spec,
        &s0,
        &GuideDomainEvent::TalentsAllocated { points_spent: 2 },
        2_000,
    )
    .expect("replay 1");
    let r2 = evaluate_domain_event(
        &spec,
        &r1.next_state,
        &GuideDomainEvent::SectSelected {
            class_id: "tianjian".into(),
        },
        3_000,
    )
    .expect("replay 2");
    assert_eq!(r2, o2);

    // Claiming reward once succeeds; claiming twice fails with IdempotencyConflict
    let c1 = claim_step_reward(&spec, &o2.next_state, "ch1_01_sect", 4_000).expect("claim 1");
    assert_eq!(c1.granted_silver, 5_000);
    let c2 = claim_step_reward(&spec, &c1.next_state, "ch1_01_sect", 4_500).unwrap_err();
    assert!(matches!(c2, GuideError::RewardAlreadyClaimed(_)));
    assert_eq!(error_code(&c2), GameErrorCode::GuideRewardAlreadyClaimed);
}

#[test]
fn starter_kit_anti_arbitrage_quiz_and_graduation_flow() {
    let spec = sample_spec();
    let s0 = init_guide_state(&spec, GuideMode::Active, 1_000).expect("init");
    let s1 = evaluate_domain_event(
        &spec,
        &s0,
        &GuideDomainEvent::SectSelected {
            class_id: "lingxu".into(),
        },
        2_000,
    )
    .unwrap()
    .next_state;
    let s2 = evaluate_domain_event(
        &spec,
        &s1,
        &GuideDomainEvent::TalentsAllocated { points_spent: 6 },
        3_000,
    )
    .unwrap()
    .next_state;

    // Request bound starter kit once, then test zero-silver recovery replacement
    let k1 = request_starter_kit(&spec, &s2, "ch3_01_potential_quiz", false, 3_500).expect("kit 1");
    assert!(!k1.is_recovery_replacement);
    assert_eq!(k1.silver, 15_000);
    assert!(k1.items.iter().all(|i| i.bound));

    let k_dup = request_starter_kit(&spec, &k1.next_state, "ch3_01_potential_quiz", false, 3_600)
        .unwrap_err();
    assert!(matches!(k_dup, GuideError::StarterKitAlreadyClaimed(_)));

    let k_rec =
        request_starter_kit(&spec, &k1.next_state, "ch3_01_potential_quiz", true, 3_700)
            .expect("zero-silver recovery");
    assert!(k_rec.is_recovery_replacement);
    assert_eq!(k_rec.silver, 0);

    // Wrong quiz answer does not advance; correct quiz answer graduates!
    let q_bad = submit_quiz_answer(
        &spec,
        &k_rec.next_state,
        "ch3_01_potential_quiz",
        "quiz_potential_jade",
        0,
        4_000,
    )
    .expect("wrong answer");
    assert!(!q_bad.correct);
    assert!(q_bad.transition.is_none());

    let q_ok = submit_quiz_answer(
        &spec,
        &q_bad.next_state,
        "ch3_01_potential_quiz",
        "quiz_potential_jade",
        1,
        5_000,
    )
    .expect("right answer");
    assert!(q_ok.correct);
    assert!(q_ok.transition.as_ref().unwrap().graduated_now);
    assert_eq!(q_ok.next_state.mode, GuideMode::Graduated);
}

#[test]
fn skip_and_replay_boundaries_enforce_confirmation_and_chapter_access() {
    let spec = sample_spec();
    let s0 = init_guide_state(&spec, GuideMode::Active, 1_000).expect("init");

    // Cannot skip without confirmation
    assert!(matches!(
        skip_guide(&s0, false, 1_100),
        Err(GuideError::SkipConfirmationRequired)
    ));

    // Cannot replay locked chapter ch3 while Active
    assert!(matches!(
        replay_chapter(&spec, &s0, "ch3", 1_200),
        Err(GuideError::ChapterNotReplayable(_))
    ));

    // Skip with confirmation -> live events ignored, but any chapter can be replayed
    let skipped = skip_guide(&s0, true, 1_300).expect("skip");
    assert_eq!(skipped.mode, GuideMode::Skipped);
    let ignored = evaluate_domain_event(
        &spec,
        &skipped,
        &GuideDomainEvent::SectSelected {
            class_id: "jishi".into(),
        },
        1_400,
    )
    .expect("ignored in skip mode");
    assert!(ignored.newly_completed_steps.is_empty());

    let replaying = replay_chapter(&spec, &skipped, "ch3", 1_500).expect("replay ch3");
    assert_eq!(replaying.replay_chapter_id.as_deref(), Some("ch3"));
    assert_eq!(
        replaying.current_step_id.as_deref(),
        Some("ch3_01_potential_quiz")
    );
}
