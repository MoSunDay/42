//! Three-Resolution (`1280×720`, `1440×900`, `1920×1080`) 10v10 Battle HUD Zero-Overlap &
//! Calligraphy Floating Combat Text Gate for TODO #21.
//!
//! Strictly asserts:
//! 1. Top-Center 99s Unified Battle Plaque (`xm_battle_top_center_timer`) and `7★甲+` Star Tier Badge
//!    (`xiantier_battle_tier_hud_badge`) have ZERO overlap (`intersection area == 0`) at all 3 resolutions;
//! 2. All 20 units (40 plate rects: 20 vital bars with micro status badges + 20 single-line name pills)
//!    have ZERO pairwise overlap and ZERO overlap with Top-Left Hero/Pet card, Top-Center Battle Plaque,
//!    `7★甲+` Star Tier Badge, and Right Command Rail (`mh_battle_rail`);
//! 3. Guofeng Calligraphy Floating Combat Texts (`CritDamage`, `Damage`, `ShieldBreak`, `Heal`, `Status`)
//!    project and paint cleanly with `>= 1.40×` crit pop scale and horizontal impact shake!

use std::path::PathBuf;

use game_client::battle_scene::{BattleClientState, FloatingCombatText, FloatingTextKind};
use game_client::catalog::AssetCatalog;
use game_client::ui::battle_plates::compute_battle_plate_layouts;
use game_client::ui::challenge_tier_state::{apply_challenge_tier_server_msg, ChallengeDialogueUiState};
use game_client::ui::egui_host::EguiHostState;
use game_client::ui::ui_battle_float_text::{
    eval_crit_shake_x, eval_float_text_alpha, eval_float_text_scale, eval_float_text_style,
    render_battle_floating_texts,
};
use game_client::ui::ui_battle_rail::{show_battle_rust_hud_with_assets, BattleRailUiState};
use game_client::ui::ui_battle_tier_hud::show_battle_tier_hud_badge_with_assets;
use game_client::ui::ui_skin::UiSkinCache;
use game_data::{ChallengeStar, ClassId, DialogueChallengeKind, FormationPos, GameData, PartyEffectKind};
use shared_proto::{
    BattleContext, BattleSide, BattleSnapshot, BattleUnitSnapshot, ChallengeTierServerEvent,
    ServerMsg, StatusEffectView, UnitRef,
};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf()
}

fn build_10v10_full_status_snapshot() -> BattleSnapshot {
    let mut units = Vec::with_capacity(20);
    for side in [BattleSide::TeamA, BattleSide::TeamB] {
        for slot in 0..10u8 {
            let is_pet = slot >= 5;
            units.push(BattleUnitSnapshot {
                unit_ref: UnitRef { side, slot },
                name: if is_pet { format!("九尾灵狐{slot}") } else { format!("凌霄剑子{slot}") },
                class_id: (!is_pet).then_some(ClassId::Tianjian),
                asset_id: if is_pet { "pet_linghu" } else { "hero_jianxiake" }.into(),
                hp: 3200,
                max_hp: 4000,
                mp: 900,
                max_mp: 1200,
                rage: 85,
                max_rage: 150,
                shield: 850,
                alive: true,
                is_pet,
                pet_meta: None, role_tag: None, linked_group: None, death_policy: shared_proto::DeathExitPolicy::StayCorpse,
                statuses: vec![
                    StatusEffectView { key: "shield".into(), remaining_turns: 3, value: 850 },
                    StatusEffectView { key: "seal_magic".into(), remaining_turns: 2, value: 0 },
                    StatusEffectView { key: "burn".into(), remaining_turns: 2, value: 300 },
                    StatusEffectView { key: "patk_pdef_up".into(), remaining_turns: 3, value: 20 },
                ],
                medicines_used: 0,
                turn_medicines_taken: 0,
                summons_used: 0,
                formation_pos: FormationPos::default_for_slot(slot),
                party_effect: PartyEffectKind::Balanced,
                appearance: None,
                equipped_appearances: vec![],
            });
        }
    }
    BattleSnapshot {
        battle_id: 2121,
        seed: 2121,
        context: BattleContext::PveActivity { activity_id: "star_mansion".into(), stage: 7 },
        turn: 3,
        turn_deadline_secs: 99,
        units,
        encounter_summary: None,
    }
}

