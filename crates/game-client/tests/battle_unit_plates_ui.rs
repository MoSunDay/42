//! Pure-functional integration tests for battlefield unit overhead vital bars (HP + ally MP)
//! and underfoot single-line nameplates across 10v10 formations, custom 5x3 rows, and PvP sides.

use std::path::PathBuf;

use game_client::battle_scene::BattleClientState;
use game_client::ui::battle_plates::{
    battle_hud_exclusion_rects, compute_battle_plate_layouts, render_battlefield_unit_plates,
};
use game_client::ui::egui_host::EguiHostState;
use game_client::ui::ui_battle_rail::{show_battle_rust_hud_with_assets, BattleRailUiState};
use game_client::AssetCatalog;
use game_data::{ClassId, FormationPos, GameData, Grade, PartyEffectKind};
use shared_proto::{
    BattleContext, BattlePetMeta, BattleSide, BattleSnapshot, BattleUnitSnapshot, ClientMsg,
    ServerMsg, UnitRef,
};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates")
        .parent()
        .expect("repo root")
        .to_path_buf()
}

fn make_unit(
    side: BattleSide,
    slot: u8,
    is_pet: bool,
    name: &str,
    row: u8,
    hp: u32,
    max_hp: u32,
    mp: u32,
    max_mp: u32,
    alive: bool,
) -> BattleUnitSnapshot {
    BattleUnitSnapshot {
        unit_ref: UnitRef { side, slot },
        is_pet,
        name: name.to_string(),
        class_id: if is_pet { None } else { Some(ClassId::Tianjian) },
        asset_id: if is_pet { "pet_paopao".into() } else { "hero_jianxiake".into() },
        hp,
        max_hp,
        mp,
        max_mp,
        rage: if is_pet { 0 } else { 60 },
        max_rage: if is_pet { 0 } else { 150 },
        shield: if slot == 0 && alive { 200 } else { 0 },
        alive,
        summons_used: 1,
        medicines_used: 0,
        turn_medicines_taken: 0,
        statuses: Vec::new(),
        formation_pos: FormationPos { col: slot % 5, row },
        party_effect: PartyEffectKind::Balanced,
        equipped_appearances: Vec::new(),
        appearance: None,
        pet_meta: if is_pet {
            Some(BattlePetMeta {
                skills: Vec::new(),
                grade: Some(Grade::Bing),
                rating_score: 210,
                burn_active: false,
                wild_capture: None,
            })
        } else {
            None
        },
        role_tag: None,
        linked_group: None,
        death_policy: shared_proto::DeathExitPolicy::StayCorpse,
    }
}

fn build_10v10_snapshot(rows_a: [u8; 5], rows_b: [u8; 5]) -> BattleSnapshot {
    let ally_heroes = ["问道星君", "青玄师妹·济世", "仙盟剑首·玄雷", "灵虚真君", "御剑散人"];
    let ally_pets = ["云灵团", "玄甲灵龟", "九尾仙狐", "墨玉玄傀", "青鸾灵雀"];
    let enemy_heroes = ["斗木獬·守御封", "牛金牛·不动剑", "女土蝠·玄阴法", "虚日鼠·御兵医", "危月燕·济世医"];
    let enemy_pets = ["墨玉玄傀", "玄甲灵龟", "幽影幻灵", "百草灵童", "碧水灵蛟"];

    let mut units = Vec::with_capacity(20);
    for col in 0..5u8 {
        let i = usize::from(col);
        let dead_hero = col == 4;
        units.push(make_unit(
            BattleSide::TeamA,
            col,
            false,
            ally_heroes[i],
            rows_a[i],
            if dead_hero { 0 } else { 1800 - u32::from(col) * 150 },
            2200,
            720 - u32::from(col) * 80,
            950,
            !dead_hero,
        ));
        units.push(make_unit(
            BattleSide::TeamA,
            col + 5,
            true,
            ally_pets[i],
            rows_a[i],
            1650 - u32::from(col) * 120,
            2047,
            480 - u32::from(col) * 50,
            638,
            true,
        ));
        units.push(make_unit(
            BattleSide::TeamB,
            col,
            false,
            enemy_heroes[i],
            rows_b[i],
            2100 - u32::from(col) * 100,
            2400,
            800,
            1000,
            true,
        ));
        units.push(make_unit(
            BattleSide::TeamB,
            col + 5,
            true,
            enemy_pets[i],
            rows_b[i],
            1500 - u32::from(col) * 80,
            1900,
            500,
            600,
            true,
        ));
    }

    BattleSnapshot {
        battle_id: 42001,
        turn: 1,
        context: BattleContext::GuildWar { war_epoch: 1, map_id: "M01".to_string() },
        units,
        turn_deadline_secs: 99,
        seed: 42001,
        encounter_summary: None,
    }
}

