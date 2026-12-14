//! Tests for `agent-fleet` unified `ItemDefId` pre-war item preparation & market trading planner.

use agent_fleet::{
    plan_pre_war_item_prep, summarize_fleet_item_prep, ItemPrepPolicy, ITEM_BURN_RENEWAL_ELIXIR,
    ITEM_PET_UPGRADE_PILL,
};
use game_data::{ClassId, GameData, Grade};
use shared_proto::{
    CharSnapshot, ClientMsg, CombatStats, HeroAppearance, InventoryAction, InventoryView,
    ItemContainer, ItemStackEntry, MarketItemPayload, MarketListingView,
};

fn build_agent_snap(char_id: u64, silver: u64, stacks: Vec<ItemStackEntry>) -> CharSnapshot {
    CharSnapshot {
        char_id,
        name: format!("仙盟战将{char_id}"),
        class_id: ClassId::Tianjian,
        sect_chosen: true,
        hero_asset_id: "hero_jianxiake".into(),
        appearance: HeroAppearance::default(),
        unlocked_skills: Vec::new(),
        skill_points_total: 8,
        talents: Vec::new(),
        stats: CombatStats::default(),
        map_id: "M01".into(),
        pos_x: 10,
        pos_y: 10,
        silver,
        guild_id: Some(1),
        guild_name: Some("昆仑仙盟".into()),
        equipment: Vec::new(),
        artifacts: Vec::new(),
        pets: Vec::new(),
        gems: Vec::new(),
        medicines: Vec::new(),
        spirit_anchor_jades: 0,
        burn_renewal_elixirs: 0,
        crafting_materials: Vec::new(),
        pet_upgrade_pills: 0,
        pet_skill_books: Vec::new(),
        inventory: InventoryView {
            bag_capacity: 120,
            warehouse_capacity: 200,
            stacks,
            equip_uids: Vec::new(),
            artifact_uids: Vec::new(),
        },
        daily_quotas: Vec::new(),
        forge_sacrifice: Default::default(),
    }
}

#[test]
fn agent_fleet_item_prep_opens_boxes_buys_scarce_elixirs_and_lists_surplus_mats() {
    let data = GameData::load_embedded().expect("game-data");
    let policy = ItemPrepPolicy::default();

    let buyer_snap = build_agent_snap(
        101,
        150_000,
        vec![
            ItemStackEntry {
                item_def_id: "box_forge_material_satchel".into(),
                count: 2,
                bound: false,
                container: ItemContainer::Bag,
            },
            ItemStackEntry {
                item_def_id: "mat_jianzhong_star_steel".into(),
                count: 20,
                bound: false,
                container: ItemContainer::Bag,
            },
        ],
    );

    let listings = vec![
        MarketListingView {
            listing_id: 501,
            seller_char_id: 202,
            seller_name: "丹阁掌柜".into(),
            price_silver: 44_000,
            grade: Grade::Yi,
            category: "treasure".into(),
            sub_category: "burn_renewal".into(),
            item_def_id: ITEM_BURN_RENEWAL_ELIXIR.into(),
            item: MarketItemPayload::Stack {
                item_def_id: ITEM_BURN_RENEWAL_ELIXIR.into(),
                count: 2,
            },
        },
        MarketListingView {
            listing_id: 502,
            seller_char_id: 203,
            seller_name: "百兽商行".into(),
            price_silver: 48_000,
            grade: Grade::Yi,
            category: "treasure".into(),
            sub_category: "pet_elixir".into(),
            item_def_id: ITEM_PET_UPGRADE_PILL.into(),
            item: MarketItemPayload::Stack {
                item_def_id: ITEM_PET_UPGRADE_PILL.into(),
                count: 2,
            },
        },
    ];

    let plan = plan_pre_war_item_prep(&data, &buyer_snap, &listings, &policy);
    assert_eq!(plan.containers_to_open, 2);
    assert!(plan.scarce_item_def_ids.iter().any(|s| s == ITEM_BURN_RENEWAL_ELIXIR));
    assert!(plan.scarce_item_def_ids.iter().any(|s| s == ITEM_PET_UPGRADE_PILL));
    assert_eq!(plan.market_buys_planned, 2);
    assert_eq!(plan.surplus_listings_planned, 1);

    assert!(plan.commands.iter().any(|c| matches!(
        c,
        ClientMsg::Inventory(InventoryAction::OpenContainerItem { item_def_id, qty: 2, .. })
            if item_def_id == "box_forge_material_satchel"
    )));
    assert!(plan.commands.iter().any(|c| matches!(
        c,
        ClientMsg::MarketBuyQty { listing_id: 501, qty: Some(2) }
    )));
    assert!(plan.commands.iter().any(|c| matches!(
        c,
        ClientMsg::MarketListStack { item_def_id, count: 8, .. }
            if item_def_id == "mat_jianzhong_star_steel"
    )));

    let summary = summarize_fleet_item_prep(&[plan]);
    assert_eq!(summary.agents_evaluated, 1);
    assert_eq!(summary.agents_with_scarce_elixirs, 1);
    assert_eq!(summary.total_market_buys, 2);
}
