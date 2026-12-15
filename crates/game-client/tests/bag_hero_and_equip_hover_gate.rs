//! Automated UI Gate: Enlarged Bag 3D Paperdoll + Split Equipment Hover Card
//! (Left = Attributes & Worn Delta, Right = Enlarged 256px-rasterized 3D Equipment Image).

use game_client::bag_panel::BagPanelState;
use game_client::catalog::AssetCatalog;
use game_client::ui::egui_host::EguiHostState;
use game_client::ui::item_icon_cache::ItemIconCache;
use game_client::ui::market_tryon::render_paperdoll_tryon_preview;
use game_client::ui::ui_bag::show_bag_window_with_events;
use game_client::ui::ui_equip_hover::{
    build_equip_hover_model, ensure_equip_hover_preview_tex, render_equip_hover_card,
};
use game_data::{ClassId, EnlightenmentSchool, EquipSlot, GameData, GemKind, Grade};
use shared_proto::{
    AffixRoll, CharSnapshot, CombatStats, EnlightenmentView, EquipSnapshot, HeroAppearance,
    InventoryView, ItemContainer,
};

fn sample_equip(
    id: u64,
    slot: EquipSlot,
    appearance_id: &str,
    grade: Grade,
    equipped: bool,
    burn_active: bool,
) -> EquipSnapshot {
    let item_def_id = appearance_id
        .strip_prefix("app_")
        .map(|rest| format!("eq_{rest}"))
        .unwrap_or_default();
    EquipSnapshot {
        item_id: id,
        item_def_id,
        slot,
        name: format!("{slot:?}"),
        grade,
        appearance_id: appearance_id.to_string(),
        identified: true,
        primary_value: if equipped { 328 } else { 462 },
        secondary_value: if equipped { 288 } else { 415 },
        affixes: vec![AffixRoll { affix_id: "affix_crit".into(), value: 8 }],
        gem_kind: Some(GemKind::Chiyang),
        gem_level: 8,
        potential_active: true,
        activated_war_epoch: Some(1),
        extension_charges: 2,
        burn_active,
        burn_war_epoch: if burn_active { Some(1) } else { None },
        burn_renewal_charges: if burn_active { 1 } else { 0 },
        burn_withered_epoch: None,
        enlightenment: Some(EnlightenmentView {
            school: EnlightenmentSchool::Yanyang,
            grade: Grade::Yi,
            value: 52,
        }),
        tradable: !burn_active && grade.is_tradable(),
        equipped,
        container: if equipped { ItemContainer::Equipped } else { ItemContainer::Bag },
        crafter_name: Some("青莲剑尊".into()),
        crafter_badge: Some("金印·魁首".into()),
        guaranteed_min_grade: None,
    }
}

fn sample_snap_with_gear() -> CharSnapshot {
    let worn_weapon = sample_equip(101, EquipSlot::Weapon, "app_weapon_qingfeng_sword", Grade::Bing, true, false);
    let bag_weapon = sample_equip(202, EquipSlot::Weapon, "app_weapon_xuanyuan", Grade::Jia, false, true);
    CharSnapshot {
        char_id: 77,
        name: "青莲剑客".into(),
        class_id: ClassId::Tianjian,
        sect_chosen: true,
        hero_asset_id: "hero_jianxiake".into(),
        appearance: HeroAppearance::default(),
        talents: vec![],
        skill_points_total: 0,
        unlocked_skills: vec![],
        stats: CombatStats {
            hp: 3200, mp: 1200, patk: 920, pdef: 540, matk: 620, mdef: 490, spd: 460,
            crit_pct: 12, seal_hit_pct: 8, seal_resist_pct: 10, heal_pct: 100,
        },
        map_id: "M01".into(),
        pos_x: 12,
        pos_y: 12,
        silver: 120_000,
        guild_id: None,
        guild_name: None,
        equipment: vec![worn_weapon, bag_weapon],
        artifacts: vec![],
        pets: vec![],
        gems: vec![],
        medicines: vec![],
        spirit_anchor_jades: 2,
        burn_renewal_elixirs: 1,
        crafting_materials: vec![],
        pet_upgrade_pills: 0,
        pet_skill_books: vec![],
        inventory: InventoryView {
            bag_capacity: 60,
            warehouse_capacity: 120,
            stacks: vec![],
            equip_uids: vec![202],
            artifact_uids: vec![],
        },
        daily_quotas: vec![],
        forge_sacrifice: Default::default(),
    }
}

