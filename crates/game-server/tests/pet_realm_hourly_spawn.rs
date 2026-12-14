//! Integration tests for `L01` hourly guaranteed Bing+ visible spawns (明雷):
//! - Crash/restart recovery with strictly 1 wave per hour bucket (zero double-spawn)
//! - 20-client same-millisecond concurrent `EngagePetRealmSpawn` single-winner lock + retreat rollback
//! - Admin `POST /admin/pet-realm/spawn` auth & `PetRealmSpawnUpdate` + `AgentAlert` broadcast

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use game_data::{ClassId, Grade};
use game_server::db::{Database, DbJournalMode};
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use shared_proto::{
    AgentEventKind, BattleContext, BattleSide, ClientMsg, GameErrorCode, PetRealmSpawnState,
    PetRealmSpawnView, ServerMsg, TurnCommand,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::Barrier;
use tokio::time::timeout;

fn unique_temp_db(tag: &str) -> (PathBuf, PathBuf) {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "xianpetrealm_hourly_{tag}_{}_{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("hourly.sqlite");
    (dir, path)
}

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

async fn spawn_on_l01(
    addr: std::net::SocketAddr,
    user: &str,
    name: &str,
    class_id: ClassId,
) -> (WsBinaryClient, u64, Vec<PetRealmSpawnView>) {
    let mut ws = WsBinaryClient::connect(addr).await.expect("connect");
    ws.send_msg(&ClientMsg::Register {
        username: user.into(),
        password: "pw".into(),
    })
    .await
    .unwrap();
    let _ = ws.recv_msg().await.unwrap();
    ws.send_msg(&ClientMsg::CreateChar {
        name: name.into(),
        class_id,
    })
    .await
    .unwrap();
    let cid = match ws.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(c) => c.char_id,
        other => panic!("expected CharSnapshot, got {other:?}"),
    };
    ws.send_msg(&ClientMsg::EnterMap {
        map_id: "L01".into(),
    })
    .await
    .unwrap();
    let _ = recv_until(&mut ws, |m| matches!(m, ServerMsg::MapEntered { .. })).await;
    let spawns = match recv_until(&mut ws, |m| matches!(m, ServerMsg::PetRealmStatus { .. })).await {
        ServerMsg::PetRealmStatus { active_spawns, .. } => active_spawns,
        _ => unreachable!(),
    };
    (ws, cid, spawns)
}

