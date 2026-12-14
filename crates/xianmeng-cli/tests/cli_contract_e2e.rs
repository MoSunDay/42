use std::process::Command;

use clap::Parser;
use game_core::{generate_equipment, DeterministicRng};
use game_data::{EnlightenmentSchool, EquipSlot, GameData, GemKind, Grade};
use game_server::auth::AuthCharService;
use game_server::db::{ArtifactRow, EquipmentRow};
use game_server::net::{GatewayConfig, RunningGateway};
use serde_json::Value;
use xianmeng_cli::{estimate_tokens, execute_cli, CliArgs, CliExitCode, CliOutput};

async fn run_argv(argv: &[&str]) -> CliOutput {
    let args = CliArgs::try_parse_from(argv).expect("parse cli argv");
    let out = execute_cli(args).await;
    // Every CLI output MUST serialize as strictly single-line valid JSON!
    let line = out.to_single_line_json();
    assert!(!line.contains('\n'), "CLI stdout must be strictly single-line JSON: {line}");
    let parsed: Value = serde_json::from_str(&line).expect("valid single-line JSON");
    assert_eq!(parsed["exit_code"].as_i64(), Some(out.exit_code as i64));
    out
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cli_schema_exit_codes_0_1_2_3_token_budget_and_full_atomic_commands() {
    let gw = RunningGateway::start(GatewayConfig::default())
        .await
        .expect("start live gateway");
    let data = GameData::load_embedded().expect("game data");
    let server = gw.local_addr.to_string();

    let session_path = std::env::temp_dir().join(format!(
        "xianmeng_cli_sess_{}.json",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&session_path);
    let sess = session_path.to_string_lossy().to_string();

    // 1. JSON Schema & Exit Code Contract (`0 / 1 / 2 / 3`)
    let schema_out = run_argv(&["xianmeng-cli", "schema"]).await;
    assert_eq!(schema_out.exit_code, CliExitCode::Ok as i32);
    let schema = schema_out.data.unwrap();
    for code in ["0", "1", "2", "3"] {
        assert!(schema["exit_codes"][code].is_string(), "missing exit code {code} in schema");
    }
    let cmds = schema["commands"].as_array().unwrap();
    for expected in [
        "state.summary",
        "inventory.list",
        "market.quote",
        "map.scan",
        "guild.status",
        "war.status",
        "gem.activate-potential",
        "jade.extend",
        "artifact.recharge",
        "events.wait",
    ] {
        assert!(cmds.iter().any(|c| c.as_str() == Some(expected)), "schema missing {expected}");
    }

    // 2. Exit Code 1: Network failure on unreachable server port
    let net_out = run_argv(&[
        "xianmeng-cli",
        "--server",
        "127.0.0.1:1",
        "--token",
        "dummy",
        "state",
        "summary",
    ])
    .await;
    assert_eq!(net_out.exit_code, CliExitCode::Network as i32);
    assert!(!net_out.ok);
    assert_eq!(net_out.error.as_ref().unwrap().kind, "network");

    // 3. Auth Register + CreateChar + Session File Reuse + Talents
    let reg = run_argv(&[
        "xianmeng-cli",
        "--server",
        &server,
        "--session-file",
        &sess,
        "auth",
        "register",
        "--username",
        "agent_alpha",
        "--password",
        "pw123",
    ])
    .await;
    assert_eq!(reg.exit_code, 0);

    let created = run_argv(&[
        "xianmeng-cli",
        "--session-file",
        &sess,
        "auth",
        "create-char",
        "--name",
        "自动化剑修",
        "--class",
        "tianjian",
    ])
    .await;
    assert_eq!(created.exit_code, 0);
    let char_id = created.data.as_ref().unwrap()["char_id"].as_u64().unwrap();

    let tal = run_argv(&[
        "xianmeng-cli",
        "--session-file",
        &sess,
        "auth",
        "talents",
        "--alloc",
        "tj_single_focus:3,tj_execute_fury:2,tj_guard_mastery:1",
    ])
    .await;
    assert_eq!(tal.exit_code, 0);

    // 4. Populate full 10-slot artifact loadout + S-grade weapon + gems + stones + jade to stress-test `< 500 tokens`!
    let mut rng = DeterministicRng::new(777);
    let s_wpn_id = 710_001u64;
    let c_wpn_id = 710_002u64;
    let s_wpn = generate_equipment(&data, s_wpn_id, EquipSlot::Weapon, Grade::Jia, &mut rng).unwrap();
    let c_wpn = generate_equipment(&data, c_wpn_id, EquipSlot::Weapon, Grade::Ding, &mut rng).unwrap();
    for (id, eq, gstr, trad) in [
        (s_wpn_id, &s_wpn, "S", true),
        (c_wpn_id, &c_wpn, "C", false),
    ] {
        gw.state
            .db
            .tx_insert_equipment(&EquipmentRow {
                item_id: id as i64,
                owner_char_id: char_id as i64,
                slot: "weapon".into(),
                name: eq.name.clone(),
                grade: gstr.into(),
                appearance_id: "app_weapon_qingfeng_sword".into(),
                identified: true,
                primary_value: eq.primary_value as i64,
                secondary_value: eq.secondary_value as i64,
                affixes_json: serde_json::to_string(&eq.affixes).unwrap(),
                gem_kind: None,
                gem_level: 0,
                potential_active: false,
                activated_war_epoch: None,
                extension_charges: 0,
                burn_active: false,
                burn_war_epoch: None,
                burn_renewal_charges: 0,
                burn_withered_epoch: None,
                enlightenment_json: None,
                tradable: trad,
                location: "bag".into(),
                destroyed_epoch: None,
                version: 1,
                crafter_name: None,
                crafter_badge: None,
                guaranteed_min_grade: None,
            })
            .unwrap();
    }

    // Add 8 more equipped artifacts so all 10 slots (0..9) are filled + 1 matching bag sacrifice!
    let extra_arts = [
        "art_taiqing_vase",
        "art_suxue_cup",
        "art_liangyi_mirror",
        "art_xuanhuang_bell",
        "art_suohun_bell",
        "art_guixu_gourd",
        "art_pojun_sword",
        "art_lihuo_lamp",
    ];
    for (i, aid) in extra_arts.iter().enumerate() {
        gw.state
            .db
            .tx_insert_artifact(&ArtifactRow {
                item_id: (720_000 + i as u64) as i64,
                owner_char_id: char_id as i64,
                artifact_id: (*aid).into(),
                grade: "A".into(),
                charges: 6,
                max_charges: 30,
                equipped_slot: Some((i + 2) as i64),
                locked_for_listing: false,
                consumed: false,
                tradable: true,
                version: 1,
            })
            .unwrap();
    }
    let sac_art_id = 720_099u64;
    gw.state
        .db
        .tx_insert_artifact(&ArtifactRow {
            item_id: sac_art_id as i64,
            owner_char_id: char_id as i64,
            artifact_id: "art_chengfeng_seal".into(),
            grade: "A".into(),
            charges: 4,
            max_charges: 30,
            equipped_slot: None,
            locked_for_listing: false,
            consumed: false,
            tradable: true,
            version: 1,
        })
        .unwrap();

    // Grant gems (2x Lv1 for synth -> Lv2, plus Lv1..7 for socketing) & stones & 1 jade
    AuthCharService::grant_gems(&gw.state.db, &data, char_id, GemKind::Chiyang, 1, 3).unwrap();
    for lv in 2..=7u8 {
        AuthCharService::grant_gems(&gw.state.db, &data, char_id, GemKind::Chiyang, lv, 1).unwrap();
    }
    AuthCharService::grant_enlightenment_stones(
        &gw.state.db,
        char_id,
        EnlightenmentSchool::Yanyang,
        Grade::Yi,
        1,
    )
    .unwrap();
    gw.state
        .db
        .tx_grant_spirit_anchor_jades(char_id as i64, 1)
        .unwrap();

    // 5. Atomic Growth Actions: equip -> gem synth -> socket Lv1..6 -> activate-potential (--confirm gate!) -> Lv7 -> jade extend -> enlighten -> artifact recharge
    assert_eq!(
        run_argv(&["xianmeng-cli", "--session-file", &sess, "equip", "--item-id", &s_wpn_id.to_string()])
            .await
            .exit_code,
        0
    );
    assert_eq!(
        run_argv(&["xianmeng-cli", "--session-file", &sess, "gem", "synth", "--kind", "chiyang", "--level", "1"])
            .await
            .exit_code,
        0
    );
    for lv in 1..=6u8 {
        assert_eq!(
            run_argv(&[
                "xianmeng-cli",
                "--session-file",
                &sess,
                "gem",
                "socket",
                "--equip-id",
                &s_wpn_id.to_string(),
                "--kind",
                "chiyang",
                "--level",
                &lv.to_string(),
            ])
            .await
            .exit_code,
            0
        );
    }

    // Business rejection (Exit Code 2): Lv7 before potential activation AND activate-potential without --confirm!
    let lv7_rej = run_argv(&[
        "xianmeng-cli",
        "--session-file",
        &sess,
        "gem",
        "socket",
        "--equip-id",
        &s_wpn_id.to_string(),
        "--kind",
        "chiyang",
        "--level",
        "7",
    ])
    .await;
    assert_eq!(lv7_rej.exit_code, CliExitCode::BusinessRejected as i32);

    let no_confirm = run_argv(&[
        "xianmeng-cli",
        "--session-file",
        &sess,
        "gem",
        "activate-potential",
        "--equip-id",
        &s_wpn_id.to_string(),
    ])
    .await;
    assert_eq!(no_confirm.exit_code, CliExitCode::BusinessRejected as i32);

    // With --confirm -> Exit Code 0, then Lv7 + jade extend + enlighten + artifact recharge!
    assert_eq!(
        run_argv(&[
            "xianmeng-cli",
            "--session-file",
            &sess,
            "gem",
            "activate-potential",
            "--equip-id",
            &s_wpn_id.to_string(),
            "--confirm",
        ])
        .await
        .exit_code,
        0
    );
    assert_eq!(
        run_argv(&[
            "xianmeng-cli",
            "--session-file",
            &sess,
            "gem",
            "socket",
            "--equip-id",
            &s_wpn_id.to_string(),
            "--kind",
            "chiyang",
            "--level",
            "7",
        ])
        .await
        .exit_code,
        0
    );
    assert_eq!(
        run_argv(&[
            "xianmeng-cli",
            "--session-file",
            &sess,
            "jade",
            "extend",
            "--equip-id",
            &s_wpn_id.to_string(),
        ])
        .await
        .exit_code,
        0
    );
    assert_eq!(
        run_argv(&[
            "xianmeng-cli",
            "--session-file",
            &sess,
            "enlighten",
            "--equip-id",
            &s_wpn_id.to_string(),
            "--school",
            "yanyang",
            "--grade",
            "A",
        ])
        .await
        .exit_code,
        0
    );
    assert_eq!(
        run_argv(&[
            "xianmeng-cli",
            "--session-file",
            &sess,
            "artifact",
            "recharge",
            "--slot",
            "0",
            "--sacrifice-id",
            &sac_art_id.to_string(),
        ])
        .await
        .exit_code,
        0
    );

    // 6. Compact `state summary` Token Budget Redline: MUST be strictly < 500 tokens even with 10 artifacts + 6 gear + 7 quotas!
    let summary_out = run_argv(&["xianmeng-cli", "--session-file", &sess, "state", "summary"]).await;
    assert_eq!(summary_out.exit_code, 0);
    let summary_json = summary_out.to_single_line_json();
    let tok_est = estimate_tokens(&summary_json);
    assert!(
        tok_est < 500,
        "state summary MUST stay strictly under 500 tokens (got {tok_est} tokens, {} bytes): {summary_json}",
        summary_json.len()
    );
    assert_eq!(summary_out.data.as_ref().unwrap()["art"].as_array().unwrap().len(), 10);
    assert_eq!(summary_out.data.as_ref().unwrap()["q"].as_array().unwrap().len(), 7);

    // 7. Inventory filter (`--grade A,S`) + A+ Market (C-grade rejected with exit 2, A-grade listed & quoted & cancelled!)
    let inv_as = run_argv(&[
        "xianmeng-cli",
        "--session-file",
        &sess,
        "inventory",
        "list",
        "--grade",
        "A,S",
    ])
    .await;
    assert_eq!(inv_as.exit_code, 0);
    let eq_list = inv_as.data.as_ref().unwrap()["equipment"].as_array().unwrap();
    assert!(eq_list.iter().all(|e| matches!(e["grade"].as_str(), Some("Yi" | "Jia"))));

    let list_c_rej = run_argv(&[
        "xianmeng-cli",
        "--session-file",
        &sess,
        "market",
        "list",
        "--item-id",
        &c_wpn_id.to_string(),
        "--price",
        "1000",
    ])
    .await;
    assert_eq!(list_c_rej.exit_code, CliExitCode::BusinessRejected as i32);
    assert_eq!(
        list_c_rej.error.as_ref().unwrap().code.as_deref(),
        Some("GradeBelowATradeForbidden")
    );

    // List an unequipped A-grade artifact on market -> quote --category artifact -> cancel
    let a_art_id = 720_200u64;
    gw.state
        .db
        .tx_insert_artifact(&ArtifactRow {
            item_id: a_art_id as i64,
            owner_char_id: char_id as i64,
            artifact_id: "art_liangyi_mirror".into(),
            grade: "A".into(),
            charges: 5,
            max_charges: 30,
            equipped_slot: None,
            locked_for_listing: false,
            consumed: false,
            tradable: true,
            version: 1,
        })
        .unwrap();
    let list_ok = run_argv(&[
        "xianmeng-cli",
        "--session-file",
        &sess,
        "market",
        "list",
        "--item-id",
        &a_art_id.to_string(),
        "--price",
        "8800",
    ])
    .await;
    assert_eq!(list_ok.exit_code, 0);
    let listing_id = list_ok.data.as_ref().unwrap()["listing_id"].as_u64().unwrap();

    let quote = run_argv(&[
        "xianmeng-cli",
        "--session-file",
        &sess,
        "market",
        "quote",
        "--category",
        "artifact",
    ])
    .await;
    assert_eq!(quote.exit_code, 0);
    assert_eq!(quote.data.as_ref().unwrap()["count"].as_u64(), Some(1));
    assert_eq!(quote.data.as_ref().unwrap()["min_price"].as_u64(), Some(8800));

    assert_eq!(
        run_argv(&[
            "xianmeng-cli",
            "--session-file",
            &sess,
            "market",
            "cancel",
            "--listing-id",
            &listing_id.to_string(),
        ])
        .await
        .exit_code,
        0
    );

    // 8. Guild create / status / chat / war status / war-signup + move + map scan + auto-combat set
    assert_eq!(
        run_argv(&[
            "xianmeng-cli",
            "--session-file",
            &sess,
            "guild",
            "create",
            "--name",
            "星河仙盟",
        ])
        .await
        .exit_code,
        0
    );
    let gstat = run_argv(&["xianmeng-cli", "--session-file", &sess, "guild", "status"]).await;
    assert_eq!(gstat.exit_code, 0);
    assert_eq!(gstat.data.as_ref().unwrap()["name"].as_str(), Some("星河仙盟"));

    assert_eq!(
        run_argv(&[
            "xianmeng-cli",
            "--session-file",
            &sess,
            "guild",
            "chat",
            "--message",
            "全员集结",
        ])
        .await
        .exit_code,
        0
    );
    gw.state
        .guild_war
        .open_registration(&gw.state.db, &gw.state.guilds, 1)
        .unwrap();
    assert_eq!(
        run_argv(&[
            "xianmeng-cli",
            "--session-file",
            &sess,
            "guild",
            "war-signup",
            "--map",
            "M06",
        ])
        .await
        .exit_code,
        0
    );
    let wstat = run_argv(&["xianmeng-cli", "--session-file", &sess, "war", "status"]).await;
    assert_eq!(wstat.exit_code, 0);
    assert_eq!(wstat.data.as_ref().unwrap()["war_epoch"].as_u64(), Some(1));

    assert_eq!(
        run_argv(&[
            "xianmeng-cli",
            "--session-file",
            &sess,
            "move",
            "--map",
            "M06",
            "--x",
            "12",
            "--y",
            "14",
        ])
        .await
        .exit_code,
        0
    );
    let scan = run_argv(&["xianmeng-cli", "--session-file", &sess, "map", "scan", "--map", "M06"]).await;
    assert_eq!(scan.exit_code, 0);
    assert_eq!(scan.data.as_ref().unwrap()["is_pvp"].as_bool(), Some(true));

    assert_eq!(
        run_argv(&[
            "xianmeng-cli",
            "--session-file",
            &sess,
            "auto-combat",
            "set",
            "--preset",
            "guild_war_all_in",
        ])
        .await
        .exit_code,
        0
    );

    // 9. Blocking `events wait`:
    //    (A) Clean timeout -> Exit Code 0 (`timed_out: true`)
    let wait_to = run_argv(&[
        "xianmeng-cli",
        "--session-file",
        &sess,
        "events",
        "wait",
        "--on",
        "s_grade_drop,ambush,war_countdown",
        "--timeout",
        "1",
    ])
    .await;
    assert_eq!(wait_to.exit_code, CliExitCode::Ok as i32);
    assert_eq!(wait_to.data.as_ref().unwrap()["timed_out"].as_bool(), Some(true));

    //    (B) Live Ambush wakeup -> Exit Code 3 (`EventInterrupt`)!
    let sess_clone = sess.clone();
    let waiter = tokio::spawn(async move {
        run_argv(&[
            "xianmeng-cli",
            "--session-file",
            &sess_clone,
            "events",
            "wait",
            "--on",
            "s_grade_drop,ambush,war_countdown,charge_low,guild_ping",
            "--map",
            "M06",
            "--timeout",
            "5",
        ])
        .await
    });

    // Give waiter 120ms to connect & enter M06, then rival attacks via CLI `pvp challenge`!
    tokio::time::sleep(std::time::Duration::from_millis(120)).await;
    let rival_sess = std::env::temp_dir().join(format!("xianmeng_rival_{}.json", std::process::id()));
    let _ = std::fs::remove_file(&rival_sess);
    let rsess = rival_sess.to_string_lossy().to_string();
    assert_eq!(
        run_argv(&[
            "xianmeng-cli",
            "--server",
            &server,
            "--session-file",
            &rsess,
            "auth",
            "register",
            "--username",
            "rival_ambusher",
            "--password",
            "pw",
        ])
        .await
        .exit_code,
        0
    );
    assert_eq!(
        run_argv(&[
            "xianmeng-cli",
            "--session-file",
            &rsess,
            "auth",
            "create-char",
            "--name",
            "野外伏兵",
            "--class",
            "lingxu",
        ])
        .await
        .exit_code,
        0
    );
    assert_eq!(
        run_argv(&["xianmeng-cli", "--session-file", &rsess, "move", "--map", "M06"])
            .await
            .exit_code,
        0
    );
    let pvp_res = run_argv(&[
        "xianmeng-cli",
        "--session-file",
        &rsess,
        "pvp",
        "challenge",
        "--target-char-id",
        &char_id.to_string(),
    ])
    .await;
    assert_eq!(pvp_res.exit_code, 0);

    let wake = waiter.await.expect("waiter task");
    assert_eq!(
        wake.exit_code,
        CliExitCode::EventInterrupt as i32,
        "events wait MUST exit 3 on Ambush alert: {:?}",
        wake
    );
    assert_eq!(
        wake.data.as_ref().unwrap()["event"]["kind"].as_str(),
        Some("Ambush")
    );

    // 10. Real compiled binary exit-code verification (`0`, `1`, `2`)
    let bin = env!("CARGO_BIN_EXE_xianmeng-cli");
    let out0 = Command::new(bin).arg("schema").output().expect("run binary schema");
    assert_eq!(out0.status.code(), Some(0));
    let s0 = String::from_utf8(out0.stdout).unwrap();
    assert_eq!(s0.lines().count(), 1);

    let out1 = Command::new(bin)
        .args(["--server", "127.0.0.1:1", "--token", "bad", "state", "summary"])
        .output()
        .expect("run binary network fail");
    assert_eq!(out1.status.code(), Some(1));

    let out2 = Command::new(bin)
        .args([
            "--session-file",
            &sess,
            "market",
            "list",
            "--item-id",
            &c_wpn_id.to_string(),
            "--price",
            "1000",
        ])
        .output()
        .expect("run binary business reject");
    assert_eq!(out2.status.code(), Some(2));

    let _ = std::fs::remove_file(&session_path);
    let _ = std::fs::remove_file(&rival_sess);
}
