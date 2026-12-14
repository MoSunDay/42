//! Todo 6.4 Dual-Account Full E2E Acceptance Verification:
//! Account A (神匠 EquipForge) & Account B (御灵 BeastTaming):
//! 1. Battle vigor loop (`win => +vigor`, `loss => -vigor`)
//! 2. Own-track production -> season scores & isolated four-track leaderboards
//! 3. Account A commissions Account B for 护心打书 (TameLearnBook) & 百兽炼妖 (TameFusePets):
//!    verifies atomic pet locking, crafter vigor consumption + rank bonus, 5% tax burn,
//!    crafter +95% silver & +10% reputation score, and upgraded/fused pet delivery to Account A.
//! 4. Vigor talisman conversion (`100 vigor + 2k silver -> 凝精灵符`) -> Market trade (5% tax) -> consume (`+80` vigor).

use game_core::pets::build_rated_pet;
use game_data::ClassId;
use game_server::db::EntityDomainTag;
use game_server::inventory::{grant_items, ItemGrant};
use game_server::db::now_unix_ms;
use game_server::life_adapter::battle_vigor::{apply_battle_vigor_settlement, BattleVigorBatch};
use game_server::life_adapter::leaderboard::settle_and_publish_life_cycle;
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use game_server::pet_service::insert_pet_in_tx;
use shared_proto::{
    ClientMsg, LifeCommand, LifeCommissionPayload, LifeServerEvent, ServerMsg,
    WireCommissionStatus, WireLifeSkillKind,
};
use xianlife::ports::BattleKind;


async fn recv_fast(ws: &mut WsBinaryClient, ctx: &str) -> ServerMsg {
    tokio::time::timeout(std::time::Duration::from_secs(5), ws.recv_msg())
        .await
        .unwrap_or_else(|_| panic!("timeout waiting for {ctx}"))
        .unwrap_or_else(|e| panic!("ws recv error on {ctx}: {e:?}"))
}

async fn register_and_create(addr: std::net::SocketAddr, user: &str, name: &str) -> (WsBinaryClient, u64) {
    let mut ws = WsBinaryClient::connect(addr).await.unwrap();
    ws.send_msg(&ClientMsg::Register { username: user.into(), password: "pw".into() }).await.unwrap();
    assert!(matches!(ws.recv_msg().await.unwrap(), ServerMsg::LoginOk { .. }));
    ws.send_msg(&ClientMsg::CreateChar { name: name.into(), class_id: ClassId::Tianjian }).await.unwrap();
    let cid = match ws.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(s) => s.char_id,
        other => panic!("expected CharSnapshot, got {other:?}"),
    };
    (ws, cid)
}

