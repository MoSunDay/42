//! Live WebSocket E2E smoke test for all `xianmeng-cli guide` perception & progression commands:
//! `state`, `handbook`, `quiz-card`, `ack`, `claim`, `starter-kit`, `drill`, `answer`, `replay`, `skip`.

use clap::Parser;
use game_server::net::{GatewayConfig, RunningGateway};
use xianmeng_cli::{execute_cli, CliArgs, CliExitCode, CliOutput};

async fn run_cli(argv: &[&str]) -> CliOutput {
    let args = CliArgs::try_parse_from(argv).unwrap_or_else(|e| panic!("clap parse {:?}: {e}", argv));
    execute_cli(args).await
}

fn data(o: &CliOutput) -> &serde_json::Value {
    o.data
        .as_ref()
        .unwrap_or_else(|| panic!("expected data in CliOutput, got {o:?}"))
}

#[tokio::test]
async fn xianmeng_cli_guide_all_subcommands_e2e_smoke() {
    let gw = RunningGateway::start(GatewayConfig {
        rate_limit_burst: 500.0,
        ..GatewayConfig::default()
    })
    .await
    .expect("start live gateway");
    let srv = gw.local_addr.to_string();

    // 1. Register + create character via CLI
    let reg = run_cli(&[
        "xianmeng-cli", "--server", &srv, "auth", "register", "--username", "guide_cli_u1", "--password", "pw_ok_123",
    ])
    .await;
    assert_eq!(reg.exit_code, CliExitCode::Ok as i32, "register: {reg:?}");
    let tok = data(&reg)["token"].as_str().unwrap().to_string();

    let mk = run_cli(&[
        "xianmeng-cli", "--server", &srv, "--token", &tok, "auth", "create-char", "--name", "指引弟子", "--class", "tianjian",
    ])
    .await;
    assert_eq!(mk.exit_code, CliExitCode::Ok as i32, "create-char: {mk:?}");
    let cid = data(&mk)["char_id"].as_u64().unwrap();

    // 2. Perception: `guide state`, `guide handbook`, `guide quiz-card`
    let st = run_cli(&["xianmeng-cli", "--server", &srv, "--token", &tok, "guide", "state"]).await;
    assert_eq!(st.exit_code, CliExitCode::Ok as i32, "guide state: {st:?}");
    assert_eq!(data(&st)["snapshot"]["total_count"].as_u64(), Some(31));

    let hb = run_cli(&["xianmeng-cli", "--server", &srv, "--token", &tok, "guide", "handbook"]).await;
    assert_eq!(hb.exit_code, CliExitCode::Ok as i32, "guide handbook: {hb:?}");
    assert_eq!(data(&hb)["chapters"].as_array().unwrap().len(), 8);

    let qc = run_cli(&[
        "xianmeng-cli", "--server", &srv, "--token", &tok, "guide", "quiz-card", "--step", "ch5_02_artifact_recharge_rule",
    ])
    .await;
    assert_eq!(qc.exit_code, CliExitCode::Ok as i32, "guide quiz-card: {qc:?}");
    assert_eq!(data(&qc)["quiz_id"].as_str(), Some("quiz_ch5_artifact_charge"));
    assert!(data(&qc)["options_zh"].as_array().unwrap().len() >= 3);

    // 3. Atomic actions: `ack` ch1_01 -> `claim` ch1_01 -> `starter-kit` ch2 -> `drill` ch1_04 -> `answer` quiz
    let ack = run_cli(&[
        "xianmeng-cli", "--server", &srv, "--token", &tok, "guide", "ack", "--step", "ch1_01_world_hud", "--dwell-ms", "1400",
    ])
    .await;
    assert_eq!(ack.exit_code, CliExitCode::Ok as i32, "guide ack: {ack:?}");
    assert!(data(&ack)["snapshot"]["completed_steps"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v.as_str() == Some("ch1_01_world_hud")));

    let claim = run_cli(&[
        "xianmeng-cli", "--server", &srv, "--token", &tok, "guide", "claim", "--step", "ch1_01_world_hud",
    ])
    .await;
    assert_eq!(claim.exit_code, CliExitCode::Ok as i32, "guide claim: {claim:?}");
    assert_eq!(data(&claim)["step_id"].as_str(), Some("ch1_01_world_hud"));

    let drill = run_cli(&[
        "xianmeng-cli", "--server", &srv, "--token", &tok, "guide", "drill", "--drill-id", "drill_first_spar",
    ])
    .await;
    assert_eq!(drill.exit_code, CliExitCode::Ok as i32, "guide drill: {drill:?}");
    assert_eq!(data(&drill)["coach_report"]["drill_id"].as_str(), Some("drill_first_spar"));
    assert_eq!(data(&drill)["coach_report"]["won"].as_bool(), Some(true));

    // Anti-arbitrage redline: locked Ch3 kit must be rejected
    let locked_kit = run_cli(&[
        "xianmeng-cli", "--server", &srv, "--token", &tok, "guide", "starter-kit", "--step", "ch3_01_craft_and_identify",
    ])
    .await;
    assert_eq!(locked_kit.exit_code, CliExitCode::BusinessRejected as i32, "locked kit must be rejected");

    // Unlock ch2_02_learn_life_skill and claim its real bound starter kit over live WS CLI
    let now = game_server::db::now_unix_ms();
    for ev in [
        xianguide::GuideDomainEvent::SectSelected { class_id: "tianjian".into() },
        xianguide::GuideDomainEvent::TalentsAllocated { points_spent: 1 },
        xianguide::GuideDomainEvent::VigorEarned { delta: 20, total_vigor: 140 },
    ] {
        let _ = game_server::guide_adapter::record_domain_event(&gw.state.db, &gw.state.data, cid, &ev, now);
    }
    let ack2 = run_cli(&[
        "xianmeng-cli", "--server", &srv, "--token", &tok, "guide", "ack", "--step", "ch2_01_vigor_loop", "--dwell-ms", "1300",
    ])
    .await;
    assert_eq!(ack2.exit_code, CliExitCode::Ok as i32, "guide ack ch2_01: {ack2:?}");

    let kit = run_cli(&[
        "xianmeng-cli", "--server", &srv, "--token", &tok, "guide", "starter-kit", "--step", "ch2_02_learn_life_skill",
    ])
    .await;
    assert_eq!(kit.exit_code, CliExitCode::Ok as i32, "guide starter-kit: {kit:?}");
    assert_eq!(data(&kit)["kit_id"].as_str(), Some("kit_ch2_life_intro"));

    // Advance cleanly to ch3_04_potential_and_jade so `guide answer` runs against an unlocked quiz step
    for ev in [
        xianguide::GuideDomainEvent::LifeSkillLearned { profession: "equip_forge".into() },
        xianguide::GuideDomainEvent::LifeCraftCompleted { profession: "equip_forge".into(), recipe_id: "forge_equip_standard".into() },
        xianguide::GuideDomainEvent::CommissionInteracted { action: "browse".into() },
        xianguide::GuideDomainEvent::EquipCrafted { appearance_id: "app_armor_qingyun_robe".into() },
        xianguide::GuideDomainEvent::EquipIdentified { slot: "armor".into(), grade: "Ding".into() },
        xianguide::GuideDomainEvent::EquipEquipped { slot: "armor".into() },
        xianguide::GuideDomainEvent::BoundItemSalvaged,
        xianguide::GuideDomainEvent::GemSynthed { gem_kind: "xuantie".into(), target_level: 2 },
        xianguide::GuideDomainEvent::GemSocketed { gem_kind: "xuantie".into(), level: 2 },
    ] {
        let _ = game_server::guide_adapter::record_domain_event(&gw.state.db, &gw.state.data, cid, &ev, now + 5);
    }

    let ans = run_cli(&[
        "xianmeng-cli", "--server", &srv, "--token", &tok, "guide", "answer",
        "--step", "ch3_04_potential_and_jade",
        "--quiz-id", "quiz_ch3_potential_jade",
        "--option", "1",
        "--latency-ms", "1600",
    ])
    .await;
    assert_eq!(ans.exit_code, CliExitCode::Ok as i32, "guide answer: {ans:?}");
    assert!(data(&ans)["explanation_zh"].as_str().is_some());

    // 4. Replay & Veteran Skip (unconfirmed rejected, confirmed succeeds)
    let first_ch_id = data(&hb)["chapters"][0]["chapter_id"].as_str().unwrap().to_string();
    let replay = run_cli(&[
        "xianmeng-cli", "--server", &srv, "--token", &tok, "guide", "replay", "--chapter", &first_ch_id,
    ])
    .await;
    assert_eq!(replay.exit_code, CliExitCode::Ok as i32, "guide replay: {replay:?}");
    assert_eq!(data(&replay)["snapshot"]["replay_chapter_id"].as_str(), Some(first_ch_id.as_str()));

    let skip_bad = run_cli(&["xianmeng-cli", "--server", &srv, "--token", &tok, "guide", "skip"]).await;
    assert_eq!(skip_bad.exit_code, CliExitCode::BusinessRejected as i32, "unconfirmed skip must fail");

    let skip_ok = run_cli(&[
        "xianmeng-cli", "--server", &srv, "--token", &tok, "guide", "skip", "--confirmed",
    ])
    .await;
    assert_eq!(skip_ok.exit_code, CliExitCode::Ok as i32, "guide skip --confirmed: {skip_ok:?}");
    assert_eq!(data(&skip_ok)["snapshot"]["mode"].as_str(), Some("skipped"));

    // 5. Live XianBond CLI commands: roster, inspect, talk, respond, gift, invite
    let roster = run_cli(&["xianmeng-cli", "--server", &srv, "--token", &tok, "npc", "roster"]).await;
    assert_eq!(roster.exit_code, CliExitCode::Ok as i32, "npc roster: {roster:?}");
    assert!(data(&roster)["RosterSync"]["bonds"].as_array().unwrap().len() >= 63);

    let insp = run_cli(&[
        "xianmeng-cli", "--server", &srv, "--token", &tok, "npc", "inspect", "--npc-id", "npc_m01_taishang_elder",
    ])
    .await;
    assert_eq!(insp.exit_code, CliExitCode::Ok as i32, "npc inspect: {insp:?}");

    let talk = run_cli(&[
        "xianmeng-cli", "--server", &srv, "--token", &tok, "npc", "talk", "--npc-id", "npc_m01_taishang_elder",
    ])
    .await;
    assert_eq!(talk.exit_code, CliExitCode::Ok as i32, "npc talk: {talk:?}");
    let ev_obj = &data(&talk)["TalkOutcome"]["event"];
    let ev_id = ev_obj["event_id"].as_u64().expect("event_id").to_string();
    let choice_s = if ev_obj["event_kind"].as_str() == Some("pk_challenge") { "0" } else { "1" };
    let resp = run_cli(&[
        "xianmeng-cli", "--server", &srv, "--token", &tok, "npc", "respond", "--event-id", &ev_id, "--choice", choice_s,
    ])
    .await;
    assert_eq!(resp.exit_code, CliExitCode::Ok as i32, "npc respond: {resp:?}");

    let gift = run_cli(&[
        "xianmeng-cli", "--server", &srv, "--token", &tok, "npc", "gift", "--npc-id", "npc_m01_taishang_elder",
    ])
    .await;
    assert_eq!(gift.exit_code, CliExitCode::Ok as i32, "npc gift: {gift:?}");

    let inv = run_cli(&[
        "xianmeng-cli", "--server", &srv, "--token", &tok, "npc", "invite", "--npc-id", "npc_m01_taishang_elder",
    ])
    .await;
    assert_eq!(inv.exit_code, CliExitCode::Ok as i32, "npc invite: {inv:?}");

    gw.shutdown();
}
