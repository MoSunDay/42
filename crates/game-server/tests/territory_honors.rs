use game_data::ClassId;
use game_server::auth::AuthCharService;
use game_server::guild_war::MapWarWinner;
use game_server::net::{GatewayConfig, RunningGateway};
use game_server::territory_honor::{HonorBoardSnapshot, TerritoryHonorService};
use game_server::war_settlement::settle_war_epoch_atomic;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

async fn http_get_json(addr: std::net::SocketAddr, path: &str) -> String {
    let mut s = TcpStream::connect(addr).await.unwrap();
    let req = format!("GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
    s.write_all(req.as_bytes()).await.unwrap();
    let mut buf = Vec::new();
    s.read_to_end(&mut buf).await.unwrap();
    let full = String::from_utf8_lossy(&buf).to_string();
    let (head, body) = full.split_once("\r\n\r\n").unwrap();
    assert!(head.starts_with("HTTP/1.1 200 OK"), "unexpected head: {head}");
    body.to_string()
}

fn create_guild(gw: &RunningGateway, user: &str, char_name: &str, cls: ClassId, gname: &str) -> (u64, u64) {
    let acc = AuthCharService::register(&gw.state.db, user, "pw").unwrap();
    let (cid, _) = AuthCharService::create_character(&gw.state.db, &gw.state.data, acc, char_name, cls).unwrap();
    let g = gw
        .state
        .guilds
        .create_guild(&gw.state.db, &gw.state.world, &gw.state.sessions, cid, gname)
        .unwrap();
    (g.guild_id, cid)
}

#[tokio::test]
async fn territory_bonus_five_city_statues_instant_handoff_and_historical_mvp_leaderboard() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();

    let (g1_id, c1_id) = create_guild(&gw, "hn_g1", "凌霄剑圣", ClassId::Tianjian, "凌霄仙盟");
    let (g2_id, c2_id) = create_guild(&gw, "hn_g2", "玄雷天尊", ClassId::Xuanlei, "玄雷古宗");

    // 1. Epoch 1: Run a real 1v1 war skirmish to produce real WarMemberMerit + settle M06 -> Guild 1!
    gw.state
        .guild_war
        .open_registration(&gw.state.db, &gw.state.guilds, 1)
        .unwrap();
    gw.state
        .guild_war
        .signup_for_map(&gw.state.db, &gw.state.data, c1_id, "M06")
        .unwrap();
    gw.state
        .guild_war
        .signup_for_map(&gw.state.db, &gw.state.data, c2_id, "M06")
        .unwrap();
    gw.state
        .guild_war
        .begin_preparation(&gw.state.db, &gw.state.sessions)
        .unwrap();
    gw.state
        .guild_war
        .register_squad(&gw.state.db, g1_id, vec![c1_id])
        .unwrap();
    gw.state
        .guild_war
        .register_squad(&gw.state.db, g2_id, vec![c2_id])
        .unwrap();
    gw.state.guild_war.begin_battle(&gw.state.db).unwrap();
    let matches = gw
        .state
        .guild_war
        .run_matchmaking_round(&gw.state.db, &gw.state.data, 0, 100)
        .unwrap();
    assert_eq!(matches.len(), 1);
    let _ = gw
        .state
        .guild_war
        .lock_and_enter_settling(&gw.state.db)
        .unwrap();

    // Settle Epoch 1 awarding M06 to Guild 1
    let ep1_winners = vec![MapWarWinner {
        map_id: "M06".into(),
        winner_guild_id: g1_id,
        winner_guild_name: "凌霄仙盟".into(),
        points: 120,
    }];
    settle_war_epoch_atomic(
        &gw.state.db,
        &gw.state.data,
        &gw.state.world,
        &gw.state.guilds,
        &gw.state.guild_war,
        &gw.state.war_auctions,
        &gw.state.sessions,
        1,
        &ep1_winners,
        100,
        2_026_361,
    )
    .unwrap();

    // Verify +15% daily bonus strictly on M06 for Guild 1, 0% on safe maps M01..M05 & 0% for Guild 2!
    assert_eq!(
        TerritoryHonorService::owner_daily_bonus_pct(
            &gw.state.data,
            &gw.state.world,
            Some(g1_id),
            "M06"
        ),
        15
    );
    assert_eq!(
        TerritoryHonorService::owner_daily_bonus_pct(
            &gw.state.data,
            &gw.state.world,
            Some(g1_id),
            "M01"
        ),
        0
    );
    assert_eq!(
        TerritoryHonorService::owner_daily_bonus_pct(
            &gw.state.data,
            &gw.state.world,
            Some(g2_id),
            "M06"
        ),
        0
    );
    assert_eq!(TerritoryHonorService::apply_silver_bonus(20_000, 15), 23_000);
    assert_eq!(TerritoryHonorService::apply_material_bonus(10, 15), 12);

    // Fetch live HTTP `GET /honors` after Epoch 1
    let body1 = http_get_json(gw.local_addr, "/honors").await;
    let board1: HonorBoardSnapshot = serde_json::from_str(&body1).unwrap();
    assert_eq!(board1.main_city_statues.len(), 5);
    let m06_s1 = board1
        .main_city_statues
        .iter()
        .find(|s| s.map_id == "M06")
        .unwrap();
    assert_eq!(m06_s1.owner_guild_id, Some(g1_id));
    assert_eq!(m06_s1.owner_guild_name.as_deref(), Some("凌霄仙盟"));
    assert_eq!(m06_s1.leader_name.as_deref(), Some("凌霄剑圣"));
    assert_eq!(m06_s1.leader_class_id, Some(ClassId::Tianjian));
    assert_eq!(m06_s1.leader_hero_asset_id.as_deref(), Some("hero_jianxiake"));
    assert_eq!(m06_s1.won_epoch, 1);

    // Verify Epoch 1 MVP was persisted automatically!
    assert_eq!(board1.epoch_mvps.len(), 1);
    assert_eq!(board1.epoch_mvps[0].war_epoch, 1);
    assert!(board1.epoch_mvps[0].merit_score > 0);

    // 2. Epoch 2 Territory Handoff: Guild 2 conquers M06, Guild 1 conquers M07!
    let ep2_winners = vec![
        MapWarWinner {
            map_id: "M06".into(),
            winner_guild_id: g2_id,
            winner_guild_name: "玄雷古宗".into(),
            points: 200,
        },
        MapWarWinner {
            map_id: "M07".into(),
            winner_guild_id: g1_id,
            winner_guild_name: "凌霄仙盟".into(),
            points: 180,
        },
    ];
    settle_war_epoch_atomic(
        &gw.state.db,
        &gw.state.data,
        &gw.state.world,
        &gw.state.guilds,
        &gw.state.guild_war,
        &gw.state.war_auctions,
        &gw.state.sessions,
        2,
        &ep2_winners,
        107,
        2_026_362,
    )
    .unwrap();

    // IMMEDIATELY: old owner Guild 1 loses M06 +15% bonus (now 0% on M06, +15% on M07!)
    // and new owner Guild 2 gains +15% on M06!
    assert_eq!(
        TerritoryHonorService::owner_daily_bonus_pct(
            &gw.state.data,
            &gw.state.world,
            Some(g1_id),
            "M06"
        ),
        0
    );
    assert_eq!(
        TerritoryHonorService::owner_daily_bonus_pct(
            &gw.state.data,
            &gw.state.world,
            Some(g1_id),
            "M07"
        ),
        15
    );
    assert_eq!(
        TerritoryHonorService::owner_daily_bonus_pct(
            &gw.state.data,
            &gw.state.world,
            Some(g2_id),
            "M06"
        ),
        15
    );

    // Fetch live HTTP `GET /honors` after Epoch 2 -> Statues & Cumulative Epochs updated live!
    let body2 = http_get_json(gw.local_addr, "/honors").await;
    let board2: HonorBoardSnapshot = serde_json::from_str(&body2).unwrap();
    let m06_s2 = board2
        .main_city_statues
        .iter()
        .find(|s| s.map_id == "M06")
        .unwrap();
    assert_eq!(m06_s2.owner_guild_id, Some(g2_id));
    assert_eq!(m06_s2.leader_name.as_deref(), Some("玄雷天尊"));
    assert_eq!(m06_s2.leader_hero_asset_id.as_deref(), Some("hero_longtaizi"));
    assert_eq!(m06_s2.won_epoch, 2);

    let m07_s2 = board2
        .main_city_statues
        .iter()
        .find(|s| s.map_id == "M07")
        .unwrap();
    assert_eq!(m07_s2.owner_guild_id, Some(g1_id));
    assert_eq!(m07_s2.won_epoch, 2);

    // Cumulative territory-epochs: Guild 1 = 2 (M06 ep1 + M07 ep2), Guild 2 = 1 (M06 ep2)
    let r_g1 = board2
        .guild_rankings
        .iter()
        .find(|r| r.guild_id == g1_id)
        .unwrap();
    let r_g2 = board2
        .guild_rankings
        .iter()
        .find(|r| r.guild_id == g2_id)
        .unwrap();
    assert_eq!(r_g1.cumulative_territory_epochs, 2);
    assert_eq!(r_g1.current_owned_maps, vec!["M07"]);
    assert_eq!(r_g2.cumulative_territory_epochs, 1);
    assert_eq!(r_g2.current_owned_maps, vec!["M06"]);
    assert_eq!(board2.guild_rankings[0].guild_id, g1_id);

    gw.shutdown();
}
