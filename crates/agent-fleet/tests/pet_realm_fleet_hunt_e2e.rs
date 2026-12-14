//! Verification suite for `agent-fleet` `pet_realm_hunt` planner & live gateway integration.

use agent_fleet::{
    plan_pet_realm_hunt, summarize_fleet_pet_realm_hunt, JADE_NET_ITEM_ID, ROPE_ITEM_ID,
};
use game_data::{ClassId, GameData, Grade, PetRole};
use shared_proto::{
    CharSnapshot, ClientMsg, CombatStats, InventoryView, ItemContainer, ItemStackEntry,
    PetRatingBreakdown, PetRealmSpawnState, PetRealmSpawnView, PetSnapshot,
};

fn mk_pet(
    pet_id: u64,
    grade: Grade,
    rating: u16,
    skills: Vec<&str>,
    slot: Option<u8>,
) -> PetSnapshot {
    PetSnapshot {
        pet_id,
        archetype_id: "pet_jiuwei_fox".into(),
        name: format!("灵兽{pet_id}"),
        role: PetRole::MagicFinisher,
        grade,
        aptitude: 112,
        traits: vec![],
        skills: skills.into_iter().map(str::to_string).collect(),
        rating_score: rating,
        rating_breakdown: PetRatingBreakdown::default(),
        generation: 1,
        burn_active: false,
        burn_war_epoch: None,
        stats: CombatStats::default(),
        loadout_slot: slot,
        tradable: matches!(grade, Grade::Bing | Grade::Yi | Grade::Jia),
    }
}

fn mk_agent_snap(
    char_id: u64,
    map_id: &str,
    silver: u64,
    pets: Vec<PetSnapshot>,
    rope: u32,
    net: u32,
    lure: u32,
) -> CharSnapshot {
    let mut stacks = Vec::new();
    if rope > 0 {
        stacks.push(ItemStackEntry {
            item_def_id: ROPE_ITEM_ID.into(),
            count: rope,
            bound: true,
            container: ItemContainer::Bag,
        });
    }
    if net > 0 {
        stacks.push(ItemStackEntry {
            item_def_id: JADE_NET_ITEM_ID.into(),
            count: net,
            bound: false,
            container: ItemContainer::Bag,
        });
    }
    if lure > 0 {
        stacks.push(ItemStackEntry {
            item_def_id: "item_pet_lure_incense".into(),
            count: lure,
            bound: true,
            container: ItemContainer::Bag,
        });
    }
    CharSnapshot {
        char_id,
        name: format!("寻灵道友{char_id}"),
        class_id: ClassId::Tianjian,
        sect_chosen: true,
        appearance: Default::default(),
        hero_asset_id: "hero_jianxiake".into(),
        unlocked_skills: vec![],
        skill_points_total: 6,
        talents: vec![],
        stats: CombatStats::default(),
        map_id: map_id.into(),
        pos_x: 11,
        pos_y: 9,
        silver,
        guild_id: None,
        guild_name: None,
        equipment: vec![],
        artifacts: vec![],
        pets,
        gems: vec![],
        medicines: vec![],
        spirit_anchor_jades: 0,
        burn_renewal_elixirs: 0,
        crafting_materials: vec![],
        pet_upgrade_pills: 2,
        pet_skill_books: vec![],
        inventory: InventoryView {
            stacks,
            ..InventoryView::default()
        },
        daily_quotas: vec![],
        forge_sacrifice: Default::default(),
    }
}

