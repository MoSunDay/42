//! End-to-end authoritative integration suite for `L01` (万灵栖境) Pet Progression Realm:
//! 1. Safe-zone 0-trigger + L01 walking hidden encounter + capture rope + victory persistence & loot
//! 2. Hourly Bing+ spawn Turso MVCC restart idempotency + 20-client concurrent Engage lock
//! 3. Hourly Bing+ anti-cheese escrow: retreat forfeits & reopens spawn; victory claims Bing+ & closes wave
//! 4. Full 20-pet roster protection (`PetRosterFull`) with zero capture-tool loss

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use game_core::{roll_wild_random_pet, DeterministicRng, MAX_PET_LOADOUT_SLOTS};
use game_data::{ClassId, GameData, GemKind, Grade};
use game_server::auth::AuthCharService;
use game_server::daily::grant_gems_in_tx;
use game_server::db::{Database, DbJournalMode, EntityDomainTag, ItemUid};
use game_server::inventory::{read_stacks_in_conn, tx_grant_items, ContainerKind, ItemGrant};
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use game_server::pet_realm::battle_bridge::count_owned_pets;
use game_server::pet_service::insert_pet_in_tx;
use shared_proto::{
    BattleContext, BattleSide, BattleSnapshot, ClientMsg, GameErrorCode, PartyCommand,
    PartyGoalTag, PetRealmSpawnView, ServerMsg, TurnCommand, UnitRef,
};
use tokio::sync::Barrier;
use tokio::time::timeout;

