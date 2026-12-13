//! End-to-End Multi-Client Online & Core Business Redline Regression Gate (`e2e_redlines`).
//!
//! Run directly in CI via:
//! `cargo test --test e2e_redlines --offline`
//!
//! Guards all 8 core game redlines end-to-end against live `RunningGateway` (Tokio + RFC6455 WS
//! binary frames + SQLite WAL) and authoritative `game-core` battle/progression engines:
//! 1. Class selection unlocks all 6 core skills at Rank 1 + fixed 6 tactical route points (zero XP/leveling, mutual exclusivity)
//! 2. Gems Lv1..=6 safe; >6 requires Potential Activation (Lv7..=10 adds flat + potential bonus)
//! 3. Strict A+ Only trading across Market / Stall / P2P (C/B & Lv<5 blocked; A/S ACID consistent)
//! 4. 10 Maps strict 50% PVP (5 Safe / 5 PVP), safe-zone block, conqueror one-way PVP privilege
//! 5. <=10 Artifacts, PVP -1 charge, 0-charge block, PVE 0-charge, same-template recharge
//! 6. Atomic Guild War settlement: destruction across equipped/bag/warehouse/market vs multi-epoch infinite 「太虚定灵玉」 renewal
//! 7. Pets: pure aptitude (zero growth rate), strictly weaker than geared humans, 5 summons/battle cap (6th rejected)
//! 8. Medicines: 4 categories, 10/battle cap (11th rejected), same-turn decay 0%/0%/-25%/-50%/-75%/-100%, next-turn reset

use std::net::SocketAddr;
use std::time::{SystemTime, UNIX_EPOCH};

use game_core::{
    apply_medicine_from_inventory, compute_character_base_stats, compute_character_stats,
    compute_pet_stats, generate_equipment, generate_pet, pet_slot_for_owner, ArtifactInstance,
    ArtifactLoadout, BattleEngine, BattleInitState, BattleUnitInit, DeterministicRng,
    MedicineInventory, MedicineTargetState,
};
use game_data::{
    ClassId, EnlightenmentSchool, EquipSlot, GameData, GemKind, Grade, MedicineCategory,
};
use game_server::auth::AuthCharService;
use game_server::daily::{
    grant_artifact_in_tx, grant_enlightenment_stone_in_tx, grant_gems_in_tx,
};
use game_server::guild_war::MapWarWinner;
use game_server::market::{
    MarketService, P2pOfferItem, P2pTradeManager, StallManager,
};
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use game_server::war_settlement::settle_war_epoch_atomic;
use shared_proto::{
    BattleContext, BattleEvent, BattleSide, CharSnapshot, ClientMsg, GameErrorCode, ServerMsg,
    TalentAllocation, TurnCommand, UnitRef,
};

fn temp_db_path(tag: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("xianmeng_e2e_redlines_{tag}_{nanos}.sqlite"))
}

async fn spawn_ws_player(
    addr: SocketAddr,
    username: &str,
    char_name: &str,
    class_id: ClassId,
) -> (WsBinaryClient, CharSnapshot) {
    let mut c = WsBinaryClient::connect(addr).await.unwrap();
    c.send_msg(&ClientMsg::Register {
        username: username.into(),
        password: "pw".into(),
    })
    .await
    .unwrap();
    assert!(matches!(
        c.recv_msg().await.unwrap(),
        ServerMsg::LoginOk { .. }
    ));
    c.send_msg(&ClientMsg::CreateChar {
        name: char_name.into(),
        class_id,
    })
    .await
    .unwrap();
    let snap = match c.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(s) => *s,
        other => panic!("expected CharSnapshot after CreateChar, got {other:?}"),
    };
    (c, snap)
}

async fn recv_non_aoi(c: &mut WsBinaryClient) -> ServerMsg {
    loop {
        match c.recv_msg().await.unwrap() {
            ServerMsg::AoiSync { .. } => continue,
            other => return other,
        }
    }
}

async fn enter_map(c: &mut WsBinaryClient, map_id: &str) -> (bool, Option<u64>) {
    c.send_msg(&ClientMsg::EnterMap {
        map_id: map_id.into(),
    })
    .await
    .unwrap();
    loop {
        match c.recv_msg().await.unwrap() {
            ServerMsg::MapEntered {
                is_pvp,
                owner_guild_id,
                ..
            } => return (is_pvp, owner_guild_id),
            ServerMsg::AoiSync { .. }
            | ServerMsg::WarSettlement(_)
            | ServerMsg::CharSnapshot(_) => continue,
            other => panic!("unexpected msg while entering map {map_id}: {other:?}"),
        }
    }
}

fn uref(side: BattleSide, slot: u8) -> UnitRef {
    UnitRef { side, slot }
}

// ============================================================================
// Redline 1: All 6 core skills Rank 1 on class pick + fixed 6 route points (zero XP/leveling)
// ============================================================================