async fn http_post(
    addr: std::net::SocketAddr,
    path: &str,
    admin_token: Option<&str>,
) -> (String, String) {
    let mut stream = TcpStream::connect(addr).await.expect("tcp connect");
    let mut req = format!(
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 0\r\nConnection: close\r\n"
    );
    if let Some(tok) = admin_token {
        req.push_str(&format!("X-Admin-Token: {tok}\r\n"));
    }
    req.push_str("\r\n");
    stream.write_all(req.as_bytes()).await.unwrap();
    let mut buf = Vec::new();
    stream.read_to_end(&mut buf).await.unwrap();
    let raw = String::from_utf8_lossy(&buf).into_owned();
    let (head, body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    let status = head.lines().next().unwrap_or("").to_string();
    (status, body.to_string())
}

#[tokio::test]
async fn restart_recovery_guarantees_single_bing_plus_wave_per_hour_and_heals_orphaned_engage() {
    let (dir, db_path) = unique_temp_db("restart");
    let cfg = || GatewayConfig {
        db_path: Some(db_path.clone()),
        db_journal_mode: DbJournalMode::Mvcc,
        ..GatewayConfig::default()
    };

    // 1. First boot spawns strictly 1 Bing+ wave
    let gw1 = RunningGateway::start(cfg()).await.expect("boot #1");
    let spawns1 = gw1.state.pet_realm.hourly().active_views(&gw1.state.data, u64::MAX / 4);
    let now_spawns1 = gw1.state.pet_realm.hourly().active_views(
        &gw1.state.data,
        game_server::net::gateway::shield::now_unix_ms(),
    );
    assert_eq!(now_spawns1.len(), 1, "boot #1 must spawn strictly 1 wave");
    assert!(spawns1.is_empty());
    let first = now_spawns1[0].clone();
    assert!(first.grade >= Grade::Bing);
    assert!(first.rating_score >= 120);
    assert_eq!(first.state, PetRealmSpawnState::Available);
    gw1.shutdown();

    // 2. Second & third boots within the same hour MUST NOT double-spawn
    for _ in 0..2 {
        let gw = RunningGateway::start(cfg()).await.expect("reboot");
        let active = gw.state.pet_realm.hourly().active_views(
            &gw.state.data,
            game_server::net::gateway::shield::now_unix_ms(),
        );
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].spawn_id, first.spawn_id);
        let total_rows: i64 = gw
            .state
            .db
            .with_conn(|c| Ok(c.query_row("SELECT COUNT(1) FROM pet_realm_spawns", [], |r| r.get(0))?))
            .unwrap();
        assert_eq!(total_rows, 1, "same hour reboots must never double-spawn");
        gw.shutdown();
    }

    // 3. Simulate crash while wave was 'engaged' -> reboot heals it back to 'available'
    {
        let db = Database::open_with_mode(&db_path, DbJournalMode::Mvcc).unwrap();
        db.with_immediate_tx(|tx| {
            tx.execute(
                "UPDATE pet_realm_spawns SET state = 'engaged' WHERE spawn_id = ?1",
                [first.spawn_id as i64],
            )?;
            Ok(())
        })
        .unwrap();
    }
    let gw_healed = RunningGateway::start(cfg()).await.expect("healed reboot");
    let healed = gw_healed.state.pet_realm.hourly().active_views(
        &gw_healed.state.data,
        game_server::net::gateway::shield::now_unix_ms(),
    );
    assert_eq!(healed.len(), 1);
    assert_eq!(healed[0].spawn_id, first.spawn_id);
    assert_eq!(healed[0].state, PetRealmSpawnState::Available);
    gw_healed.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn twenty_clients_concurrent_engage_awards_single_winner_and_retreat_reopens_spawn() {
    let gw = RunningGateway::start(GatewayConfig::default())
        .await
        .expect("start gateway");

    // Probe initial hourly spawn coordinates
    let (mut scout, _, spawns) = spawn_on_l01(gw.local_addr, "hr_scout", "探路客", ClassId::Lingxu).await;
    assert_eq!(spawns.len(), 1);
    let target = spawns[0].clone();
    assert!(target.grade >= Grade::Bing);

    // Distance redline: scout is at entrance (28,36), far from non-adjacent anchors if dist > 6
    if (28u16).abs_diff(target.pos_x).max((36u16).abs_diff(target.pos_y)) > 6 {
        scout
            .send_msg(&ClientMsg::EngagePetRealmSpawn {
                spawn_id: target.spawn_id,
            })
            .await
            .unwrap();
        let far_err = recv_until(&mut scout, |m| matches!(m, ServerMsg::Error { .. })).await;
        assert!(matches!(
            far_err,
            ServerMsg::Error {
                code: GameErrorCode::InvalidTarget,
                ..
            }
        ));
    }

    // Spawn 20 challengers on L01 positioned at the spawn anchor and fire concurrently via Barrier
    let barrier = Arc::new(Barrier::new(20));
    let mut handles = Vec::with_capacity(20);
    for idx in 0..20usize {
        let addr = gw.local_addr;
        let b = Arc::clone(&barrier);
        let sid = target.spawn_id;
        let (sx, sy) = (target.pos_x, target.pos_y);
        handles.push(tokio::spawn(async move {
            let (mut ws, _cid, _) = spawn_on_l01(
                addr,
                &format!("hr_rush_{idx}"),
                &format!("争锋客{idx}"),
                ClassId::Tianjian,
            )
            .await;
            ws.send_msg(&ClientMsg::MoveTo { x: sx, y: sy }).await.unwrap();
            let _ = recv_until(&mut ws, |m| matches!(m, ServerMsg::AoiSync { .. })).await;

            b.wait().await;
            ws.send_msg(&ClientMsg::EngagePetRealmSpawn { spawn_id: sid })
                .await
                .unwrap();
            let resp = recv_until(&mut ws, |m| {
                matches!(m, ServerMsg::BattleStart(_) | ServerMsg::Error { .. })
            })
            .await;
            (ws, resp)
        }));
    }

    let mut winner_opt = None;
    let mut losers = Vec::new();
    for h in handles {
        let (ws, resp) = h.await.expect("join challenger");
        match resp {
            ServerMsg::BattleStart(snap) => {
                assert!(winner_opt.is_none(), "strictly 1 challenger may win engage lock");
                winner_opt = Some((ws, snap));
            }
            ServerMsg::Error {
                code: GameErrorCode::PetRealmSpawnUnavailable,
                ..
            } => losers.push(ws),
            other => panic!("unexpected concurrent engage response: {other:?}"),
        }
    }

    assert_eq!(losers.len(), 19, "exactly 19 of 20 concurrent challengers must be rejected");
    let (mut winner_ws, snap) = winner_opt.expect("exactly 1 winner must enter battle");
    assert_eq!(
        snap.context,
        BattleContext::PetRealm {
            map_id: "L01".into(),
            is_hourly_boss: true,
            spawn_id: Some(target.spawn_id),
        }
    );
    // Verify hourly boss wild pet + >= 3 challenging guardians are present on TeamB
    let boss_wild = snap
        .units
        .iter()
        .find(|u| u.unit_ref.side == BattleSide::TeamB && u.wild_capture_meta().is_some())
        .expect("TeamB must include hourly Bing+ wild summon");
    let meta = boss_wild.wild_capture_meta().unwrap();
    assert!(meta.capturable && meta.is_hourly_boss && meta.escrow_locked);
    assert!(meta.revealed_grade.unwrap() >= Grade::Bing);
    let guardian_cnt = snap
        .units
        .iter()
        .filter(|u| u.unit_ref.side == BattleSide::TeamB && !u.is_pet)
        .count();
    assert!(guardian_cnt >= 3, "hourly boss must be guarded by >= 3 challenging NPCs");

    // Winner retreats (resilient if a fast Lingxu guardian disrupts turn 1) -> spawn reopens Available!
    let mut cur_turn = 1u16;
    for _ in 0..6 {
        winner_ws
            .send_msg(&ClientMsg::SubmitTurnCommand {
                battle_id: snap.battle_id,
                turn: cur_turn,
                char_cmd: TurnCommand::Retreat,
                pet_cmd: Some(TurnCommand::Retreat),
            })
            .await
            .unwrap();
        let ev = recv_until(&mut winner_ws, |m| {
            matches!(m, ServerMsg::BattleEnd { .. } | ServerMsg::TurnResolution { .. })
        })
        .await;
        match ev {
            ServerMsg::BattleEnd { .. } => break,
            ServerMsg::TurnResolution { turn, snapshot, .. } => {
                let team_a_alive = snapshot.units.iter().any(|u| u.unit_ref.side == BattleSide::TeamA && u.alive);
                if !team_a_alive {
                    let _ = recv_until(&mut winner_ws, |m| matches!(m, ServerMsg::BattleEnd { .. })).await;
                    break;
                }
                cur_turn = turn + 1;
            }
            _ => unreachable!(),
        }
    }

    let mut second_ws = losers.remove(0);
    second_ws
        .send_msg(&ClientMsg::EngagePetRealmSpawn {
            spawn_id: target.spawn_id,
        })
        .await
        .unwrap();
    let second_battle =
        recv_until(&mut second_ws, |m| matches!(m, ServerMsg::BattleStart(_))).await;
    assert!(matches!(second_battle, ServerMsg::BattleStart(_)));

    gw.shutdown();
}