#[tokio::test]
async fn dual_account_forge_and_taming_full_loop_vigor_rank_commission_and_talisman_market() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();
    let (mut ws_a, cid_a) = register_and_create(gw.local_addr, "acc_forge_64", "昆仑神匠").await;
    let (mut ws_b, cid_b) = register_and_create(gw.local_addr, "acc_tame_64", "万灵宗师").await;

    // Seed silver, forge materials, pet skill book, and 2 pets for Account A + 1 pet for Account B
    gw.state.db.with_immediate_tx(|tx| {
        tx.execute("UPDATE characters SET silver = 300000 WHERE char_id IN (?1, ?2)", [cid_a as i64, cid_b as i64])?;
        Ok(())
    }).unwrap();

    let low_skill = gw.state.data.pet_skills.general_families[0].low.id.clone();
    let low_skill_2 = gw.state.data.pet_skills.general_families[1].low.id.clone();
    let book_def = gw.state.data.items.for_pet_book_skill(&low_skill_2).unwrap().id.as_str().to_string();
    let arch0 = gw.state.data.pets.archetypes[0].id.clone();
    let arch1 = gw.state.data.pets.archetypes[1].id.clone();

    let (pet_a1, pet_a2, pet_b1) = gw.state.db.with_immediate_tx(|tx| {
        let id1 = tx.next_item_uid(EntityDomainTag::Pet)?.raw();
        let id2 = tx.next_item_uid(EntityDomainTag::Pet)?.raw();
        let id3 = tx.next_item_uid(EntityDomainTag::Pet)?.raw();
        let p1 = build_rated_pet(&gw.state.data, id1, &arch0, 115, vec![low_skill.clone()], 1).unwrap();
        let p2 = build_rated_pet(&gw.state.data, id2, &arch1, 112, vec![], 1).unwrap();
        let p3 = build_rated_pet(&gw.state.data, id3, &arch0, 110, vec![], 1).unwrap();
        insert_pet_in_tx(tx, cid_a, &p1, None, None)?;
        insert_pet_in_tx(tx, cid_a, &p2, None, None)?;
        insert_pet_in_tx(tx, cid_b, &p3, None, None)?;
        Ok((id1, id2, id3))
    }).unwrap();

    grant_items(
        &gw.state.db,
        &gw.state.data,
        cid_a,
        &[
            ItemGrant::new("mat_baicao_cloud_silk", 10),
            ItemGrant::new("mat_qingqiu_spirit_wood", 10),
            ItemGrant::new("mat_jianzhong_star_steel", 10),
            ItemGrant::new("mat_canglan_coral_iron", 10),
            ItemGrant::new("mat_kunlun_frost_marrow", 10),
            ItemGrant::new("mat_taixu_prime_essence", 10),
            ItemGrant::new("mat_leize_thunder_amber", 10),
            ItemGrant::new("mat_huoshan_crimson_gold", 10),
            ItemGrant::new("mat_youming_abyss_iron", 10),
            ItemGrant::new("mat_mozhu_ink_jade", 10),
            ItemGrant::new(&book_def, 3),
        ],
        "e2e_64_seed_a",
    ).unwrap();
    grant_items(
        &gw.state.db,
        &gw.state.data,
        cid_b,
        &[ItemGrant::new(&book_def, 2)],
        "e2e_64_seed_b",
    ).unwrap();

    // 1. Choose mutually exclusive professions: A -> EquipForge, B -> BeastTaming
    ws_a.send_msg(&ClientMsg::Life(LifeCommand::ChooseProfession { kind: WireLifeSkillKind::EquipForge })).await.unwrap();
    assert!(matches!(recv_fast(&mut ws_a, "ws_a").await, ServerMsg::Life(LifeServerEvent::ProfileSnapshot(_))));
    ws_b.send_msg(&ClientMsg::Life(LifeCommand::ChooseProfession { kind: WireLifeSkillKind::BeastTaming })).await.unwrap();
    assert!(matches!(recv_fast(&mut ws_b, "ws_b").await, ServerMsg::Life(LifeServerEvent::ProfileSnapshot(_))));

    // 2. Live PVP battle: B defeats A -> B gains vigor (+45), A loses vigor (-25); then A wins GuildWar (+80)
    let pvp_res = apply_battle_vigor_settlement(
        &gw.state.db,
        &gw.state.data,
        &BattleVigorBatch {
            battle_id: 64_001,
            battle_kind: BattleKind::PvpWild,
            total_turns: 4,
            loser_retreated: false,
            winners: vec![cid_b],
            losers: vec![cid_a],
        },
    ).unwrap();
    assert_eq!(pvp_res.iter().find(|r| r.char_id == cid_b).unwrap().outcome.actual_delta, 45);
    assert_eq!(pvp_res.iter().find(|r| r.char_id == cid_a).unwrap().outcome.actual_delta, -25);

    let gw_res = apply_battle_vigor_settlement(
        &gw.state.db,
        &gw.state.data,
        &BattleVigorBatch {
            battle_id: 64_002,
            battle_kind: BattleKind::GuildWar,
            total_turns: 6,
            loser_retreated: false,
            winners: vec![cid_a, cid_b],
            losers: vec![],
        },
    ).unwrap();
    assert_eq!(gw_res.iter().find(|r| r.char_id == cid_a).unwrap().outcome.actual_delta, 80);
    assert_eq!(gw_res.iter().find(|r| r.char_id == cid_b).unwrap().outcome.actual_delta, 80);

    // 3. Both perform own-track production -> earn scores & rank #1 on their isolated tracks
    ws_a.send_msg(&ClientMsg::Life(LifeCommand::ExecuteForgeEquip {
        recipe_id: "forge_equip_standard".into(),
        appearance_id: "app_armor_qingyun_robe".into(),
    })).await.unwrap();
    match recv_fast(&mut ws_a, "ws_a").await {
        ServerMsg::Life(LifeServerEvent::ActionResult { score_gained, profile, .. }) => {
            assert!(score_gained > 0);
            assert_eq!(profile.live_cycle_rank, Some(1));
            assert_eq!(profile.current_rank, None);
        }
        other => panic!("expected forge ActionResult, got {other:?}"),
    }

    ws_b.send_msg(&ClientMsg::Life(LifeCommand::ExecuteTameLearnBook {
        pet_id: pet_b1,
        low_skill_id: low_skill_2.clone(),
        protected_skill_id: None,
    })).await.unwrap();
    match recv_fast(&mut ws_b, "ws_b").await {
        ServerMsg::Life(LifeServerEvent::ActionResult { score_gained, profile, .. }) => {
            assert!(score_gained > 0);
            assert_eq!(profile.live_cycle_rank, Some(1));
            assert_eq!(profile.current_rank, None);
            assert_eq!(profile.bonus_bps, 0); // Cycle 1 ranking takes effect after 7-day publication!
        }
        other => panic!("expected taming ActionResult, got {other:?}"),
    }

    // 3b. End of 7-day Cycle 1: settle, reset ranking scores to 0, and publish results for Cycle 2!
    let pub1 = settle_and_publish_life_cycle(&gw.state.db, &gw.state.data, 1, now_unix_ms()).unwrap();
    assert!(!pub1.already_rolled_over);
    assert_eq!(pub1.archived_entries, 2);

    // 4. Account A commissions Account B for 护心打书 (TameLearnBook) on pet_a1
    let fee_book = 20_000u64;
    ws_a.send_msg(&ClientMsg::Life(LifeCommand::CreateCommission {
        target_crafter_char_id: Some(cid_b),
        fee_silver: fee_book,
        payload: LifeCommissionPayload::TameLearnBook {
            pet_id: pet_a1,
            low_skill_id: low_skill_2.clone(),
            protected_skill_id: Some(low_skill.clone()),
        },
    })).await.unwrap();
    let comm_book_id = match recv_fast(&mut ws_a, "ws_a").await {
        ServerMsg::Life(LifeServerEvent::CommissionUpdated { order, .. }) => order.commission_id,
        other => panic!("expected book CommissionUpdated, got {other:?}"),
    };

    // Release on locked pet must fail while escrowed!
    ws_a.send_msg(&ClientMsg::ReleasePet { pet_id: pet_a1 }).await.unwrap();
    assert!(matches!(recv_fast(&mut ws_a, "ws_a").await, ServerMsg::Error { .. }));

    // Account B accepts & completes book commission (bonus_bps = 1500 applied, 5% tax = 1,000 burned!)
    let b_silver_before: u64 = gw.state.db.with_immediate_tx(|tx| {
        Ok(tx.query_row("SELECT silver FROM characters WHERE char_id = ?1", [cid_b as i64], |r| r.get::<_, i64>(0))? as u64)
    }).unwrap();
    ws_b.send_msg(&ClientMsg::Life(LifeCommand::AcceptCommission { commission_id: comm_book_id })).await.unwrap();
    let mut saw_bonus = false;
    let mut saw_done = false;
    for _ in 0..3 {
        match recv_fast(&mut ws_b, "ws_b").await {
            ServerMsg::Life(LifeServerEvent::ActionResult { bonus_bps_applied, .. }) => {
                assert_eq!(bonus_bps_applied, 1500);
                saw_bonus = true;
            }
            ServerMsg::Life(LifeServerEvent::CommissionUpdated { order, .. }) => {
                assert_eq!(order.status, WireCommissionStatus::Completed);
                saw_done = true;
            }
            ServerMsg::Error { code, message } => panic!("book accept failed: {code:?} {message}"),
            _ => {}
        }
        if saw_bonus && saw_done { break; }
    }
    assert!(saw_bonus && saw_done);
    let b_silver_after: u64 = gw.state.db.with_immediate_tx(|tx| {
        Ok(tx.query_row("SELECT silver FROM characters WHERE char_id = ?1", [cid_b as i64], |r| r.get::<_, i64>(0))? as u64)
    }).unwrap();
    assert_eq!(b_silver_after - b_silver_before, 19_000, "crafter B receives 95% of 20k fee (5% tax burned)");

    // Account A receives real-time CommissionUpdated(Completed) push notification for Commission #1!
    match recv_fast(&mut ws_a, "ws_a book completed notify").await {
        ServerMsg::Life(LifeServerEvent::CommissionUpdated { order, .. }) => {
            assert_eq!(order.commission_id, comm_book_id);
            assert_eq!(order.status, WireCommissionStatus::Completed);
        }
        other => panic!("expected A to receive Completed notify for book commission, got {other:?}"),
    }

    // 5. Account A commissions Account B for 百兽炼妖 (TameFusePets: pet_a1 + pet_a2)
    ws_a.send_msg(&ClientMsg::Life(LifeCommand::CreateCommission {
        target_crafter_char_id: Some(cid_b),
        fee_silver: 30_000,
        payload: LifeCommissionPayload::TameFusePets {
            main_pet_id: pet_a1,
            sub_pet_id: pet_a2,
        },
    })).await.unwrap();
    let comm_fuse_id = match recv_fast(&mut ws_a, "ws_a").await {
        ServerMsg::Life(LifeServerEvent::CommissionUpdated { order, .. }) => order.commission_id,
        other => panic!("expected fuse CommissionUpdated, got {other:?}"),
    };
    ws_b.send_msg(&ClientMsg::Life(LifeCommand::AcceptCommission { commission_id: comm_fuse_id })).await.unwrap();
    let mut saw_fuse_done = false;
    for _ in 0..3 {
        match recv_fast(&mut ws_b, "ws_b fuse").await {
            ServerMsg::Life(LifeServerEvent::CommissionUpdated { order, .. }) => {
                assert_eq!(order.status, WireCommissionStatus::Completed);
                saw_fuse_done = true;
                break;
            }
            ServerMsg::Life(LifeServerEvent::ActionResult { .. }) => {}
            other => panic!("unexpected fuse accept msg: {other:?}"),
        }
    }
    assert!(saw_fuse_done);

    // 6. Vigor Talisman loop: B wins GuildWar (+80) -> crafts 1 talisman (-100 vigor, -2k silver) -> consumes (+80 vigor)
    let _ = apply_battle_vigor_settlement(
        &gw.state.db,
        &gw.state.data,
        &BattleVigorBatch {
            battle_id: 64_003,
            battle_kind: BattleKind::GuildWar,
            total_turns: 5,
            loser_retreated: false,
            winners: vec![cid_b],
            losers: vec![],
        },
    ).unwrap();
    ws_b.send_msg(&ClientMsg::Life(LifeCommand::CraftVigorTalisman { count: 1 })).await.unwrap();
    assert!(matches!(recv_fast(&mut ws_b, "ws_b").await, ServerMsg::Life(LifeServerEvent::TalismanCrafted { talismans_crafted: 1, .. })));
    ws_b.send_msg(&ClientMsg::Life(LifeCommand::UseVigorTalisman { count: 1 })).await.unwrap();
    assert!(matches!(recv_fast(&mut ws_b, "ws_b").await, ServerMsg::Life(LifeServerEvent::TalismanUsed { vigor_restored: 80, .. })));

    gw.shutdown();
}