#[tokio::test]
async fn redline_01_class_unlock_six_point_routes_and_zero_level_grinding() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();

    // Every class unlocks all 6 core skills at Rank 1 immediately with fixed 6 tactical route points
    let mut clients = Vec::new();
    for (idx, cls) in [
        ClassId::Lingxu,
        ClassId::Tianjian,
        ClassId::Xuanlei,
        ClassId::Jishi,
    ]
    .into_iter()
    .enumerate()
    {
        let (c, snap) = spawn_ws_player(
            gw.local_addr,
            &format!("rl1_u{idx}"),
            &format!("问道者{idx}"),
            cls,
        )
        .await;
        assert_eq!(snap.class_id, cls);
        assert_eq!(snap.unlocked_skills.len(), 6, "{cls:?} must unlock all 6 core skills at Rank 1");
        assert_eq!(snap.skill_points_total, 6, "fixed 6 tactical route points (zero XP grind)");
        assert!(snap.talents.is_empty());
        clients.push((c, snap));
    }

    // 1a. Jishi exclusive fork: `js_phys_immune_ward` vs `js_magic_aoe_wrath`
    let (ref mut jishi, _) = clients[3];
    jishi
        .send_msg(&ClientMsg::AllocateTalents {
            allocations: vec![
                TalentAllocation {
                    talent_id: "js_phys_immune_ward".into(),
                    rank: 2,
                },
                TalentAllocation {
                    talent_id: "js_single_heal".into(),
                    rank: 3,
                },
                TalentAllocation {
                    talent_id: "js_group_heal".into(),
                    rank: 1,
                },
            ],
        })
        .await
        .unwrap();
    match recv_non_aoi(jishi).await {
        ServerMsg::CharSnapshot(s) => {
            let spent: u8 = s.talents.iter().map(|t| t.rank).sum();
            assert_eq!(spent, 6);
            assert!(s.unlocked_skills.iter().any(|sk| sk == "jishi_phys_ward"));
            assert!(!s.unlocked_skills.iter().any(|sk| sk == "jishi_lotus_wrath"));
        }
        other => panic!("expected CharSnapshot after valid Jishi build, got {other:?}"),
    }

    // Attempting to take BOTH mutually exclusive branches MUST be rejected!
    jishi
        .send_msg(&ClientMsg::AllocateTalents {
            allocations: vec![
                TalentAllocation {
                    talent_id: "js_phys_immune_ward".into(),
                    rank: 1,
                },
                TalentAllocation {
                    talent_id: "js_magic_aoe_wrath".into(),
                    rank: 1,
                },
            ],
        })
        .await
        .unwrap();
    match recv_non_aoi(jishi).await {
        ServerMsg::Error { code, .. } => assert_eq!(code, GameErrorCode::InvalidTalentAllocation),
        other => panic!("expected InvalidTalentAllocation for exclusive Jishi fork, got {other:?}"),
    }

    // Respeccing cleanly into `js_magic_aoe_wrath` swaps branch skill
    jishi
        .send_msg(&ClientMsg::AllocateTalents {
            allocations: vec![TalentAllocation {
                talent_id: "js_magic_aoe_wrath".into(),
                rank: 2,
            }],
        })
        .await
        .unwrap();
    match recv_non_aoi(jishi).await {
        ServerMsg::CharSnapshot(s) => {
            let spent: u8 = s.talents.iter().map(|t| t.rank).sum();
            assert_eq!(spent, 2);
            assert!(s.unlocked_skills.iter().any(|sk| sk == "jishi_lotus_wrath"));
            assert!(!s.unlocked_skills.iter().any(|sk| sk == "jishi_phys_ward"));
        }
        other => panic!("expected CharSnapshot after Jishi pivot, got {other:?}"),
    }

    // 1b. Lingxu exclusive fork: `lx_seal_artifact` vs `lx_seal_medicine`
    let (ref mut lingxu, _) = clients[0];
    lingxu
        .send_msg(&ClientMsg::AllocateTalents {
            allocations: vec![
                TalentAllocation {
                    talent_id: "lx_seal_artifact".into(),
                    rank: 1,
                },
                TalentAllocation {
                    talent_id: "lx_seal_medicine".into(),
                    rank: 1,
                },
            ],
        })
        .await
        .unwrap();
    match recv_non_aoi(lingxu).await {
        ServerMsg::Error { code, .. } => assert_eq!(code, GameErrorCode::InvalidTalentAllocation),
        other => panic!("expected InvalidTalentAllocation for exclusive Lingxu fork, got {other:?}"),
    }

    // 1c. Tianjian over-budget (7 > 6 points) MUST be rejected!
    let (ref mut tianjian, _) = clients[1];
    tianjian
        .send_msg(&ClientMsg::AllocateTalents {
            allocations: vec![
                TalentAllocation {
                    talent_id: "tj_single_focus".into(),
                    rank: 3,
                },
                TalentAllocation {
                    talent_id: "tj_aoe_focus".into(),
                    rank: 3,
                },
                TalentAllocation {
                    talent_id: "tj_execute_fury".into(),
                    rank: 1,
                },
            ],
        })
        .await
        .unwrap();
    match recv_non_aoi(tianjian).await {
        ServerMsg::Error { code, .. } => assert_eq!(code, GameErrorCode::InvalidTalentAllocation),
        other => panic!("expected InvalidTalentAllocation for >6 points, got {other:?}"),
    }

    for (c, _) in clients {
        c.close().await;
    }
    gw.shutdown();
}

// ============================================================================
// Redline 2: Safe Lv1..=6 gem socketing & >6 Potential Gate + Lv7..=10 bonus
// ============================================================================

#[tokio::test]
async fn redline_02_gem_safe_lv6_gate_and_potential_lv7_to_10_bonus() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();
    let (mut client, init_snap) =
        spawn_ws_player(gw.local_addr, "rl2_gem", "炼器剑修", ClassId::Tianjian).await;
    let cid = init_snap.char_id;
    let (weapon_id, _) = game_server::equip_forge::craft_identify_and_equip(
        &gw.state.db,
        &gw.state.data,
        cid,
        "app_weapon_qingfeng_sword",
        202,
    )
    .unwrap();

    // Grant Lv1..=10 Chiyang (+PATK) gems
    for lv in 1..=10u8 {
        AuthCharService::grant_gems(&gw.state.db, &gw.state.data, cid, GemKind::Chiyang, lv, 1)
            .unwrap();
    }

    // Socket Lv1..=6 safely via live WS
    let mut patk_lv6 = 0u32;
    for lv in 1..=6u8 {
        client
            .send_msg(&ClientMsg::SocketGem {
                equip_id: weapon_id,
                gem_kind: GemKind::Chiyang,
                target_level: lv,
            })
            .await
            .unwrap();
        match recv_non_aoi(&mut client).await {
            ServerMsg::CharSnapshot(s) => {
                let w = s.equipment.iter().find(|e| e.item_id == weapon_id).unwrap();
                assert_eq!(w.gem_level, lv);
                assert!(!w.potential_active);
                if lv == 6 {
                    patk_lv6 = s.stats.patk;
                }
            }
            other => panic!("expected CharSnapshot for Lv{lv} gem, got {other:?}"),
        }
    }

    // Attempting to socket Lv7 WITHOUT Potential Activation MUST be rejected!
    client
        .send_msg(&ClientMsg::SocketGem {
            equip_id: weapon_id,
            gem_kind: GemKind::Chiyang,
            target_level: 7,
        })
        .await
        .unwrap();
    match recv_non_aoi(&mut client).await {
        ServerMsg::Error { code, .. } => {
            assert_eq!(code, GameErrorCode::PotentialActivationRequired)
        }
        other => panic!("expected PotentialActivationRequired before activation, got {other:?}"),
    }

    // Attempting to activate potential WITHOUT explicit warning confirmation MUST be rejected!
    client
        .send_msg(&ClientMsg::ActivatePotential {
            equip_id: weapon_id,
            confirmed: false,
        })
        .await
        .unwrap();
    match recv_non_aoi(&mut client).await {
        ServerMsg::Error { code, .. } => {
            assert_eq!(code, GameErrorCode::PotentialConfirmationRequired)
        }
        other => panic!("expected PotentialConfirmationRequired, got {other:?}"),
    }

    // Confirm Potential Activation via live WS
    client
        .send_msg(&ClientMsg::ActivatePotential {
            equip_id: weapon_id,
            confirmed: true,
        })
        .await
        .unwrap();
    match recv_non_aoi(&mut client).await {
        ServerMsg::CharSnapshot(s) => {
            let w = s.equipment.iter().find(|e| e.item_id == weapon_id).unwrap();
            assert!(w.potential_active);
        }
        other => panic!("expected CharSnapshot after ActivatePotential, got {other:?}"),
    }

    // Socket Lv7 -> Lv8 -> Lv9 -> Lv10 and verify strict flat + potential % bonus progression!
    let mut prev_patk = patk_lv6;
    for lv in 7..=10u8 {
        client
            .send_msg(&ClientMsg::SocketGem {
                equip_id: weapon_id,
                gem_kind: GemKind::Chiyang,
                target_level: lv,
            })
            .await
            .unwrap();
        match recv_non_aoi(&mut client).await {
            ServerMsg::CharSnapshot(s) => {
                let w = s.equipment.iter().find(|e| e.item_id == weapon_id).unwrap();
                assert_eq!(w.gem_level, lv);
                assert!(w.potential_active);
                // Lv7+ adds flat +28 PATK PLUS growing potential bonus (+12%/+22%/+35%/+50% of weapon primary)
                assert!(
                    s.stats.patk > prev_patk + 28,
                    "Lv{lv} potential must exceed pure flat +28 gem gain (prev={prev_patk}, now={})",
                    s.stats.patk
                );
                let recomputed =
                    compute_character_stats(&gw.state.data, ClassId::Tianjian, &s.equipment)
                        .unwrap();
                assert_eq!(s.stats.patk, recomputed.patk);
                prev_patk = s.stats.patk;
            }
            other => panic!("expected CharSnapshot for Lv{lv} gem, got {other:?}"),
        }
    }

    client.close().await;
    gw.shutdown();
}

