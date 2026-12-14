//! End-to-end verification for:
//! 1. New account registration starter gift box (`box_newbie_starter_gift`):
//!    opening grants a complete 6-slot bound Wu outfit + 2 full-charge (30/30) tactical artifacts.
//! 2. Solo challenge 4-helper squad (`build_solo_matched_helpers`):
//!    adds 4 random peer-level petless helpers forming strictly 1 Healer + 1 Sealer + 3 DPS
//!    across all 4 player classes and challenge modes, scaling dynamically with the player's power level.

use std::collections::HashSet;
use std::time::Duration;

use game_core::{generate_equipment_with_appearance, generate_pet, DeterministicRng};
use game_data::{ChallengeStar, ClassId, EquipSlot, GameData, Grade};
use game_server::auth::{equip_slot_to_str, AuthCharService};
use game_server::db::{grade_str, Database, EntityDomainTag, EquipmentRow};
use game_server::net::session::SessionManager;
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use game_server::party::PartyManager;
use game_server::pvp::PvpBattleManager;
use game_server::world::WorldManager;
use shared_proto::{
    BattleSide, CharSnapshot, ClientMsg, HeroAppearance, InventoryAction, ItemContainer, ServerMsg,
};

async fn recv_char_snap(ws: &mut WsBinaryClient) -> CharSnapshot {
    for _ in 0..16 {
        match ws.recv_msg().await.unwrap() {
            ServerMsg::CharSnapshot(s) => return *s,
            ServerMsg::InventoryFeedback { .. }
            | ServerMsg::ActivityFeedback { .. }
            | ServerMsg::Guide(_) => continue,
            other => panic!("expected CharSnapshot, got {other:?}"),
        }
    }
    panic!("timed out waiting for CharSnapshot");
}

fn gift_box_count(snap: &CharSnapshot) -> u32 {
    snap.inventory
        .stacks
        .iter()
        .filter(|s| {
            s.container == ItemContainer::Bag
                && s.item_def_id == "box_newbie_starter_gift"
                && s.bound
        })
        .map(|s| s.count)
        .sum()
}

#[tokio::test]
async fn new_account_starter_gift_grants_full_wu_set_and_two_full_charge_artifacts() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();

    // Flow A: CreateChar; Flow B: CreateWanderer
    for (idx, use_wanderer) in [false, true].into_iter().enumerate() {
        let mut ws = WsBinaryClient::connect(gw.local_addr).await.unwrap();
        ws.send_msg(&ClientMsg::Register {
            username: format!("newbie_gift_u_{idx}"),
            password: "pw".into(),
        })
        .await
        .unwrap();
        assert!(matches!(ws.recv_msg().await.unwrap(), ServerMsg::LoginOk { .. }));

        if use_wanderer {
            ws.send_msg(&ClientMsg::CreateWanderer {
                name: format!("迎新散修{idx}"),
                appearance: HeroAppearance::default(),
            })
            .await
            .unwrap();
        } else {
            ws.send_msg(&ClientMsg::CreateChar {
                name: format!("迎新道友{idx}"),
                class_id: ClassId::Tianjian,
            })
            .await
            .unwrap();
        }
        let init_snap = recv_char_snap(&mut ws).await;
        assert!(init_snap.equipment.is_empty(), "must spawn in 素白中衣 before opening gift");
        assert_eq!(
            gift_box_count(&init_snap),
            1,
            "fresh account must receive 1× bound box_newbie_starter_gift"
        );
        let init_art_ids: HashSet<u64> = init_snap.artifacts.iter().map(|a| a.item_id).collect();

        // Open starter gift box via standard unified InventoryAction::OpenContainerItem
        ws.send_msg(&ClientMsg::Inventory(InventoryAction::OpenContainerItem {
            item_def_id: "box_newbie_starter_gift".into(),
            qty: 1,
            choice_item_def_id: None,
        }))
        .await
        .unwrap();
        let after_open = recv_char_snap(&mut ws).await;
        assert_eq!(gift_box_count(&after_open), 0, "gift box must be consumed on open");

        // 1. Verify full 6-slot bound Wu equipment set
        assert_eq!(after_open.equipment.len(), 6, "gift must grant all 6 equipment slots");
        let slots: HashSet<EquipSlot> = after_open.equipment.iter().map(|e| e.slot).collect();
        for expected in [
            EquipSlot::Weapon,
            EquipSlot::Helmet,
            EquipSlot::Armor,
            EquipSlot::Necklace,
            EquipSlot::Belt,
            EquipSlot::Boots,
        ] {
            assert!(slots.contains(&expected), "missing slot {expected:?}");
        }
        for eq in &after_open.equipment {
            assert_eq!(eq.grade, Grade::Wu, "starter set equipment must be Grade::Wu");
            assert!(eq.identified, "starter set equipment must be identified and equippable");
            assert!(!eq.tradable, "starter set equipment must be bound");
            assert!(eq.primary_value > 0 && eq.secondary_value > 0);
        }

        // 2. Verify 2 newly granted tactical artifacts with FULL energy (30 / 30)
        let new_arts: Vec<_> = after_open
            .artifacts
            .iter()
            .filter(|a| !init_art_ids.contains(&a.item_id))
            .collect();
        assert_eq!(new_arts.len(), 2, "gift must grant exactly 2 tactical artifacts");
        for art in &new_arts {
            assert_eq!(
                art.charges, art.max_charges,
                "starter gift artifact '{}' must have full energy ({}/{})",
                art.artifact_id, art.charges, art.max_charges
            );
            assert_eq!(art.charges, 30);
            assert!(!art.tradable, "starter gift artifacts must be bound");
        }

        // Equip one Wu piece immediately to confirm full playability
        let weapon_id = after_open
            .equipment
            .iter()
            .find(|e| e.slot == EquipSlot::Weapon)
            .unwrap()
            .item_id;
        ws.send_msg(&ClientMsg::EquipItem { item_id: weapon_id }).await.unwrap();
        let equipped_snap = recv_char_snap(&mut ws).await;
        assert!(equipped_snap.equipment.iter().any(|e| e.item_id == weapon_id && e.equipped));

        ws.close().await;
    }

    gw.shutdown();
}

