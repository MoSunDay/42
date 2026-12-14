//! Integration tests for new-wanderer automatic takeover, legacy sected-character
//! non-intrusive backfill, veteran skip telemetry signal, replay/resume idempotency,
//! and wire snapshot projection against the real embedded 8-chapter 28-step `GameData`.

use game_data::GameData;
use shared_proto::{
    decode_frame, encode_frame, GuideServerMsg, ServerMsg, WireGuideMode,
};
use xianguide::{
    activate_optional_guide, bootstrap_guide_state_for_character, claim_step_reward,
    evaluate_domain_event, replay_chapter, resolve_initial_guide_mode, skip_guide_with_signal,
    step_status, to_wire_snapshot, CharacterOnboardingFacts, GuideDomainEvent, GuideError,
    GuideMode, StepStatus,
};

fn wanderer_facts() -> CharacterOnboardingFacts {
    CharacterOnboardingFacts {
        sect_chosen: false,
        class_id_key: "tianjian".into(),
        talent_points_spent: 0,
        life_skill_learned: false,
        has_identified_equip: false,
        has_equipped_item: false,
        has_socketed_gem: false,
        has_enlightened_equip: false,
        has_pet: false,
        has_pet_loadout: false,
        has_equipped_artifact: false,
        guild_id: None,
    }
}

fn legacy_veteran_facts() -> CharacterOnboardingFacts {
    CharacterOnboardingFacts {
        sect_chosen: true,
        class_id_key: "lingxu".into(),
        talent_points_spent: 6,
        life_skill_learned: true,
        has_identified_equip: true,
        has_equipped_item: true,
        has_socketed_gem: true,
        has_enlightened_equip: true,
        has_pet: true,
        has_pet_loadout: true,
        has_equipped_artifact: true,
        guild_id: Some(77),
    }
}

#[test]
fn new_plain_robed_wanderer_starts_active_at_ch1_01_and_transitions_to_sect() {
    let data = GameData::load_embedded().expect("load embedded GameData");
    let spec = &data.newbie_guide;
    let facts = wanderer_facts();

    assert_eq!(resolve_initial_guide_mode(&facts), GuideMode::Active);
    let state = bootstrap_guide_state_for_character(spec, &facts, 1_000).expect("bootstrap");
    assert_eq!(state.mode, GuideMode::Active);
    assert_eq!(state.current_step_id.as_deref(), Some("ch1_01_world_hud"));
    assert!(state.completed_steps.is_empty());

    // Complete step 1 -> immediately unlocks ch1_02_select_sect
    let out1 = evaluate_domain_event(spec, &state, &GuideDomainEvent::WorldHudExplored, 2_000)
        .expect("hud explored");
    assert_eq!(out1.newly_completed_steps, vec!["ch1_01_world_hud"]);
    assert_eq!(out1.unlocked_steps, vec!["ch1_02_select_sect"]);

    // Claim step 1 reward -> active step advances cleanly to ch1_02_select_sect
    let claimed = claim_step_reward(spec, &out1.next_state, "ch1_01_world_hud", 2_500)
        .expect("claim step 1");
    assert_eq!(
        claimed.next_state.current_step_id.as_deref(),
        Some("ch1_02_select_sect")
    );
}

