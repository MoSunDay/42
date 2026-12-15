//! Pure-Rust client UI tests for the Equipment Forge Sacrifice (`打造祭炼炉`) widget
//! across BOTH Growth Forge Workshop and XianLife Master Forge (`tab_equip_forge`).

use game_client::growth_panel::{GrowthPanelState, GrowthTab};
use game_client::ui::life_state::LifeClientState;
use game_client::ui::life_workbench::tab_equip_forge::render_equip_forge_tab;
use game_client::ui::life_workbench::{cached_client_life_spec, LifeWorkbenchSelection};
use game_client::ui::ui_forge_sacrifice::{
    collect_sacrifice_eligible_equips, format_sacrifice_counts_line, format_sacrifice_floor_badge,
};
use game_client::ui::ui_growth::render_growth_egui_frame;
use game_data::{ClassId, EquipSlot, GameData, Grade};
use shared_proto::{
    CharSnapshot, ClientMsg, CombatStats, EquipSnapshot, ForgeSacrificeSnapshot, HeroAppearance,
    InventoryView, ItemContainer, LifeProfileView, WireLifeSkillKind,
};

fn make_eq(id: u64, slot: EquipSlot, grade: Grade, identified: bool, equipped: bool) -> EquipSnapshot {
    EquipSnapshot {
        item_id: id,
        item_def_id: "eq_armor_qingyun_robe".into(),
        slot,
        name: format!("{}·青云道袍", grade.zh_title()),
        grade,
        appearance_id: "app_armor_qingyun_robe".into(),
        identified,
        primary_value: 215,
        secondary_value: 555,
        affixes: vec![],
        gem_kind: None,
        gem_level: 0,
        potential_active: false,
        activated_war_epoch: None,
        extension_charges: 0,
        burn_active: false,
        burn_war_epoch: None,
        burn_renewal_charges: 0,
        burn_withered_epoch: None,
        enlightenment: None,
        tradable: identified && grade.is_tradable(),
        equipped,
        container: if equipped { ItemContainer::Equipped } else { ItemContainer::Bag },
        crafter_name: None,
        crafter_badge: None,
        guaranteed_min_grade: if identified { None } else { Some(Grade::Yi) },
    }
}

fn sample_snap(pool: ForgeSacrificeSnapshot) -> CharSnapshot {
    CharSnapshot {
        char_id: 77,
        name: "祭炼验真侠".into(),
        class_id: ClassId::Tianjian,
        sect_chosen: true,
        hero_asset_id: "char_tianjian_hero".into(),
        appearance: HeroAppearance::default(),
        unlocked_skills: vec![],
        skill_points_total: 6,
        talents: vec![],
        stats: CombatStats::default(),
        map_id: "M01".into(),
        pos_x: 10,
        pos_y: 10,
        silver: 100_000,
        guild_id: None,
        guild_name: None,
        equipment: vec![
            make_eq(1, EquipSlot::Armor, Grade::Ding, true, false),
            make_eq(2, EquipSlot::Armor, Grade::Bing, true, false),
            make_eq(3, EquipSlot::Weapon, Grade::Yi, true, false),
            make_eq(4, EquipSlot::Helmet, Grade::Jia, true, true),
            make_eq(5, EquipSlot::Boots, Grade::Wu, false, false),
        ],
        artifacts: vec![],
        pets: vec![],
        gems: vec![],
        medicines: vec![],
        spirit_anchor_jades: 0,
        burn_renewal_elixirs: 0,
        crafting_materials: vec![],
        pet_upgrade_pills: 0,
        pet_skill_books: vec![],
        inventory: InventoryView::default(),
        forge_sacrifice: pool,
        daily_quotas: vec![],
    }
}

#[test]
fn forge_sacrifice_ui_helpers_and_both_forge_tabs_render_cleanly() {
    let data = GameData::load_embedded().unwrap();
    let pool = ForgeSacrificeSnapshot {
        bing_count: 5,
        yi_count: 1,
        jia_count: 0,
        sacrifice_value: 10,
        max_value: 100,
        guaranteed_min_grade: Some(Grade::Yi),
    };
    assert_eq!(format_sacrifice_counts_line(&pool), "已祭炼：丙 ×5  ｜  乙 ×1  ｜  甲 ×0");
    assert_eq!(format_sacrifice_floor_badge(&pool), "保底：不低于乙品");

    let snap = sample_snap(pool);
    // Only identified unequipped Bing (#2) and Yi (#3) qualify; Ding (#1), equipped Jia (#4), blank (#5) excluded.
    let eligible = collect_sacrifice_eligible_equips(&snap);
    let ids: Vec<u64> = eligible.iter().map(|e| e.item_id).collect();
    assert_eq!(ids, vec![2, 3]);

    // GrowthPanelState request validation + command emission
    let mut growth = GrowthPanelState::new(data.clone());
    growth.sync_char(snap.clone());
    growth.active_tab = GrowthTab::ForgeWorkshop;
    assert_eq!(growth.forge_sacrifice_snapshot(), pool);
    assert!(growth.request_sacrifice_equipment_for_forge(1).is_err());
    assert!(growth.request_sacrifice_equipment_for_forge(4).is_err());
    assert_eq!(
        growth.request_sacrifice_equipment_for_forge(2).unwrap(),
        ClientMsg::SacrificeEquipmentForForge { item_id: 2 }
    );

    // Full cap rejects further sacrifice requests
    let mut full_snap = snap.clone();
    full_snap.forge_sacrifice = ForgeSacrificeSnapshot {
        bing_count: 0,
        yi_count: 0,
        jia_count: 4,
        sacrifice_value: 100,
        max_value: 100,
        guaranteed_min_grade: Some(Grade::Jia),
    };
    growth.sync_char(full_snap);
    assert!(growth.request_sacrifice_equipment_for_forge(2).is_err());

    // Render Growth Forge Workshop tab cleanly in headless egui
    growth.sync_char(snap.clone());
    let ctx = egui::Context::default();
    let mut outbound = Vec::new();
    let shapes = render_growth_egui_frame(&ctx, &mut growth, &mut outbound);
    assert!(shapes > 10, "Growth ForgeWorkshop with sacrifice panel must emit shapes");

    // Render XianLife Master Forge tab cleanly in headless egui
    let spec = cached_client_life_spec(&data);
    let mut life_state = LifeClientState::default();
    life_state.profile = LifeProfileView {
        profession: Some(WireLifeSkillKind::EquipForge),
        current_vigor: 300,
        max_vigor: 1000,
        ..LifeProfileView::default()
    };
    let mut sel = LifeWorkbenchSelection::default();
    let raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0))),
        ..Default::default()
    };
    let mut out = ctx.run_ui(raw, |ui| {
        egui::CentralPanel::default().show(ui, |ui| {
            render_equip_forge_tab(ui, &mut life_state, &mut sel, &snap, &data, spec, None, None, &mut outbound);
        });
    });
    assert!(out.shapes.len() > 10, "XianLife EquipForge tab with sacrifice panel must emit shapes");
    out.textures_delta.clear();
}
