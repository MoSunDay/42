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
        has_npc_bond_talk: false,
        has_npc_gift: false,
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
        has_npc_bond_talk: true,
        has_npc_gift: true,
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
    assert_eq!(wire.total_count, 31);
    assert_eq!(wire.completed_count, 1);
    let frame = encode_frame(7, &ServerMsg::Guide(GuideServerMsg::GuideStateSync(wire.clone())))
        .expect("encode wire snapshot");
    let (_hdr, decoded): (_, ServerMsg) = decode_frame(&frame).expect("decode wire snapshot");
    assert_eq!(
        decoded,
        ServerMsg::Guide(GuideServerMsg::GuideStateSync(wire))
    );
}

#[test]
fn xianbond_events_satisfy_ch6_03_ch6_04_and_principle_cards_are_grounded() {
    let data = GameData::load_embedded().expect("load embedded GameData");
    let spec = &data.newbie_guide;

    let cards = xianguide::chapters::build_ch6_npc_bond_principle_cards(&data);
    assert_eq!(cards.len(), 2);
    assert_eq!(cards[0].step_id, "ch6_03_npc_bond_and_event");
    assert_eq!(cards[1].step_id, "ch6_04_npc_gift_and_party_invite");
    assert_eq!(xianguide::chapters::build_npc_bond_stages_guide().len(), 6);
    assert_eq!(xianguide::chapters::build_npc_dialogue_events_guide().len(), 5);

    let auto_nav_card = xianguide::chapters::build_ch7_daily_auto_nav_principle_card(&data);
    assert_eq!(auto_nav_card.step_id, "ch7_00_daily_hub_and_auto_nav");

    // Pre-satisfy ch6_03 and ch6_04 out of order from fresh Active state
    let mut state = xianguide::init_guide_state(spec, GuideMode::Active, 1_000).unwrap();
    for ev in [
        GuideDomainEvent::NpcTalked {
            npc_id: "npc_m01_taishang_elder".into(),
            talked_today_count: 1,
        },
        GuideDomainEvent::NpcDialogueEventResolved {
            npc_id: "npc_m01_taishang_elder".into(),
            event_kind: "pk_challenge".into(),
            pk_duel: true,
        },
        GuideDomainEvent::NpcGifted {
            npc_id: "npc_m01_taishang_elder".into(),
            new_affinity: 39,
        },
        GuideDomainEvent::NpcPartyInvited {
            npc_id: "npc_m01_taishang_elder".into(),
            accepted: false,
            affinity: 39,
        },
    ] {
        state = evaluate_domain_event(spec, &state, &ev, 1_100).unwrap().next_state;
    }
    assert!(
        state.pre_satisfied_steps.contains("ch6_03_npc_bond_and_event"),
        "ch6_03 must pre-satisfy once talk + dialogue/PK event resolved"
    );
    assert!(
        !state.pre_satisfied_steps.contains("ch6_04_npc_gift_and_party_invite"),
        "ch6_04 must still require quiz_ch6_npc_bond_rules"
    );
    // Quiz cannot be submitted while ch6_04 is still locked
    assert!(matches!(
        xianguide::submit_quiz_answer(
            spec,
            &state,
            "ch6_04_npc_gift_and_party_invite",
            "quiz_ch6_npc_bond_rules",
            1,
            1_150,
        ),
        Err(GuideError::StepLocked(_))
    ));
    // Once prerequisite ch6_02 is completed, pre-satisfied ch6_03 auto-completes and unlocks ch6_04!
    state.completed_steps.insert("ch6_02_battle_marks".into());
    let unlock_out = evaluate_domain_event(
        spec,
        &state,
        &GuideDomainEvent::NpcTalked {
            npc_id: "npc_m01_sparring_referee".into(),
            talked_today_count: 2,
        },
        1_180,
    )
    .unwrap();
    assert!(
        unlock_out.newly_completed_steps.contains(&"ch6_03_npc_bond_and_event".to_string()),
        "pre-satisfied ch6_03 must auto-complete when ch6_02 completes"
    );
    let q_out = xianguide::submit_quiz_answer(
        spec,
        &unlock_out.next_state,
        "ch6_04_npc_gift_and_party_invite",
        "quiz_ch6_npc_bond_rules",
        1,
        1_200,
    )
    .unwrap();
    assert!(q_out.correct);
    assert!(
        q_out
            .next_state
            .completed_steps
            .contains("ch6_04_npc_gift_and_party_invite"),
        "ch6_04 must complete immediately once unlocked and quiz passed (gift+invite pre-satisfied)"
    );
}