fn temp_mvcc_db(tag: &str) -> (PathBuf, PathBuf) {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("pet_realm_e2e_{tag}_{}_{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    (dir.clone(), dir.join("e2e.sqlite"))
}

async fn recv_until<F: Fn(&ServerMsg) -> bool>(ws: &mut WsBinaryClient, pred: F) -> ServerMsg {
    timeout(Duration::from_secs(6), async {
        loop {
            let msg = ws.recv_msg().await.expect("ws recv");
            if pred(&msg) { return msg; }
        }
    }).await.expect("timed out waiting for ServerMsg")
}

async fn spawn_char_on_l01(
    addr: std::net::SocketAddr,
    user: &str,
    name: &str,
    class_id: ClassId,
) -> (WsBinaryClient, u64, Vec<PetRealmSpawnView>) {
    let mut ws = WsBinaryClient::connect(addr).await.expect("connect");
    ws.send_msg(&ClientMsg::Register { username: user.into(), password: "pw".into() }).await.unwrap();
    let _ = ws.recv_msg().await.unwrap();
    ws.send_msg(&ClientMsg::CreateChar { name: name.into(), class_id }).await.unwrap();
    let cid = match recv_until(&mut ws, |m| matches!(m, ServerMsg::CharSnapshot(_))).await {
        ServerMsg::CharSnapshot(c) => c.char_id,
        _ => unreachable!(),
    };
    ws.send_msg(&ClientMsg::EnterMap { map_id: "L01".into() }).await.unwrap();
    let _ = recv_until(&mut ws, |m| matches!(m, ServerMsg::MapEntered { .. })).await;
    let spawns = match recv_until(&mut ws, |m| matches!(m, ServerMsg::PetRealmStatus { .. })).await {
        ServerMsg::PetRealmStatus { active_spawns, .. } => active_spawns,
        _ => unreachable!(),
    };
    (ws, cid, spawns)
}

fn equip_jia_six_slot(db: &Database, data: &GameData, cid: u64) {
    const SET: [(&str, GemKind); 6] = [
        ("eq_weapon_qingfeng_sword", GemKind::Chiyang),
        ("eq_helmet_qingyun_crown", GemKind::Xuantie),
        ("eq_armor_qingyun_robe", GemKind::Xuantie),
        ("eq_belt_qingyun_sash", GemKind::Changsheng),
        ("eq_boots_qingyun_cloud", GemKind::Liufeng),
        ("eq_neck_qingyun_ribbon", GemKind::Biyu),
    ];
    let uids: Vec<(u64, GemKind)> = db
        .with_immediate_tx(|tx| {
            let grants: Vec<ItemGrant> = SET.iter().map(|(id, _)| ItemGrant::new(*id, 1).with_grade(Grade::Jia)).collect();
            let minted = tx_grant_items(tx, data, cid, &grants, "e2e_equip_jia")?;
            let mut out = Vec::new();
            for (r, &(_, gk)) in minted.into_iter().zip(SET.iter()) {
                if let Some(uid) = r.item_uid {
                    tx.execute(
                        "UPDATE items_equipment SET location = 'equipped', potential_active = 1, burn_active = 1 WHERE item_id = ?1",
                        [uid as i64],
                    )?;
                    for lv in 1..=6u8 {
                        grant_gems_in_tx(tx, data, cid, gk, lv, 1)?;
                    }
                    out.push((uid, gk));
                }
            }
            Ok(out)
        })
        .expect("equip Jia 6-slot set");
    for (uid, gk) in uids {
        for lv in 1..=6u8 {
            let _ = AuthCharService::socket_gem_and_sync(db, data, cid, uid, gk, lv);
        }
    }
}

fn bag_qty(db: &Database, cid: u64, item_def_id: &str) -> u32 {
    db.with_conn(|c| read_stacks_in_conn(c, cid, Some(ContainerKind::Bag)))
        .unwrap()
        .into_iter()
        .filter(|s| s.item_def_id == item_def_id)
        .map(|s| s.count.max(0) as u32)
        .sum()
}

async fn await_turn_or_end(
    ws: &mut WsBinaryClient,
    expected_source: &str,
) -> (Option<BattleSnapshot>, Option<shared_proto::PetSnapshot>, Option<Option<BattleSide>>) {
    timeout(Duration::from_secs(6), async {
        let mut cap_pet = None;
        loop {
            match ws.recv_msg().await.unwrap() {
                ServerMsg::TurnResolution { snapshot, .. } => {
                    let b_alive = snapshot.units.iter().any(|u| u.unit_ref.side == BattleSide::TeamB && u.alive);
                    let a_alive = snapshot.units.iter().any(|u| u.unit_ref.side == BattleSide::TeamA && u.alive);
                    if b_alive && a_alive { return (Some(snapshot), cap_pet, None); }
                }
                ServerMsg::PetCapturedNotice { pet, source, escrowed } if !escrowed => {
                    assert_eq!(source, expected_source);
                    cap_pet = Some(pet);
                }
                ServerMsg::BattleEnd { winner, .. } => return (None, cap_pet, Some(winner)),
                ServerMsg::Error { code, message } => panic!("unexpected battle error {code:?}: {message}"),
                _ => {}
            }
        }
    }).await.expect("timed out in await_turn_or_end")
}

async fn walk_for_hidden_battle(ws: &mut WsBinaryClient, route: &[(u16, u16)]) -> BattleSnapshot {
    for step in 0..35usize {
        let (x, y) = route[step % route.len()];
        ws.send_msg(&ClientMsg::MoveTo { x, y }).await.unwrap();
        let mut saw_aoi = false;
        while !saw_aoi {
            match ws.recv_msg().await.expect("ws recv") {
                ServerMsg::AoiSync { .. } => saw_aoi = true,
                ServerMsg::BattleStart(snap) => return snap,
                _ => {}
            }
        }
        while let Ok(Ok(extra)) = timeout(Duration::from_millis(40), ws.recv_msg()).await {
            if let ServerMsg::BattleStart(snap) = extra {
                return snap;
            }
        }
    }
    panic!("walking in L01 capture zone did not trigger BattleStart");
}

#[tokio::test]
async fn e2e_hidden_walk_capture_rope_victory_persists_domain_uid_and_loot() {
    let gw = RunningGateway::start(GatewayConfig { enforce_map_walkable: true, rate_limit_burst: 500.0, rate_limit_per_sec: 500.0, ..GatewayConfig::default() }).await.unwrap();
    let (mut ws, cid, _) = spawn_char_on_l01(gw.local_addr, "e2e_hid_1", "捕灵侠", ClassId::Tianjian).await;
    equip_jia_six_slot(&gw.state.db, &gw.state.data, cid);
    gw.state.db.with_immediate_tx(|tx| {
        tx_grant_items(
            tx, &gw.state.data, cid,
            &[ItemGrant::bound("item_pet_lure_incense", 1), ItemGrant::bound("item_pet_capture_rope", 40)],
            "e2e_hidden_supplies",
        )
    }).unwrap();
    let pets_before = count_owned_pets(&gw.state.db, cid).unwrap();

    // 1. Safe plaza 30 steps -> 0 battles
    for i in 0..30u16 {
        let x = if i % 2 == 0 { 25 } else { 26 };
        ws.send_msg(&ClientMsg::MoveTo { x, y: 36 }).await.unwrap();
        let _ = recv_until(&mut ws, |m| matches!(m, ServerMsg::AoiSync { .. })).await;
    }
    assert_eq!(gw.state.pet_realm.current_steps(cid), 0);

    // 2. Activate lure incense and walk capture zone until a wild catchable summon appears
    ws.send_msg(&ClientMsg::UsePetLureIncense).await.unwrap();
    let _ = recv_until(&mut ws, |m| matches!(m, ServerMsg::PetRealmStatus { .. })).await;

    let route = [(13u16, 12u16), (14, 12), (15, 12), (16, 12), (15, 12), (14, 12)];
    let mut captured_notice = None;
    let mut attempts_made = 0u32;

    'encounters: for _ in 0..12 {
        let mut snap = walk_for_hidden_battle(&mut ws, &route).await;
        assert_eq!(
            snap.context,
            BattleContext::PetRealm { map_id: "L01".into(), is_hourly_boss: false, spawn_id: None }
        );
        let has_wild = snap.units.iter().any(|u| u.unit_ref.side == BattleSide::TeamB && u.wild_capture_meta().is_some());
        if !has_wild {
            ws.send_msg(&ClientMsg::SubmitTurnCommand {
                battle_id: snap.battle_id, turn: 1, char_cmd: TurnCommand::Retreat, pet_cmd: None,
            }).await.unwrap();
            let _ = recv_until(&mut ws, |m| matches!(m, ServerMsg::BattleEnd { .. })).await;
            continue;
        }

        // Capture the wild summon with item_pet_capture_rope, then clear mobs for victory!
        for _turn_guard in 0..25 {
            let wild_target = snap.units.iter().find(|u| u.alive && u.unit_ref.side == BattleSide::TeamB && u.wild_capture_meta().is_some());
            let mob_target = snap.units.iter().find(|u| u.alive && u.unit_ref.side == BattleSide::TeamB && u.wild_capture_meta().is_none());
            let (char_cmd, pet_cmd) = if let Some(w) = wild_target {
                attempts_made += 1;
                let pcmd = if w.hp * 2 > w.max_hp {
                    TurnCommand::BasicAttack { target: w.unit_ref }
                } else {
                    TurnCommand::Defend
                };
                (TurnCommand::CapturePet { target: w.unit_ref, tool_item_def_id: Some("item_pet_capture_rope".into()) }, Some(pcmd))
            } else if let Some(m) = mob_target {
                let atk = TurnCommand::BasicAttack { target: m.unit_ref };
                (atk.clone(), Some(atk))
            } else {
                (TurnCommand::Defend, None)
            };
            ws.send_msg(&ClientMsg::SubmitTurnCommand {
                battle_id: snap.battle_id, turn: snap.turn, char_cmd, pet_cmd,
            }).await.unwrap();

            let (next_snap, cap, end_winner) = await_turn_or_end(&mut ws, "hidden_encounter").await;
            if let Some(p) = cap { captured_notice = Some(p); }
            if let Some(w) = end_winner {
                assert_eq!(w, Some(BattleSide::TeamA));
                if captured_notice.is_some() { break 'encounters; }
                break;
            }
            snap = next_snap.unwrap();
        }
    }

    let pet = captured_notice.expect("must capture a random wild summon in L01 hidden encounter");
    assert_eq!(ItemUid::domain(pet.pet_id), Some(EntityDomainTag::Pet));
    assert!(ItemUid::is_js_safe(pet.pet_id));
    assert_eq!(count_owned_pets(&gw.state.db, cid).unwrap(), pets_before + 1);
    let spent_in_ledger: i64 = gw.state.db.with_conn(|c| {
        Ok(c.query_row(
            "SELECT COALESCE(SUM(-delta), 0) FROM item_ledger_logs
             WHERE char_id = ?1 AND item_def_id = 'item_pet_capture_rope' AND reason = 'pet_realm_capture_attempt'",
            [cid as i64],
            |r| r.get(0),
        )?)
    }).unwrap();
    assert!(attempts_made >= 1 && spent_in_ledger >= 1 && spent_in_ledger <= i64::from(attempts_made));
    // Verify hidden loot table dropped progression supplies (elixir_pet_wash / pet books)
    assert!(bag_qty(&gw.state.db, cid, "elixir_pet_wash") >= 1);
    gw.shutdown();
}

#[tokio::test]
async fn e2e_hourly_restart_concurrency_escrow_forfeit_victory_and_full_roster_protection() {
    let (dir, db_path) = temp_mvcc_db("full_cycle");
    let cfg = || GatewayConfig { db_path: Some(db_path.clone()), db_journal_mode: DbJournalMode::Mvcc, rate_limit_burst: 500.0, rate_limit_per_sec: 500.0, ..GatewayConfig::default() };

    // 1. Restart idempotency across 2 boots -> strictly 1 Bing+ wave
    let gw0 = RunningGateway::start(cfg()).await.unwrap();
    let first_id = gw0.state.pet_realm.hourly().active_views(&gw0.state.data, game_server::net::gateway::shield::now_unix_ms())[0].spawn_id;
    gw0.shutdown();

    let gw = RunningGateway::start(cfg()).await.unwrap();
    let active = gw.state.pet_realm.hourly().active_views(&gw.state.data, game_server::net::gateway::shield::now_unix_ms());
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].spawn_id, first_id);
    let target = active[0].clone();
    assert!(target.grade >= Grade::Bing);

    // 2. 20 concurrent clients race EngagePetRealmSpawn -> strictly 1 winner, 19 rejected
    let barrier = Arc::new(Barrier::new(20));
    let handles: Vec<_> = (0..20usize).map(|idx| {
        let (addr, b, sid, sx, sy) = (gw.local_addr, Arc::clone(&barrier), target.spawn_id, target.pos_x, target.pos_y);
        tokio::spawn(async move {
            let (mut ws, cid, _) = spawn_char_on_l01(addr, &format!("e2e_c_{idx}"), &format!("争锋{idx}"), ClassId::Tianjian).await;
            ws.send_msg(&ClientMsg::MoveTo { x: sx, y: sy }).await.unwrap();
            let _ = recv_until(&mut ws, |m| matches!(m, ServerMsg::AoiSync { .. })).await;
            b.wait().await;
            ws.send_msg(&ClientMsg::EngagePetRealmSpawn { spawn_id: sid }).await.unwrap();
            let resp = recv_until(&mut ws, |m| matches!(m, ServerMsg::BattleStart(_) | ServerMsg::Error { .. })).await;
            (ws, cid, resp)
        })
    }).collect();
    let mut winner = None;
    let mut rejected = 0usize;
    for h in handles {
        let (ws, cid, resp) = h.await.unwrap();
        match resp {
            ServerMsg::BattleStart(snap) => winner = Some((ws, cid, snap)),
            ServerMsg::Error { code: GameErrorCode::PetRealmSpawnUnavailable, .. } => rejected += 1,
            other => panic!("unexpected engage response: {other:?}"),
        }
    }
    assert_eq!(rejected, 19);
    let (mut w_ws, w_cid, w_snap) = winner.expect("1 winner");
    let w_pets_before = count_owned_pets(&gw.state.db, w_cid).unwrap();

    // 3. Anti-cheese escrow: winner retreats -> 0 pets added & spawn reopens Available
    w_ws.send_msg(&ClientMsg::SubmitTurnCommand {
        battle_id: w_snap.battle_id, turn: 1, char_cmd: TurnCommand::Retreat, pet_cmd: None,
    }).await.unwrap();
    let _ = recv_until(&mut w_ws, |m| matches!(m, ServerMsg::BattleEnd { .. })).await;
    assert_eq!(count_owned_pets(&gw.state.db, w_cid).unwrap(), w_pets_before);

    // 4. Full 20-pet roster protection: 20/20 character rejected with PetRosterFull & 0 jade net loss
    let (mut full_ws, full_cid, _) = spawn_char_on_l01(gw.local_addr, "e2e_full20", "满栏客", ClassId::Lingxu).await;
    let mut rng = DeterministicRng::new(0x7788_99AA);
    let cur = count_owned_pets(&gw.state.db, full_cid).unwrap();
    gw.state.db.with_immediate_tx(|tx| {
        tx_grant_items(tx, &gw.state.data, full_cid, &[ItemGrant::new("item_pet_capture_jade_net", 3)], "e2e_full_nets")?;
        for _ in cur..MAX_PET_LOADOUT_SLOTS {
            let uid = tx.next_item_uid(EntityDomainTag::Pet)?.raw();
            let filler = roll_wild_random_pet(&gw.state.data, uid, &mut rng).unwrap();
            insert_pet_in_tx(tx, full_cid, &filler, None, None)?;
        }
        Ok(())
    }).unwrap();
    full_ws.send_msg(&ClientMsg::MoveTo { x: target.pos_x, y: target.pos_y }).await.unwrap();
    let _ = recv_until(&mut full_ws, |m| matches!(m, ServerMsg::AoiSync { .. })).await;
    full_ws.send_msg(&ClientMsg::EngagePetRealmSpawn { spawn_id: target.spawn_id }).await.unwrap();
    let full_battle = match recv_until(&mut full_ws, |m| matches!(m, ServerMsg::BattleStart(_))).await {
        ServerMsg::BattleStart(s) => s,
        _ => unreachable!(),
    };
    full_ws.send_msg(&ClientMsg::SubmitTurnCommand {
        battle_id: full_battle.battle_id, turn: 1,
        char_cmd: TurnCommand::CapturePet {
            target: UnitRef { side: BattleSide::TeamB, slot: 5 },
            tool_item_def_id: Some("item_pet_capture_jade_net".into()),
        },
        pet_cmd: None,
    }).await.unwrap();
    let full_err = recv_until(&mut full_ws, |m| matches!(m, ServerMsg::Error { .. })).await;
    assert!(matches!(full_err, ServerMsg::Error { code: GameErrorCode::PetRosterFull, .. }));
    assert_eq!(bag_qty(&gw.state.db, full_cid, "item_pet_capture_jade_net"), 3, "zero tool loss on PetRosterFull");
    full_ws.send_msg(&ClientMsg::SubmitTurnCommand {
        battle_id: full_battle.battle_id, turn: 1, char_cmd: TurnCommand::Retreat, pet_cmd: None,
    }).await.unwrap();
    let _ = recv_until(&mut full_ws, |m| matches!(m, ServerMsg::BattleEnd { .. })).await;

    // 5. Geared 2-player party engages, captures Bing+ into escrow, defeats all guardians -> Bing+ claimed + loot + wave closed!
    let (mut lead_ws, lead_cid, _) = spawn_char_on_l01(gw.local_addr, "e2e_v_lead", "破渊队长", ClassId::Tianjian).await;
    let (mut mate_ws, mate_cid, _) = spawn_char_on_l01(gw.local_addr, "e2e_v_mate", "济灵队友", ClassId::Jishi).await;
    equip_jia_six_slot(&gw.state.db, &gw.state.data, lead_cid);
    equip_jia_six_slot(&gw.state.db, &gw.state.data, mate_cid);
    gw.state.db.with_immediate_tx(|tx| {
        tx_grant_items(tx, &gw.state.data, lead_cid, &[ItemGrant::new("item_pet_capture_jade_net", 25)], "e2e_boss_nets")
    }).unwrap();
    let lead_pets_before = count_owned_pets(&gw.state.db, lead_cid).unwrap();

    lead_ws.send_msg(&ClientMsg::Party(PartyCommand::Create { goal_tag: PartyGoalTag::FreeRoam, auto_approve: true })).await.unwrap();
    let pid = match recv_until(&mut lead_ws, |m| matches!(m, ServerMsg::PartySnapshot(Some(_)))).await {
        ServerMsg::PartySnapshot(Some(p)) => p.party_id,
        _ => unreachable!(),
    };
    lead_ws.send_msg(&ClientMsg::Party(PartyCommand::Invite { target_char_id: mate_cid })).await.unwrap();
    let _ = recv_until(&mut mate_ws, |m| matches!(m, ServerMsg::PartyInviteReceived { .. })).await;
    mate_ws.send_msg(&ClientMsg::Party(PartyCommand::RespondInvite { party_id: pid, accept: true })).await.unwrap();
    let _ = recv_until(&mut mate_ws, |m| matches!(m, ServerMsg::PartySnapshot(Some(_)))).await;

    lead_ws.send_msg(&ClientMsg::MoveTo { x: target.pos_x, y: target.pos_y }).await.unwrap();
    let _ = recv_until(&mut lead_ws, |m| matches!(m, ServerMsg::AoiSync { .. })).await;
    lead_ws.send_msg(&ClientMsg::EngagePetRealmSpawn { spawn_id: target.spawn_id }).await.unwrap();
    let mut bsnap = match recv_until(&mut lead_ws, |m| matches!(m, ServerMsg::BattleStart(_))).await {
        ServerMsg::BattleStart(s) => s,
        _ => unreachable!(),
    };
    let _ = recv_until(&mut mate_ws, |m| matches!(m, ServerMsg::BattleStart(_))).await;

    let mut saw_final_bing_plus = None;
    for _ in 0..40 {
        let wild = bsnap.units.iter().find(|u| u.alive && u.unit_ref.side == BattleSide::TeamB && u.wild_capture_meta().is_some());
        let mut guards: Vec<_> = bsnap.units.iter().filter(|u| u.alive && u.unit_ref.side == BattleSide::TeamB && u.wild_capture_meta().is_none()).collect();
        guards.sort_by_key(|g| (g.class_id != Some(ClassId::Jishi), g.hp));
        let lead_u = bsnap.units.iter().find(|u| u.unit_ref == UnitRef { side: BattleSide::TeamA, slot: 0 });
        let mate_u = bsnap.units.iter().find(|u| u.unit_ref == UnitRef { side: BattleSide::TeamA, slot: 1 });
        let hurt_ally = bsnap.units.iter().find(|u| u.alive && u.unit_ref.side == BattleSide::TeamA && u.hp * 4 < u.max_hp * 3);
        let dead_ally = bsnap.units.iter().find(|u| !u.alive && !u.is_pet && u.unit_ref.side == BattleSide::TeamA);
        let mate_mp = mate_u.map_or(0, |u| u.mp);
        let mate_support = if let Some(da) = dead_ally.filter(|_| mate_mp >= 140) {
            Some(TurnCommand::UseSkill { skill_id: "jishi_revive_dew".into(), target: da.unit_ref })
        } else if let Some(ha) = hurt_ally.filter(|_| mate_mp >= 115) {
            Some(TurnCommand::UseSkill { skill_id: "jishi_spring_rain".into(), target: ha.unit_ref })
        } else {
            None
        };
        let (lead_cmd, mate_cmd, pcmd) = if let Some(w) = wild {
            let mcmd = mate_support.unwrap_or_else(|| {
                if guards.len() > 1 {
                    TurnCommand::BasicAttack { target: guards[0].unit_ref }
                } else {
                    TurnCommand::Defend
                }
            });
            (TurnCommand::CapturePet { target: w.unit_ref, tool_item_def_id: Some("item_pet_capture_jade_net".into()) }, mcmd, Some(TurnCommand::Defend))
        } else if let Some(g) = guards.first() {
            let can_triple = lead_u.is_some_and(|u| u.mp >= 120) && bsnap.turn % 2 == 1;
            let lcmd = if can_triple {
                TurnCommand::UseSkill { skill_id: "tianjian_triple_slash".into(), target: g.unit_ref }
            } else {
                TurnCommand::BasicAttack { target: g.unit_ref }
            };
            let mcmd = mate_support.unwrap_or_else(|| TurnCommand::BasicAttack { target: g.unit_ref });
            (lcmd, mcmd, Some(TurnCommand::BasicAttack { target: g.unit_ref }))
        } else {
            (TurnCommand::Defend, TurnCommand::Defend, Some(TurnCommand::Defend))
        };
        lead_ws.send_msg(&ClientMsg::SubmitTurnCommand { battle_id: bsnap.battle_id, turn: bsnap.turn, char_cmd: lead_cmd, pet_cmd: pcmd.clone() }).await.unwrap();
        mate_ws.send_msg(&ClientMsg::SubmitTurnCommand { battle_id: bsnap.battle_id, turn: bsnap.turn, char_cmd: mate_cmd, pet_cmd: pcmd }).await.unwrap();

        let (next_snap, cap, end_winner) = await_turn_or_end(&mut lead_ws, "hourly_boss").await;
        if let Some(p) = cap { saw_final_bing_plus = Some(p); }
        if let Some(w) = end_winner {
            assert_eq!(w, Some(BattleSide::TeamA), "geared party must defeat hourly guardians");
            break;
        }
        bsnap = next_snap.unwrap();
    }

    let claimed = saw_final_bing_plus.expect("victory must claim escrowed hourly Bing+ summon");
    assert!(claimed.grade >= Grade::Bing && claimed.tradable);
    assert_eq!(ItemUid::domain(claimed.pet_id), Some(EntityDomainTag::Pet));
    assert_eq!(count_owned_pets(&gw.state.db, lead_cid).unwrap(), lead_pets_before + 1);
    assert!(bag_qty(&gw.state.db, lead_cid, "elixir_pet_upgrade") >= 1);
    let db_state: String = gw.state.db.with_conn(|c| {
        Ok(c.query_row("SELECT state FROM pet_realm_spawns WHERE spawn_id = ?1", [target.spawn_id as i64], |r| r.get(0))?)
    }).unwrap();
    assert_eq!(db_state, "captured");
    assert!(gw.state.pet_realm.hourly().active_views(&gw.state.data, game_server::net::gateway::shield::now_unix_ms()).is_empty());

    gw.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}