// ============================================================================
// Redline 3: Strict A+ Only Trading across Market, Stall & P2P + ACID Consistency
// ============================================================================

#[tokio::test]
async fn redline_03_a_plus_only_trading_market_stall_p2p_and_acid_consistency() {
    let db_path = temp_db_path("rl3_trade");
    let gw = RunningGateway::start(GatewayConfig {
        db_path: Some(db_path.clone()),
        ..GatewayConfig::default()
    })
    .await
    .unwrap();
    let db = &gw.state.db;
    let data = &gw.state.data;

    let (mut seller, s_snap) =
        spawn_ws_player(gw.local_addr, "rl3_seller", "天宝商贾", ClassId::Xuanlei).await;
    let (mut buyer, b_snap) =
        spawn_ws_player(gw.local_addr, "rl3_buyer", "豪侠买家", ClassId::Tianjian).await;
    let sid = s_snap.char_id;
    let bid = b_snap.char_id;

    // Seed Wu/Ding (bound) and Bing/Yi/Jia (tradable) equipment, artifacts, gems, stones, Taixu Jade
    let (art_wu_id, art_ding_id, art_a_id) = db
        .with_immediate_tx(|tx| {
            for (iid, grade, name, trad) in [
                (810_001i64, "Wu", "粗铁戊剑", 0i64),
                (810_002, "Ding", "凡铁丁刀", 0),
                (810_003, "Bing", "灵钢丙剑", 1),
                (810_004, "Yi", "青霜乙刃", 1),
                (810_005, "Jia", "绝世甲枪", 1),
            ] {
                tx.execute(
                    "INSERT INTO items_equipment (
                        item_id, owner_char_id, slot, name, grade, primary_value, secondary_value,
                        affixes_json, gem_kind, gem_level, potential_active, activated_war_epoch,
                        extension_charges, enlightenment_json, tradable, location, version, updated_at
                     ) VALUES (?1, ?2, 'weapon', ?3, ?4, 300, 120, '[]', NULL, 0, 0, NULL, 0, NULL, ?5, 'bag', 1, 1000)",
                    game_server::db::params![iid, sid as i64, name, grade, trad],
                )?;
            }
            let aw = grant_artifact_in_tx(tx, data, sid, "art_xuanjia_shield", Grade::Ding, 2)?;
            let ad = grant_artifact_in_tx(tx, data, sid, "art_hanyu_pendant", Grade::Ding, 5)?;
            let aa = grant_artifact_in_tx(tx, data, sid, "art_taiqing_vase", Grade::Yi, 8)?;
            grant_gems_in_tx(tx, data, sid, GemKind::Chiyang, 4, 2)?;
            grant_gems_in_tx(tx, data, sid, GemKind::Chiyang, 5, 2)?;
            grant_enlightenment_stone_in_tx(tx, sid, EnlightenmentSchool::Yanyang, Grade::Wu, 1)?;
            grant_enlightenment_stone_in_tx(tx, sid, EnlightenmentSchool::Yanyang, Grade::Ding, 1)?;
            grant_enlightenment_stone_in_tx(tx, sid, EnlightenmentSchool::Yanyang, Grade::Yi, 1)?;
            tx.execute(
                "UPDATE characters SET spirit_anchor_jades = 1, silver = 50000 WHERE char_id = ?1",
                [sid as i64],
            )?;
            tx.execute(
                "UPDATE characters SET silver = 500000 WHERE char_id = ?1",
                [bid as i64],
            )?;
            Ok((aw, ad, aa))
        })
        .unwrap();

    // 3a. Market strictly rejects Wu/Ding equipment, Wu/Ding artifacts, Lv4 gems, Wu/Ding stones (Bing+ tradable!)
    for bad_item_id in [810_001u64, 810_002, art_wu_id, art_ding_id] {
        seller
            .send_msg(&ClientMsg::MarketListItem {
                item_id: bad_item_id,
                price_silver: 10_000,
            })
            .await
            .unwrap();
        match recv_non_aoi(&mut seller).await {
            ServerMsg::Error { code, .. } => {
                assert_eq!(code, GameErrorCode::GradeBelowATradeForbidden);
            }
            other => panic!("expected GradeBelowATradeForbidden on market for {bad_item_id}, got {other:?}"),
        }
    }
    assert_eq!(
        MarketService::list_gems(db, data, sid, GemKind::Chiyang, 4, 1, 5_000)
            .unwrap_err()
            .error_code(),
        GameErrorCode::GradeBelowATradeForbidden
    );
    for bad_grade in [Grade::Wu, Grade::Ding] {
        assert_eq!(
            MarketService::list_enlightenment_stones(
                db,
                data,
                sid,
                EnlightenmentSchool::Yanyang,
                bad_grade,
                1,
                5_000
            )
            .unwrap_err()
            .error_code(),
            GameErrorCode::GradeBelowATradeForbidden
        );
    }

    // 3b. Market accepts A-equip & A-artifact over live WS and executes exact ACID transfer (-5% tax)
    seller
        .send_msg(&ClientMsg::MarketListItem {
            item_id: 810_003,
            price_silver: 40_000,
        })
        .await
        .unwrap();
    let eq_lid = match recv_non_aoi(&mut seller).await {
        ServerMsg::MarketTradeOk { listing_id, .. } => listing_id,
        other => panic!("expected MarketTradeOk listing A-equip, got {other:?}"),
    };
    let s_silver_0 = db.get_character(sid as i64).unwrap().unwrap().silver as u64;
    let b_silver_0 = db.get_character(bid as i64).unwrap().unwrap().silver as u64;

    buyer
        .send_msg(&ClientMsg::MarketBuy { listing_id: eq_lid })
        .await
        .unwrap();
    match recv_non_aoi(&mut buyer).await {
        ServerMsg::MarketTradeOk { silver_balance, .. } => {
            assert_eq!(silver_balance, b_silver_0 - 40_000);
        }
        other => panic!("expected MarketTradeOk on buy, got {other:?}"),
    }
    let _ = recv_non_aoi(&mut buyer).await; // buyer refreshed CharSnapshot
    assert_eq!(
        db.get_character(sid as i64).unwrap().unwrap().silver as u64,
        s_silver_0 + 38_000,
        "seller receives exact 95% after 5% market tax"
    );
    let _ = MarketService::list_gems(db, data, sid, GemKind::Chiyang, 5, 1, 15_000).unwrap();
    let _ = MarketService::list_enlightenment_stones(
        db,
        data,
        sid,
        EnlightenmentSchool::Yanyang,
        Grade::Yi,
        1,
        18_000,
    )
    .unwrap();
    let art_lid = MarketService::list_artifact(db, data, sid, art_a_id, 25_000).unwrap();
    MarketService::buy_listing(db, data, bid, art_lid).unwrap();

    // 3c. Stall in M01 strictly blocks C/B and cleanly settles A-equip with 5% tax
    let stalls = StallManager::new();
    stalls.open_stall(sid, "M01", 12, 12, "仙城珍宝摊").unwrap();
    assert_eq!(
        stalls
            .add_stall_item(db, data, sid, 810_002, 10_000)
            .unwrap_err()
            .error_code(),
        GameErrorCode::GradeBelowATradeForbidden
    );
    let stall_lid = stalls.add_stall_item(db, data, sid, 810_004, 20_000).unwrap();
    let (_, net, tax) = stalls.buy_from_stall(db, data, bid, sid, stall_lid).unwrap();
    assert_eq!((net, tax), (19_000, 1_000));
    stalls.close_stall(db, sid).unwrap();

    // 3d. P2P direct trade strictly blocks B-equip & Lv4 gem, atomically swaps S-weapon + Taixu Jade for silver
    let p2p = P2pTradeManager::new();
    let tid = p2p.open_trade(sid, bid).unwrap();
    assert_eq!(
        p2p.add_offer_item(db, data, tid, sid, P2pOfferItem::Equipment { item_id: 810_002 })
            .unwrap_err()
            .error_code(),
        GameErrorCode::GradeBelowATradeForbidden
    );
    assert_eq!(
        p2p.add_offer_item(
            db,
            data,
            tid,
            sid,
            P2pOfferItem::Gem {
                gem_kind: GemKind::Chiyang,
                level: 4,
                count: 1,
            },
        )
        .unwrap_err()
        .error_code(),
        GameErrorCode::GradeBelowATradeForbidden
    );
    p2p.add_offer_item(db, data, tid, sid, P2pOfferItem::Equipment { item_id: 810_005 })
        .unwrap();
    p2p.add_offer_item(db, data, tid, sid, P2pOfferItem::SpiritAnchorJade { count: 1 })
        .unwrap();
    p2p.set_offer_silver(tid, bid, 100_000).unwrap();
    p2p.lock_trade(tid, sid).unwrap();
    p2p.lock_trade(tid, bid).unwrap();
    p2p.confirm_trade(db, data, tid, sid).unwrap();
    let completed = p2p.confirm_trade(db, data, tid, bid).unwrap();
    assert!(completed);

    // Reload snapshots from SQLite and verify exact ownership & zero duplication!
    let s_after = AuthCharService::build_char_snapshot(db, data, sid).unwrap();
    let b_after = AuthCharService::build_char_snapshot(db, data, bid).unwrap();
    for moved_id in [810_003u64, 810_004, 810_005] {
        assert!(!s_after.equipment.iter().any(|e| e.item_id == moved_id));
        assert!(b_after.equipment.iter().any(|e| e.item_id == moved_id));
    }
    assert_eq!(s_after.spirit_anchor_jades, 0);
    assert_eq!(b_after.spirit_anchor_jades, 1);

    seller.close().await;
    buyer.close().await;
    gw.shutdown();
    let _ = std::fs::remove_file(&db_path);
}