fn rects_overlap(a: egui::Rect, b: egui::Rect) -> bool {
    let ox = a.max.x.min(b.max.x) - a.min.x.max(b.min.x);
    let oy = a.max.y.min(b.max.y) - a.min.y.max(b.min.y);
    ox > 0.25 && oy > 0.25
}

fn assert_zero_overlap_and_in_bounds(
    layouts: &[game_client::ui::battle_plates::BattleUnitPlateLayout],
    screen: egui::Rect,
    has_active_pet: bool,
) {
    let blocked = battle_hud_exclusion_rects(screen, has_active_pet);
    let mut all_rects = Vec::with_capacity(layouts.len() * 2);
    for l in layouts {
        let mut rects = vec![l.name_rect];
        if l.has_overhead_plate {
            rects.push(l.bar_rect);
        }
        for r in rects {
            assert!(
                r.min.x >= screen.min.x && r.min.y >= screen.min.y
                    && r.max.x <= screen.max.x && r.max.y <= screen.max.y,
                "plate rect {r:?} for {:?} ({}) escaped screen {screen:?}",
                l.unit_ref,
                l.display_name
            );
            for b in blocked {
                assert!(
                    !rects_overlap(r, b),
                    "plate rect {r:?} for {:?} ({}) overlapped HUD exclusion {b:?}",
                    l.unit_ref,
                    l.display_name
                );
            }
            all_rects.push((l.unit_ref, l.display_name.as_str(), r));
        }
    }
    for i in 0..all_rects.len() {
        for j in (i + 1)..all_rects.len() {
            assert!(
                !rects_overlap(all_rects[i].2, all_rects[j].2),
                "overlap between {:?}({}) {:?} and {:?}({}) {:?}",
                all_rects[i].0, all_rects[i].1, all_rects[i].2,
                all_rects[j].0, all_rects[j].1, all_rects[j].2
            );
        }
    }
}

#[test]
fn ten_v_ten_all_unit_names_and_ally_hp_mp_bars_zero_overlap() {
    let data = GameData::load_embedded().expect("embedded GameData");
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    let self_ref = UnitRef { side: BattleSide::TeamA, slot: 0 };
    let mut battle = BattleClientState::new(data, catalog, self_ref, ClassId::Tianjian);
    battle.apply_server_msg(ServerMsg::BattleStart(build_10v10_snapshot([1; 5], [1; 5])));

    for (w, h) in [(1280.0_f32, 720.0_f32), (1440.0, 900.0), (1920.0, 1080.0)] {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
        let layouts = compute_battle_plate_layouts(&battle, screen, None, 0.5);
        assert_eq!(layouts.len(), 20, "all 20 characters & pets must render plates at {w}x{h}");

        let ally_chars = layouts.iter().filter(|l| l.is_ally && !l.is_pet).count();
        let ally_pets = layouts.iter().filter(|l| l.is_ally && l.is_pet).count();
        let enemy_chars = layouts.iter().filter(|l| !l.is_ally && !l.is_pet).count();
        let enemy_pets = layouts.iter().filter(|l| !l.is_ally && l.is_pet).count();
        assert_eq!((ally_chars, ally_pets, enemy_chars, enemy_pets), (5, 5, 5, 5));

        for l in &layouts {
            assert!(!l.display_name.is_empty(), "every unit must have a visible name");
            if l.is_ally {
                assert!(l.show_hp_bar, "ally {:?} ({}) MUST display HP bar", l.unit_ref, l.display_name);
                assert!(l.show_mp_bar, "ally {:?} ({}) MUST display MP bar (蓝条)", l.unit_ref, l.display_name);
                assert!(l.has_overhead_plate);
                assert!(l.mp_frac > 0.0 && l.mp_frac <= 1.0);
                assert!(l.bar_rect.height() >= 15.0, "ally dual HP+MP bar height too small: {}", l.bar_rect.height());
            } else {
                assert!(!l.show_hp_bar, "enemy {:?} MUST NOT display HP bar", l.unit_ref);
                assert!(!l.show_mp_bar, "enemy {:?} should not display ally MP bar", l.unit_ref);
                assert!(!l.has_overhead_plate, "plain enemy without badges/statuses should have no overhead bar plate");
                assert_eq!(l.bar_rect, egui::Rect::NOTHING);
            }
            if !l.alive {
                assert!(l.display_name.ends_with("[倒]"), "downed unit should show [倒] tag");
                assert_eq!(l.hp_frac, 0.0);
            }
        }
        assert_zero_overlap_and_in_bounds(&layouts, screen, true);
    }
}

