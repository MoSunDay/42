//! Live E2E contract tests for TODO #21:
//! - `xianmeng schema` exports all `pet-realm.*`, `battle.capture` & `auto.pet_realm_hunt` commands
//! - `parse_unit_ref`, `parse_event_kinds_csv("pet_realm_hourly_spawn")` & `PersonaStrategicReasoner` wakeup
//! - Live `RunningGateway` E2E: `pet-realm enter` -> `use-lure` -> `status` -> `engage` -> `battle capture`
//! - Zero-LLM `auto pet_realm_hunt` compliant patrol -> hidden encounter -> battle & fodder recycling

use clap::Parser;
use game_server::inventory::{grant_items, ItemGrant};
use game_server::net::{GatewayConfig, RunningGateway};
use shared_proto::{AgentEventKind, BattleSide, UnitRef};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use xianmeng_cli::cli::parse_event_kinds_csv;
use xianmeng_cli::{
    execute_cli, find_persona, parse_unit_ref, CliArgs, CliExitCode, CliOutput,
    PersonaStrategicReasoner, StrategicDecisionBackend,
};

async fn run_cli(argv: &[&str]) -> CliOutput {
    let args = CliArgs::try_parse_from(argv).unwrap_or_else(|e| panic!("clap parse {:?}: {e}", argv));
    execute_cli(args).await
}

fn data(o: &CliOutput) -> &serde_json::Value {
    o.data
        .as_ref()
        .unwrap_or_else(|| panic!("expected data in CliOutput, got {o:?}"))
}

async fn setup_account(srv: &str, user: &str, name: &str) -> (String, u64) {
    let reg = run_cli(&[
        "xianmeng-cli", "--server", srv, "auth", "register", "--username", user, "--password", "pw_ok_123",
    ])
    .await;
    assert_eq!(reg.exit_code, CliExitCode::Ok as i32, "register {user}: {reg:?}");
    let tok = data(&reg)["token"].as_str().unwrap().to_string();
    let mk = run_cli(&[
        "xianmeng-cli", "--server", srv, "--token", &tok, "auth", "create-char", "--name", name, "--class", "tianjian",
    ])
    .await;
    assert_eq!(mk.exit_code, CliExitCode::Ok as i32, "create-char {name}: {mk:?}");
    let cid = data(&mk)["char_id"].as_u64().unwrap();
    (tok, cid)
}