// ============================================================================
// Redline 4: 10 Maps 50% PVP, Safe-Zone Block, Conqueror One-Way PVP Privilege
// ============================================================================

#[tokio::test]
async fn redline_04_ten_maps_50pct_pvp_safe_zone_block_and_conqueror_one_way_pvp() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();

    // Exact 50% PVP layout: 10 maps = 5 Safe (M01..M05) + 5 PVP (M06..M10)
    assert_eq!(gw.state.data.maps.maps.len(), 10);
    let safe_cnt = gw.state.data.maps.maps.iter().filter(|m| !m.is_pvp).count();
    let pvp_cnt = gw.state.data.maps.maps.iter().filter(|m| m.is_pvp).count();
    assert_eq!(safe_cnt, 5);
    assert_eq!(pvp_cnt, 5);

    let (mut owner_c, owner_snap) =
        spawn_ws_player(gw.local_addr, "rl4_owner", "霸主盟主", ClassId::Tianjian).await;
    let (mut chal_c, chal_snap) =
        spawn_ws_player(gw.local_addr, "rl4_chal", "挑战散修", ClassId::Xuanlei).await;

    let g_owner = gw
        .state
        .guilds
        .create_guild(
            &gw.state.db,
            &gw.state.world,
            &gw.state.sessions,
            owner_snap.char_id,
            "青云宗",
        )
        .unwrap();
    let _g_chal = gw
        .state
        .guilds
        .create_guild(
            &gw.state.db,
            &gw.state.world,
            &gw.state.sessions,
            chal_snap.char_id,
            "赤霄帮",
        )
        .unwrap();

    // 4a. Safe zone (M03) strictly blocks PVP!
    let (m03_pvp, _) = enter_map(&mut owner_c, "M03").await;
    let _ = enter_map(&mut chal_c, "M03").await;
    assert!(!m03_pvp);

    owner_c
        .send_msg(&ClientMsg::InitiatePvp {
            target_char_id: chal_snap.char_id,
        })
        .await
        .unwrap();
    match recv_non_aoi(&mut owner_c).await {
        ServerMsg::Error { code, .. } => assert_eq!(code, GameErrorCode::SafeZoneNoPvp),
        other => panic!("expected SafeZoneNoPvp on M03, got {other:?}"),
    }

    // 4b. Award M06 territory via Guild War settlement -> Guild Alpha owns M06!
    settle_war_epoch_atomic(
        &gw.state.db,
        &gw.state.data,
        &gw.state.world,
        &gw.state.guilds,
        &gw.state.guild_war,
        &gw.state.war_auctions,
        &gw.state.sessions,
        1,
        &[MapWarWinner {
            map_id: "M06".into(),
            winner_guild_id: g_owner.guild_id,
            winner_guild_name: "青云宗".into(),
            points: 300,
        }],
        100,
        2026_5004,
    )
    .unwrap();

    // Drain settlement push notifications before entering M06
    let (m06_pvp, m06_owner) = enter_map(&mut owner_c, "M06").await;
    let (_, chal_sees_owner) = enter_map(&mut chal_c, "M06").await;
    assert!(m06_pvp);
    assert_eq!(m06_owner, Some(g_owner.guild_id));
    assert_eq!(chal_sees_owner, Some(g_owner.guild_id));

    // 4c. Non-owner MUST be blocked from initiating PVP against territory owner!
    chal_c
        .send_msg(&ClientMsg::InitiatePvp {
            target_char_id: owner_snap.char_id,
        })
        .await
        .unwrap();
    match recv_non_aoi(&mut chal_c).await {
        ServerMsg::Error { code, .. } => {
            assert_eq!(code, GameErrorCode::TargetIsMapOwnerProtected)
        }
        other => panic!("expected TargetIsMapOwnerProtected when non-owner attacks owner, got {other:?}"),
    }

    // 4d. Territory owner CAN initiate one-way PVP against non-owner -> live BattleStart!
    owner_c
        .send_msg(&ClientMsg::InitiatePvp {
            target_char_id: chal_snap.char_id,
        })
        .await
        .unwrap();
    assert!(matches!(
        recv_non_aoi(&mut owner_c).await,
        ServerMsg::BattleStart(_)
    ));
    let mut chal_got_battle = false;
    for _ in 0..4 {
        match recv_non_aoi(&mut chal_c).await {
            ServerMsg::BattleStart(_) => {
                chal_got_battle = true;
                break;
            }
            ServerMsg::AgentAlert { .. } => continue,
            other => panic!("unexpected msg on defender during one-way PVP: {other:?}"),
        }
    }
    assert!(chal_got_battle, "defender must enter live PVP battle initiated by map owner");

    owner_c.close().await;
    chal_c.close().await;
    gw.shutdown();
}

