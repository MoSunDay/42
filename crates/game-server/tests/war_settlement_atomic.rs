use game_data::{ClassId, EquipSlot, GemKind};
use game_server::auth::AuthCharService;
use game_server::guild_war::{MapWarWinner, WarMemberMerit};
use game_server::market::MarketService;
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use game_server::war_settlement::settle_war_epoch_atomic;
use shared_proto::{ClientMsg, GameErrorCode, ServerMsg};

async fn create_logged_player(
    addr: std::net::SocketAddr,
    u: &str,
    name: &str,
    cls: ClassId,
) -> (WsBinaryClient, u64) {
    let mut c = WsBinaryClient::connect(addr).await.unwrap();
    c.send_msg(&ClientMsg::Register {
        username: u.into(),
        password: "pw".into(),
    })
    .await
    .unwrap();
    assert!(matches!(c.recv_msg().await.unwrap(), ServerMsg::LoginOk { .. }));
    c.send_msg(&ClientMsg::CreateChar {
        name: name.into(),
        class_id: cls,
    })
    .await
    .unwrap();
    let cid = match c.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(s) => s.char_id,
        other => panic!("expected CharSnapshot, got {other:?}"),
    };
    (c, cid)
}

fn activate_potential_on_slot(
    gw: &RunningGateway,
    cid: u64,
    slot: EquipSlot,
    gk: GemKind,
    war_epoch: u32,
) -> u64 {
    let snap = AuthCharService::build_char_snapshot(&gw.state.db, &gw.state.data, cid).unwrap();
    let eq_id = match snap.equipment.iter().find(|e| e.slot == slot) {
        Some(e) => e.item_id,
        None => {
            let app_id = match slot {
                EquipSlot::Weapon => "app_weapon_qingfeng_sword",
                EquipSlot::Helmet => "app_helmet_qingyun_crown",
                EquipSlot::Armor => "app_armor_qingyun_robe",
                EquipSlot::Necklace => "app_neck_qingyun_ribbon",
                EquipSlot::Belt => "app_belt_qingyun_sash",
                EquipSlot::Boots => "app_boots_qingyun_cloud",
            };
            game_server::equip_forge::craft_identify_and_equip(
                &gw.state.db,
                &gw.state.data,
                cid,
                app_id,
                cid ^ (war_epoch as u64),
            )
            .unwrap()
            .0
        }
    };
    for lvl in 1..=6u8 {
        AuthCharService::grant_gems(&gw.state.db, &gw.state.data, cid, gk, lvl, 1).unwrap();
        AuthCharService::socket_gem_and_sync(&gw.state.db, &gw.state.data, cid, eq_id, gk, lvl)
            .unwrap();
    }
    AuthCharService::activate_potential_and_sync(
        &gw.state.db,
        &gw.state.data,
        cid,
        eq_id,
        true,
        war_epoch,
    )
    .unwrap();
    eq_id
}

