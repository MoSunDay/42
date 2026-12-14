//! Live E2E contract tests for all `xianmeng-cli life ...` subcommands against `RunningGateway`.

use clap::Parser;
use game_server::inventory::{grant_items, ItemGrant};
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

async fn setup_account(srv: &str, user: &str, name: &str) -> (String, u64) {
    let reg = run_cli(&["xianmeng-cli", "--server", srv, "auth", "register", "--username", user, "--password", "pw"]).await;
    assert_eq!(reg.exit_code, CliExitCode::Ok as i32, "register {user}: {reg:?}");
    let tok = data(&reg)["token"].as_str().unwrap().to_string();
    let mk = run_cli(&["xianmeng-cli", "--server", srv, "--token", &tok, "auth", "create-char", "--name", name, "--class", "tianjian"]).await;
    assert_eq!(mk.exit_code, CliExitCode::Ok as i32, "create-char {name}: {mk:?}");
    let cid = data(&mk)["char_id"].as_u64().unwrap();
    (tok, cid)
}

#[tokio::test]
async fn life_cli_all_subcommands_profile_learn_craft_talisman_commission_respec_e2e() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();
    let srv = gw.local_addr.to_string();

    // 1. Schema advertises all 11 life.* commands
    let schema = run_cli(&["xianmeng-cli", "schema"]).await;
    assert_eq!(schema.exit_code, CliExitCode::Ok as i32);
    let cmds = data(&schema)["commands"].as_array().unwrap();
    for expected in [
        "life.profile",
        "life.learn",
        "life.respec",
        "life.leaderboard",
        "life.craft",
        "life.talisman.craft",
        "life.talisman.use",
        "life.commissions",
        "life.commission.create",
        "life.commission.accept",
        "life.commission.cancel",
    ] {
        assert!(cmds.iter().any(|c| c.as_str() == Some(expected)), "schema missing {expected}");
    }

    let (tok_a, cid_a) = setup_account(&srv, "life_cli_alch", "青囊丹师").await;
    let (tok_b, cid_b) = setup_account(&srv, "life_cli_forge", "天工神匠").await;

    // Seed silver + herbs for tests
    gw.state.db.with_immediate_tx(|tx| {
        tx.execute("UPDATE characters SET silver = 300000 WHERE char_id IN (?1, ?2)", [cid_a as i64, cid_b as i64])?;
        Ok(())
    }).unwrap();
    grant_items(
        &gw.state.db,
        &gw.state.data,
        cid_a,
        &[ItemGrant::new("mat_spirit_herb_dew", 6)],
        "life_cli_seed",
    ).unwrap();
    grant_items(
        &gw.state.db,
        &gw.state.data,
        cid_b,
        &[ItemGrant::new("mat_spirit_herb_dew", 6)],
        "life_cli_seed",
    ).unwrap();

    // 2. Profile query & single-profession lock (learn alchemy, duplicate learn rejected with exit 2)
    let prof0 = run_cli(&["xianmeng-cli", "--server", &srv, "--token", &tok_a, "life", "profile"]).await;
    assert_eq!(prof0.exit_code, CliExitCode::Ok as i32);
    assert_eq!(data(&prof0)["ProfileSnapshot"]["current_vigor"], 120);

    let learn_a = run_cli(&["xianmeng-cli", "--server", &srv, "--token", &tok_a, "life", "learn", "--kind", "alchemy"]).await;
    assert_eq!(learn_a.exit_code, CliExitCode::Ok as i32, "{learn_a:?}");
    assert_eq!(data(&learn_a)["ProfileSnapshot"]["profession"], "alchemy");

    let dup = run_cli(&["xianmeng-cli", "--server", &srv, "--token", &tok_a, "life", "learn", "--kind", "equip"]).await;
    assert_eq!(dup.exit_code, CliExitCode::BusinessRejected as i32);

    let learn_b = run_cli(&["xianmeng-cli", "--server", &srv, "--token", &tok_b, "life", "learn", "--kind", "equip"]).await;
    assert_eq!(learn_b.exit_code, CliExitCode::Ok as i32);

    // 3. Craft Alchemy pill -> gains season_score & appears on leaderboard
    let brew = run_cli(&[
        "xianmeng-cli", "--server", &srv, "--token", &tok_a,
        "life", "craft", "--action", "brew", "--recipe", "alchemy_heal_bing",
    ]).await;
    assert_eq!(brew.exit_code, CliExitCode::Ok as i32, "{brew:?}");
    assert!(data(&brew)["ActionResult"]["score_gained"].as_u64().unwrap() > 0);

    let lb = run_cli(&[
        "xianmeng-cli", "--server", &srv, "--token", &tok_a,
        "life", "leaderboard", "--kind", "alchemy",
    ]).await;
    assert_eq!(lb.exit_code, CliExitCode::Ok as i32);
    assert_eq!(data(&lb)["LeaderboardPage"]["total_ranked"], 1);

    // 4. Vigor Talisman craft & use via CLI (Account B has 120 vigor -> craft 1 (-100) -> use 1 (+80) -> 100)
    let t_craft = run_cli(&[
        "xianmeng-cli", "--server", &srv, "--token", &tok_b,
        "life", "talisman", "craft", "--count", "1",
    ]).await;
    assert_eq!(t_craft.exit_code, CliExitCode::Ok as i32, "{t_craft:?}");
    assert_eq!(data(&t_craft)["TalismanCrafted"]["current_vigor"], 20);

    let t_use = run_cli(&[
        "xianmeng-cli", "--server", &srv, "--token", &tok_b,
        "life", "talisman", "use", "--count", "1",
    ]).await;
    assert_eq!(t_use.exit_code, CliExitCode::Ok as i32, "{t_use:?}");
    assert_eq!(data(&t_use)["TalismanUsed"]["current_vigor"], 100);

    // 5. Cross-track Commission: EquipForge B creates Alchemy order, lists open, Alchemy A accepts & settles!
    let c_create = run_cli(&[
        "xianmeng-cli", "--server", &srv, "--token", &tok_b,
        "life", "commission", "create", "--action", "brew", "--recipe", "alchemy_heal_bing", "--fee", "15000",
    ]).await;
    assert_eq!(c_create.exit_code, CliExitCode::Ok as i32, "{c_create:?}");
    let order_id = data(&c_create)["CommissionUpdated"]["order"]["commission_id"].as_u64().unwrap();

    let c_list = run_cli(&[
        "xianmeng-cli", "--server", &srv, "--token", &tok_a,
        "life", "commissions", "--open", "--kind", "alchemy",
    ]).await;
    assert_eq!(c_list.exit_code, CliExitCode::Ok as i32);
    assert!(!data(&c_list)["result"]["CommissionList"]["orders"].as_array().unwrap().is_empty());

    let id_str = order_id.to_string();
    let c_accept = run_cli(&[
        "xianmeng-cli", "--server", &srv, "--token", &tok_a,
        "life", "commission", "accept", "--id", &id_str,
    ]).await;
    assert_eq!(c_accept.exit_code, CliExitCode::Ok as i32, "{c_accept:?}");
    assert_eq!(data(&c_accept)["CommissionUpdated"]["order"]["status"], "completed");

    // 6. Commission cancel flow
    let c2 = run_cli(&[
        "xianmeng-cli", "--server", &srv, "--token", &tok_b,
        "life", "commission", "create", "--action", "brew", "--recipe", "alchemy_heal_bing", "--fee", "10000",
    ]).await;
    assert_eq!(c2.exit_code, CliExitCode::Ok as i32);
    let c2_id = data(&c2)["CommissionUpdated"]["order"]["commission_id"].as_u64().unwrap().to_string();
    let c2_cancel = run_cli(&[
        "xianmeng-cli", "--server", &srv, "--token", &tok_b,
        "life", "commission", "cancel", "--id", &c2_id,
    ]).await;
    assert_eq!(c2_cancel.exit_code, CliExitCode::Ok as i32);
    assert_eq!(data(&c2_cancel)["CommissionUpdated"]["order"]["status"], "cancelled");

    // 7. Respec requires --confirmed (unconfirmed rejected with exit 2; confirmed succeeds & wipes season_score)
    let bad_respec = run_cli(&[
        "xianmeng-cli", "--server", &srv, "--token", &tok_b,
        "life", "respec", "--kind", "artifact",
    ]).await;
    assert_eq!(bad_respec.exit_code, CliExitCode::BusinessRejected as i32);

    // Confirmed respec immediately after learning is blocked by 7-day anti-flip cooldown (exit 2)
    let cd_respec = run_cli(&[
        "xianmeng-cli", "--server", &srv, "--token", &tok_b,
        "life", "respec", "--kind", "artifact", "--confirmed",
    ]).await;
    assert_eq!(cd_respec.exit_code, CliExitCode::BusinessRejected as i32);

    // After 7-day cooldown elapses, confirmed respec succeeds & switches profession cleanly
    gw.state.db.with_immediate_tx(|tx| {
        tx.execute("UPDATE character_life_profiles SET last_respec_at = 1000 WHERE char_id = ?1", [cid_b as i64])?;
        Ok(())
    }).unwrap();

    let ok_respec = run_cli(&[
        "xianmeng-cli", "--server", &srv, "--token", &tok_b,
        "life", "respec", "--kind", "artifact", "--confirmed",
    ]).await;
    assert_eq!(ok_respec.exit_code, CliExitCode::Ok as i32, "{ok_respec:?}");
    assert_eq!(data(&ok_respec)["ProfileSnapshot"]["profession"], "artifact_craft");

    gw.shutdown();
}