async fn admin_trigger_hourly_spawn(addr: std::net::SocketAddr, token: &str) -> serde_json::Value {
    let mut s = TcpStream::connect(addr).await.unwrap();
    let req = format!(
        "POST /admin/pet-realm/spawn HTTP/1.1\r\nHost: {addr}\r\nX-Admin-Token: {token}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    s.write_all(req.as_bytes()).await.unwrap();
    let mut buf = String::new();
    s.read_to_string(&mut buf).await.unwrap();
    let body = buf.split("\r\n\r\n").nth(1).unwrap_or("{}");
    serde_json::from_str(body).unwrap_or_else(|e| panic!("admin spawn JSON parse {e}: {body}"))
}

#[test]
fn pet_realm_cli_parsers_schema_and_agent_loop_hourly_wakeup_contract() {
    assert_eq!(parse_unit_ref("team_b:5").unwrap(), UnitRef { side: BattleSide::TeamB, slot: 5 });
    assert_eq!(parse_unit_ref("enemy:5").unwrap(), UnitRef { side: BattleSide::TeamB, slot: 5 });
    assert_eq!(parse_unit_ref("a:0").unwrap(), UnitRef { side: BattleSide::TeamA, slot: 0 });
    assert!(parse_unit_ref("bad").is_err());

    let kinds = parse_event_kinds_csv("s_grade_drop,pet_realm_hourly_spawn").unwrap();
    assert!(kinds.contains(&AgentEventKind::PetRealmHourlySpawn));

    // PersonaStrategicReasoner subscribes to pet_realm_hourly_spawn and dispatches pet_realm_hunt on wakeup
    let reasoner = PersonaStrategicReasoner::default();
    let trader = find_persona("market_tycoon").expect("market_tycoon persona");
    let plan = reasoner
        .decide(
            &trader,
            0,
            "PetRealmHourlySpawn",
            "prompt",
            &serde_json::json!({"cid": 1, "ag": 50000, "q": []}),
            None,
            None,
            None,
        )
        .expect("plan");
    assert!(plan.sleep_on.contains("pet_realm_hourly_spawn"));
    assert!(
        plan.cli_actions
            .iter()
            .any(|a| a.starts_with(&["auto".to_string(), "pet_realm_hunt".to_string()])),
        "trader persona must autonomously dispatch auto pet_realm_hunt on PetRealmHourlySpawn: {:?}",
        plan.cli_actions
    );
}

#[tokio::test]
async fn pet_realm_cli_full_e2e_status_enter_lure_engage_capture_and_hunt_playbook() {
    let admin_tok = "pet-realm-cli-e2e-tok".to_string();
    let gw = RunningGateway::start(GatewayConfig {
        admin_token: Some(admin_tok.clone()),
        rate_limit_burst: 500.0,
        ..GatewayConfig::default()
    })
    .await
    .expect("start gateway");
    let srv = gw.local_addr.to_string();

    // 1. `xianmeng schema` exports all new Pet Realm & Battle Capture commands
    let schema = run_cli(&["xianmeng-cli", "schema"]).await;
    assert_eq!(schema.exit_code, CliExitCode::Ok as i32);
    let cmds = data(&schema)["commands"].as_array().unwrap();
    for expected in [
        "pet-realm.status",
        "pet-realm.enter",
        "pet-realm.use-lure",
        "pet-realm.patrol",
        "pet-realm.engage",
        "battle.capture",
        "auto.pet_realm_hunt",
    ] {
        assert!(
            cmds.iter().any(|c| c.as_str() == Some(expected)),
            "schema missing '{expected}'"
        );
    }

    // 2. Setup Hunter A with capture tools + lure incense
    let (tok_a, cid_a) = setup_account(&srv, "pr_cli_hunter_a", "灵渊猎手").await;
    grant_items(
        &gw.state.db,
        &gw.state.data,
        cid_a,
        &[
            ItemGrant { item_def_id: "item_pet_capture_rope".into(), qty: 5, grade_override: None, bound_override: Some(true), initial_charges: None },
            ItemGrant { item_def_id: "item_pet_capture_jade_net".into(), qty: 3, grade_override: None, bound_override: Some(false), initial_charges: None },
            ItemGrant { item_def_id: "item_pet_lure_incense".into(), qty: 2, grade_override: None, bound_override: Some(true), initial_charges: None },
        ],
        "test_pet_realm_cli_seed",
    )
    .expect("grant capture tools");

    // 3. Enter L01 + burn lure incense + spawn hourly Bing+ boss + inspect status
    let enter_out = run_cli(&["xianmeng-cli", "--server", &srv, "--token", &tok_a, "pet-realm", "enter"]).await;
    assert_eq!(enter_out.exit_code, CliExitCode::Ok as i32, "enter: {enter_out:?}");
    assert_eq!(data(&enter_out)["map_id"], "L01");

    let lure_out = run_cli(&["xianmeng-cli", "--server", &srv, "--token", &tok_a, "pet-realm", "use-lure"]).await;
    assert_eq!(lure_out.exit_code, CliExitCode::Ok as i32, "use-lure: {lure_out:?}");
    assert_eq!(data(&lure_out)["lure_active"], true);

    let spawn_resp = admin_trigger_hourly_spawn(gw.local_addr, &admin_tok).await;
    assert_eq!(spawn_resp["ok"], true, "admin spawn failed: {spawn_resp:?}");

    let status_out = run_cli(&["xianmeng-cli", "--server", &srv, "--token", &tok_a, "pet-realm", "status"]).await;
    assert_eq!(status_out.exit_code, CliExitCode::Ok as i32, "status: {status_out:?}");
    assert_eq!(data(&status_out)["tools"]["rope_count"], 5);
    assert_eq!(data(&status_out)["tools"]["jade_net_count"], 3);
    assert_eq!(data(&status_out)["tools"]["lure_incense_count"], 1);
    let spawns = data(&status_out)["active_spawns"].as_array().unwrap();
    assert!(!spawns.is_empty(), "hourly Bing+ spawn must appear in pet-realm status");
    let spawn_id = spawns[0]["spawn_id"].as_u64().unwrap();
    let spawn_x = spawns[0]["pos_x"].as_u64().unwrap() as u16;
    let spawn_y = spawns[0]["pos_y"].as_u64().unwrap() as u16;
    let spawn_grade = spawns[0]["grade"].as_str().unwrap();
    assert!(matches!(spawn_grade, "Bing" | "Yi" | "Jia"), "expected Bing+, got {spawn_grade}");

    // Persist Hunter A next to the hourly spawn anchor so `pet-realm engage` tests the hourly Bing+ boss directly
    game_server::world::WorldManager::persist_location(
        &gw.state.db,
        cid_a,
        "L01",
        spawn_x.saturating_sub(1),
        spawn_y,
    )
    .expect("position hunter near hourly spawn");

    // 4. Engage hourly spawn -> then execute atomic `battle capture`!
    let engage_out = run_cli(&[
        "xianmeng-cli", "--server", &srv, "--token", &tok_a, "pet-realm", "engage", "--spawn-id", &spawn_id.to_string(),
    ])
    .await;
    assert_eq!(engage_out.exit_code, CliExitCode::Ok as i32, "engage: {engage_out:?}");
    let battle_id = data(&engage_out)["battle_id"].as_u64().unwrap();
    let turn = data(&engage_out)["turn"].as_u64().unwrap();
    let targets = data(&engage_out)["capturable_targets"].as_array().unwrap();
    assert!(!targets.is_empty(), "engaged hourly battle must expose capturable target");
    let target_str = targets[0]["target"].as_str().unwrap().to_string();

    let cap_out = run_cli(&[
        "xianmeng-cli", "--server", &srv, "--token", &tok_a,
        "battle", "capture",
        "--battle-id", &battle_id.to_string(),
        "--turn", &turn.to_string(),
        "--target", &target_str,
        "--tool", "item_pet_capture_jade_net",
    ])
    .await;
    assert_eq!(cap_out.exit_code, CliExitCode::Ok as i32, "battle capture: {cap_out:?}");
    let cap_evs = data(&cap_out)["capture_events"].as_array();
    let ended = data(&cap_out)["battle_ended"].as_bool().unwrap_or(false);
    assert!(
        ended || cap_evs.is_some_and(|evs| !evs.is_empty() && evs[0]["rate_bps"].as_u64().unwrap_or(0) > 0),
        "battle capture must emit CaptureAttempted telemetry: {cap_out:?}"
    );

    // 5. Setup Hunter B -> run zero-LLM `auto pet_realm_hunt` playbook (patrol -> hidden battle -> settle!)
    let (tok_b, cid_b) = setup_account(&srv, "pr_cli_hunter_b", "百兽巡使").await;
    grant_items(
        &gw.state.db,
        &gw.state.data,
        cid_b,
        &[ItemGrant { item_def_id: "item_pet_capture_rope".into(), qty: 4, grade_override: None, bound_override: Some(true), initial_charges: None }],
        "test_pet_realm_hunt_seed",
    )
    .expect("grant ropes");

    let hunt_out = run_cli(&[
        "xianmeng-cli", "--server", &srv, "--token", &tok_b,
        "auto", "pet_realm_hunt", "--steps", "36", "--max-secs", "25",
    ])
    .await;
    assert_eq!(hunt_out.exit_code, CliExitCode::Ok as i32, "pet_realm_hunt: {hunt_out:?}");
    assert_eq!(data(&hunt_out)["map_id"], "L01");
    assert!(data(&hunt_out)["steps_walked"].as_u64().unwrap_or(0) >= 6, "hunt_out={hunt_out:?}");
    assert_eq!(data(&hunt_out)["battles_fought"], 1, "36 steps past pity=22 must trigger 1 hidden battle");

    gw.shutdown();
}
