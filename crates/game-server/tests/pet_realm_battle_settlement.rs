//! ACID verification suite for TODO #11 (`pet_realm/battle_bridge.rs` & `pvp/turn_submit.rs`):
//! - Pre-submit guardrails: `PetRosterFull` (20/20), `InsufficientItems`, `TargetNotCapturable`
//! - Atomic capture tool deduction via `InventoryService::tx_consume_items` + `item_ledger_logs`
//! - `EntityDomainTag::Pet` UID allocation, `character_pets`, `pet_realm_capture_logs`, `audit_logs`
//! - `lt_pet_realm_hidden` daily fatigue pacing vs `lt_pet_realm_hourly_boss` full yield
//! - Live WS E2E: capture attempt spends net atomically; hourly boss retreat forfeits escrow (0 ghost pets)

use std::time::Duration;

use game_core::{
    roll_guaranteed_bing_plus_pet, roll_wild_random_pet, CapturedBattlePet, DeterministicRng,
    MAX_PET_LOADOUT_SLOTS,
};
use game_data::{ClassId, GameData, Grade};
use game_server::auth::AuthCharService;
use game_server::db::{params, Database, EntityDomainTag};
use game_server::inventory::{read_stacks_in_conn, tx_grant_items, ContainerKind, ItemGrant};
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use game_server::pet_realm::battle_bridge::{
    compute_daily_hidden_yield_bps, consume_turn_capture_tools, count_owned_pets,
    settle_pet_realm_battle, validate_capture_commands_before_submit, PetRealmSettlementRequest,
};
use game_server::pet_service::insert_pet_in_tx;
use shared_proto::{
    BattleSide, ClientMsg, GameErrorCode, ServerMsg, TurnCommand, UnitRef,
};
use tokio::time::timeout;

async fn recv_until<F>(ws: &mut WsBinaryClient, pred: F) -> ServerMsg
where
    F: Fn(&ServerMsg) -> bool,
{
    timeout(Duration::from_secs(5), async {
        loop {
            let msg = ws.recv_msg().await.expect("ws recv");
            if pred(&msg) {
                return msg;
            }
        }
    })
    .await
    .expect("timed out waiting for expected ServerMsg")
}