// ============================================================================
// Redline 5: <=10 Artifacts, PVP -1 charge, 0-charge block, PVE 0-charge, Same-artifact Recharge
// ============================================================================

#[tokio::test]
async fn redline_05_ten_slot_artifacts_pvp_charge_decay_zero_block_pve_free_and_recharge() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();
    let db = &gw.state.db;
    let data = &gw.state.data;

    let (mut client, snap) =
        spawn_ws_player(gw.local_addr, "rl5_art", "百宝真人", ClassId::Lingxu).await;
    let cid = snap.char_id;

    // Clear starter artifact so we precisely control all 10 equipped slots
    db.with_immediate_tx(|tx| {
        tx.execute("DELETE FROM character_artifacts WHERE owner_char_id = ?1", [cid as i64])?;
        Ok(())
    })
    .unwrap();

    let ten_ids = [
        "art_taiqing_vase",
        "art_suxue_cup",
        "art_liangyi_mirror",
        "art_xuanhuang_bell",
        "art_guixu_gourd",
        "art_ganlin_chalice",
        "art_pojun_sword",
        "art_guanri_cone",
        "art_lihuo_lamp",
        "art_suohun_bell",
    ];
    let (granted_ten, extra_eleventh, dup_pojun_copy, wrong_copy) = db
        .with_immediate_tx(|tx| {
            let mut ids = Vec::new();
            for aid in ten_ids {
                let g = data.artifact(aid).unwrap().max_grade;
                ids.push(grant_artifact_in_tx(tx, data, cid, aid, g, 3)?);
            }
            let eleventh = grant_artifact_in_tx(tx, data, cid, "art_hanyu_pendant", Grade::Yi, 3)?;
            let same_copy = grant_artifact_in_tx(tx, data, cid, "art_pojun_sword", Grade::Yi, 1)?;
            let mismatch = grant_artifact_in_tx(tx, data, cid, "art_chengfeng_seal", Grade::Yi, 1)?;
            Ok((ids, eleventh, same_copy, mismatch))
        })
        .unwrap();

    // Equip exactly 10 distinct artifacts into slots 0..=9 via live WS
    for (slot_idx, item_id) in granted_ten.iter().enumerate() {
        client
            .send_msg(&ClientMsg::EquipArtifact {
                item_id: *item_id,
                slot_idx: slot_idx as u8,
            })
            .await
            .unwrap();
        assert!(matches!(
            recv_non_aoi(&mut client).await,
            ServerMsg::CharSnapshot(_)
        ));
    }

    // 11th slot (`slot_idx = 10`) MUST be strictly rejected!
    client
        .send_msg(&ClientMsg::EquipArtifact {
            item_id: extra_eleventh,
            slot_idx: 10,
        })
        .await
        .unwrap();
    match recv_non_aoi(&mut client).await {
        ServerMsg::Error { code, .. } => assert_eq!(code, GameErrorCode::ArtifactSlotLimitReached),
        other => panic!("expected ArtifactSlotLimitReached on 11th slot, got {other:?}"),
    }

    // Recharge slot 6 (`art_pojun_sword`, charges=3) with MISMATCHED artifact -> MUST reject!
    client
        .send_msg(&ClientMsg::RechargeArtifact {
            target_slot_idx: 6,
            sacrifice_item_id: wrong_copy,
        })
        .await
        .unwrap();
    match recv_non_aoi(&mut client).await {
        ServerMsg::Error { code, .. } => {
            assert_eq!(code, GameErrorCode::ArtifactMismatchForRecharge)
        }
        other => panic!("expected ArtifactMismatchForRecharge, got {other:?}"),
    }

    // Recharge slot 6 (`art_pojun_sword`, charges=3) with same-template Grade A copy (+5 -> 8 charges!)
    client
        .send_msg(&ClientMsg::RechargeArtifact {
            target_slot_idx: 6,
            sacrifice_item_id: dup_pojun_copy,
        })
        .await
        .unwrap();
    match recv_non_aoi(&mut client).await {
        ServerMsg::CharSnapshot(s) => {
            let slot6 = s.artifacts.iter().find(|a| a.equipped_slot == Some(6)).unwrap();
            assert_eq!(slot6.artifact_id, "art_pojun_sword");
            assert_eq!(slot6.charges, 8, "Grade A same-artifact sacrifice adds +5 charges (3->8)");
            assert!(
                !s.artifacts.iter().any(|a| a.item_id == dup_pojun_copy),
                "sacrificed copy must be consumed"
            );
        }
        other => panic!("expected CharSnapshot after same-artifact recharge, got {other:?}"),
    }

    // BattleEngine verification: PVP consumes 1 charge & blocks at 0; PVE consumes 0 charges!
    let mk_unit = |side: BattleSide, charges: u16| {
        let mut loadout = ArtifactLoadout::new();
        let inst = ArtifactInstance::new(data, 7001, "art_pojun_sword", Grade::Yi, charges).unwrap();
        loadout.equip(data, inst, 0).unwrap();
        let mut u = BattleUnitInit::hero(
            uref(side, 0),
            "法器试剑",
            ClassId::Tianjian,
            "hero_jianxiake",
            compute_character_base_stats(data, ClassId::Tianjian).unwrap(),
        )
        .with_artifacts(loadout);
        u.stats.hp = 20_000;
        u.initial_rage = 150;
        u
    };

    // 5a. PVP: charges 1 -> 0 on cast, 2nd cast at 0 charges strictly rejected (`ArtifactOutOfCharges`)!
    let mut pvp_eng = BattleEngine::new(
        BattleInitState::new(
            5001,
            BattleContext::PvpWild {
                map_id: "M06".into(),
            },
            42,
            vec![mk_unit(BattleSide::TeamA, 1), mk_unit(BattleSide::TeamB, 1)],
        ),
        data,
    )
    .unwrap();
    pvp_eng
        .submit_command(
            uref(BattleSide::TeamA, 0),
            TurnCommand::UseArtifact {
                artifact_slot: 0,
                target: uref(BattleSide::TeamB, 0),
            },
        )
        .unwrap();
    pvp_eng
        .submit_command(uref(BattleSide::TeamB, 0), TurnCommand::Defend)
        .unwrap();
    let res = pvp_eng.resolve_turn(data).unwrap();
    assert!(res.events.iter().any(|ev| matches!(
        ev,
        BattleEvent::ArtifactCast {
            pvp_charge_consumed: true,
            remaining_charges: 0,
            ..
        }
    )));
    // 2nd cast at 0 charges MUST be blocked with `artifact_out_of_charges` and ZERO rage spent!
    pvp_eng.unit_mut(uref(BattleSide::TeamA, 0)).unwrap().rage = 150;
    let rage_before = pvp_eng.unit(uref(BattleSide::TeamA, 0)).unwrap().rage;
    pvp_eng
        .submit_command(
            uref(BattleSide::TeamA, 0),
            TurnCommand::UseArtifact {
                artifact_slot: 0,
                target: uref(BattleSide::TeamB, 0),
            },
        )
        .unwrap();
    pvp_eng
        .submit_command(uref(BattleSide::TeamB, 0), TurnCommand::Defend)
        .unwrap();
    let t2 = pvp_eng.resolve_turn(data).unwrap();
    assert!(t2.events.iter().any(|ev| matches!(
        ev,
        BattleEvent::ActionSkipped { actor, reason }
            if *actor == uref(BattleSide::TeamA, 0) && reason == "artifact_out_of_charges"
    )));
    assert!(
        !t2.events.iter().any(|ev| matches!(ev, BattleEvent::ArtifactCast { .. })),
        "0-charge PVP artifact MUST NOT cast"
    );
    assert_eq!(
        pvp_eng.unit(uref(BattleSide::TeamA, 0)).unwrap().rage,
        rage_before,
        "rage must NOT be consumed when blocked at 0 charges (already at 150 cap)"
    );

    // 5b. PVE: casting consumes ZERO charges (1 -> 1)!
    let mut pve_eng = BattleEngine::new(
        BattleInitState::new(
            5002,
            BattleContext::PveActivity {
                activity_id: "five_peaks_purge".into(),
                stage: 1,
            },
            42,
            vec![mk_unit(BattleSide::TeamA, 1), mk_unit(BattleSide::TeamB, 1)],
        ),
        data,
    )
    .unwrap();
    pve_eng
        .submit_command(
            uref(BattleSide::TeamA, 0),
            TurnCommand::UseArtifact {
                artifact_slot: 0,
                target: uref(BattleSide::TeamB, 0),
            },
        )
        .unwrap();
    pve_eng
        .submit_command(uref(BattleSide::TeamB, 0), TurnCommand::Defend)
        .unwrap();
    let pve_res = pve_eng.resolve_turn(data).unwrap();
    assert!(pve_res.events.iter().any(|ev| matches!(
        ev,
        BattleEvent::ArtifactCast {
            pvp_charge_consumed: false,
            remaining_charges: 1,
            ..
        }
    )));

    client.close().await;
    gw.shutdown();
}