fn dress_full_jia_set(db: &Database, data: &GameData, char_id: u64) {
    for slot in [
        EquipSlot::Weapon,
        EquipSlot::Helmet,
        EquipSlot::Armor,
        EquipSlot::Necklace,
        EquipSlot::Belt,
        EquipSlot::Boots,
    ] {
        let uid = db.next_item_uid(EntityDomainTag::Equipment).unwrap().raw();
        let eq = generate_equipment_with_appearance(data, uid, slot, Grade::Jia, None).unwrap();
        db.tx_insert_equipment(&EquipmentRow {
            item_id: uid as i64,
            owner_char_id: char_id as i64,
            slot: equip_slot_to_str(slot).into(),
            name: eq.name,
            grade: grade_str(Grade::Jia).into(),
            appearance_id: eq.appearance_id,
            identified: true,
            primary_value: eq.primary_value as i64,
            secondary_value: eq.secondary_value as i64,
            affixes_json: "[]".into(),
            gem_kind: None,
            gem_level: 0,
            potential_active: false,
            activated_war_epoch: None,
            extension_charges: 0,
            burn_active: false,
            burn_war_epoch: None,
            burn_renewal_charges: 0,
            burn_withered_epoch: None,
            enlightenment_json: None,
            tradable: true,
            location: "equipped".into(),
            destroyed_epoch: None,
            version: 1,
            crafter_name: None,
            crafter_badge: None,
            guaranteed_min_grade: None,
        })
        .unwrap();
    }
}

