use std::fs;
use std::path::{Path, PathBuf};

use game_ai::{GameModeCanaryKind, SmartNpcCanaryConfig};
use game_data::GameData;
use xianarena::canary::{run_npc_canary_and_fleet_stress, CanaryFleetConfig};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf()
}

#[test]
fn canary_switchboard_smooth_tower_curve_and_1000_agent_sla_pass() {
    let data = GameData::load_embedded().expect("embedded GameData");
    let root = workspace_root();

    // 1. Verify Nine Heavens Tower smooth canary progression (floors <35 = 0%, 35..50 strictly ramps)
    let sw = SmartNpcCanaryConfig::default();
    let f20 = sw.resolve_params(GameModeCanaryKind::NineHeavensTower { floor: 20 });
    let f35 = sw.resolve_params(GameModeCanaryKind::NineHeavensTower { floor: 35 });
    let f42 = sw.resolve_params(GameModeCanaryKind::NineHeavensTower { floor: 42 });
    let f50 = sw.resolve_params(GameModeCanaryKind::NineHeavensTower { floor: 50 });

    assert_eq!(f20.canary_traffic_pct, 0, "low tower floors must stay 0% neural canary");
    assert!(f35.canary_traffic_pct >= 20 && f35.canary_traffic_pct < f42.canary_traffic_pct);
    assert!(f42.canary_traffic_pct < f50.canary_traffic_pct && f50.canary_traffic_pct == 100);
    assert!(
        f35.temperature > f42.temperature && f42.temperature > f50.temperature,
        "Tower temperature must smoothly sharpen from floor 35 -> 42 -> 50"
    );

    // Deterministic bucketing: same (mode, battle_id) always maps identically
    assert_eq!(
        sw.should_route_neural(GameModeCanaryKind::StarMansionElite, 4242),
        sw.should_route_neural(GameModeCanaryKind::StarMansionElite, 4242)
    );

    // 2. Run live 5-mode Canary + 1,000-Agent Fleet SLA + Replay Feedback Loop
    let tmp_out = std::env::temp_dir().join("xianarena_test_canary_fleet");
    let _ = fs::remove_dir_all(&tmp_out);
    let cfg = CanaryFleetConfig {
        model_path: root.join("data/models/deploy_v1/combat_model_int8.xamodel"),
        model_version: "deploy_v1_int8".into(),
        battles_per_mode: if cfg!(debug_assertions) { 2 } else { 4 },
        concurrent_agents: if cfg!(debug_assertions) { 200 } else { 1000 },
        turns_per_agent_wave: if cfg!(debug_assertions) { 1 } else { 2 },
        micro_batch_size: 16,
        seed: 2026_2727,
        out_dir: tmp_out.clone(),
    };
    let rep = run_npc_canary_and_fleet_stress(&data, &cfg).expect("canary fleet stress");
    assert_eq!(rep.mode_summaries.len(), 8);
    assert!(rep.tactical_kpis.zero_illegal_commands);
    assert_eq!(rep.tactical_kpis.medicine_resistance_waste_events, 0);
    assert!(rep.replay_feedback.live_replays_captured >= 1);
    assert_eq!(
        rep.replay_feedback.sha256_verified_ingested,
        rep.replay_feedback.live_replays_captured
    );
    assert!(rep.replay_feedback.zero_fog_leakage_verified);
    assert!(tmp_out.join("smart_npc_canary.toml").exists());
    assert!(tmp_out.join("canary_fleet_report.md").exists());
    assert!(tmp_out.join("feedback_data_lake/manifest.json").exists());

    if !cfg!(debug_assertions) {
        assert!(
            rep.fleet_sla.sla_p99_under_15ms,
            "1,000-agent concurrent P99 latency must be < 15ms, got {:.2}ms",
            rep.fleet_sla.p99_latency_ms
        );
        assert!(rep.all_gates_passed);
    }
    let _ = fs::remove_dir_all(&tmp_out);
}
