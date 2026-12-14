//! Verification gate for XianTier procedural UI star-tier seal emblems (7 tiers)
//! and procedural star-selection / `7★ 甲+` resonant gong SFX blueprints.

use game_client::ui::challenge_tier_state::{
    apply_challenge_tier_server_msg, select_challenge_star, star_tier_icon_asset_id,
    star_tier_sfx_asset_id, take_pending_challenge_sfx, ActiveBattleTierBadge,
    ChallengeDialogueUiState,
};
use game_client::ui::ui_battle_tier_hud::show_battle_tier_hud_badge_with_assets;
use game_client::ui::ui_challenge_dialogue::show_challenge_dialogue_modal_with_assets;
use game_client::ui::ui_skin::UiSkinCache;
use game_client::AssetCatalog;
use game_data::{ChallengeStar, DialogueChallengeKind, GameData};
use shared_proto::{
    ChallengeDialogueOfferView, ChallengeStarOptionView, ChallengeTierServerEvent, ServerMsg,
};
use xianforge_core::audio::{resolve_star_tier_sfx, ALL_CANONICAL_SFX_IDS};
use xianforge_core::render_ui_blueprint_yaml;
use xiantier::{build_all_tier_preview_cards, score_character_loadout};

fn avg_warm_luminance(rgba: &[u8]) -> f64 {
    let mut sum = 0.0f64;
    let mut count = 0usize;
    for px in rgba.chunks_exact(4) {
        if px[3] > 24 {
            sum += f64::from(px[0]) - f64::from(px[2]);
            count += 1;
        }
    }
    if count == 0 { 0.0 } else { sum / (count as f64) }
}

#[test]
fn seven_star_tier_seal_ui_blueprints_render_deterministically_with_jia_plus_ember_glow() {
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    let mut warmth_by_star = Vec::new();

    for star in ChallengeStar::all() {
        let id = star_tier_icon_asset_id(star);
        let yaml = catalog
            .ui_blueprint_yaml(id)
            .unwrap_or_else(|| panic!("missing UI blueprint '{id}' in AssetCatalog"));
        let first = render_ui_blueprint_yaml(yaml)
            .unwrap_or_else(|e| panic!("UI blueprint '{id}' failed to compile: {e}"));
        let second = render_ui_blueprint_yaml(yaml).expect("deterministic re-render");
        assert_eq!(first.image.width, 32, "icon '{id}' must be 32px wide");
        assert_eq!(first.image.height, 32, "icon '{id}' must be 32px tall");
        assert_eq!(
            first.image.data, second.image.data,
            "icon '{id}' must be bit-for-bit deterministic"
        );
        let opaque = first.image.data.chunks_exact(4).filter(|px| px[3] > 24).count();
        assert!(opaque >= 64, "icon '{id}' unexpectedly empty: {opaque} opaque pixels");
        warmth_by_star.push((star, avg_warm_luminance(&first.image.data)));
    }

    let wu_minus_warmth = warmth_by_star[0].1;
    let jia_plus_warmth = warmth_by_star[6].1;
    assert!(
        jia_plus_warmth > wu_minus_warmth + 20.0,
        "7★ 甲+ ember seal ({jia_plus_warmth:.1}) must read noticeably warmer/brighter than 1★ 戊- ({wu_minus_warmth:.1})"
    );
}