#[test]
fn bag_hero_fullbody_enlarged_without_clipping_and_split_equip_hover_renders_cleanly() {
    let data = GameData::load_embedded().expect("GameData");
    let catalog = AssetCatalog::load_embedded().expect("AssetCatalog");
    let snap = sample_snap_with_gear();

    // 1. Verify enlarged 300x420 fullbody preview fills generously without head/foot clipping
    let img = render_paperdoll_tryon_preview(&catalog, "hero_jianxiake", &[], 14.0, 300, 420)
        .expect("render enlarged hero fullbody");
    assert_eq!((img.width, img.height), (300, 420));
    // Sample edge background luminance vs foreground silhouette to measure vertical fill
    let px_at = |x: u32, y: u32| -> [u8; 3] {
        let idx = ((y * img.width + x) * 4) as usize;
        [img.data[idx], img.data[idx + 1], img.data[idx + 2]]
    };
    let mut min_y = img.height;
    let mut max_y = 0u32;
    for y in 0..img.height {
        // Horizontal neighbor jump detects crisp hero geometry edge while ignoring smooth radial bg glow
        for x in 20..(img.width - 20) {
            let a = px_at(x - 1, y);
            let b = px_at(x, y);
            let jump = (b[0] as i32 - a[0] as i32).abs()
                + (b[1] as i32 - a[1] as i32).abs()
                + (b[2] as i32 - a[2] as i32).abs();
            if jump > 36 {
                min_y = min_y.min(y);
                max_y = max_y.max(y);
                break;
            }
        }
    }
    let fill_ratio = (max_y.saturating_sub(min_y)) as f32 / img.height as f32;
    assert!(
        fill_ratio >= 0.72 && fill_ratio <= 0.96,
        "Expected enlarged fullbody vertical fill in [0.72, 0.96], got {fill_ratio:.3} (min_y={min_y}, max_y={max_y})"
    );
    assert!(min_y >= 4 && max_y <= img.height - 4, "Hero silhouette clipped edge: min_y={min_y}, max_y={max_y}");

    // 2. Verify EquipHoverModel computes burn +10%, delta vs worn, gem, enlightenment & crafter
    let bag_eq = snap.equipment.iter().find(|e| e.item_id == 202).unwrap();
    let def = data.items.resolve(&bag_eq.item_def_id);
    let model = build_equip_hover_model(Some(bag_eq), def, Some(&snap), &data, None, None, "背包中");
    assert_eq!(model.grade, Grade::Jia);
    assert!(model.burn_active);
    assert!(model.delta_primary.unwrap() > 100, "Jia+burn weapon must beat Bing worn weapon: {:?}", model.delta_primary);
    assert!(model.gem_line.as_deref().unwrap_or("").contains("赤阳石"));
    assert!(model.enlightenment_line.as_deref().unwrap_or("").contains("炎阳点化"));
    assert!(model.crafter_inscription.as_deref().unwrap_or("").contains("青莲剑尊"));

    // 3. Verify 256px enlarged equipment preview texture & dual-column render inside Bag at 1280x720
    let host = EguiHostState::new();
    let mut bag_st = BagPanelState::default();
    let mut icons = ItemIconCache::new();
    let mut open = true;
    let mut raw = egui::RawInput::default();
    raw.screen_rect = Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1280.0, 720.0)));

    let mut hover_card_rect = egui::Rect::NOTHING;
    let mut out = host.ctx.run_ui(raw, |ui| {
        let mut outbound = Vec::new();
        let mut events = Vec::new();
        show_bag_window_with_events(
            ui.ctx(), &mut open, &mut bag_st, &snap, &data, Some(&catalog),
            Some(&mut icons), &[], None, &mut outbound, &mut events,
        );
        let tex = ensure_equip_hover_preview_tex(
            ui.ctx(), Some(&mut icons), Some(&catalog), &model.appearance_id,
            model.grade, model.burn_active, model.bound,
        );
        assert!(tex.is_some(), "256px enlarged equipment texture must rasterize");
        egui::Area::new(egui::Id::new("test_equip_hover_card")).show(ui.ctx(), |ui| {
            let resp = ui.scope(|ui| render_equip_hover_card(ui, &model, tex)).response;
            hover_card_rect = resp.rect;
        });
    });
    assert!(!out.shapes.is_empty());
    out.textures_delta.clear();
    assert!(
        hover_card_rect.width() >= 440.0 && hover_card_rect.height() >= 210.0,
        "Split equipment hover card must contain left stats + right 184x184 image: {hover_card_rect:?}"
    );
    let bag_rect = host.ctx.memory(|m| m.area_rect(egui::Id::new("xm_rust_bag_warehouse_market"))).expect("bag rect");
    assert!(bag_rect.width() <= 1080.0 && bag_rect.height() <= 710.0, "Enlarged bag must fit inside 1280x720: {bag_rect:?}");
}