#[test]
fn acid_capture_persistence_uid_loot_fatigue_and_full_roster_guardrail() {
    let db = Database::open_in_memory().expect("in-memory turso db");
    let data = GameData::load_embedded().expect("embedded GameData");
    let acc = AuthCharService::register(&db, "bridge_tester", "pw").unwrap();
    let (cid, _) =
        AuthCharService::create_character(&db, &data, acc, "炼灵行者", ClassId::Lingxu).unwrap();
    let initial_pets = count_owned_pets(&db, cid).unwrap();

    // 1. Daily hidden loot fatigue curve (catching pets never fatigues)
    let hcfg = &data.pet_realm.hidden_encounter;
    assert_eq!(compute_daily_hidden_yield_bps(hcfg, 0), 10_000);
    assert_eq!(compute_daily_hidden_yield_bps(hcfg, hcfg.full_yield_daily_encounters - 1), 10_000);
    assert_eq!(
        compute_daily_hidden_yield_bps(hcfg, hcfg.full_yield_daily_encounters),
        hcfg.reduced_yield_bps
    );
    assert_eq!(
        compute_daily_hidden_yield_bps(hcfg, hcfg.reduced_yield_daily_encounters),
        hcfg.floor_yield_bps
    );

    // 2. Pre-validation rejects missing capture tool & unknown tool ID without touching DB
    let hero_ref = UnitRef { side: BattleSide::TeamA, slot: 0 };
    let wild_ref = UnitRef { side: BattleSide::TeamB, slot: 5 };
    let bad_tool_cmd = vec![(
        hero_ref,
        TurnCommand::CapturePet {
            target: wild_ref,
            tool_item_def_id: Some("not_a_real_tool".into()),
        },
    )];
    assert_eq!(
        validate_capture_commands_before_submit(&db, &data, cid, 0, &bad_tool_cmd),
        Err(GameErrorCode::InvalidTarget)
    );
    let net_cmd = vec![(
        hero_ref,
        TurnCommand::CapturePet {
            target: wild_ref,
            tool_item_def_id: Some("item_pet_capture_jade_net".into()),
        },
    )];
    assert_eq!(
        validate_capture_commands_before_submit(&db, &data, cid, 0, &net_cmd),
        Err(GameErrorCode::InsufficientCurrency)
    );

    // Grant 2 jade nets -> pre-validation passes, atomic consumption deducts exactly 1 + logs ledger
    db.with_immediate_tx(|tx| {
        tx_grant_items(
            tx,
            &data,
            cid,
            &[ItemGrant::new("item_pet_capture_jade_net", 2)],
            "test_grant_net",
        )
    })
    .unwrap();
    assert_eq!(validate_capture_commands_before_submit(&db, &data, cid, 0, &net_cmd), Ok(()));
    let changed = consume_turn_capture_tools(&db, &data, &[(cid, "item_pet_capture_jade_net".into())]);
    assert_eq!(changed, vec![cid]);
    let rem_nets: u32 = db
        .with_conn(|c| read_stacks_in_conn(c, cid, Some(ContainerKind::Bag)))
        .unwrap()
        .into_iter()
        .filter(|s| s.item_def_id == "item_pet_capture_jade_net")
        .map(|s| s.count.max(0) as u32)
        .sum();
    assert_eq!(rem_nets, 1, "exactly 1 jade net must be deducted");

    // 3. Hidden encounter victory settles captured wild pet with EntityDomainTag::Pet UID + loot
    let mut rng = DeterministicRng::new(0x1122_3344_5566_7788);
    let wild_pet = roll_wild_random_pet(&data, 999_001, &mut rng).unwrap();
    let hidden_req = PetRealmSettlementRequest {
        battle_id: 50001,
        map_id: "L01".into(),
        is_hourly_boss: false,
        spawn_id: None,
        seed: 0xAAAA_BBBB,
        today: 20261213,
        winner: Some(BattleSide::TeamA),
        retreated_side: None,
        team_a_humans: vec![cid],
        effective_captures: vec![(
            cid,
            CapturedBattlePet {
                capturer_unit: hero_ref,
                target_unit: wild_ref,
                turn: 2,
                pet: wild_pet.clone(),
                escrowed_until_victory: false,
                tool_item_def_id: Some("item_pet_capture_rope".into()),
                rate_bps: 7200,
            },
        )],
        forfeited_escrow_count: 0,
    };
    let hidden_out = settle_pet_realm_battle(&db, &data, &hidden_req).unwrap();
    assert_eq!(hidden_out.capture_notices.len(), 1);
    assert_eq!(count_owned_pets(&db, cid).unwrap(), initial_pets + 1);
    let persisted_hidden_uid = match &hidden_out.capture_notices[0].1 {
        ServerMsg::PetCapturedNotice { pet, source, escrowed } => {
            assert_eq!(source, "hidden_encounter");
            assert!(!escrowed);
            assert_ne!(pet.pet_id, 999_001, "must allocate fresh persistent ItemUid");
            assert_eq!(pet.skills, wild_pet.skills);
            assert_eq!(pet.rating_score, wild_pet.rating_score);
            assert_eq!(pet.tradable, wild_pet.grade.is_tradable());
            pet.pet_id
        }
        other => panic!("expected PetCapturedNotice, got {other:?}"),
    };

    // Verify pet_realm_capture_logs & audit_logs recorded cleanly
    let (log_cnt, audit_cnt): (i64, i64) = db
        .with_conn(|c| {
            let l: i64 = c.query_row(
                "SELECT COUNT(1) FROM pet_realm_capture_logs WHERE char_id = ?1 AND pet_id = ?2",
                params![cid as i64, persisted_hidden_uid as i64],
                |r| r.get(0),
            )?;
            let a: i64 = c.query_row(
                "SELECT COUNT(1) FROM audit_logs WHERE action_type = 'pet_realm_capture' AND entity_id = ?1",
                params![persisted_hidden_uid as i64],
                |r| r.get(0),
            )?;
            Ok((l, a))
        })
        .unwrap();
    assert_eq!(log_cnt, 1);
    assert_eq!(audit_cnt, 1);

    // 4. Hourly Bing+ boss victory settles tradable Bing+ summon + full hourly loot
    let boss_pet = roll_guaranteed_bing_plus_pet(&data, 999_002, &mut rng).unwrap();
    assert!(boss_pet.grade >= Grade::Bing);
    let boss_req = PetRealmSettlementRequest {
        battle_id: 50002,
        map_id: "L01".into(),
        is_hourly_boss: true,
        spawn_id: None,
        seed: 0xCCCC_DDDD,
        today: 20261213,
        winner: Some(BattleSide::TeamA),
        retreated_side: None,
        team_a_humans: vec![cid],
        effective_captures: vec![(
            cid,
            CapturedBattlePet {
                capturer_unit: hero_ref,
                target_unit: wild_ref,
                turn: 4,
                pet: boss_pet.clone(),
                escrowed_until_victory: true,
                tool_item_def_id: Some("item_pet_capture_jade_net".into()),
                rate_bps: 6500,
            },
        )],
        forfeited_escrow_count: 0,
    };
    let boss_out = settle_pet_realm_battle(&db, &data, &boss_req).unwrap();
    assert_eq!(count_owned_pets(&db, cid).unwrap(), initial_pets + 2);
    match &boss_out.capture_notices[0].1 {
        ServerMsg::PetCapturedNotice { pet, source, escrowed } => {
            assert_eq!(source, "hourly_boss");
            assert!(!escrowed);
            assert!(pet.grade >= Grade::Bing);
            assert!(pet.tradable, "Bing+ hourly summon must be tradable");
        }
        other => panic!("expected PetCapturedNotice, got {other:?}"),
    }

    // 5. Hourly boss retreat with forfeited escrow creates 0 ghost pets
    let retreat_req = PetRealmSettlementRequest {
        battle_id: 50003,
        map_id: "L01".into(),
        is_hourly_boss: true,
        spawn_id: None,
        seed: 0xEEEE_FFFF,
        today: 20261213,
        winner: Some(BattleSide::TeamB),
        retreated_side: Some(BattleSide::TeamA),
        team_a_humans: vec![cid],
        effective_captures: vec![],
        forfeited_escrow_count: 1,
    };
    let retreat_out = settle_pet_realm_battle(&db, &data, &retreat_req).unwrap();
    assert!(retreat_out.capture_notices.is_empty());
    assert_eq!(count_owned_pets(&db, cid).unwrap(), initial_pets + 2);
    assert!(retreat_out.per_char_summaries[&cid][0].contains("挣脱"));

    // 6. Fill roster to 20/20 -> pre-validation rejects PetRosterFull BEFORE spending any tool
    let current = count_owned_pets(&db, cid).unwrap();
    db.with_immediate_tx(|tx| {
        for _ in current..MAX_PET_LOADOUT_SLOTS {
            let uid = tx.next_item_uid(EntityDomainTag::Pet)?.raw();
            let filler = roll_wild_random_pet(&data, uid, &mut rng).unwrap();
            insert_pet_in_tx(tx, cid, &filler, None, None)?;
        }
        Ok(())
    })
    .unwrap();
    assert_eq!(count_owned_pets(&db, cid).unwrap(), MAX_PET_LOADOUT_SLOTS);
    assert_eq!(
        validate_capture_commands_before_submit(&db, &data, cid, 0, &net_cmd),
        Err(GameErrorCode::PetRosterFull)
    );
}

