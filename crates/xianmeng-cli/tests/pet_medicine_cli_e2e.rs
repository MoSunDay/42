use clap::Parser;
use game_core::{generate_pet, DeterministicRng};
use game_data::{GameData, Grade};
use game_server::net::{GatewayConfig, RunningGateway};
use game_server::db::params;
use serde_json::{json, Value};
use xianmeng_cli::{estimate_tokens, execute_cli, CliArgs, CliOutput};

async fn run_argv(argv: &[&str]) -> CliOutput {
    let args = CliArgs::try_parse_from(argv).expect("parse argv");
    let out = execute_cli(args).await;
    let line = out.to_single_line_json();
    assert!(!line.contains('\n'));
    let _: Value = serde_json::from_str(&line).expect("valid JSON");
    out
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cli_pet_equip_wash_medicine_restock_and_5_pet_compact_summary_under_500_tokens() {
    let gw = RunningGateway::start(GatewayConfig::default())
        .await
        .expect("start gateway");
    let data = GameData::load_embedded().unwrap();
    let server = gw.local_addr.to_string();

    let sess_file = std::env::temp_dir().join(format!("xm_pet_med_{}.json", std::process::id()));
    let _ = std::fs::remove_file(&sess_file);
    let sess = sess_file.to_string_lossy().to_string();

    assert_eq!(
        run_argv(&[
            "xianmeng-cli",
            "--server",
            &server,
            "--session-file",
            &sess,
            "auth",
            "register",
            "--username",
            "pet_master",
            "--password",
            "pw",
        ])
        .await
        .exit_code,
        0
    );
    let cr = run_argv(&[
        "xianmeng-cli",
        "--session-file",
        &sess,
        "auth",
        "create-char",
        "--name",
        "驭兽真君",
        "--class",
        "jishi",
    ])
    .await;
    let cid = cr.data.as_ref().unwrap()["char_id"].as_u64().unwrap();

    // Seed 4 additional pets (so total 5!) + 3 wash pills in DB
    let mut rng = DeterministicRng::new(20_26_47);
    let extra_ids: Vec<(u64, &str, &str)> = vec![
        (950_001, "pet_cangyuan_chi", "physical_burst"),
        (950_002, "pet_jiuwei_fox", "magic_finisher"),
        (950_003, "pet_xuanjia_turtle", "turtle_tank"),
        (950_004, "pet_moyu_golem", "shield_guard"),
    ];
    gw.state
        .db
        .with_immediate_tx(|tx| {
            tx.execute(
                "UPDATE characters SET wash_pills = 3 WHERE char_id = ?1",
                [cid as i64],
            )?;
            for (pid, arch, role_s) in &extra_ids {
                let p = generate_pet(&data, *pid, arch, Grade::Yi, &mut rng).unwrap();
                tx.execute(
                    "INSERT INTO character_pets (
                        pet_id, owner_char_id, archetype_id, name, role, grade, aptitude,
                        traits_json, loadout_slot, locked_for_listing, tradable, version, updated_at
                     ) VALUES (?1, ?2, ?3, ?4, ?5, 'A', ?6, ?7, NULL, 0, 1, 1, 1000)",
                    params![
                        *pid as i64,
                        cid as i64,
                        p.archetype_id,
                        p.name,
                        *role_s,
                        p.aptitude as i64,
                        serde_json::to_string(&p.traits).unwrap()
                    ],
                )?;
            }
            Ok(())
        })
        .unwrap();

    // 1. Equip all 4 extra pets into slots 1..=4 via `xianmeng-cli pet equip`
    for (idx, (pid, _, _)) in extra_ids.iter().enumerate() {
        let out = run_argv(&[
            "xianmeng-cli",
            "--session-file",
            &sess,
            "pet",
            "equip",
            "--pet-id",
            &pid.to_string(),
            "--slot",
            &(idx + 1).to_string(),
        ])
        .await;
        assert_eq!(out.exit_code, 0, "pet equip failed: {out:?}");
    }

    // 2. Wash pet aptitude via `xianmeng-cli pet wash`
    let wash = run_argv(&[
        "xianmeng-cli",
        "--session-file",
        &sess,
        "pet",
        "wash",
        "--pet-id",
        "950001",
    ])
    .await;
    assert_eq!(wash.exit_code, 0, "pet wash failed: {wash:?}");

    // 3. Check `medicine restock --min-total 10` (starter has 10 heal + 10 mp = 20 >= 10 -> war_ready!)
    let med = run_argv(&[
        "xianmeng-cli",
        "--session-file",
        &sess,
        "medicine",
        "restock",
        "--min-total",
        "10",
    ])
    .await;
    assert_eq!(med.exit_code, 0);
    assert_eq!(med.data.as_ref().unwrap()["war_ready"].as_bool(), Some(true));
    assert!(med.data.as_ref().unwrap()["total_medicines"].as_u64().unwrap() >= 20);

    // 4. Compact `state summary` MUST include all 5 pets + 4-category medicine counts AND stay < 500 tokens!
    let sum = run_argv(&["xianmeng-cli", "--session-file", &sess, "state", "summary"]).await;
    assert_eq!(sum.exit_code, 0);
    let line = sum.to_single_line_json();
    let toks = estimate_tokens(&line);
    assert!(
        toks < 500,
        "5-pet + 4-medicine state summary MUST stay < 500 tokens (got {toks}): {line}"
    );
    let d = sum.data.as_ref().unwrap();
    assert_eq!(d["pets"].as_array().unwrap().len(), 5);
    assert_eq!(d["med"].as_array().unwrap().len(), 4);

    // 5. `auto prepare-war` verifies >= 10 medicines & 5-pet loadout cleanly!
    let plan_path = std::env::temp_dir().join(format!("wp_47_{}.json", std::process::id()));
    std::fs::write(
        &plan_path,
        json!({
            "recharge_all_matching_artifacts": true,
            "ensure_min_medicines": 10,
            "verify_pet_loadout": true
        })
        .to_string(),
    )
    .unwrap();
    let prep = run_argv(&[
        "xianmeng-cli",
        "--session-file",
        &sess,
        "auto",
        "prepare-war",
        "--plan",
        &format!("@{}", plan_path.display()),
    ])
    .await;
    assert_eq!(prep.exit_code, 0);
    let succ = prep.data.as_ref().unwrap()["succeeded"].as_array().unwrap();
    assert!(succ.iter().any(|s| s.as_str().unwrap_or("").starts_with("medicine_ready:")));
    assert!(succ.iter().any(|s| s.as_str().unwrap_or("").starts_with("pet_loadout_verified:5/5")));

    let _ = std::fs::remove_file(&sess_file);
    let _ = std::fs::remove_file(&plan_path);
}