#[tokio::test]
async fn atomic_war_settlement_switches_territory_pvp_privilege_destroys_vs_extends_and_is_idempotent()
{
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();

    // Create 2 guilds: 天剑仙盟 (2 members) vs 玄煞教 (1 leader)
    let (mut win_lead, cid_w1) =
        create_logged_player(gw.local_addr, "ws_win1", "天剑盟主", ClassId::Tianjian).await;
    let (win_mem, cid_w2) =
        create_logged_player(gw.local_addr, "ws_win2", "天剑长老", ClassId::Jishi).await;
    let (mut lose_lead, cid_l1) =
        create_logged_player(gw.local_addr, "ws_lose1", "玄煞教主", ClassId::Xuanlei).await;

    let g1 = gw
        .state
        .guilds
        .create_guild(
            &gw.state.db,
            &gw.state.world,
            &gw.state.sessions,
            cid_w1,
            "天剑仙盟",
        )
        .unwrap();
    gw.state
        .guilds
        .apply_to_guild(&gw.state.db, cid_w2, g1.guild_id)
        .unwrap();
    gw.state
        .guilds
        .approve_application(
            &gw.state.db,
            &gw.state.world,
            &gw.state.sessions,
            cid_w1,
            cid_w2,
        )
        .unwrap();
    let _g2 = gw
        .state
        .guilds
        .create_guild(
            &gw.state.db,
            &gw.state.world,
            &gw.state.sessions,
            cid_l1,
            "玄煞教",
        )
        .unwrap();

    // Move win_lead & lose_lead into M06 (苍莽剑冢)
    for c in [&mut win_lead, &mut lose_lead] {
        c.send_msg(&ClientMsg::EnterMap {
            map_id: "M06".into(),
        })
        .await
        .unwrap();
        loop {
            if matches!(c.recv_msg().await.unwrap(), ServerMsg::MapEntered { .. }) {
                break;
            }
        }
    }

    // 1. Prepare 4 active potential equipment items across both players (including 1 listed on A+ market!)
    // - win_lead Weapon: extended x2 with 太虚定灵玉 -> MUST SURVIVE with remaining_extensions == 1!
    // - win_lead Helmet: 0 jade -> MUST BE DESTROYED!
    // - lose_lead Weapon: 0 jade -> MUST BE DESTROYED!
    // - lose_lead listed Grade A potential armor: 0 jade -> MUST BE DESTROYED & listing cancelled!
    let w1_weapon = activate_potential_on_slot(&gw, cid_w1, EquipSlot::Weapon, GemKind::Chiyang, 1);
    let w1_helmet = activate_potential_on_slot(&gw, cid_w1, EquipSlot::Helmet, GemKind::Xuantie, 1);
    let l1_weapon = activate_potential_on_slot(&gw, cid_l1, EquipSlot::Weapon, GemKind::Chiyang, 1);

    // Seed Grade A potential armor in lose_lead's bag & list on A+ Market (evasion attempt!)
    gw.state
        .db
        .with_immediate_tx(|tx| {
            tx.execute(
                "INSERT INTO items_equipment (
                    item_id, owner_char_id, slot, name, grade, primary_value, secondary_value,
                    affixes_json, gem_kind, gem_level, potential_active, activated_war_epoch,
                    extension_charges, enlightenment_json, tradable, location, version, updated_at
                 ) VALUES (990_777, ?1, 'armor', '逃逸潜能玄甲A', 'A', 400, 200, '[]', 'xuantie', 7, 1, 1, 0, NULL, 1, 'bag', 1, 1000)",
                [cid_l1 as i64],
            )?;
            tx.execute(
                "UPDATE characters SET spirit_anchor_jades = 2, silver = 200000 WHERE char_id = ?1",
                [cid_w1 as i64],
            )?;
            tx.execute(
                "UPDATE characters SET silver = 200000 WHERE char_id = ?1",
                [cid_w2 as i64],
            )?;
            Ok(())
        })
        .unwrap();
    let evasion_lid =
        MarketService::list_equipment(&gw.state.db, &gw.state.data, cid_l1, 990_777, 50_000)
            .unwrap();

    // Apply 2 S-grade 「太虚定灵玉」 onto w1_weapon
    gw.state
        .db
        .tx_apply_spirit_anchor_jade(cid_w1 as i64, w1_weapon as i64)
        .unwrap();
    gw.state
        .db
        .tx_apply_spirit_anchor_jade(cid_w1 as i64, w1_weapon as i64)
        .unwrap();

    // 2. Run TRIPLE ATOMIC SETTLEMENT awarding M06 to 天剑仙盟!
    let winners = vec![MapWarWinner {
        map_id: "M06".into(),
        winner_guild_id: g1.guild_id,
        winner_guild_name: "天剑仙盟".into(),
        points: 240,
    }];
    let settled = settle_war_epoch_atomic(
        &gw.state.db,
        &gw.state.data,
        &gw.state.world,
        &gw.state.guilds,
        &gw.state.guild_war,
        &gw.state.war_auctions,
        &gw.state.sessions,
        1,
        &winners,
        100,
        20_26_35,
    )
    .unwrap();
    assert!(!settled.already_settled);
    assert_eq!(settled.destroyed_count, 3); // w1_helmet + l1_weapon + evasion market armor
    assert_eq!(settled.extended_count, 1); // w1_weapon extended 2 -> 1!
    assert!(settled.spawned_auction_lots.len() >= 3);

    // Verify personalized WarSettlement + refreshed CharSnapshot arrived over WS on win_lead!
    let mut got_report = false;
    let mut refreshed_snap = None;
    while !(got_report && refreshed_snap.is_some()) {
        match win_lead.recv_msg().await.unwrap() {
            ServerMsg::WarSettlement(rep) => {
                assert_eq!(rep.war_epoch, 1);
                assert_eq!(rep.destroyed_count, 3);
                assert_eq!(rep.extended_count, 1);
                assert_eq!(rep.personal_items.len(), 2);
                let w_item = rep
                    .personal_items
                    .iter()
                    .find(|i| i.item_id == w1_weapon)
                    .unwrap();
                assert!(!w_item.destroyed && w_item.remaining_extensions == 1);
                let h_item = rep
                    .personal_items
                    .iter()
                    .find(|i| i.item_id == w1_helmet)
                    .unwrap();
                assert!(h_item.destroyed);
                got_report = true;
            }
            ServerMsg::CharSnapshot(s) => refreshed_snap = Some(*s),
            ServerMsg::AoiSync { .. } => {}
            other => panic!("unexpected msg on win_lead: {other:?}"),
        }
    }
    let w1_snap = refreshed_snap.unwrap();
    assert!(!w1_snap.equipment.iter().any(|e| e.item_id == w1_helmet));
    assert_eq!(
        w1_snap
            .equipment
            .iter()
            .find(|e| e.item_id == w1_weapon)
            .unwrap()
            .extension_charges,
        1
    );

    // Verify lose_lead's weapon & evasion market listing are BOTH destroyed!
    let l1_snap =
        AuthCharService::build_char_snapshot(&gw.state.db, &gw.state.data, cid_l1).unwrap();
    assert!(!l1_snap.equipment.iter().any(|e| e.item_id == l1_weapon));
    assert!(!l1_snap.equipment.iter().any(|e| e.item_id == 990_777));
    let listing_status: String = gw
        .state
        .db
        .with_conn(|conn| {
            Ok(conn.query_row(
                "SELECT status FROM market_listings WHERE listing_id = ?1",
                [evasion_lid as i64],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(listing_status, "destroyed");

    // 3. INSTANT TERRITORY ONE-WAY PVP PRIVILEGE CHECK!
    // lose_lead tries to InitiatePvp against new M06 owner win_lead -> IMMEDIATELY BLOCKED!
    lose_lead
        .send_msg(&ClientMsg::InitiatePvp {
            target_char_id: cid_w1,
        })
        .await
        .unwrap();
    loop {
        match lose_lead.recv_msg().await.unwrap() {
            ServerMsg::WarSettlement(_) | ServerMsg::CharSnapshot(_) | ServerMsg::AoiSync { .. } => {
                continue;
            }
            ServerMsg::Error {
                code: GameErrorCode::TargetIsMapOwnerProtected,
                ..
            } => break,
            other => panic!("expected TargetIsMapOwnerProtected immediately after settlement, got {other:?}"),
        }
    }

    // 4. CRASH-RECOVERY IDEMPOTENCY CHECK: re-running Epoch 1 settlement MUST be a complete no-op!
    let retry = settle_war_epoch_atomic(
        &gw.state.db,
        &gw.state.data,
        &gw.state.world,
        &gw.state.guilds,
        &gw.state.guild_war,
        &gw.state.war_auctions,
        &gw.state.sessions,
        1,
        &winners,
        100,
        20_26_35,
    )
    .unwrap();
    assert!(retry.already_settled);
    assert_eq!(retry.destroyed_count, 0);
    assert_eq!(retry.extended_count, 0);
    // w1_weapon MUST STILL have extension_charges == 1 (never double-decremented!)
    let w1_after_retry =
        AuthCharService::build_char_snapshot(&gw.state.db, &gw.state.data, cid_w1).unwrap();
    assert_eq!(
        w1_after_retry
            .equipment
            .iter()
            .find(|e| e.item_id == w1_weapon)
            .unwrap()
            .extension_charges,
        1
    );

    // 5. WINNING GUILD INTERNAL AUCTION: outsider rejected, outbid refunds cleanly, 8% tax & 92% merit dividend!
    let lot = settled.spawned_auction_lots[0].clone();
    // Outsider cannot bid!
    assert_eq!(
        gw.state
            .war_auctions
            .place_bid(&gw.state.db, cid_l1, lot.lot_id, 40_000)
            .unwrap_err()
            .error_code(),
        GameErrorCode::GuildPermissionDenied
    );

    let w1_bal_0 = gw.state.db.get_character(cid_w1 as i64).unwrap().unwrap().silver as u64;
    let w2_bal_0 = gw.state.db.get_character(cid_w2 as i64).unwrap().unwrap().silver as u64;

    // w1 bids 35,000, then w2 outbids at 50,000 -> w1 MUST get full 35,000 escrow refunded!
    gw.state
        .war_auctions
        .place_bid(&gw.state.db, cid_w1, lot.lot_id, 35_000)
        .unwrap();
    assert_eq!(
        gw.state.db.get_character(cid_w1 as i64).unwrap().unwrap().silver as u64,
        w1_bal_0 - 35_000
    );
    gw.state
        .war_auctions
        .place_bid(&gw.state.db, cid_w2, lot.lot_id, 50_000)
        .unwrap();
    assert_eq!(
        gw.state.db.get_character(cid_w1 as i64).unwrap().unwrap().silver as u64,
        w1_bal_0,
        "outbid player MUST receive immediate full escrow refund!"
    );
    assert_eq!(
        gw.state.db.get_character(cid_w2 as i64).unwrap().unwrap().silver as u64,
        w2_bal_0 - 50_000
    );

    // Settle auction with 3:1 merit weights (w1 = 300 merit, w2 = 100 merit) -> 8% tax = 4,000, dividend = 46,000!
    let merits = vec![
        WarMemberMerit {
            char_id: cid_w1,
            guild_id: g1.guild_id,
            merit_score: 300,
            ..Default::default()
        },
        WarMemberMerit {
            char_id: cid_w2,
            guild_id: g1.guild_id,
            merit_score: 100,
            ..Default::default()
        },
    ];
    let auc = gw
        .state
        .war_auctions
        .settle_guild_auction(&gw.state.db, &gw.state.data, 1, g1.guild_id, &merits, 888)
        .unwrap();
    assert_eq!(auc.lots_sold, 1);
    assert_eq!(auc.gross_silver, 50_000);
    assert_eq!(auc.tax_burned, 4_000); // exact 8% war auction tax!
    assert_eq!(auc.dividend_pool, 46_000);

    let w1_final = gw.state.db.get_character(cid_w1 as i64).unwrap().unwrap().silver as u64;
    let w2_final = gw.state.db.get_character(cid_w2 as i64).unwrap().unwrap().silver as u64;
    assert_eq!(w1_final, w1_bal_0 + 34_500); // 75% of 46,000!
    assert_eq!(w2_final, w2_bal_0 - 50_000 + 11_500); // paid 50k, got 25% of 46k dividend!

    win_lead.close().await;
    win_mem.close().await;
    lose_lead.close().await;
    gw.shutdown();
}
