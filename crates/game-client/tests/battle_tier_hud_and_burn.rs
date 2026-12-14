//! Verifies in-battle XianTier HUD star badge, settlement banner highlight, and 3D battle scene
//! burn/potential visual contrast across `1★ 戊-`, `6★ 甲`, and `7★ 甲+`.

use game_ai::{build_star_mansion_squad_with_star, StarMansionFormation};
use game_client::assets::catalog::AssetCatalog;
use game_client::battle_scene::BattleClientState;
use game_client::ui::challenge_tier_state::{
    apply_challenge_tier_server_msg, ChallengeDialogueUiState,
};
use game_client::ui::ui_battle_tier_hud::{
    format_star_glyphs, render_reward_line_highlighted, show_battle_tier_hud_badge,
};
use game_core::{assemble_tiered_npc_unit, BattleEngine, BattleInitState};
use game_data::{ChallengeStar, ClassId, DialogueChallengeKind, GameData};
use shared_proto::{
    BattleContext, BattleSide, ChallengeTierServerEvent, ServerMsg, UnitRef,
};
use xiantier::BPS_SCALE;

#[test]
fn headless_egui_renders_battle_tier_badge_and_settlement_highlights_across_anchors() {
    let ctx = egui::Context::default();
    let mut state = ChallengeDialogueUiState::default();

    for (star, badge, gem_level, burn_active, mult) in [
        (ChallengeStar::Star1WuMinus, "戊-", 0u8, false, 6_000u32),
        (ChallengeStar::Star6Jia, "甲", 6u8, false, 20_000u32),
        (ChallengeStar::Star7JiaPlus, "甲+", 10u8, true, 28_000u32),
    ] {
        assert_eq!(format_star_glyphs(star).chars().count(), usize::from(star.as_u8()));
        apply_challenge_tier_server_msg(
            &mut state,
            &ServerMsg::ChallengeTier(ChallengeTierServerEvent::BattleTierAssigned {
                battle_id: 700 + u64::from(star.as_u8()),
                kind: DialogueChallengeKind::StarMansion,
                star,
                tiangan_label: badge.into(),
                equip_summary: format!("{badge}全套装备"),
                gem_level,
                burn_active,
                pet_summary: format!("{badge}灵兽"),
                silver_mult_bps: mult,
                material_qty_mult_bps: mult,
                extra_roll_summary: "额外掉落".into(),
            }),
        );

        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            show_battle_tier_hud_badge(ui.ctx(), &state);
            egui::Window::new("settlement_preview").show(ui.ctx(), |ui| {
                render_reward_line_highlighted(
                    ui,
                    &format!("【{}★ {badge}｜银两×{:.2} · 材料×{:.2} · 至宝×2.20】", star.as_u8(), mult as f32 / 10_000.0, mult as f32 / 10_000.0),
                );
                if burn_active {
                    render_reward_line_highlighted(ui, "【首通荣誉 · 二十八宿 · 7★ 甲+】破境留名！");
                }
                render_reward_line_highlighted(ui, "银两 +50400");
            });
        });
        assert!(!out.shapes.is_empty(), "battle tier HUD & settlement must paint shapes for {star:?}");
        out.textures_delta.clear();
    }
}

#[test]
fn battle_scene_draw_requests_ignite_7star_burn_heroes_and_pets_while_keeping_1star_and_6star_unburned() {
    let data = GameData::load_embedded().unwrap();

    for (star, expected_burn_count) in [
        (ChallengeStar::Star1WuMinus, 0usize),
        (ChallengeStar::Star6Jia, 0usize),
        (ChallengeStar::Star7JiaPlus, 10usize), // 5 burned Jia+ heroes + 5 burned Jia+ pets
    ] {
        let mut units = vec![assemble_tiered_npc_unit(
            &data,
            UnitRef { side: BattleSide::TeamA, slot: 0 },
            "测绘剑修",
            ClassId::Tianjian,
            &[],
            &[],
            &[(91_001, "pet_yunling")],
            ChallengeStar::Star4Bing,
            BPS_SCALE,
            101,
        )
        .unwrap()];
        units.extend(build_star_mansion_squad_with_star(
            &data,
            StarMansionFormation::AzureDragonControl,
            star,
            BattleSide::TeamB,
            777,
        ));
        let init = BattleInitState::new(
            1,
            BattleContext::PveActivity {
                activity_id: "star_mansions".into(),
                stage: 1,
            },
            777,
            units,
        );
        let engine = BattleEngine::new(init, &data).unwrap();
        let snap = engine.snapshot();

        let catalog = AssetCatalog::load_embedded().unwrap();
        let mut client = BattleClientState::new(
            data.clone(),
            catalog,
            UnitRef { side: BattleSide::TeamA, slot: 0 },
            ClassId::Tianjian,
        );
        client.apply_server_msg(ServerMsg::BattleStart(snap));
        let (_cam, draws) = client.build_25d_battle_draws(1.25);

        let ignited_units = draws
            .iter()
            .filter(|d| !d.asset_id.starts_with("__vfx_fx__:") && d.potential_ignited)
            .count();
        let burn_rings = draws
            .iter()
            .filter(|d| d.asset_id == "__vfx_fx__:circle:lotus" && d.dye_tint[0] > 0.9 && d.dye_tint[1] < 0.45)
            .count();

        assert_eq!(
            ignited_units, expected_burn_count,
            "potential_ignited unit count mismatch for {star:?}"
        );
        let min_rings = if expected_burn_count == 0 { 0 } else { expected_burn_count - 1 };
        assert!(
            burn_rings >= min_rings && burn_rings <= expected_burn_count,
            "ember burn foot-ring count mismatch for {star:?}: got {burn_rings}"
        );
    }
}
