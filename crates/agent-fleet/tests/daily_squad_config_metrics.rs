//! Verification tests for declarative `DailySquadPolicyConfig` fail-fast validation,
//! `DailySquadMetricsCollector` percentile/JSON aggregation, and `run_daily_squad_fleet` smoke run.

use std::path::Path;
use std::sync::Arc;

use agent_fleet::daily_squad::{
    compute_p95_u64, load_policy_file, parse_policy_toml, run_daily_squad_fleet, validate_policy,
    DailySquadMetricsCollector, DailySquadPhase, DailySquadPolicyConfig, DailySquadRunMode,
    SquadMetricEvent,
};
use game_data::GameData;
use game_server::net::{GatewayConfig, RunningGateway};
use shared_proto::GameErrorCode;
use tokio::sync::watch;

#[test]
fn example_policy_toml_loads_validates_and_contains_zero_credentials() {
    let data = GameData::load_embedded().unwrap();
    let example_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("daily_squad_policy.example.toml");
    let raw = std::fs::read_to_string(&example_path).expect("read example TOML");
    assert!(!raw.contains("password ="), "example TOML must never embed password keys");
    assert!(!raw.contains("token ="), "example TOML must never embed token keys");

    let cfg = load_policy_file(&example_path, &data).expect("example TOML must validate cleanly");
    assert_eq!(cfg.run_mode, DailySquadRunMode::Once);
    assert!(cfg.shout_cooldown_secs >= 15);
    assert!(cfg.max_leader_ratio > 0.0 && cfg.max_leader_ratio <= 1.0);
}

#[test]
fn policy_validation_fails_fast_on_invalid_activities_cooldown_ratio_or_preset() {
    let data = GameData::load_embedded().unwrap();

    let bad_toml = r#"
        priority_activities = ["nonexistent_raid"]
        shout_cooldown_secs = 5
        max_leader_ratio = 1.5
        target_party_size = 5
        min_depart_size = 6
        formation_preset_id = "bogus_preset"
        initial_map = "M99"
    "#;
    let err = parse_policy_toml(bad_toml, &data).unwrap_err();
    assert!(err.contains("nonexistent_raid"));
    assert!(err.contains("shout_cooldown_secs"));
    assert!(err.contains("max_leader_ratio"));
    assert!(err.contains("min_depart_size"));
    assert!(err.contains("bogus_preset"));
    assert!(err.contains("M99"));

    let zero_ratio = DailySquadPolicyConfig { max_leader_ratio: 0.0, ..DailySquadPolicyConfig::default() };
    assert!(validate_policy(&zero_ratio, &data).is_err());
}

#[test]
fn metrics_collector_computes_percentiles_counters_and_valid_json_snapshot() {
    assert_eq!(compute_p95_u64(&[]), 0);
    assert_eq!(compute_p95_u64(&[100, 200, 300, 400, 500, 600, 700, 800, 900, 1000]), 1000);

    let collector = Arc::new(DailySquadMetricsCollector::new());
    let sink = collector.make_sink();
    sink(SquadMetricEvent::WorldShoutSent);
    sink(SquadMetricEvent::WorldShoutSent);
    sink(SquadMetricEvent::WorldShoutThrottled);
    sink(SquadMetricEvent::SmallSquadMerged);
    sink(SquadMetricEvent::PartyFormed { fill_ms: 1_200, human_mixed: false });
    sink(SquadMetricEvent::PartyFormed { fill_ms: 2_800, human_mixed: true });
    sink(SquadMetricEvent::ActivityDone("five_peaks_purge".into()));
    sink(SquadMetricEvent::ActivityDone("dao_sparring".into()));
    sink(SquadMetricEvent::ReRecruitTriggered);
    sink(SquadMetricEvent::LeaderHandover);
    sink(SquadMetricEvent::SoloFallbackTriggered);
    sink(SquadMetricEvent::ErrorObserved(GameErrorCode::PartyFull));

    let snap = collector.snapshot(&[], 4_321);
    assert_eq!(snap.parties_formed_total, 2);
    assert_eq!(snap.human_agent_mixed_parties, 1);
    assert_eq!(snap.parties_merged_anti_livelock, 1);
    assert_eq!(snap.world_shouts_sent, 2);
    assert_eq!(snap.world_shouts_throttled, 1);
    assert!((snap.avg_party_fill_ms - 2_000.0).abs() < 1e-6);
    assert_eq!(snap.p95_party_fill_ms, 2_800);
    assert_eq!(snap.re_recruits_on_disconnect, 1);
    assert_eq!(snap.leader_handovers, 1);
    assert_eq!(snap.solo_fallbacks, 1);
    assert_eq!(snap.error_code_counts.get("PartyFull"), Some(&1));

    let json_txt = serde_json::to_string_pretty(&snap).expect("serialize metrics JSON");
    let parsed: serde_json::Value = serde_json::from_str(&json_txt).expect("parse metrics JSON");
    assert_eq!(parsed["parties_formed_total"].as_u64(), Some(2));
    assert_eq!(parsed["human_agent_mixed_parties"].as_u64(), Some(1));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn fleet_runner_smoke_completes_five_agents_and_emits_full_metrics_snapshot() {
    let gw = RunningGateway::start(GatewayConfig {
        max_conns_per_ip: 64,
        ..GatewayConfig::default()
    })
    .await
    .expect("start gateway");

    let policy = DailySquadPolicyConfig {
        run_mode: DailySquadRunMode::Once,
        max_run_duration_secs: 25,
        account_prefix: "smoke_ds".into(),
        char_name_prefix: "烟测侠".into(),
        priority_activities: vec!["five_peaks_purge".into(), "dao_sparring".into()],
        target_party_size: 5,
        min_depart_size: 3,
        shout_cooldown_secs: 16,
        fill_timeout_secs: 12,
        leader_jitter_max_ms: 1_400,
        max_leader_ratio: 0.30,
        ..DailySquadPolicyConfig::default()
    };
    let (_tx, rx) = watch::channel(false);
    let report = run_daily_squad_fleet(&gw.local_addr.to_string(), 5, &policy, "pw123456", rx)
        .await
        .expect("run_daily_squad_fleet");

    assert_eq!(report.cycles_executed, 1);
    assert_eq!(report.metrics.agents_launched, 5);
    assert_eq!(report.metrics.agents_completed, 5);
    assert!((report.metrics.daily_quota_completion_rate - 1.0).abs() < 1e-6);
    assert_eq!(report.metrics.total_llm_calls_used, 0);
    assert!(report.metrics.parties_formed_total >= 1);
    assert!(report.metrics.world_shouts_sent >= 1);
    assert!(report
        .outcomes
        .iter()
        .all(|o| o.final_phase == DailySquadPhase::Completed));

    gw.shutdown();
}