// ============================================================================
// Redline 6: Atomic War Destruction (equipped/market/warehouse) vs Multi-Epoch Infinite Jade Renewal
// ============================================================================

#[tokio::test]
async fn redline_06_war_settlement_atomic_destruction_including_market_warehouse_and_infinite_jade_renewal()
{
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();
    let db = &gw.state.db;
    let data = &gw.state.data;

    let (mut client, snap) =
        spawn_ws_player(gw.local_addr, "rl6_war", "定灵战神", ClassId::Tianjian).await;
    let cid = snap.char_id;
    let g = gw
        .state
        .guilds
        .create_guild(db, &gw.state.world, &gw.state.sessions, cid, "太虚神盟")
        .unwrap();

    // Safe Lv6 helmet MUST survive every epoch untouched
    let (safe_helmet, _) = game_server::equip_forge::craft_identify_and_equip(
        db,
        data,
        cid,
        "app_helmet_qingyun_crown",
        601,
    )
    .unwrap();
    for lv in 1..=6u8 {
        AuthCharService::grant_gems(db, data, cid, GemKind::Xuantie, lv, 1).unwrap();
        AuthCharService::socket_gem_and_sync(db, data, cid, safe_helmet, GemKind::Xuantie, lv)
            .unwrap();
    }

    // Equipped potential weapon (0 jade -> destroyed Epoch 1)
    let (pot_weapon, _) = game_server::equip_forge::craft_identify_and_equip(
        db,
        data,
        cid,
        "app_weapon_qingfeng_sword",
        602,
    )
    .unwrap();
    for lv in 1..=6u8 {
        AuthCharService::grant_gems(db, data, cid, GemKind::Chiyang, lv, 1).unwrap();
        AuthCharService::socket_gem_and_sync(db, data, cid, pot_weapon, GemKind::Chiyang, lv)
            .unwrap();
    }
    AuthCharService::activate_potential_and_sync(db, data, cid, pot_weapon, true, 1).unwrap();

    // Seed:
    // - 960_001: Potential A-Armor in bag -> listed on A+ Market (evasion test -> MUST destroy!)
    // - 960_002: Potential A-Belt in 'warehouse' (evasion test -> MUST destroy!)
    // - 960_003: Potential S-Boots equipped -> continuously renewed across 3 epochs via 「太虚定灵玉」!
    db.with_immediate_tx(|tx| {
        tx.execute(
            "INSERT INTO items_equipment (
                item_id, owner_char_id, slot, name, grade, primary_value, secondary_value,
                affixes_json, gem_kind, gem_level, potential_active, activated_war_epoch,
                extension_charges, enlightenment_json, tradable, location, version, updated_at
             ) VALUES
               (960001, ?1, 'armor', '交易行逃逸潜能甲', 'A', 400, 200, '[]', 'xuantie', 7, 1, 1, 0, NULL, 1, 'bag', 1, 1000),
               (960002, ?1, 'belt',  '仓库逃逸潜能带',   'A', 380, 180, '[]', 'changsheng', 7, 1, 1, 0, NULL, 1, 'warehouse', 1, 1000),
               (960003, ?1, 'boots', '定灵续命潜能履',   'S', 460, 220, '[]', 'liufeng', 8, 1, 1, 0, NULL, 1, 'bag', 1, 1000)",
            [cid as i64],
        )?;
        tx.execute(
            "UPDATE characters SET spirit_anchor_jades = 3 WHERE char_id = ?1",
            [cid as i64],
        )?;
        Ok(())
    })
    .unwrap();
    let market_lid = MarketService::list_equipment(db, data, cid, 960_001, 88_000).unwrap();

    // Apply 1 S-grade 「太虚定灵玉」 via live WS onto 960_003 before Epoch 1
    client
        .send_msg(&ClientMsg::ApplySpiritAnchorJade { equip_id: 960_003 })
        .await
        .unwrap();
    match recv_non_aoi(&mut client).await {
        ServerMsg::CharSnapshot(s) => {
            assert_eq!(s.spirit_anchor_jades, 2);
            let b = s.equipment.iter().find(|e| e.item_id == 960_003).unwrap();
            assert_eq!(b.extension_charges, 1);
        }
        other => panic!("expected CharSnapshot after ApplySpiritAnchorJade, got {other:?}"),
    }

    let winner = vec![MapWarWinner {
        map_id: "M06".into(),
        winner_guild_id: g.guild_id,
        winner_guild_name: "太虚神盟".into(),
        points: 200,
    }];

    // --- Epoch 1 Settlement ---
    let s1 = settle_war_epoch_atomic(
        db,
        data,
        &gw.state.world,
        &gw.state.guilds,
        &gw.state.guild_war,
        &gw.state.war_auctions,
        &gw.state.sessions,
        1,
        &winner,
        100,
        2_026_601,
    )
    .unwrap();
    assert!(!s1.already_settled);
    assert_eq!(s1.destroyed_count, 3, "equipped weapon + market armor + warehouse belt destroyed");
    assert_eq!(s1.extended_count, 1, "960_003 extended by Taixu Jade");
    // Drain WarSettlement + CharSnapshot pushed over WS
    let _ = recv_non_aoi(&mut client).await;
    let _ = recv_non_aoi(&mut client).await;

    // Re-running Epoch 1 settlement MUST be idempotent (zero double destroy/decrement!)
    let s1_dup = settle_war_epoch_atomic(
        db,
        data,
        &gw.state.world,
        &gw.state.guilds,
        &gw.state.guild_war,
        &gw.state.war_auctions,
        &gw.state.sessions,
        1,
        &winner,
        100,
        2_026_601,
    )
    .unwrap();
    assert!(s1_dup.already_settled);

    let after_e1 = AuthCharService::build_char_snapshot(db, data, cid).unwrap();
    assert!(after_e1.equipment.iter().any(|e| e.item_id == safe_helmet));
    assert!(!after_e1.equipment.iter().any(|e| e.item_id == pot_weapon));
    assert!(!after_e1.equipment.iter().any(|e| e.item_id == 960_001));
    assert!(!after_e1.equipment.iter().any(|e| e.item_id == 960_002));
    assert_eq!(
        after_e1
            .equipment
            .iter()
            .find(|e| e.item_id == 960_003)
            .unwrap()
            .extension_charges,
        0
    );
    let listing_st: String = db
        .with_conn(|conn| {
            Ok(conn.query_row(
                "SELECT status FROM market_listings WHERE listing_id = ?1",
                [market_lid as i64],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(listing_st, "destroyed");

    // --- Continuous Infinite Renewal across Epoch 2 AND Epoch 3 ---
    for epoch in [2u32, 3u32] {
        client
            .send_msg(&ClientMsg::ApplySpiritAnchorJade { equip_id: 960_003 })
            .await
            .unwrap();
        assert!(matches!(
            recv_non_aoi(&mut client).await,
            ServerMsg::CharSnapshot(_)
        ));
        let se = settle_war_epoch_atomic(
            db,
            data,
            &gw.state.world,
            &gw.state.guilds,
            &gw.state.guild_war,
            &gw.state.war_auctions,
            &gw.state.sessions,
            epoch,
            &winner,
            100,
            2_026_600 + epoch as u64,
        )
        .unwrap();
        assert_eq!(se.destroyed_count, 0);
        assert_eq!(se.extended_count, 1);
        let _ = recv_non_aoi(&mut client).await;
        let _ = recv_non_aoi(&mut client).await;
    }

    let after_e3 = AuthCharService::build_char_snapshot(db, data, cid).unwrap();
    assert!(
        after_e3.equipment.iter().any(|e| e.item_id == 960_003),
        "960_003 must survive 3 consecutive epochs when renewed with 太虚定灵玉"
    );
    assert!(after_e3.equipment.iter().any(|e| e.item_id == safe_helmet));
    assert_eq!(after_e3.spirit_anchor_jades, 0);

    client.close().await;
    gw.shutdown();
}

// ============================================================================
// Redline 7: Pets pure aptitude, strictly weaker than geared humans, 5 summons/battle cap
// ============================================================================

#[tokio::test]
async fn redline_07_pet_pure_aptitude_weaker_than_human_and_five_summon_battle_cap() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();
    let data = &gw.state.data;

    // 7a. Pure aptitude check: even S-grade max-aptitude pets MUST stay strictly weaker than Safe-Lv6 humans!
    let mut rng = DeterministicRng::new(2026_5007);
    let mut safe_a_set = Vec::new();
    for (i, slot) in EquipSlot::all().into_iter().enumerate() {
        let mut eq = generate_equipment(data, 700 + i as u64, slot, Grade::Yi, &mut rng).unwrap();
        eq.equipped = true;
        eq.gem_kind = Some(match slot {
            EquipSlot::Weapon | EquipSlot::Helmet => GemKind::Chiyang,
            EquipSlot::Armor => GemKind::Xuantie,
            EquipSlot::Necklace => GemKind::Biyu,
            EquipSlot::Belt => GemKind::Changsheng,
            EquipSlot::Boots => GemKind::Liufeng,
        });
        eq.gem_level = 6;
        safe_a_set.push(eq.to_snapshot());
    }
    let geared_tianjian = compute_character_stats(data, ClassId::Tianjian, &safe_a_set).unwrap();
    let geared_xuanlei = compute_character_stats(data, ClassId::Xuanlei, &safe_a_set).unwrap();
    let geared_jishi = compute_character_stats(data, ClassId::Jishi, &safe_a_set).unwrap();
    let geared_lingxu = compute_character_stats(data, ClassId::Lingxu, &safe_a_set).unwrap();

    for arch in &data.pets.archetypes {
        let c_pet = compute_pet_stats(data, &arch.id, arch.aptitude_ranges.ding.max as u16).unwrap();
        let max_s_pet = compute_pet_stats(data, &arch.id, arch.aptitude_ranges.jia.max as u16)
            .expect("compute pure-aptitude pet stats");
        // Pure aptitude monotonic scaling (zero growth rate multiplier!)
        assert!(max_s_pet.hp > c_pet.hp && max_s_pet.spd > c_pet.spd);
        // Hard ceiling: EVERY S-max pet is strictly weaker than geared Safe-Lv6 human specialists!
        assert!(
            max_s_pet.hp < geared_jishi.hp,
            "max S pet {} HP ({}) must stay strictly below geared Jishi ({})",
            arch.id,
            max_s_pet.hp,
            geared_jishi.hp
        );
        assert!(
            max_s_pet.patk < geared_tianjian.patk,
            "max S pet {} PATK ({}) must stay strictly below geared Tianjian ({})",
            arch.id,
            max_s_pet.patk,
            geared_tianjian.patk
        );
        assert!(
            max_s_pet.matk < geared_xuanlei.matk,
            "max S pet {} MATK ({}) must stay strictly below geared Xuanlei ({})",
            arch.id,
            max_s_pet.matk,
            geared_xuanlei.matk
        );
        assert!(
            max_s_pet.spd < geared_lingxu.spd,
            "max S pet {} SPD ({}) must stay strictly below geared Lingxu ({})",
            arch.id,
            max_s_pet.spd,
            geared_lingxu.spd
        );
    }

    // 7b. Live WS 20-slot Carried Pet Loadout enforcement (21st slot rejected!)
    let (mut client, snap) =
        spawn_ws_player(gw.local_addr, "rl7_pet", "御灵尊者", ClassId::Jishi).await;
    let cid = snap.char_id;
    let archetypes = [
        "pet_yunling",
        "pet_xuanjia_turtle",
        "pet_jiuwei_fox",
        "pet_cangyuan_chi",
        "pet_moyu_golem",
    ];
    let mut pet_ids = Vec::new();
    for idx in 0..21usize {
        let aid = archetypes[idx % archetypes.len()];
        let pid = 770_000 + idx as i64;
        gw.state
            .db
            .with_immediate_tx(|tx| {
                tx.execute(
                    "INSERT INTO character_pets (
                        pet_id, owner_char_id, archetype_id, name, role, grade, aptitude,
                        traits_json, loadout_slot, locked_for_listing, tradable, version, updated_at
                     ) VALUES (?1, ?2, ?3, ?4, 'speed_support', 'Yi', 95, '[]', NULL, 0, 1, 1, 1000)",
                    game_server::db::params![pid, cid as i64, aid, format!("灵兽{idx}")],
                )?;
                Ok(())
            })
            .unwrap();
        pet_ids.push(pid as u64);
    }

    for slot in 0..20u8 {
        client
            .send_msg(&ClientMsg::SetPetLoadout {
                pet_id: pet_ids[slot as usize],
                loadout_slot: slot,
            })
            .await
            .unwrap();
        assert!(matches!(
            recv_non_aoi(&mut client).await,
            ServerMsg::CharSnapshot(_)
        ));
    }
    client
        .send_msg(&ClientMsg::SetPetLoadout {
            pet_id: pet_ids[20],
            loadout_slot: 20,
        })
        .await
        .unwrap();
    match recv_non_aoi(&mut client).await {
        ServerMsg::Error { code, .. } => assert_eq!(code, GameErrorCode::PetLoadoutLimitReached),
        other => panic!("expected PetLoadoutLimitReached for 21st slot, got {other:?}"),
    }

    // 7c. BattleEngine 5-summon/battle hard cap (starter + 4 replacements = 5; 6th & dead pet rejected!)
    let roster: Vec<_> = [
        "pet_yunling",
        "pet_xuanjia_turtle",
        "pet_jiuwei_fox",
        "pet_cangyuan_chi",
        "pet_moyu_golem",
    ]
    .into_iter()
    .enumerate()
    .map(|(i, aid)| generate_pet(data, 950 + i as u64, aid, Grade::Yi, &mut rng).unwrap())
    .collect();

    let a0 = uref(BattleSide::TeamA, 0);
    let a0_pet = pet_slot_for_owner(a0).unwrap();
    let b0 = uref(BattleSide::TeamB, 0);

    let mut hero_a = BattleUnitInit::hero(
        a0,
        "御灵主",
        ClassId::Jishi,
        "hero_xuancaie",
        compute_character_base_stats(data, ClassId::Jishi).unwrap(),
    )
    .with_pet_roster(roster);
    hero_a.stats.hp = 30_000;
    let mut enemy_b = BattleUnitInit::hero(
        b0,
        "试炼剑",
        ClassId::Tianjian,
        "hero_jianxiake",
        compute_character_base_stats(data, ClassId::Tianjian).unwrap(),
    );
    enemy_b.stats.patk = 8_000;
    enemy_b.stats.spd = 900;
    enemy_b
        .initial_statuses
        .push(game_core::StatusEffect::new("perception", 99, 1));

    let mut eng = BattleEngine::new(
        BattleInitState::new(
            7007,
            BattleContext::GuildWar {
                war_epoch: 1,
                map_id: "M06".into(),
            },
            77,
            vec![hero_a, enemy_b],
        ),
        data,
    )
    .unwrap();
    assert_eq!(eng.unit(a0).unwrap().summons_used, 1);

    // Enemy defeats starter pet (up to 2 hits if blessed_revive procs once) -> re-summoning slot 0 rejected!
    for _ in 0..2 {
        if !eng.unit(a0_pet).unwrap().alive {
            break;
        }
        eng.submit_pair_commands(a0, TurnCommand::Defend, Some(TurnCommand::Defend))
            .unwrap();
        eng.submit_command(b0, TurnCommand::BasicAttack { target: a0_pet })
            .unwrap();
        eng.resolve_turn(data).unwrap();
    }
    assert_eq!(
        eng.validate_summon_pet(data, a0, 0).unwrap_err().error_code(),
        GameErrorCode::PetAlreadyDefeated
    );

    // Summon pets #2, #3, #4, #5 (`loadout_slot = 1, 2, 3, 4`)
    for slot in 1..=4u8 {
        eng.submit_command(a0, TurnCommand::SummonPet { loadout_slot: slot })
            .unwrap();
        eng.submit_command(b0, TurnCommand::Defend).unwrap();
        eng.resolve_turn(data).unwrap();
    }
    assert_eq!(eng.unit(a0).unwrap().summons_used, 5);
    assert_eq!(eng.remaining_summons(data, a0), 0);

    // Attempting a 6th summon MUST be rejected (`BattleSummonLimitReached`)!
    assert_eq!(
        eng.validate_summon_pet(data, a0, 1).unwrap_err().error_code(),
        GameErrorCode::BattleSummonLimitReached
    );

    client.close().await;
    gw.shutdown();
}

// ============================================================================
// Redline 8: Medicines (4 categories, 10/battle cap, 0/0/-25/-50/-75/-100% same-turn decay)
// ============================================================================

#[test]
fn redline_08_medicine_ten_per_battle_cap_and_same_turn_resistance_decay() {
    let data = GameData::load_embedded().unwrap();
    let mut rng = DeterministicRng::new(2026_5008);

    // Verify all 4 canonical categories exist in static tables
    for cat in [
        MedicineCategory::HealHp,
        MedicineCategory::RestoreMp,
        MedicineCategory::CleanseSeal,
        MedicineCategory::CleanseDebuff,
    ] {
        assert!(
            data.medicines.medicines.iter().any(|m| m.category == cat),
            "missing medicine category {cat:?}"
        );
    }

    let mut inv = MedicineInventory::new();
    inv.add(&data, "med_heal_a", 15).unwrap(); // base 1800 HP

    let actor = uref(BattleSide::TeamA, 5);
    let mut target = MedicineTargetState::new(uref(BattleSide::TeamA, 0), 50_000, 3_000);
    target.hp = 500;

    // Turn 1: 6 consecutive medicines -> exact step decay 0%, 0%, -25%, -50%, -75%, -100%!
    let expected_red = [0u8, 0, 25, 50, 75, 100];
    let expected_heal = [1800u32, 1800, 1350, 900, 450, 0];
    for i in 0..6 {
        let out =
            apply_medicine_from_inventory(&data, &mut inv, actor, &mut target, "med_heal_a", &mut rng)
                .unwrap();
        assert_eq!(out.battle_count, (i + 1) as u8);
        assert_eq!(out.turn_count, (i + 1) as u8);
        assert_eq!(out.reduction_pct, expected_red[i]);
        assert_eq!(out.effective_value, expected_heal[i]);
        assert_eq!(out.succeeded, i < 5);
    }
    assert_eq!(target.tracker.battle_used, 6);

    // End of Turn 1: same-turn resistance resets to 0%, battle total stays at 6/10!
    target.tracker.on_turn_end();
    assert_eq!(target.tracker.turn_used, 0);
    assert_eq!(target.tracker.battle_used, 6);

    // Turn 2: uses 7 & 8 back at full 100% effectiveness (0% decay)!
    for expected_cnt in [7u8, 8u8] {
        let out =
            apply_medicine_from_inventory(&data, &mut inv, actor, &mut target, "med_heal_a", &mut rng)
                .unwrap();
        assert_eq!(out.battle_count, expected_cnt);
        assert_eq!(out.reduction_pct, 0);
        assert_eq!(out.effective_value, 1800);
    }

    // Turn 3: uses 9 & 10 hit exact battle cap (10/10)
    target.tracker.on_turn_end();
    for expected_cnt in [9u8, 10u8] {
        let out =
            apply_medicine_from_inventory(&data, &mut inv, actor, &mut target, "med_heal_a", &mut rng)
                .unwrap();
        assert_eq!(out.battle_count, expected_cnt);
        assert_eq!(out.reduction_pct, 0);
    }
    assert!(target.tracker.is_battle_capped(&data.medicines));

    // Turn 4: attempting 11th medicine MUST be rejected (`BattleMedicineLimitReached`) without consuming stock!
    target.tracker.on_turn_end();
    let stock_before = inv.count("med_heal_a");
    let err = apply_medicine_from_inventory(
        &data,
        &mut inv,
        actor,
        &mut target,
        "med_heal_a",
        &mut rng,
    )
    .unwrap_err();
    assert_eq!(err.error_code(), GameErrorCode::BattleMedicineLimitReached);
    assert_eq!(inv.count("med_heal_a"), stock_before);
}
