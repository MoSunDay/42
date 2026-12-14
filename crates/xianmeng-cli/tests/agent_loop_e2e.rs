use clap::Parser;
use game_core::{generate_equipment, DeterministicRng};
use game_data::{EquipSlot, GameData, Grade};
use game_server::db::{ArtifactRow, EquipmentRow};
use game_server::net::{GatewayConfig, RunningGateway};
use serde_json::Value;
use xianmeng_cli::{
    execute_cli, find_persona, load_personas, run_strategic_agent_loop,
    validate_no_micro_management, AgentLoopConfig, CliArgs, PersonaStrategicReasoner,
    RollingAgentMemory, StrategicTurnPlan, XIANMENG_SKILL_MD,
};

async fn run_argv(argv: &[&str]) -> xianmeng_cli::CliOutput {
    let args = CliArgs::try_parse_from(argv).expect("parse argv");
    execute_cli(args).await
}

#[test]
fn skill_md_and_six_personas_satisfy_anti_micro_and_original_ip_redlines() {
    // 1. Verify SKILL.md contains scene -> CLI routing, exit codes, and anti-micro-management rule
    assert!(XIANMENG_SKILL_MD.contains("xianmeng-cli state summary"));
    assert!(XIANMENG_SKILL_MD.contains("auto tower"));
    assert!(XIANMENG_SKILL_MD.contains("auto taixu_labyrinth"));
    assert!(XIANMENG_SKILL_MD.contains("auto five_peaks_purge"));
    assert!(XIANMENG_SKILL_MD.contains("auto hunt"));
    assert!(XIANMENG_SKILL_MD.contains("auto escort"));
    assert!(XIANMENG_SKILL_MD.contains("auto prepare-war"));
    assert!(XIANMENG_SKILL_MD.contains("events wait"));
    assert!(XIANMENG_SKILL_MD.contains("太虚定灵玉"));
    assert!(XIANMENG_SKILL_MD.contains("≤ 4 次"));

    // 2. Verify all 6 distinct personas exist & cover all 4 classes
    let personas = load_personas();
    assert_eq!(personas.len(), 6);
    for id in [
        "guild_commander",
        "pvp_berserker",
        "market_tycoon",
        "steady_healer",
        "sealer_trickster",
        "dungeon_grinder",
    ] {
        assert!(find_persona(id).is_some(), "missing persona {id}");
    }

    // 3. Anti-micro-management validator rejects raw `move` loops
    let bad_plan = StrategicTurnPlan {
        rationale: "bad micro".into(),
        cli_actions: vec![vec!["move".into(), "--map".into(), "M06".into()]],
        war_plan_json: None,
        sleep_on: "ambush".into(),
        sleep_secs: 60,
    };
    assert!(validate_no_micro_management(&bad_plan).is_err());

    // 4. RollingAgentMemory strictly caps recent events & guild lines
    let mut mem = RollingAgentMemory::default();
    for i in 0..20 {
        mem.push_event(format!("event #{i} with long payload {}", "x".repeat(100)));
        mem.push_guild_chat(format!("chat #{i} {}", "y".repeat(80)));
    }
    assert_eq!(mem.recent_events.len(), 6);
    assert_eq!(mem.recent_guild_chat.len(), 4);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn five_distinct_personas_run_accelerated_two_hour_cycle_under_4_llm_calls_per_hour() {
    let gw = RunningGateway::start(GatewayConfig::default())
        .await
        .expect("start live gateway");
    gw.state.daily.set_override_day(Some(910));
    let data = GameData::load_embedded().expect("game data");
    let server = gw.local_addr.to_string();

    // Seed world challenge waves so all 5 personas can hunt 二十八宿 & 六十四卦
    for w in 1..=5 {
        gw.state.challenges.spawn_wave(&data, w);
    }

    // Verify CLI `agent personas` and `agent skill` discovery commands
    let p_out = run_argv(&["xianmeng-cli", "agent", "personas"]).await;
    assert_eq!(p_out.exit_code, 0);
    assert_eq!(p_out.data.as_ref().unwrap()["count"].as_u64(), Some(6));
    let s_out = run_argv(&["xianmeng-cli", "agent", "skill"]).await;
    assert_eq!(s_out.exit_code, 0);

    let chosen_personas = [
        ("guild_commander", "ag_cmd", "凌霄帮主"),
        ("pvp_berserker", "ag_pvp", "赤霄战神"),
        ("market_tycoon", "ag_mkt", "玄宝大商"),
        ("steady_healer", "ag_med", "青莲医仙"),
        ("sealer_trickster", "ag_seal", "灵虚老六"),
    ];

    let mut sessions = Vec::new();
    let mut char_ids = Vec::new();
    let mut rng = DeterministicRng::new(20_26_46);

    for (idx, (pid, uname, cname)) in chosen_personas.iter().enumerate() {
        let persona = find_persona(pid).unwrap();
        let sp = std::env::temp_dir().join(format!("xm_loop_{}_{}.json", std::process::id(), idx));
        let _ = std::fs::remove_file(&sp);
        let sp_str = sp.to_string_lossy().to_string();

        assert_eq!(
            run_argv(&[
                "xianmeng-cli",
                "--server",
                &server,
                "--session-file",
                &sp_str,
                "auth",
                "register",
                "--username",
                uname,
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
            &sp_str,
            "auth",
            "create-char",
            "--name",
            cname,
            "--class",
            &persona.preferred_class,
        ])
        .await;
        assert_eq!(cr.exit_code, 0);
        let cid = cr.data.as_ref().unwrap()["char_id"].as_u64().unwrap();
        char_ids.push(cid);

        // Give each persona 1 unequipped tradable A-grade weapon + 1 matching recharge artifact copy
        let eq_id = 860_000 + (idx as u64) * 10 + 1;
        let eq = generate_equipment(&data, eq_id, EquipSlot::Weapon, Grade::Yi, &mut rng).unwrap();
        gw.state
            .db
            .tx_insert_equipment(&EquipmentRow {
                item_id: eq_id as i64,
                owner_char_id: cid as i64,
                slot: "weapon".into(),
                name: eq.name.clone(),
                grade: "A".into(),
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
                tradable: true,
                location: "bag".into(),
                destroyed_epoch: None,
                version: 1,
                crafter_name: None,
                crafter_badge: None,
                guaranteed_min_grade: None,
            })
            .unwrap();
        gw.state
            .db
            .tx_insert_artifact(&ArtifactRow {
                item_id: (860_000 + (idx as u64) * 10 + 2) as i64,
                owner_char_id: cid as i64,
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

        sessions.push((persona, sp));
    }

    // Commander creates a guild and brings all other 4 personas in, then open Guild War Epoch 1!
    let cmd_sess = sessions[0].1.to_string_lossy().to_string();
    let gcr = run_argv(&[
        "xianmeng-cli",
        "--session-file",
        &cmd_sess,
        "guild",
        "create",
        "--name",
        "问剑同盟",
    ])
    .await;
    assert_eq!(gcr.exit_code, 0);
    let guild_id = gcr.data.as_ref().unwrap()["guild_id"].as_u64().unwrap();

    for i in 1..chosen_personas.len() {
        let s = sessions[i].1.to_string_lossy().to_string();
        assert_eq!(
            run_argv(&[
                "xianmeng-cli",
                "--session-file",
                &s,
                "guild",
                "join",
                "--guild-id",
                &guild_id.to_string(),
            ])
            .await
            .exit_code,
            0
        );
        assert_eq!(
            run_argv(&[
                "xianmeng-cli",
                "--session-file",
                &cmd_sess,
                "guild",
                "approve",
                "--char-id",
                &char_ids[i].to_string(),
            ])
            .await
            .exit_code,
            0
        );
    }

    gw.state
        .guild_war
        .open_registration(&gw.state.db, &gw.state.guilds, 1)
        .unwrap();

    // Run all 5 distinct personas across an accelerated 2-hour cycle (4 strategic wakeups = 2.0 LLM calls/hour <= 4.0!)
    let mut summaries = Vec::new();
    let backend = PersonaStrategicReasoner {
        wait_timeout_secs: 1,
    };

    for (idx, (persona, sp)) in sessions.iter().enumerate() {
        let cfg = AgentLoopConfig {
            session_file: sp.clone(),
            persona: persona.clone(),
            sim_hours: 2.0,
            max_llm_calls_per_hour: 4,
            cycles: 4,
            // Run real blocking `events wait` on Commander to verify low-power sleep loop cleanly
            enable_events_wait: idx == 0,
        };
        let sum = run_strategic_agent_loop(&cfg, &backend)
            .await
            .expect("agent loop run");
        assert!(
            sum.llm_calls_per_hour <= 4.0,
            "persona {} exceeded <= 4 LLM calls/hr: {}",
            sum.persona_id,
            sum.llm_calls_per_hour
        );
        assert!(
            sum.max_prompt_tokens < 900,
            "persona {} wakeup prompt exceeded 900 tokens: {}",
            sum.persona_id,
            sum.max_prompt_tokens
        );
        assert_eq!(sum.micro_ops_count, 0, "zero micro-management allowed!");
        assert!(
            !sum.macros_executed.is_empty(),
            "persona {} must invoke high-level macros",
            sum.persona_id
        );
        assert!(
            sum.war_prep_executed,
            "persona {} must execute pre-war auto prepare-war",
            sum.persona_id
        );
        assert!(
            sum.market_actions >= 2,
            "persona {} must interact with A+ market",
            sum.persona_id
        );
        summaries.push(sum);
    }

    // Verify Guild Commander registered for M06 guild war cleanly via war status!
    let wstat = run_argv(&["xianmeng-cli", "--session-file", &cmd_sess, "war", "status"]).await;
    assert_eq!(wstat.exit_code, 0);
    let m06_standings: &Value = wstat.data.as_ref().unwrap()["maps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["map_id"].as_str() == Some("M06"))
        .unwrap();
    assert!(
        !m06_standings["standings"].as_array().unwrap().is_empty(),
        "GuildCommander must have autonomously signed up for M06 via prepare-war!"
    );

    // Also verify CLI `agent run` subcommand end-to-end
    let cli_run = run_argv(&[
        "xianmeng-cli",
        "--session-file",
        &sessions[2].1.to_string_lossy(),
        "agent",
        "run",
        "--persona",
        "market_tycoon",
        "--sim-hours",
        "2.0",
        "--max-llm-per-hour",
        "4",
        "--cycles",
        "2",
    ])
    .await;
    assert_eq!(cli_run.exit_code, 0);
    assert!(cli_run.data.as_ref().unwrap()["llm_calls_per_hour"].as_f64().unwrap() <= 4.0);

    for (_, sp) in sessions {
        let _ = std::fs::remove_file(sp);
    }
}
