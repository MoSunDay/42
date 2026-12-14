use clap::Parser;
use game_core::{generate_equipment, DeterministicRng};
use game_data::{EnlightenmentSchool, EquipSlot, GameData, GemKind, Grade};
use game_server::auth::AuthCharService;
use game_server::db::{ArtifactRow, EquipmentRow};
use game_server::net::{GatewayConfig, RunningGateway};
use serde_json::{json, Value};
use xianmeng_cli::{execute_cli, CliArgs, CliExitCode, CliOutput};

async fn run_argv(argv: &[&str]) -> CliOutput {
    let args = CliArgs::try_parse_from(argv).expect("parse playbook argv");
    let out = execute_cli(args).await;
    let line = out.to_single_line_json();
    assert!(!line.contains('\n'), "CLI output must be single-line JSON");
    let _: Value = serde_json::from_str(&line).expect("valid JSON");
    out
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn playbooks_complete_all_7_daily_activities_zero_llm_and_war_prep_and_ambush_interrupt() {
    let gw = RunningGateway::start(GatewayConfig::default())
        .await
        .expect("start live gateway");
    gw.state.daily.set_override_day(Some(888));
    let data = GameData::load_embedded().expect("game data");
    let server = gw.local_addr.to_string();

    // Spawn 2 world challenge waves so both Star Mansions (3/day) and Hexagram Trials (2/day) have plenty of spawns!
    gw.state.challenges.spawn_wave(&data, 1);
    gw.state.challenges.spawn_wave(&data, 2);

    let sess_file = std::env::temp_dir().join(format!("xianmeng_pb_{}.json", std::process::id()));
    let _ = std::fs::remove_file(&sess_file);
    let sess = sess_file.to_string_lossy().to_string();

    // Register + create character via CLI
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
            "pb_runner",
            "--password",
            "pw",
        ])
        .await
        .exit_code,
        0
    );
    let created = run_argv(&[
        "xianmeng-cli",
        "--session-file",
        &sess,
        "auth",
        "create-char",
        "--name",
        "自动宏剑尊",
        "--class",
        "tianjian",
    ])
    .await;
    assert_eq!(created.exit_code, 0);
    let char_id = created.data.as_ref().unwrap()["char_id"].as_u64().unwrap();

    // ==================== 1. `auto tower --until-cap --profile balanced` (10/10 floors) ====================
    let tower = run_argv(&[
        "xianmeng-cli",
        "--session-file",
        &sess,
        "auto",
        "tower",
        "--until-cap",
        "--profile",
        "balanced",
    ])
    .await;
    assert_eq!(tower.exit_code, 0, "tower failed: {tower:?}");
    let td = tower.data.as_ref().unwrap();
    assert_eq!(td["completed"].as_bool(), Some(true));
    assert!(td["floors_count"].as_u64().unwrap() >= 10);
    assert_eq!(td["llm_calls"].as_u64(), Some(0));

    // ==================== 2. `auto taixu_labyrinth --strategy greedy-chest` (25 steps + Boss!) ====================
    let taixu = run_argv(&[
        "xianmeng-cli",
        "--session-file",
        &sess,
        "auto",
        "taixu_labyrinth",
        "--strategy",
        "greedy-chest",
    ])
    .await;
    assert_eq!(taixu.exit_code, 0, "taixu failed: {taixu:?}");
    let tx = taixu.data.as_ref().unwrap();
    assert_eq!(tx["completed"].as_bool(), Some(true));
    assert_eq!(tx["steps_executed"].as_u64(), Some(25));
    assert_eq!(tx["boss_defeated"].as_bool(), Some(true));
    assert_eq!(tx["llm_calls"].as_u64(), Some(0));

    // ==================== 3. `auto five_peaks_purge --match-team --profile aggressive` ====================
    let peaks = run_argv(&[
        "xianmeng-cli",
        "--session-file",
        &sess,
        "auto",
        "five_peaks_purge",
        "--match-team",
        "--profile",
        "aggressive",
    ])
    .await;
    // Accepts either 0 (normal clear) or 3 (S-grade drop interrupt on clear!)
    assert!(
        peaks.exit_code == 0 || peaks.exit_code == 3,
        "five_peaks failed: {peaks:?}"
    );
    assert_eq!(peaks.data.as_ref().unwrap()["completed"].as_bool(), Some(true));

    // ==================== 4A. `auto hunt --mode star_mansions --maps all` (3/3 cap) ====================
    let star = run_argv(&[
        "xianmeng-cli",
        "--session-file",
        &sess,
        "auto",
        "hunt",
        "--mode",
        "star_mansions",
        "--maps",
        "all",
        "--max-wait",
        "15",
    ])
    .await;
    assert!(star.exit_code == 0 || star.exit_code == 3, "star hunt failed: {star:?}");
    assert!(star.data.as_ref().unwrap()["clears"].as_u64().unwrap() >= 1);
    // If an S-grade drop interrupted early, finish remaining star mansion cap
    if star.exit_code == 3 {
        let _ = run_argv(&[
            "xianmeng-cli",
            "--session-file",
            &sess,
            "auto",
            "hunt",
            "--mode",
            "star_mansions",
            "--maps",
            "all",
            "--max-wait",
            "15",
        ])
        .await;
    }

    // ==================== 4B. `auto hunt --mode hexagram_trials --maps pvp` (2/2 cap) ====================
    let hex = run_argv(&[
        "xianmeng-cli",
        "--session-file",
        &sess,
        "auto",
        "hunt",
        "--mode",
        "hexagram_trials",
        "--maps",
        "pvp",
        "--max-wait",
        "15",
    ])
    .await;
    assert!(hex.exit_code == 0 || hex.exit_code == 3, "hex hunt failed: {hex:?}");
    assert!(hex.data.as_ref().unwrap()["clears"].as_u64().unwrap() >= 1);
    if hex.exit_code == 3 {
        let _ = run_argv(&[
            "xianmeng-cli",
            "--session-file",
            &sess,
            "auto",
            "hunt",
            "--mode",
            "hexagram_trials",
            "--maps",
            "pvp",
            "--max-wait",
            "15",
        ])
        .await;
    }

    // ==================== 5. `auto escort --map M06 --on-ambush alert` (3/3 cap) ====================
    for _ in 0..3 {
        let esc = run_argv(&[
            "xianmeng-cli",
            "--session-file",
            &sess,
            "auto",
            "escort",
            "--map",
            "M06",
            "--on-ambush",
            "alert",
        ])
        .await;
        assert_eq!(esc.exit_code, 0, "escort failed: {esc:?}");
        assert_eq!(esc.data.as_ref().unwrap()["completed"].as_bool(), Some(true));
    }

    // ==================== 6. `auto spar --until-cap` (2/2 cap) ====================
    let spar = run_argv(&[
        "xianmeng-cli",
        "--session-file",
        &sess,
        "auto",
        "spar",
        "--until-cap",
    ])
    .await;
    assert_eq!(spar.exit_code, 0, "spar failed: {spar:?}");
    assert_eq!(spar.data.as_ref().unwrap()["clears"].as_u64(), Some(2));

    // Verify via compact `state summary` that ALL 7 daily activities have been driven cleanly!
    let summary = run_argv(&["xianmeng-cli", "--session-file", &sess, "state", "summary"]).await;
    assert_eq!(summary.exit_code, 0);
    let q_arr = summary.data.as_ref().unwrap()["q"].as_array().unwrap();
    assert_eq!(q_arr.len(), 7);
    for q in q_arr {
        let id = q[0].as_str().unwrap();
        let rem = q[1].as_u64().unwrap();
        let lim = q[2].as_u64().unwrap();
        assert!(
            rem < lim,
            "activity {id} must have progressed cleanly via Playbook Runner (rem={rem}, lim={lim})"
        );
    }

    // ==================== 7. `auto prepare-war --plan @war-plan.json` ====================
    // Create guild & open war epoch 1 registration
    assert_eq!(
        run_argv(&[
            "xianmeng-cli",
            "--session-file",
            &sess,
            "guild",
            "create",
            "--name",
            "天枢仙盟",
        ])
        .await
        .exit_code,
        0
    );
    gw.state
        .guild_war
        .open_registration(&gw.state.db, &gw.state.guilds, 1)
        .unwrap();

    // Seed S weapon (equipped), Lv1..7 gems (extra Lv1 for synth), 1 jade, 1 stone, 1 new artifact + 1 matching recharge copy
    let mut rng = DeterministicRng::new(20_26_45);
    let s_wpn_id = 830_001u64;
    let s_wpn = generate_equipment(&data, s_wpn_id, EquipSlot::Weapon, Grade::Jia, &mut rng).unwrap();
    gw.state
        .db
        .tx_insert_equipment(&EquipmentRow {
            item_id: s_wpn_id as i64,
            owner_char_id: char_id as i64,
            slot: "weapon".into(),
            name: s_wpn.name.clone(),
            grade: "S".into(),
            appearance_id: "app_weapon_qingfeng_sword".into(),
            identified: true,
            primary_value: s_wpn.primary_value as i64,
            secondary_value: s_wpn.secondary_value as i64,
            affixes_json: serde_json::to_string(&s_wpn.affixes).unwrap(),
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
            tradable: true,
            location: "bag".into(),
            destroyed_epoch: None,
            version: 1,
            crafter_name: None,
            crafter_badge: None,
            guaranteed_min_grade: None,
        })
        .unwrap();
    assert_eq!(
        run_argv(&[
            "xianmeng-cli",
            "--session-file",
            &sess,
            "equip",
            "--item-id",
            &s_wpn_id.to_string(),
        ])
        .await
        .exit_code,
        0
    );

    AuthCharService::grant_gems(&gw.state.db, &data, char_id, GemKind::Chiyang, 1, 3).unwrap();
    for lv in 2..=7u8 {
        AuthCharService::grant_gems(&gw.state.db, &data, char_id, GemKind::Chiyang, lv, 1).unwrap();
    }
    gw.state
        .db
        .tx_grant_spirit_anchor_jades(char_id as i64, 1)
        .unwrap();
    AuthCharService::grant_enlightenment_stones(
        &gw.state.db,
        char_id,
        EnlightenmentSchool::Yanyang,
        Grade::Yi,
        1,
    )
    .unwrap();

    let war_art_id = 830_100u64;
    let war_art_sac = 830_101u64;
    for (id, ch) in [(war_art_id, 4), (war_art_sac, 4)] {
        gw.state
            .db
            .tx_insert_artifact(&ArtifactRow {
                item_id: id as i64,
                owner_char_id: char_id as i64,
                artifact_id: "art_taiqing_vase".into(),
                grade: "S".into(),
                charges: ch,
                max_charges: 30,
                equipped_slot: None,
                locked_for_listing: false,
                consumed: false,
                tradable: true,
                version: 1,
            })
            .unwrap();
    }

    let plan_path = std::env::temp_dir().join(format!("war_plan_{}.json", std::process::id()));
    let plan_json = json!({
        "talents": [
            { "talent_id": "tj_single_focus", "rank": 3 },
            { "talent_id": "tj_execute_fury", "rank": 2 },
            { "talent_id": "tj_guard_mastery", "rank": 1 }
        ],
        "gems_synth": [{ "kind": "chiyang", "level": 1, "count": 1 }],
        "gems_socket": [
            { "equip_id": s_wpn_id, "kind": "chiyang", "level": 1 },
            { "equip_id": s_wpn_id, "kind": "chiyang", "level": 2 },
            { "equip_id": s_wpn_id, "kind": "chiyang", "level": 3 },
            { "equip_id": s_wpn_id, "kind": "chiyang", "level": 4 },
            { "equip_id": s_wpn_id, "kind": "chiyang", "level": 5 },
            { "equip_id": s_wpn_id, "kind": "chiyang", "level": 6 }
        ],
        "activate_potential": [{ "equip_id": s_wpn_id, "confirm": true }],
        "jade_extend": [s_wpn_id],
        "enlighten": [{ "equip_id": s_wpn_id, "school": "yanyang", "grade": "A" }],
        "artifact_loadout": [{ "slot": 2, "item_id": war_art_id }],
        "recharge_all_matching_artifacts": true,
        "war_signup_map": "M06"
    });
    std::fs::write(&plan_path, serde_json::to_string_pretty(&plan_json).unwrap()).unwrap();
    let plan_arg = format!("@{}", plan_path.display());

    let prep = run_argv(&[
        "xianmeng-cli",
        "--session-file",
        &sess,
        "auto",
        "prepare-war",
        "--plan",
        &plan_arg,
    ])
    .await;
    assert_eq!(prep.exit_code, 0, "prepare-war failed: {prep:?}");
    let pd = prep.data.as_ref().unwrap();
    assert_eq!(pd["steps_skipped"].as_u64(), Some(0), "skipped: {pd}");
    assert!(pd["steps_succeeded"].as_u64().unwrap() >= 13);
    // Verify slot 2 art_taiqing_vase was auto-recharged from 4 -> 12 (+8 S-grade sacrifice)!
    let slot2_ch = pd["state"]["art"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a[0].as_u64() == Some(2))
        .unwrap()[2]
        .as_u64()
        .unwrap();
    assert_eq!(slot2_ch, 12);

    // ==================== 8. Boss-Rush Taixu + Live Ambush Interrupt (`Exit Code 3`) during Escort ====================
    let sess2_file = std::env::temp_dir().join(format!("xianmeng_pb2_{}.json", std::process::id()));
    let _ = std::fs::remove_file(&sess2_file);
    let sess2 = sess2_file.to_string_lossy().to_string();
    assert_eq!(
        run_argv(&[
            "xianmeng-cli",
            "--server",
            &server,
            "--session-file",
            &sess2,
            "auth",
            "register",
            "--username",
            "pb_victim",
            "--password",
            "pw",
        ])
        .await
        .exit_code,
        0
    );
    let c2 = run_argv(&[
        "xianmeng-cli",
        "--session-file",
        &sess2,
        "auth",
        "create-char",
        "--name",
        "护航散修",
        "--class",
        "jishi",
    ])
    .await;
    let victim_cid = c2.data.as_ref().unwrap()["char_id"].as_u64().unwrap();

    // Test BossRush strategy on Taixu Labyrinth
    let boss_rush = run_argv(&[
        "xianmeng-cli",
        "--session-file",
        &sess2,
        "auto",
        "taixu_labyrinth",
        "--strategy",
        "boss-rush",
    ])
    .await;
    assert_eq!(boss_rush.exit_code, 0);
    assert_eq!(boss_rush.data.as_ref().unwrap()["boss_defeated"].as_bool(), Some(true));

    // Spawn victim running `auto escort --map M07 --on-ambush alert` while attacker ambushes them mid-route!
    let sess2_clone = sess2.clone();
    let escort_task = tokio::spawn(async move {
        run_argv(&[
            "xianmeng-cli",
            "--session-file",
            &sess2_clone,
            "auto",
            "escort",
            "--map",
            "M07",
            "--on-ambush",
            "alert",
        ])
        .await
    });

    tokio::time::sleep(std::time::Duration::from_millis(70)).await;
    assert_eq!(
        run_argv(&["xianmeng-cli", "--session-file", &sess, "move", "--map", "M07"])
            .await
            .exit_code,
        0
    );
    let _ = run_argv(&[
        "xianmeng-cli",
        "--session-file",
        &sess,
        "pvp",
        "challenge",
        "--target-char-id",
        &victim_cid.to_string(),
    ])
    .await;

    let esc_res = escort_task.await.unwrap();
    assert_eq!(
        esc_res.exit_code,
        CliExitCode::EventInterrupt as i32,
        "ambushed escort with --on-ambush alert MUST interrupt with exit 3: {esc_res:?}"
    );
    assert_eq!(
        esc_res.data.as_ref().unwrap()["interrupt_reason"].as_str(),
        Some("ambush")
    );

    let _ = std::fs::remove_file(&sess_file);
    let _ = std::fs::remove_file(&sess2_file);
    let _ = std::fs::remove_file(&plan_path);
}
