//! Headless pure-Rust `egui` tests for the XianTier 「问道选星」 dialogue challenge modal & reducer.

use game_client::ui::ui_challenge_dialogue::{
    apply_challenge_tier_server_msg, build_start_challenge_msg, select_challenge_star,
    show_challenge_dialogue_modal, show_first_clear_milestone_toast, tick_challenge_tier_toast,
    ChallengeDialogueUiState,
};
use game_data::{ChallengeStar, DialogueChallengeKind, GameData};
use shared_proto::{
    ChallengeDialogueOfferView, ChallengeStarOptionView, ChallengeTierCommand,
    ChallengeTierServerEvent, ClientMsg, ServerMsg,
};
use xiantier::{build_all_tier_preview_cards, score_character_loadout};

fn sample_offer(data: &GameData, kind: DialogueChallengeKind, multi_stage_lock: bool) -> ChallengeDialogueOfferView {
    let loadout = score_character_loadout(&[], &[]);
    let cards = build_all_tier_preview_cards(data, loadout).unwrap();
    let options = cards
        .into_iter()
        .map(|c| ChallengeStarOptionView {
            star: c.star,
            tiangan_label: c.tiangan_badge,
            label: c.label,
            equip_summary: c.equip_summary,
            gem_level: c.gem_level,
            gem_summary: c.gem_summary,
            burn_active: c.burn_active,
            potential_active: c.potential_active,
            pet_summary: c.pet_summary,
            artifact_slots: c.artifact_slots,
            silver_mult_bps: c.silver_mult_bps,
            material_qty_mult_bps: c.material_qty_mult_bps,
            extra_roll_summary: c.extra_roll_summary,
            rare_treasure_mult_bps: c.rare_treasure_mult_bps,
            vigor_mult_bps: c.vigor_mult_bps,
            recommended_power_hint: c.readiness.zh_label().to_string(),
            unlocked: true,
            cleared_before: c.star == ChallengeStar::Star6Jia,
        })
        .collect();
    ChallengeDialogueOfferView {
        kind,
        npc_name: "二十八宿·星官法身".into(),
        dialogue_greeting: "星象垂天，四象布阵！请道友择定星级。".into(),
        map_id: "M06".into(),
        spawn_id: Some(88),
        floor: None,
        default_star: ChallengeStar::Star4Bing,
        recommended_star: ChallengeStar::Star4Bing,
        highest_cleared_star: Some(ChallengeStar::Star6Jia),
        first_clear_stars_mask: ChallengeStar::Star6Jia.bit_mask(),
        remaining_daily_quota: 3,
        daily_limit: 3,
        multi_stage_lock,
        options,
    }
}

#[test]
fn reducer_ingests_offer_switches_all_seven_stars_and_emits_exact_start_challenge() {
    let data = GameData::load_embedded().unwrap();
    let mut state = ChallengeDialogueUiState::default();
    let offer = sample_offer(&data, DialogueChallengeKind::StarMansion, false);

    apply_challenge_tier_server_msg(
        &mut state,
        &ServerMsg::ChallengeTier(ChallengeTierServerEvent::DialogueOffer(Box::new(offer))),
    );
    assert!(state.active_offer.is_some());
    assert_eq!(state.selected_star, ChallengeStar::Star4Bing);
    assert!(state.interactive_mode);

    // Switch through every star 1★ 戊- .. 7★ 甲+ and verify outbound StartChallenge payload
    for star in ChallengeStar::all() {
        assert!(select_challenge_star(&mut state, star));
        let msg = build_start_challenge_msg(&state).expect("must produce StartChallenge");
        assert!(matches!(
            msg,
            ClientMsg::ChallengeTier(ChallengeTierCommand::StartChallenge {
                kind: DialogueChallengeKind::StarMansion,
                star: Some(s),
                ref map_id,
                spawn_id: Some(88),
                floor: None,
                interactive: true,
            }) if s == star && map_id == "M06"
        ));
    }

    // Multi-stage lock defaults interactive_mode = false
    let lock_offer = sample_offer(&data, DialogueChallengeKind::FivePeaksPurge, true);
    apply_challenge_tier_server_msg(
        &mut state,
        &ServerMsg::ChallengeTier(ChallengeTierServerEvent::DialogueOffer(Box::new(lock_offer))),
    );
    assert!(!state.interactive_mode);

    // BattleTierAssigned binds badge and closes modal; BattleEnd clears badge
    apply_challenge_tier_server_msg(
        &mut state,
        &ServerMsg::ChallengeTier(ChallengeTierServerEvent::BattleTierAssigned {
            battle_id: 9001,
            kind: DialogueChallengeKind::StarMansion,
            star: ChallengeStar::Star7JiaPlus,
            tiangan_label: "甲+".into(),
            equip_summary: "全套甲品燃烧 (+10%)".into(),
            gem_level: 10,
            burn_active: true,
            pet_summary: "甲品燃魂召唤兽".into(),
            silver_mult_bps: 28_000,
            material_qty_mult_bps: 26_000,
            extra_roll_summary: "必+2额外掉落".into(),
        }),
    );
    assert!(state.active_offer.is_none());
    assert_eq!(
        state.active_battle_tier.as_ref().map(|b| (b.star, b.gem_level, b.burn_active)),
        Some((ChallengeStar::Star7JiaPlus, 10, true))
    );
    apply_challenge_tier_server_msg(
        &mut state,
        &ServerMsg::BattleEnd {
            battle_id: 9001,
            winner: None,
            rewards_summary: vec![],
        },
    );
    assert!(state.active_battle_tier.is_none());
}

#[test]
fn headless_egui_renders_dialogue_modal_across_all_seven_stars_and_milestone_toast() {
    let data = GameData::load_embedded().unwrap();
    let mut state = ChallengeDialogueUiState::default();
    let offer = sample_offer(&data, DialogueChallengeKind::HexagramTrial, false);
    apply_challenge_tier_server_msg(
        &mut state,
        &ServerMsg::ChallengeTier(ChallengeTierServerEvent::DialogueOffer(Box::new(offer))),
    );
    apply_challenge_tier_server_msg(
        &mut state,
        &ServerMsg::ChallengeTier(ChallengeTierServerEvent::FirstClearMilestone {
            kind: DialogueChallengeKind::HexagramTrial,
            star: ChallengeStar::Star7JiaPlus,
            title_banner: "【首通荣誉 · 六十四卦 · 7★ 甲+】".into(),
            bonus_summary: vec!["银两 +60000".into()],
        }),
    );

    let ctx = egui::Context::default();
    for star in ChallengeStar::all() {
        assert!(select_challenge_star(&mut state, star));
        let mut outbound = Vec::new();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            show_challenge_dialogue_modal(ui.ctx(), &mut state, None, &data, &mut outbound);
            show_first_clear_milestone_toast(ui.ctx(), &state);
        });
        assert!(!out.shapes.is_empty(), "modal must emit painted egui shapes for {star:?}");
        out.textures_delta.clear();
    }
    tick_challenge_tier_toast(&mut state, 10.0);
    assert!(state.first_clear_toast.is_none());
}