#[tokio::test]
async fn admin_spawn_enforces_token_and_broadcasts_map_update_and_agent_alert() {
    let gw = RunningGateway::start(GatewayConfig {
        admin_token: Some("secret_ops_token".into()),
        ..GatewayConfig::default()
    })
    .await
    .expect("start gateway");

    // 1. Unauthorized POST rejected with 401
    let (status_unauth, _) = http_post(gw.local_addr, "/admin/pet-realm/spawn", None).await;
    assert!(status_unauth.contains("401"), "got {status_unauth}");

    // 2. Connect L01 player + subscribed agent
    let (mut l01_ws, _, _) = spawn_on_l01(gw.local_addr, "hr_watch", "灵坛观者", ClassId::Jishi).await;
    let (mut agent_ws, _, _) = spawn_on_l01(gw.local_addr, "hr_agent", "灵兽哨兵", ClassId::Xuanlei).await;
    agent_ws
        .send_msg(&ClientMsg::SubscribeAgentEvents {
            kinds: vec![AgentEventKind::PetRealmHourlySpawn],
        })
        .await
        .unwrap();
    let _ = recv_until(&mut agent_ws, |m| matches!(m, ServerMsg::ActivityFeedback { .. })).await;

    // 3. Authorized admin trigger broadcasts PetRealmSpawnUpdate to L01 + AgentAlert to agent
    let (status_ok, body) =
        http_post(gw.local_addr, "/admin/pet-realm/spawn", Some("secret_ops_token")).await;
    assert!(status_ok.contains("200"), "got {status_ok}: {body}");
    let json: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(json["ok"], true);
    let spawned_id = json["spawn_id"].as_u64().unwrap();
    assert!(matches!(
        json["grade"].as_str().unwrap(),
        "bing" | "yi" | "jia"
    ));

    let map_update = recv_until(&mut l01_ws, |m| {
        matches!(
            m,
            ServerMsg::PetRealmSpawnUpdate {
                spawn: Some(s),
                ..
            } if s.spawn_id == spawned_id
        )
    })
    .await;
    assert!(matches!(map_update, ServerMsg::PetRealmSpawnUpdate { .. }));

    let alert = recv_until(&mut agent_ws, |m| {
        matches!(
            m,
            ServerMsg::AgentAlert {
                kind: AgentEventKind::PetRealmHourlySpawn,
                ..
            }
        )
    })
    .await;
    if let ServerMsg::AgentAlert { detail_json, .. } = alert {
        let d: serde_json::Value = serde_json::from_str(&detail_json).unwrap();
        assert_eq!(d["spawn_id"].as_u64(), Some(spawned_id));
    }

    gw.shutdown();
}