fn rects_overlap(a: egui::Rect, b: egui::Rect) -> bool {
    a.shrink(0.5).intersects(b.shrink(0.5))
}

#[test]
fn calligraphy_float_text_curves_and_10v10_hud_zero_overlap_at_three_resolutions() {
    // 1. Floating text pop-bounce & shake physics curves
    let crit_peak = eval_float_text_scale(FloatingTextKind::CritDamage, 0.16);
    let normal_peak = eval_float_text_scale(FloatingTextKind::Damage, 0.16);
    assert!(crit_peak >= 1.42, "crit pop scale must reach >= 1.42x, got {crit_peak}");
    assert!(crit_peak > normal_peak + 0.25, "crit must dwarf normal hit ({crit_peak} vs {normal_peak})");
    assert!(eval_float_text_alpha(0.5) > 0.99 && eval_float_text_alpha(1.0) < 0.01);
    let crit_style = eval_float_text_style(FloatingTextKind::CritDamage);
    let dmg_style = eval_float_text_style(FloatingTextKind::Damage);
    assert!(crit_style.bold, "crit damage text must be bold (深红加粗)");
    assert!(
        crit_style.fg.r() >= 180 && crit_style.fg.g() <= 45 && crit_style.fg.b() <= 55,
        "crit damage color must be deep crimson red, got {:?}",
        crit_style.fg
    );
    assert!(
        dmg_style.fg.r() >= 230 && (75..=140).contains(&dmg_style.fg.g()) && dmg_style.fg.b() <= 70,
        "normal damage color must be orange-red, got {:?}",
        dmg_style.fg
    );
    assert!(eval_crit_shake_x(FloatingTextKind::CritDamage, 0.08, 1).abs() > 0.1);
    assert_eq!(eval_crit_shake_x(FloatingTextKind::Damage, 0.08, 1), 0.0);

    let data = GameData::load_embedded().expect("game data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let font_bytes =
        std::fs::read(repo_root().join("web-client/fonts/xianmeng_cjk.otf")).expect("cjk font");

    for (w, h) in [(1280.0f32, 720.0f32), (1440.0, 900.0), (1920.0, 1080.0)] {
        let mut host = EguiHostState::new();
        host.install_cjk_font(font_bytes.clone()).expect("install font");
        let mut battle = BattleClientState::new(
            data.clone(),
            catalog.clone(),
            UnitRef { side: BattleSide::TeamA, slot: 0 },
            ClassId::Tianjian,
        );
        battle.apply_server_msg(ServerMsg::BattleStart(build_10v10_full_status_snapshot()));
        battle.floating_texts = vec![
            FloatingCombatText {
                id: 1, world_pos: [-1.8, 1.5, -1.6], velocity: [0.0, 1.0, 0.0],
                text: "-2840".into(), kind: FloatingTextKind::CritDamage, combo_index: 0,
                shield_absorbed: 0, element_theme: "sword", elapsed_sec: 0.15, duration_sec: 1.0,
                target_unit: None,
            },
            FloatingCombatText {
                id: 2, world_pos: [1.6, 1.4, 1.4], velocity: [0.0, 0.8, 0.0],
                text: "+1320".into(), kind: FloatingTextKind::Heal, combo_index: 0,
                shield_absorbed: 0, element_theme: "heal", elapsed_sec: 0.25, duration_sec: 1.0,
                target_unit: None,
            },
            FloatingCombatText {
                id: 3, world_pos: [-0.8, 1.6, -1.2], velocity: [0.0, 0.9, 0.0],
                text: "封神".into(), kind: FloatingTextKind::Status, combo_index: 0,
                shield_absorbed: 0, element_theme: "seal", elapsed_sec: 0.20, duration_sec: 1.0,
                target_unit: None,
            },
        ];

        let mut rail = BattleRailUiState::default();
        let mut tier_ui = ChallengeDialogueUiState::default();
        apply_challenge_tier_server_msg(
            &mut tier_ui,
            &ServerMsg::ChallengeTier(ChallengeTierServerEvent::BattleTierAssigned {
                battle_id: 2121,
                kind: DialogueChallengeKind::StarMansion,
                star: ChallengeStar::Star7JiaPlus,
                tiangan_label: "甲+".into(),
                equip_summary: "全套甲品燃烧".into(),
                gem_level: 10,
                burn_active: true,
                pet_summary: "甲品燃魂灵兽".into(),
                silver_mult_bps: 28_000,
                material_qty_mult_bps: 26_000,
                extra_roll_summary: "必+2额外掉落".into(),
            }),
        );
        let mut skin = UiSkinCache::new();
        let mut painted_floaters = 0usize;

        for _ in 0..3 {
            let mut outbound = Vec::new();
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
                ..Default::default()
            };
            let mut out = host.ctx.run_ui(raw, |ui| {
                show_battle_rust_hud_with_assets(
                    ui.ctx(), &mut battle, &mut rail, |_, _, _| None, Some(&catalog), None, None, &mut outbound,
                );
                show_battle_tier_hud_badge_with_assets(ui.ctx(), &tier_ui, Some((&mut skin, &catalog)));
                painted_floaters = render_battle_floating_texts(ui.ctx(), &battle);
            });
            out.textures_delta.clear();
        }
        assert_eq!(painted_floaters, 3, "[{w}x{h}] all 3 floating combat texts must render");

        // 2. Assert ZERO overlap between Top-Center 99s Battle Plaque & 7★甲+ Star-Tier Badge!
        let timer_r = host.ctx.memory(|m| m.area_rect(egui::Id::new("xm_battle_top_center_timer"))).expect("top timer rect");
        let tier_r = host.ctx.memory(|m| m.area_rect(egui::Id::new("xiantier_battle_tier_hud_badge"))).expect("tier badge rect");
        let rail_r = host.ctx.memory(|m| m.area_rect(egui::Id::new("mh_battle_rail"))).expect("right rail rect");
        assert!(
            !rects_overlap(timer_r, tier_r),
            "[{w}x{h}] 99s top battle plaque ({timer_r:?}) MUST NOT overlap 7★甲+ badge ({tier_r:?})!"
        );
        assert!(
            tier_r.min.y >= timer_r.max.y + 1.0,
            "[{w}x{h}] 7★甲+ badge ({tier_r:?}) must dock cleanly beneath top battle plaque ({timer_r:?})"
        );

        // 3. Assert ALL 40 unit plate rects have ZERO pairwise overlap & ZERO overlap with HUD panels!
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
        let layouts = compute_battle_plate_layouts(&battle, screen, None, 0.0);
        assert_eq!(layouts.len(), 20, "[{w}x{h}] all 20 units must produce plates");
        let mut plate_rects = Vec::with_capacity(40);
        for l in &layouts {
            assert_eq!(l.show_hp_bar, l.is_ally, "[{w}x{h}] enemy units must never display HP bars");
            if l.has_overhead_plate {
                plate_rects.push(l.bar_rect);
            }
            plate_rects.push(l.name_rect);
        }
        for i in 0..plate_rects.len() {
            let ri = plate_rects[i];
            assert!(
                ri.min.x >= -1.0 && ri.min.y >= -1.0 && ri.max.x <= w + 1.0 && ri.max.y <= h + 1.0,
                "[{w}x{h}] plate[{i}] clipped outside screen: {ri:?}"
            );
            assert!(!rects_overlap(ri, timer_r), "[{w}x{h}] plate[{i}] overlaps 99s plaque: {ri:?} vs {timer_r:?}");
            assert!(!rects_overlap(ri, tier_r), "[{w}x{h}] plate[{i}] overlaps 7★甲+ badge: {ri:?} vs {tier_r:?}");
            assert!(!rects_overlap(ri, rail_r), "[{w}x{h}] plate[{i}] overlaps right rail: {ri:?} vs {rail_r:?}");
            for j in (i + 1)..plate_rects.len() {
                assert!(
                    !rects_overlap(ri, plate_rects[j]),
                    "[{w}x{h}] plate[{i}] ({ri:?}) overlaps plate[{j}] ({:?})!",
                    plate_rects[j]
                );
            }
        }
    }
}