#[test]
fn star_tier_sfx_blueprints_register_in_catalog_and_synthesize_clean_pcm() {
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    let expected_ids = ["sfx_star_tier_select", "sfx_star_tier_jia_plus_gong"];

    for id in expected_ids {
        assert!(
            ALL_CANONICAL_SFX_IDS.contains(&id),
            "SFX '{id}' must be registered in xianforge_core::audio::ALL_CANONICAL_SFX_IDS"
        );
        assert!(catalog.has_audio(id), "SFX '{id}' missing from AssetCatalog");
        let a = catalog
            .synthesize_audio(id, 0)
            .unwrap_or_else(|e| panic!("SFX '{id}' failed synthesis: {e}"));
        let b = catalog.synthesize_audio(id, 0).expect("deterministic re-synth");
        assert_eq!(a.left, b.left, "SFX '{id}' must be deterministic");
        assert_eq!(a.right, b.right, "SFX '{id}' must be deterministic");
        assert!(a.left.len() > 2000, "SFX '{id}' too short: {}", a.left.len());
        let peak = a
            .left
            .iter()
            .chain(a.right.iter())
            .map(|s| s.abs())
            .fold(0.0f32, f32::max);
        assert!(peak > 0.05 && peak <= 1.0 && peak.is_finite(), "SFX '{id}' bad peak={peak}");
    }

    let data = GameData::load_embedded().expect("embedded game data");
    let loadout = score_character_loadout(&[], &[]);
    let cards = build_all_tier_preview_cards(&data, loadout).expect("preview cards");
    let mut ui_state = ChallengeDialogueUiState::default();
    apply_challenge_tier_server_msg(
        &mut ui_state,
        &ServerMsg::ChallengeTier(ChallengeTierServerEvent::DialogueOffer(Box::new(
            ChallengeDialogueOfferView {
                kind: DialogueChallengeKind::StarMansion,
                npc_name: "角木蛟星君".into(),
                dialogue_greeting: "请择星级".into(),
                map_id: "M06".into(),
                spawn_id: None,
                floor: None,
                default_star: ChallengeStar::Star4Bing,
                recommended_star: ChallengeStar::Star4Bing,
                highest_cleared_star: None,
                first_clear_stars_mask: 0,
                remaining_daily_quota: 3,
                daily_limit: 3,
                multi_stage_lock: false,
                options: cards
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
                        cleared_before: false,
                    })
                    .collect(),
            },
        ))),
    );
    for star in ChallengeStar::all() {
        let expected = if star == ChallengeStar::Star7JiaPlus {
            "sfx_star_tier_jia_plus_gong"
        } else {
            "sfx_star_tier_select"
        };
        assert_eq!(resolve_star_tier_sfx(star.as_u8()), expected);
        assert_eq!(star_tier_sfx_asset_id(star), expected);
        assert!(select_challenge_star(&mut ui_state, star));
        assert_eq!(take_pending_challenge_sfx(&mut ui_state), Some(expected));
        assert_eq!(take_pending_challenge_sfx(&mut ui_state), None);
    }
}

#[test]
fn egui_dialogue_and_battle_hud_mount_procedural_star_seals_without_panic() {
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    let data = GameData::load_embedded().expect("embedded game data");
    let mut skin = UiSkinCache::default();
    let mut state = ChallengeDialogueUiState::default();

    let loadout = score_character_loadout(&[], &[]);
    let cards = build_all_tier_preview_cards(&data, loadout).expect("preview cards");
    let options: Vec<ChallengeStarOptionView> = cards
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
    apply_challenge_tier_server_msg(
        &mut state,
        &ServerMsg::ChallengeTier(ChallengeTierServerEvent::DialogueOffer(Box::new(
            ChallengeDialogueOfferView {
                kind: DialogueChallengeKind::StarMansion,
                npc_name: "角木蛟星君".into(),
                dialogue_greeting: "择定星级以启阵！".into(),
                map_id: "M06".into(),
                spawn_id: Some(7),
                floor: None,
                default_star: ChallengeStar::Star7JiaPlus,
                recommended_star: ChallengeStar::Star7JiaPlus,
                highest_cleared_star: Some(ChallengeStar::Star6Jia),
                first_clear_stars_mask: ChallengeStar::Star6Jia.bit_mask(),
                remaining_daily_quota: 2,
                daily_limit: 3,
                multi_stage_lock: false,
                options,
            },
        ))),
    );
    state.active_battle_tier = Some(ActiveBattleTierBadge {
        battle_id: 99,
        kind: DialogueChallengeKind::StarMansion,
        star: ChallengeStar::Star7JiaPlus,
        tiangan_label: "甲+".into(),
        equip_summary: "甲级燃魂六件".into(),
        gem_level: 10,
        burn_active: true,
        pet_summary: "甲+ 燃魂九技神宠".into(),
        silver_mult_bps: 28_000,
        material_qty_mult_bps: 26_000,
        extra_roll_summary: "额外 +2 抽".into(),
    });

    let ctx = egui::Context::default();
    let mut outbound = Vec::new();
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        show_battle_tier_hud_badge_with_assets(ui.ctx(), &state, Some((&mut skin, &catalog)));
        show_challenge_dialogue_modal_with_assets(
            ui.ctx(),
            &mut state,
            None,
            &data,
            Some((&mut skin, &catalog)),
            &mut outbound,
        );
    });
    assert!(
        !out.textures_delta.set.is_empty(),
        "rendering XianForge star-tier seal icons must upload procedural textures"
    );
    out.textures_delta.clear();
}
