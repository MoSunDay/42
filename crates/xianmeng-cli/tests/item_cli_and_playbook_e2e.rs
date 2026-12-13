//! Live E2E contract tests for unified `xianmeng-cli item ...`, `status --json`,
//! `market list-stack`, and upgraded `auto prepare-war` item hooks against `RunningGateway`.

use clap::Parser;
use game_data::Grade;
use game_server::inventory::{grant_items, ItemGrant};
use game_server::net::{GatewayConfig, RunningGateway};
use xianmeng_cli::{estimate_tokens, execute_cli, CliArgs, CliExitCode, CliOutput};

async fn run_cli(argv: &[&str]) -> CliOutput {
    let args = CliArgs::try_parse_from(argv).unwrap_or_else(|e| panic!("clap parse {:?}: {e}", argv));
    execute_cli(args).await
}

fn data(o: &CliOutput) -> &serde_json::Value {
    o.data.as_ref().unwrap_or_else(|| panic!("expected data in CliOutput, got {o:?}"))
}

#[tokio::test]
async fn unified_item_cli_commands_status_market_stack_and_war_prep_e2e() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();
    let srv = gw.local_addr.to_string();

    // 1. Offline schema & `item info` metadata inspection
    let schema = run_cli(&["xianmeng-cli", "schema"]).await;
    assert_eq!(schema.exit_code, CliExitCode::Ok as i32);
    let cmds = data(&schema)["commands"].as_array().unwrap();
    for expected in ["status", "item.list", "item.info", "item.open", "item.stash", "item.withdraw", "item.sort", "item.salvage-bound", "market.list-stack"] {
        assert!(cmds.iter().any(|c| c.as_str() == Some(expected)), "schema missing '{expected}'");
    }

    let info = run_cli(&["xianmeng-cli", "item", "info", "gem_chiyang_lv07"]).await;
    assert_eq!(info.exit_code, CliExitCode::Ok as i32);
    assert_eq!(data(&info)["item_def_id"], "gem_chiyang_lv07");
    assert_eq!(data(&info)["category"], "gem");
    assert_eq!(data(&info)["sub_category"], "gem_patk");

    // 2. Register & create character via CLI
    let reg = run_cli(&["xianmeng-cli", "--server", &srv, "auth", "register", "--username", "cli_item_u", "--password", "pw"]).await;
    assert_eq!(reg.exit_code, CliExitCode::Ok as i32);
    let tok = data(&reg)["token"].as_str().unwrap().to_string();

    let mk = run_cli(&["xianmeng-cli", "--server", &srv, "--token", &tok, "auth", "create-char", "--name", "百宝行者", "--class", "tianjian"]).await;
    assert_eq!(mk.exit_code, CliExitCode::Ok as i32);
    let cid = data(&mk)["char_id"].as_u64().unwrap();

    // 3. Seed diverse XianItem assets across categories (gems, boxes, materials, elixirs, bound Ding gear)
    grant_items(
        &gw.state.db,
        &gw.state.data,
        cid,
        &[
            ItemGrant::new("gem_chiyang_lv06", 6),
            ItemGrant::new("mat_jianzhong_star_steel", 12),
            ItemGrant::new("box_gem_pouch_lv1_3", 2),
            ItemGrant::new("box_minor_artifact_choice", 1),
            ItemGrant::new("elixir_burn_renewal", 3),
            ItemGrant::new("elixir_pet_upgrade", 2),
            ItemGrant::new("eq_weapon_pojun_greatsword", 1).with_grade(Grade::Ding),
        ],
        "seed_cli_item_e2e",
    )
    .unwrap();

    // 4. Verify `state summary` stays < 500 tokens AND includes compact `inv`, plus `status --json`
    let sum = run_cli(&["xianmeng-cli", "--server", &srv, "--token", &tok, "state", "summary"]).await;
    assert_eq!(sum.exit_code, CliExitCode::Ok as i32);
    assert!(estimate_tokens(&sum.to_single_line_json()) < 500, "state summary must stay < 500 tokens");
    assert!(data(&sum)["inv"].is_array());

    let st = run_cli(&["xianmeng-cli", "--server", &srv, "--token", &tok, "status", "--json"]).await;
    assert_eq!(st.exit_code, CliExitCode::Ok as i32);
    assert!(data(&st)["inventory"]["stacks"].as_array().unwrap().len() >= 5);

    // 5. `item list` filtering by category & tradable
    let ls_gem = run_cli(&["xianmeng-cli", "--server", &srv, "--token", &tok, "item", "list", "--category", "gem", "--tradable"]).await;
    assert_eq!(ls_gem.exit_code, CliExitCode::Ok as i32);
    assert!(data(&ls_gem)["items"].as_array().unwrap().iter().any(|x| x["item_def_id"] == "gem_chiyang_lv06"));

    // 6. `item stash` & `item withdraw` + `item list --container warehouse`
    let stash = run_cli(&["xianmeng-cli", "--server", &srv, "--token", &tok, "item", "stash", "mat_jianzhong_star_steel", "--qty", "4"]).await;
    assert_eq!(stash.exit_code, CliExitCode::Ok as i32);
    let ls_wh = run_cli(&["xianmeng-cli", "--server", &srv, "--token", &tok, "item", "list", "--container", "warehouse"]).await;
    assert_eq!(ls_wh.exit_code, CliExitCode::Ok as i32);
    assert_eq!(data(&ls_wh)["items"][0]["item_def_id"], "mat_jianzhong_star_steel");
    assert_eq!(data(&ls_wh)["items"][0]["count"], 4);

    let withdraw = run_cli(&["xianmeng-cli", "--server", &srv, "--token", &tok, "item", "withdraw", "mat_jianzhong_star_steel", "--qty", "2"]).await;
    assert_eq!(withdraw.exit_code, CliExitCode::Ok as i32);

    // 7. `item open` on PlayerChoice container + `item sort`
    let open_choice = run_cli(&[
        "xianmeng-cli", "--server", &srv, "--token", &tok,
        "item", "open", "box_minor_artifact_choice", "--qty", "1", "--choice", "art_chengfeng_seal",
    ]).await;
    assert_eq!(open_choice.exit_code, CliExitCode::Ok as i32);

    let sorted = run_cli(&["xianmeng-cli", "--server", &srv, "--token", &tok, "item", "sort", "--container", "bag"]).await;
    assert_eq!(sorted.exit_code, CliExitCode::Ok as i32);

    // 8. `market list-stack <item_def_id> <qty> <unit_price>` (compliant vs bound redline)
    let list_ok = run_cli(&[
        "xianmeng-cli", "--server", &srv, "--token", &tok,
        "market", "list-stack", "gem_chiyang_lv06", "2", "3500",
    ]).await;
    assert_eq!(list_ok.exit_code, CliExitCode::Ok as i32);
    assert!(data(&list_ok)["listing_id"].as_u64().unwrap() > 0);
    assert_eq!(data(&list_ok)["total_price_silver"], 7000);

    let list_bad = run_cli(&[
        "xianmeng-cli", "--server", &srv, "--token", &tok,
        "market", "list-stack", "box_gem_pouch_lv1_3", "1", "1000",
    ]).await;
    assert_eq!(list_bad.exit_code, CliExitCode::BusinessRejected as i32);

    // 9. `item salvage-bound` salvages Ding weapon cleanly
    let salv = run_cli(&["xianmeng-cli", "--server", &srv, "--token", &tok, "item", "salvage-bound"]).await;
    assert_eq!(salv.exit_code, CliExitCode::Ok as i32);
    assert!(data(&salv)["salvaged_targets"].as_u64().unwrap() >= 1);

    // 10. Upgraded `auto prepare-war` with unified item hooks (auto-open boxes, list surplus, stash mats, sort, audit elixirs)
    let plan_path = std::env::temp_dir().join(format!("xianmeng_war_item_plan_{}.json", std::process::id()));
    std::fs::write(
        &plan_path,
        r#"{
            "open_random_containers": true,
            "salvage_bound_wu_ding": true,
            "list_surplus_stacks": [
                { "item_def_id": "gem_chiyang_lv06", "keep_min": 2, "unit_price_silver": 4000 }
            ],
            "stash_materials": true,
            "sort_bag": true,
            "ensure_min_burn_renewal": 2,
            "ensure_min_pet_upgrade": 2
        }"#,
    )
    .unwrap();
    let plan_arg = format!("@{}", plan_path.display());
    let prep = run_cli(&["xianmeng-cli", "--server", &srv, "--token", &tok, "auto", "prepare-war", "--plan", &plan_arg]).await;
    let _ = std::fs::remove_file(&plan_path);
    assert_eq!(prep.exit_code, CliExitCode::Ok as i32, "war prep failed: {prep:?}");
    let succ: Vec<&str> = data(&prep)["succeeded"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    assert!(succ.iter().any(|s| s.starts_with("open_box(box_gem_pouch_lv1_3")), "expected auto box open: {succ:?}");
    assert!(succ.iter().any(|s| s.starts_with("list_surplus(gem_chiyang_lv06")), "expected surplus stack listing: {succ:?}");
    assert!(succ.iter().any(|s| s.starts_with("stash_mat(")), "expected material stash: {succ:?}");
    assert!(succ.iter().any(|s| s.starts_with("sort_bag")), "expected bag sort: {succ:?}");
    assert!(succ.iter().any(|s| s.starts_with("reserve_ok(elixir_burn_renewal")), "expected elixir reserve audit: {succ:?}");
    assert!(succ.iter().any(|s| s.starts_with("reserve_ok(elixir_pet_upgrade")), "expected pet pill reserve audit: {succ:?}");

    gw.shutdown();
}