#[test]
fn custom_5x3_back_row_and_pvp_teamb_ally_perspective() {
    let data = GameData::load_embedded().expect("embedded GameData");
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    // Player defending as TeamB with extreme row=2 back-row placements
    let self_ref = UnitRef { side: BattleSide::TeamB, slot: 2 };
    let mut battle = BattleClientState::new(data, catalog, self_ref, ClassId::Tianjian);
    battle.apply_server_msg(ServerMsg::BattleStart(build_10v10_snapshot([2, 1, 0, 1, 2], [2, 2, 1, 0, 2])));

    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0));
    let layouts = compute_battle_plate_layouts(&battle, screen, None, 0.25);
    assert_eq!(layouts.len(), 20, "row=2 edge units must NOT be dropped");

    for l in &layouts {
        let expect_ally = l.unit_ref.side == BattleSide::TeamB;
        assert_eq!(l.is_ally, expect_ally);
        assert_eq!(l.show_hp_bar, expect_ally, "only allies (TeamB) may show HP bar");
        assert_eq!(l.show_mp_bar, expect_ally, "all TeamB allies (heroes + pets) must show MP bar");
    }
    assert_zero_overlap_and_in_bounds(&layouts, screen, true);
}

#[test]
fn egui_full_10v10_battle_hud_paints_all_plates_with_cjk_font() {
    let font_bytes = std::fs::read(repo_root().join("web-client/fonts/xianmeng_cjk.otf")).expect("CJK font");
    let mut host = EguiHostState::new();
    host.install_cjk_font(font_bytes).expect("install CJK font");

    let data = GameData::load_embedded().expect("embedded GameData");
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    let self_ref = UnitRef { side: BattleSide::TeamA, slot: 0 };
    let mut battle = BattleClientState::new(data, catalog.clone(), self_ref, ClassId::Tianjian);
    battle.apply_server_msg(ServerMsg::BattleStart(build_10v10_snapshot([1; 5], [1; 5])));

    let mut rail_ui = BattleRailUiState::default();
    let mut outbound: Vec<ClientMsg> = Vec::new();
    let mut rendered_count = 0usize;
    let mut ally_mp_count = 0usize;

    let mut out = host.run_frame(1440, 900, 1.0, |ui, _, _| {
        show_battle_rust_hud_with_assets(
            ui.ctx(),
            &mut battle,
            &mut rail_ui,
            |_, _, _| None,
            Some(&catalog),
            None,
            None,
            &mut outbound,
        );
        let layouts = render_battlefield_unit_plates(ui.ctx(), &battle, None, 0.5);
        rendered_count = layouts.len();
        ally_mp_count = layouts.iter().filter(|l| l.is_ally && l.show_mp_bar).count();
        assert_zero_overlap_and_in_bounds(&layouts, ui.ctx().content_rect(), true);
    });
    assert!(!out.shapes.is_empty());
    assert_eq!(rendered_count, 20);
    assert_eq!(ally_mp_count, 10, "all 5 ally heroes + 5 ally pets must render MP bars");
    out.textures_delta.clear();
}