#[test]
fn legacy_character_gets_non_intrusive_optional_banner_with_accurate_backfill() {
    let data = GameData::load_embedded().expect("load embedded GameData");
    let spec = &data.newbie_guide;
    let facts = legacy_veteran_facts();

    assert_eq!(resolve_initial_guide_mode(&facts), GuideMode::OptionalBanner);
    let state = bootstrap_guide_state_for_character(spec, &facts, 10_000).expect("bootstrap");
    assert_eq!(state.mode, GuideMode::OptionalBanner);

    // Chapter 1 steps 1..3 (HUD, Sect, Talents) are immediately backfilled as CompletedUnclaimed
    for sid in ["ch1_01_world_hud", "ch1_02_select_sect", "ch1_03_allocate_talents"] {
        assert_eq!(
            step_status(spec, &state, sid),
            StepStatus::CompletedUnclaimed,
            "legacy veteran must have '{sid}' auto-backfilled"
        );
    }
    // Step 4 (first spar) is unlocked next, while later already-owned milestones wait in pre_satisfied_steps
    assert_eq!(
        step_status(spec, &state, "ch1_04_first_spar"),
        StepStatus::Unlocked
    );
    assert!(
        state.pre_satisfied_steps.contains("ch2_02_learn_life_skill"),
        "already-learned life skill must be pre-satisfied for automatic cascade backfill"
    );
    assert!(
        state.pre_satisfied_steps.contains("ch8_01_guild_and_war_cycle"),
        "already-joined guild must be pre-satisfied for automatic cascade backfill"
    );

    // Opting into active guidance preserves backfilled progress and prevents double rewards
    let active = activate_optional_guide(spec, &state, 11_000).expect("activate");
    assert_eq!(active.mode, GuideMode::Active);
    let c1 = claim_step_reward(spec, &active, "ch1_02_select_sect", 12_000).expect("claim once");
    assert!(matches!(
        claim_step_reward(spec, &c1.next_state, "ch1_02_select_sect", 12_500),
        Err(GuideError::RewardAlreadyClaimed(_))
    ));
}

#[test]
fn veteran_skip_emits_signal_supports_replay_and_resume_without_duplicate_rewards() {
    let data = GameData::load_embedded().expect("load embedded GameData");
    let spec = &data.newbie_guide;
    let s0 = bootstrap_guide_state_for_character(spec, &wanderer_facts(), 1_000).expect("init");
    let o1 = evaluate_domain_event(spec, &s0, &GuideDomainEvent::WorldHudExplored, 2_000)
        .expect("complete ch1_01");
    let claimed = claim_step_reward(spec, &o1.next_state, "ch1_01_world_hud", 2_500)
        .expect("claim ch1_01");

    // Veteran skips with confirmation -> signal carries veteran_skip telemetry tag
    let skip_out = skip_guide_with_signal(&claimed.next_state, true, 3_000).expect("skip");
    assert_eq!(skip_out.next_state.mode, GuideMode::Skipped);
    assert_eq!(skip_out.signal.telemetry_tag, "veteran_skip");
    assert_eq!(skip_out.signal.prior_mode, GuideMode::Active);
    assert_eq!(skip_out.signal.completed_count, 1);
    assert_eq!(skip_out.signal.claimed_count, 1);

    // Any chapter (even ch4 pet realm) can be replayed from handbook while skipped
    let replaying = replay_chapter(spec, &skip_out.next_state, "ch4", 4_000).expect("replay ch4");
    assert_eq!(replaying.replay_chapter_id.as_deref(), Some("ch4"));
    assert_eq!(
        replaying.current_step_id.as_deref(),
        Some("ch4_01_enter_pet_realm")
    );

    // Resuming active guidance never resets claimed_steps
    let resumed = activate_optional_guide(spec, &replaying, 5_000).expect("resume");
    assert_eq!(resumed.mode, GuideMode::Active);
    assert!(matches!(
        claim_step_reward(spec, &resumed, "ch1_01_world_hud", 5_100),
        Err(GuideError::RewardAlreadyClaimed(_))
    ));

    // Wire projection roundtrips cleanly over shared_proto binary frames
    let wire = to_wire_snapshot(spec, &resumed);
    assert_eq!(wire.mode, WireGuideMode::Active);
    assert_eq!(wire.total_count, 28);
    assert_eq!(wire.completed_count, 1);
    let frame = encode_frame(7, &ServerMsg::Guide(GuideServerMsg::GuideStateSync(wire.clone())))
        .expect("encode wire snapshot");
    let (_hdr, decoded): (_, ServerMsg) = decode_frame(&frame).expect("decode wire snapshot");
    assert_eq!(
        decoded,
        ServerMsg::Guide(GuideServerMsg::GuideStateSync(wire))
    );
}
