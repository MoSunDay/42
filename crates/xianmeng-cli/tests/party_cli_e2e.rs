//! Live WebSocket CLI E2E test for `xianmeng-cli party *` subcommands and compact `state summary`.

use clap::Parser;
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use serde_json::Value;
use shared_proto::{ClientMsg, ServerMsg};
use xianmeng_cli::{estimate_tokens, execute_cli, CliArgs, CliOutput, SavedSession};

async fn run_argv(argv: &[&str]) -> CliOutput {
    let args = CliArgs::try_parse_from(argv).expect("parse argv");
    let out = execute_cli(args).await;
    let line = out.to_single_line_json();
    assert!(!line.contains('\n'), "CLI output must be single-line JSON");
    let _: Value = serde_json::from_str(&line).expect("valid JSON");
    out
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cli_party_lifecycle_free_formation_effects_and_compact_state_summary() {
    let gw = RunningGateway::start(GatewayConfig::default())
        .await
        .expect("start gateway");
    let server = gw.local_addr.to_string();
    let pid = std::process::id();
    let s1_path = std::env::temp_dir().join(format!("xm_party_cli_1_{pid}.json"));
    let s2_path = std::env::temp_dir().join(format!("xm_party_cli_2_{pid}.json"));
    let _ = std::fs::remove_file(&s1_path);
    let _ = std::fs::remove_file(&s2_path);
    let s1 = s1_path.to_string_lossy().to_string();
    let s2 = s2_path.to_string_lossy().to_string();

    // 1. Register + create 2 characters and enter M01
    for (sess, user, name, cls) in [
        (&s1, "cli_ldr", "队长青云", "tianjian"),
        (&s2, "cli_mem", "队员灵虚", "lingxu"),
    ] {
        assert_eq!(
            run_argv(&["xianmeng-cli", "--server", &server, "--session-file", sess, "auth", "register", "--username", user, "--password", "pw"]).await.exit_code,
            0
        );
        assert_eq!(
            run_argv(&["xianmeng-cli", "--session-file", sess, "auth", "create-char", "--name", name, "--class", cls]).await.exit_code,
            0
        );
        assert_eq!(
            run_argv(&["xianmeng-cli", "--session-file", sess, "move", "--map", "M01"]).await.exit_code,
            0
        );
    }

    let st1 = run_argv(&["xianmeng-cli", "--session-file", &s1, "state", "summary"]).await;
    let st2 = run_argv(&["xianmeng-cli", "--session-file", &s2, "state", "summary"]).await;
    let cid1 = st1.data.as_ref().unwrap()["cid"].as_u64().unwrap().to_string();
    let cid2 = st2.data.as_ref().unwrap()["cid"].as_u64().unwrap().to_string();

    // 2. Leader creates party (auto_approve=true); keep leader's live WS online on M01
    //    so nearby-party discovery and cross-map return-to-leader see the online leader!
    let created = run_argv(&[
        "xianmeng-cli", "--session-file", &s1,
        "party", "create", "--goal", "five_peaks", "--auto-approve",
    ]).await;
    assert_eq!(created.exit_code, 0);
    let party_id = created.data.as_ref().unwrap()["party_id"].as_u64().unwrap();
    let party_id_str = party_id.to_string();

    let s1_saved = SavedSession::load(&s1_path).expect("load leader session");
    let mut ws_ldr = WsBinaryClient::connect(gw.local_addr).await.expect("leader ws");
    ws_ldr.send_msg(&ClientMsg::ResumeSession { token: s1_saved.token }).await.unwrap();
    loop {
        if matches!(ws_ldr.recv_msg().await.unwrap(), ServerMsg::CharSnapshot(_)) {
            break;
        }
    }
    ws_ldr.send_msg(&ClientMsg::EnterMap { map_id: "M01".into() }).await.unwrap();
    loop {
        if matches!(ws_ldr.recv_msg().await.unwrap(), ServerMsg::MapEntered { .. }) {
            break;
        }
    }

    let listed = run_argv(&["xianmeng-cli", "--session-file", &s2, "party", "list"]).await;
    assert_eq!(listed.exit_code, 0);
    assert!(listed.data.as_ref().unwrap()["count"].as_u64().unwrap() >= 1);

    let applied = run_argv(&[
        "xianmeng-cli", "--session-file", &s2,
        "party", "apply", "--party-id", &party_id_str,
    ]).await;
    assert_eq!(applied.exit_code, 0);

    // 3. Member Away -> Return (while leader is online on M01)
    assert_eq!(run_argv(&["xianmeng-cli", "--session-file", &s2, "party", "away"]).await.exit_code, 0);
    assert_eq!(run_argv(&["xianmeng-cli", "--session-file", &s2, "party", "return"]).await.exit_code, 0);
    drop(ws_ldr);

    // 4. Leader sets custom free-formation cell, assigns Offense & Speed, applies preset & uniform effect
    let set_pos = run_argv(&[
        "xianmeng-cli", "--session-file", &s1,
        "party", "set-pos", "--char-id", &cid2, "--col", "4", "--row", "0",
    ]).await;
    assert_eq!(set_pos.exit_code, 0);
    let set_eff = run_argv(&[
        "xianmeng-cli", "--session-file", &s1,
        "party", "set-effect", "--char-id", &cid1, "--effect", "offense",
    ]).await;
    assert_eq!(set_eff.exit_code, 0);
    let all_eff = run_argv(&[
        "xianmeng-cli", "--session-file", &s1,
        "party", "apply-all-effect", "--effect", "speed",
    ]).await;
    assert_eq!(all_eff.exit_code, 0);
    let preset = run_argv(&[
        "xianmeng-cli", "--session-file", &s1,
        "party", "apply-preset", "--preset", "spearhead_rush",
    ]).await;
    assert_eq!(preset.exit_code, 0);

    // 5. Non-leader attempting set-effect MUST be rejected with exit_code 2
    let non_ldr_err = run_argv(&[
        "xianmeng-cli", "--session-file", &s2,
        "party", "set-effect", "--char-id", &cid2, "--effect", "vitality",
    ]).await;
    assert_eq!(non_ldr_err.exit_code, 2);

    // 6. Compact `state summary` includes `party` summary and remains strictly < 500 tokens!
    let sum_in_party = run_argv(&["xianmeng-cli", "--session-file", &s1, "state", "summary"]).await;
    assert_eq!(sum_in_party.exit_code, 0);
    let sum_data = sum_in_party.data.as_ref().unwrap();
    assert_eq!(sum_data["party"]["id"].as_u64(), Some(party_id));
    assert_eq!(sum_data["party"]["ldr"].as_bool(), Some(true));
    assert_eq!(sum_data["party"]["eff"].as_str(), Some("speed"));
    assert!(
        estimate_tokens(&sum_in_party.to_single_line_json()) < 500,
        "state summary with party must remain < 500 tokens"
    );

    // 7. Member Leave -> Leader Disband
    assert_eq!(run_argv(&["xianmeng-cli", "--session-file", &s2, "party", "leave"]).await.exit_code, 0);
    let disbanded = run_argv(&["xianmeng-cli", "--session-file", &s1, "party", "disband"]).await;
    assert_eq!(disbanded.exit_code, 0);
    assert_eq!(disbanded.data.as_ref().unwrap()["in_party"].as_bool(), Some(false));

    let _ = std::fs::remove_file(&s1_path);
    let _ = std::fs::remove_file(&s2_path);
    gw.shutdown();
}