#[test]
fn fleet_pet_realm_hunt_planner_recycles_fodder_fuses_or_lists_bing_plus_and_rushes_hourly_spawn() {
    let data = GameData::load_embedded().expect("embedded GameData");
    let hourly = vec![PetRealmSpawnView {
        spawn_id: 5001,
        wave_hour_epoch: 472_240,
        archetype_id: "pet_zidian_jiao".into(),
        pet_name: "紫电蛟龙".into(),
        asset_id: "pet_zidian_jiao".into(),
        grade: Grade::Yi,
        rating_score: 176,
        pos_x: 28,
        pos_y: 21,
        state: PetRealmSpawnState::Available,
        engaged_by_name: None,
        expires_at_ms: 1_900_000_000_000,
    }];

    // Agent 1 (Pet Trader): releases 2 Wu/Ding fodder, lists spare tradable Yi on market, enters L01, burns lure, rushes spawn 5001
    let trader_snap = mk_agent_snap(
        1,
        "M01",
        60_000,
        vec![
            mk_pet(10, Grade::Jia, 210, vec!["p_aoe_flame_high", "p_crit_high"], Some(0)),
            mk_pet(11, Grade::Yi, 168, vec!["p_aoe_thunder_high", "p_speed_high"], None),
            mk_pet(12, Grade::Ding, 88, vec!["p_aoe_flame_low"], None),
            mk_pet(13, Grade::Wu, 64, vec!["p_crit_low"], None),
        ],
        6,
        2,
        1,
    );
    let p1 = plan_pet_realm_hunt(&data, &trader_snap, &hourly, false, true);
    assert_eq!(p1.fodder_released, 2);
    assert_eq!(p1.bing_plus_kept, 2);
    assert_eq!(p1.planned_market_listings, 1);
    assert!(p1.should_enter_l01);
    assert!(p1.should_use_lure);
    assert_eq!(p1.target_hourly_spawn_id, Some(5001));
    assert!(p1.commands.iter().any(|c| matches!(c, ClientMsg::ReleasePet { pet_id: 12 })));
    assert!(p1.commands.iter().any(|c| matches!(c, ClientMsg::MarketListItem { item_id: 11, .. })));
    assert!(p1.commands.iter().any(|c| matches!(c, ClientMsg::EngagePetRealmSpawn { spawn_id: 5001 })));

    // Agent 2 (War Commander): fuses two multi-skill spare Bing+ summons instead of selling
    let war_snap = mk_agent_snap(
        2,
        "L01",
        80_000,
        vec![
            mk_pet(20, Grade::Jia, 215, vec!["p_aoe_flame_high", "p_crit_high"], Some(0)),
            mk_pet(21, Grade::Bing, 134, vec!["p_magic_amp_low", "p_aoe_flame_low"], None),
            mk_pet(22, Grade::Bing, 130, vec!["p_swift_low", "p_perception_low"], None),
        ],
        4,
        1,
        0,
    );
    let p2 = plan_pet_realm_hunt(&data, &war_snap, &hourly, true, false);
    assert_eq!(p2.planned_fusions, 1);
    assert!(!p2.should_enter_l01, "already inside L01");
    assert!(!p2.should_use_lure, "lure already active");
    assert!(p2.commands.iter().any(|c| matches!(c, ClientMsg::FusePets { main_pet_id: 21, sub_pet_id: 22 })));

    // Agent 3 (Full 20/20 Bing+ roster): respects 20-pet cap and does NOT enter or rush spawn
    let full_pets: Vec<PetSnapshot> = (0..20)
        .map(|i| mk_pet(100 + i, Grade::Bing, 135, vec!["p_crit_low"], Some(i as u8)))
        .collect();
    let full_snap = mk_agent_snap(3, "M01", 40_000, full_pets, 5, 2, 1);
    let p3 = plan_pet_realm_hunt(&data, &full_snap, &hourly, false, false);
    assert!(!p3.should_enter_l01);
    assert_eq!(p3.target_hourly_spawn_id, None);

    let summary = summarize_fleet_pet_realm_hunt(&[p1, p2, p3]);
    assert_eq!(summary.agents_evaluated, 3);
    assert_eq!(summary.agents_entering_l01, 1);
    assert_eq!(summary.agents_rushing_hourly_spawn, 2);
    assert_eq!(summary.total_fodder_released, 2);
    assert_eq!(summary.total_fusions_planned, 1);
    assert_eq!(summary.total_market_listings_planned, 1);
}