#[tokio::test]
async fn live_ws_hourly_capture_deducts_tool_blocks_non_capturable_and_forfeits_on_retreat() {
    let gw = RunningGateway::start(GatewayConfig::default())
        .await
        .expect("start gateway");
    let mut ws = WsBinaryClient::connect(gw.local_addr).await.expect("connect");
    ws.send_msg(&ClientMsg::Register {
        username: "bridge_ws_1".into(),
        password: "pw".into(),
    })
    .await
    .unwrap();
    let _ = ws.recv_msg().await.unwrap();
    ws.send_msg(&ClientMsg::CreateChar {
        name: "捕灵道友".into(),
        class_id: ClassId::Lingxu,
    })
    .await
    .unwrap();
    let cid = match ws.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(c) => c.char_id,
        other => panic!("expected CharSnapshot, got {other:?}"),
    };
    let pets_before = count_owned_pets(&gw.state.db, cid).unwrap();

    // Grant 2 jade nets into bag
    gw.state
        .db
        .with_immediate_tx(|tx| {
            tx_grant_items(
                tx,
                &gw.state.data,
                cid,
                &[ItemGrant::new("item_pet_capture_jade_net", 2)],
                "ws_test_grant_net",
            )
        })
        .unwrap();

    // Enter L01, walk to hourly Bing+ spawn, and engage
    ws.send_msg(&ClientMsg::EnterMap { map_id: "L01".into() }).await.unwrap();
    let _ = recv_until(&mut ws, |m| matches!(m, ServerMsg::MapEntered { .. })).await;
    let spawn = match recv_until(&mut ws, |m| matches!(m, ServerMsg::PetRealmStatus { .. })).await {
        ServerMsg::PetRealmStatus { active_spawns, .. } => active_spawns[0].clone(),
        _ => unreachable!(),
    };
    ws.send_msg(&ClientMsg::MoveTo {
        x: spawn.pos_x,
        y: spawn.pos_y,
    })
    .await
    .unwrap();
    let _ = recv_until(&mut ws, |m| matches!(m, ServerMsg::AoiSync { .. })).await;
    ws.send_msg(&ClientMsg::EngagePetRealmSpawn {
        spawn_id: spawn.spawn_id,
    })
    .await
    .unwrap();
    let battle = match recv_until(&mut ws, |m| matches!(m, ServerMsg::BattleStart(_))).await {
        ServerMsg::BattleStart(s) => s,
        _ => unreachable!(),
    };

    // 1. Attempting CapturePet on non-capturable guardian NPC (slot 0) rejected with TargetNotCapturable & 0 net spent
    ws.send_msg(&ClientMsg::SubmitTurnCommand {
        battle_id: battle.battle_id,
        turn: 1,
        char_cmd: TurnCommand::CapturePet {
            target: UnitRef { side: BattleSide::TeamB, slot: 0 },
            tool_item_def_id: Some("item_pet_capture_jade_net".into()),
        },
        pet_cmd: None,
    })
    .await
    .unwrap();
    let rej = recv_until(&mut ws, |m| matches!(m, ServerMsg::Error { .. })).await;
    assert!(matches!(
        rej,
        ServerMsg::Error {
            code: GameErrorCode::TargetNotCapturable,
            ..
        }
    ));

    // 2. Valid CapturePet on hourly Bing+ wild summon (slot 5) executes turn & atomically deducts 1 jade net
    ws.send_msg(&ClientMsg::SubmitTurnCommand {
        battle_id: battle.battle_id,
        turn: 1,
        char_cmd: TurnCommand::CapturePet {
            target: UnitRef { side: BattleSide::TeamB, slot: 5 },
            tool_item_def_id: Some("item_pet_capture_jade_net".into()),
        },
        pet_cmd: None,
    })
    .await
    .unwrap();
    let (next_turn, still_active) = match recv_until(&mut ws, |m| {
        matches!(m, ServerMsg::TurnResolution { .. })
    })
    .await
    {
        ServerMsg::TurnResolution { turn, snapshot, .. } => {
            let team_a_alive = snapshot
                .units
                .iter()
                .any(|u| u.unit_ref.side == BattleSide::TeamA && u.alive);
            (turn + 1, team_a_alive)
        }
        _ => unreachable!(),
    };
    let nets_after_turn1: u32 = gw
        .state
        .db
        .with_conn(|c| read_stacks_in_conn(c, cid, Some(ContainerKind::Bag)))
        .unwrap()
        .into_iter()
        .filter(|s| s.item_def_id == "item_pet_capture_jade_net")
        .map(|s| s.count.max(0) as u32)
        .sum();
    assert_eq!(nets_after_turn1, 1, "1 jade net must be atomically consumed after turn 1 capture");

    // 3. If hero survived turn 1, retreat on turn 2; either way BattleEnd arrives with 0 ghost pets!
    if still_active {
        ws.send_msg(&ClientMsg::SubmitTurnCommand {
            battle_id: battle.battle_id,
            turn: next_turn,
            char_cmd: TurnCommand::Retreat,
            pet_cmd: None,
        })
        .await
        .unwrap();
    }
    let _ = recv_until(&mut ws, |m| matches!(m, ServerMsg::BattleEnd { .. })).await;
    assert_eq!(
        count_owned_pets(&gw.state.db, cid).unwrap(),
        pets_before,
        "retreating from hourly Bing+ boss must never persist escrowed pet"
    );

    gw.shutdown();
}
