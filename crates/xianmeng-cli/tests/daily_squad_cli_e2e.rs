//! E2E test for `xianmeng-cli` World chat, daily quota readiness, structured World recruitment,
//! global recruit directory search, `events wait --on world_recruit_match` (exit code 3), and apply.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use clap::Parser;
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use shared_proto::{ClientMsg, ServerMsg};
use xianmeng_cli::{execute_cli, CliArgs, CliOutput, SavedSession};

async fn run_argv(argv: &[&str]) -> CliOutput {
    let args = CliArgs::try_parse_from(argv).expect("cli parse");
    execute_cli(args).await
}

fn temp_session(tag: &str) -> std::path::PathBuf {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("xianmeng_daily_squad_cli_{tag}_{ts}.json"))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cli_daily_status_world_chat_recruit_event_wakeup_and_search_e2e() {
    let gw = RunningGateway::start(GatewayConfig::default())
        .await
        .expect("start gateway");
    let srv = gw.local_addr.to_string();

    let s_ldr_path = temp_session("ldr");
    let s_skr_path = temp_session("skr");
    let s_ldr = s_ldr_path.to_str().unwrap().to_string();
    let s_skr = s_skr_path.to_str().unwrap().to_string();

    for (sess, user, name, cls) in [
        (&s_ldr, "cli_ds_ldr", "剑尊喊话", "tianjian"),
        (&s_skr, "cli_ds_skr", "济世求组", "jishi"),
    ] {
        assert_eq!(
            run_argv(&[
                "xianmeng-cli", "--server", &srv, "--session-file", sess,
                "auth", "register", "--username", user, "--password", "pw123456",
            ])
            .await
            .exit_code,
            0
        );
        assert_eq!(
            run_argv(&[
                "xianmeng-cli", "--session-file", sess,
                "auth", "create-char", "--name", name, "--class", cls,
            ])
            .await
            .exit_code,
            0
        );
        assert_eq!(
            run_argv(&["xianmeng-cli", "--session-file", sess, "move", "--map", "M01"])
                .await
                .exit_code,
            0
        );
    }

    // 1. `daily status` reports all 7 activities with remaining quotas and team/solo classification.
    let daily = run_argv(&["xianmeng-cli", "--session-file", &s_ldr, "daily", "status"]).await;
    assert_eq!(daily.exit_code, 0, "daily.status failed: {:?}", daily);
    let dd = daily.data.as_ref().unwrap();
    assert_eq!(dd["all_completed"].as_bool(), Some(false));
    assert!(dd["remaining_total_charges"].as_u64().unwrap() >= 20);
    let acts = dd["activities"].as_array().unwrap();
    assert_eq!(acts.len(), 7);
    let team_pending: Vec<&str> = dd["party_required_pending"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    assert!(team_pending.contains(&"five_peaks_purge"));
    assert!(team_pending.contains(&"hexagram_trials"));
    let solo_pending: Vec<&str> = dd["solo_ready_pending"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    assert!(solo_pending.contains(&"nine_heavens_tower"));

    // 2. `chat send --channel world` broadcasts cleanly; immediate second shout hits anti-spam (exit 2).
    let chat_ok = run_argv(&[
        "xianmeng-cli", "--session-file", &s_ldr,
        "chat", "send", "--channel", "world", "--message", "世界频道测试：清日常一条龙！",
    ])
    .await;
    assert_eq!(chat_ok.exit_code, 0, "chat.send failed: {:?}", chat_ok);
    assert_eq!(chat_ok.data.as_ref().unwrap()["channel"].as_str(), Some("world"));

    let chat_spam = run_argv(&[
        "xianmeng-cli", "--session-file", &s_ldr,
        "chat", "send", "--channel", "world", "--message", "连发刷屏测试",
    ])
    .await;
    assert_eq!(chat_spam.exit_code, 2, "rapid world chat must be rate-limited");

    // 3. Leader creates party and keeps live WS online; seeker waits on `world_recruit_match`.
    let created = run_argv(&[
        "xianmeng-cli", "--session-file", &s_ldr,
        "party", "create", "--goal", "daily_activities", "--auto-approve",
    ])
    .await;
    assert_eq!(created.exit_code, 0);
    let party_id = created.data.as_ref().unwrap()["party_id"].as_u64().unwrap();
    let party_id_str = party_id.to_string();

    let ldr_saved = SavedSession::load(&s_ldr_path).expect("load leader session");
    let mut ws_ldr = WsBinaryClient::connect(gw.local_addr).await.expect("leader ws");
    ws_ldr
        .send_msg(&ClientMsg::ResumeSession { token: ldr_saved.token })
        .await
        .unwrap();
    loop {
        if matches!(ws_ldr.recv_msg().await.unwrap(), ServerMsg::CharSnapshot(_)) {
            break;
        }
    }
    ws_ldr
        .send_msg(&ClientMsg::EnterMap { map_id: "M01".into() })
        .await
        .unwrap();
    loop {
        if matches!(ws_ldr.recv_msg().await.unwrap(), ServerMsg::MapEntered { .. }) {
            break;
        }
    }

    let s_skr_wait = s_skr.clone();
    let waiter = tokio::spawn(async move {
        run_argv(&[
            "xianmeng-cli", "--session-file", &s_skr_wait,
            "events", "wait", "--on", "world_recruit_match", "--timeout", "5",
        ])
        .await
    });
    tokio::time::sleep(Duration::from_millis(200)).await;

    // 4. Leader posts structured World recruitment card.
    let recruited = run_argv(&[
        "xianmeng-cli", "--session-file", &s_ldr,
        "party", "recruit",
        "--activities", "five_peaks_purge,star_mansions",
        "--need-classes", "jishi",
        "--min-members", "3",
        "--message", "五岳+星宿一条龙 1=4 来济世奶妈",
    ])
    .await;
    assert_eq!(recruited.exit_code, 0, "party.recruit failed: {:?}", recruited);
    let card = &recruited.data.as_ref().unwrap()["recruit_card"];
    assert_eq!(card["party_id"].as_u64(), Some(party_id));
    assert_eq!(card["min_members"].as_u64(), Some(3));

    // 5. Concurrent `events wait --on world_recruit_match` wakes immediately with exit code 3!
    let wake_out = waiter.await.expect("waiter join");
    assert_eq!(wake_out.exit_code, 3, "expected exit code 3 wakeup: {:?}", wake_out);
    assert_eq!(
        wake_out.data.as_ref().unwrap()["event"]["kind"].as_str(),
        Some("WorldRecruitMatch")
    );

    // 6. Seeker queries global recruitment directory via `party search` and applies!
    let searched = run_argv(&[
        "xianmeng-cli", "--session-file", &s_skr,
        "party", "search", "--activity", "five_peaks_purge",
    ])
    .await;
    assert_eq!(searched.exit_code, 0, "party.search failed: {:?}", searched);
    assert!(searched.data.as_ref().unwrap()["count"].as_u64().unwrap() >= 1);
    let found = searched.data.as_ref().unwrap()["recruits"]
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c["party_id"].as_u64() == Some(party_id));
    assert!(found, "global recruit list must contain leader's active card");

    let applied = run_argv(&[
        "xianmeng-cli", "--session-file", &s_skr,
        "party", "apply", "--party-id", &party_id_str,
    ])
    .await;
    assert_eq!(applied.exit_code, 0, "party.apply failed: {:?}", applied);

    drop(ws_ldr);
    let _ = std::fs::remove_file(&s_ldr_path);
    let _ = std::fs::remove_file(&s_skr_path);
    gw.shutdown();
}