#[test]
fn solo_challenge_spawns_4_peer_level_petless_helpers_with_1_healer_1_sealer_3_dps() {
    let data = GameData::load_embedded().unwrap();
    let db = Database::open_in_memory().unwrap();
    let world = WorldManager::new(&data, &db).unwrap();
    let sessions = SessionManager::new(Duration::from_secs(30));
    let parties = PartyManager::new();

    // Verify composition & zero helper pets across ALL 4 player classes in interactive challenges
    for (idx, class_id) in [
        ClassId::Jishi,
        ClassId::Lingxu,
        ClassId::Tianjian,
        ClassId::Xuanlei,
    ]
    .into_iter()
    .enumerate()
    {
        let aid = AuthCharService::register(&db, &format!("solo_cls_{idx}"), "pw").unwrap();
        let (cid, _snap) = AuthCharService::create_character(
            &db,
            &data,
            aid,
            &format!("单挑侠{idx}"),
            class_id,
        )
        .unwrap();

        let pvp = PvpBattleManager::new();
        let (bsnap, _) = pvp
            .start_interactive_pve_with_star(
                &db,
                &data,
                &world,
                &sessions,
                &parties,
                cid,
                "star_mansion",
                Some(ChallengeStar::Star2Wu),
                1,
            )
            .unwrap();

        let team_a_heroes: Vec<_> = bsnap
            .units
            .iter()
            .filter(|u| u.unit_ref.side == BattleSide::TeamA && !u.is_pet)
            .collect();
        let team_a_pets: Vec<_> = bsnap
            .units
            .iter()
            .filter(|u| u.unit_ref.side == BattleSide::TeamA && u.is_pet)
            .collect();

        assert_eq!(team_a_heroes.len(), 5, "solo challenge must field 1 player + 4 helpers");
        // Helper pets (slots 6..=9) MUST be strictly zero; only player's slot-5 pet may exist
        assert!(
            team_a_pets.iter().all(|p| p.unit_ref.slot == 5),
            "helpers must have ZERO pets, found TeamA pet slots: {:?}",
            team_a_pets.iter().map(|p| p.unit_ref.slot).collect::<Vec<_>>()
        );

        let healers = team_a_heroes.iter().filter(|u| u.class_id == Some(ClassId::Jishi)).count();
        let sealers = team_a_heroes.iter().filter(|u| u.class_id == Some(ClassId::Lingxu)).count();
        let dps = team_a_heroes
            .iter()
            .filter(|u| matches!(u.class_id, Some(ClassId::Tianjian | ClassId::Xuanlei)))
            .count();
        assert_eq!((healers, sealers, dps), (1, 1, 3), "class={class_id:?}");
    }

    // Verify peer-level stat scaling: geared Jia player gets much stronger helpers than naked starter!
    let aid_low = AuthCharService::register(&db, "peer_low", "pw").unwrap();
    let (cid_low, _) =
        AuthCharService::create_character(&db, &data, aid_low, "素衣散修", ClassId::Tianjian).unwrap();
    let aid_hi = AuthCharService::register(&db, "peer_hi", "pw").unwrap();
    let (cid_hi, _) =
        AuthCharService::create_character(&db, &data, aid_hi, "甲品剑尊", ClassId::Tianjian).unwrap();
    dress_full_jia_set(&db, &data, cid_hi);

    let pvp_low = PvpBattleManager::new();
    let (snap_low, _) = pvp_low
        .start_interactive_pve_with_star(
            &db, &data, &world, &sessions, &parties, cid_low, "tower_trial", Some(ChallengeStar::Star2Wu), 1,
        )
        .unwrap();
    let pvp_hi = PvpBattleManager::new();
    let (snap_hi, _) = pvp_hi
        .start_interactive_pve_with_star(
            &db, &data, &world, &sessions, &parties, cid_hi, "tower_trial", Some(ChallengeStar::Star2Wu), 1,
        )
        .unwrap();

    let avg_helper_hp = |s: &shared_proto::BattleSnapshot| -> u32 {
        let hs: Vec<u32> = s
            .units
            .iter()
            .filter(|u| u.unit_ref.side == BattleSide::TeamA && !u.is_pet && u.unit_ref.slot >= 1)
            .map(|u| u.max_hp)
            .collect();
        assert_eq!(hs.len(), 4);
        hs.iter().sum::<u32>() / 4
    };
    let hp_low = avg_helper_hp(&snap_low);
    let hp_hi = avg_helper_hp(&snap_hi);
    assert!(
        hp_hi > hp_low + 800,
        "Jia-geared player helpers (avg HP {hp_hi}) must match player power above naked starter helpers (avg HP {hp_low})"
    );

    // Also verify solo PetRealm hourly boss challenge injects 4 petless helpers (1 Healer + 1 Sealer + 3 DPS)
    let pvp_pr = PvpBattleManager::new();
    let mut rng = DeterministicRng::new(9001);
    let wild_boss = generate_pet(&data, 99_001, "pet_jiuwei_fox", Grade::Bing, &mut rng).unwrap();
    let (pr_snap, _) = pvp_pr
        .start_pet_realm_hourly_battle_with_star(
            &db, &data, &world, &parties, &sessions, cid_low, 701, wild_boss, Some(ChallengeStar::Star2Wu), 77, 1,
        )
        .unwrap();
    let pr_team_a_heroes: Vec<_> = pr_snap
        .units
        .iter()
        .filter(|u| u.unit_ref.side == BattleSide::TeamA && !u.is_pet)
        .collect();
    let pr_team_a_pets: Vec<_> = pr_snap
        .units
        .iter()
        .filter(|u| u.unit_ref.side == BattleSide::TeamA && u.is_pet)
        .collect();
    assert_eq!(pr_team_a_heroes.len(), 5);
    assert!(pr_team_a_pets.iter().all(|p| p.unit_ref.slot == 5));
    assert_eq!(pr_team_a_heroes.iter().filter(|u| u.class_id == Some(ClassId::Jishi)).count(), 1);
    assert_eq!(pr_team_a_heroes.iter().filter(|u| u.class_id == Some(ClassId::Lingxu)).count(), 1);
    assert_eq!(
        pr_team_a_heroes
            .iter()
            .filter(|u| matches!(u.class_id, Some(ClassId::Tianjian | ClassId::Xuanlei)))
            .count(),
        3
    );
}
