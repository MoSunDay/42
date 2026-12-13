use std::fs;

use game_data::GameData;
use xianarena::arena::ArenaMatchConfig;
use xianarena::dataset::ingest::{
    ingest_replay_directory, QualityTier, ReplayIngestConfig, ShardFormat,
};
use xianarena::dataset::recorder::{
    collect_dataset_shards, record_match_trajectory, CollectorConfig,
};
use xianarena::dataset::schema::{compute_game_data_fingerprint, read_bincode_shard};
use xianarena::loadout::{GearTierPreset, TeamCompPreset};

#[test]
fn streaming_collector_shards_audits_and_passes_permutation_invariance() {
    let data = GameData::load_embedded().unwrap();
    let out_dir = std::env::temp_dir().join("xianarena_test_collect_shards");
    let _ = fs::remove_dir_all(&out_dir);

    let cfg = CollectorConfig {
        scenarios: vec![
            "guild_war_safe_lv6".into(),
            "star_mansion_elite_trial".into(),
        ],
        battles_per_scenario: 6,
        battles_per_shard: 5,
        format: ShardFormat::Bincode,
        seed: 2026_1020,
        out_dir: out_dir.clone(),
        ..CollectorConfig::default()
    };

    let manifest = collect_dataset_shards(&data, &cfg).expect("collect shards must succeed");
    assert_eq!(manifest.total_battles, 12);
    assert_eq!(manifest.shards.len(), 3); // 5 + 5 + 2
    assert!(manifest.total_unit_decision_steps >= 500);
    assert_eq!(manifest.audit.classes_observed, 4);
    assert!(manifest.audit.action_entropy_normalized > 0.25);
    assert_eq!(
        manifest.audit.permutation_invariance_passed,
        manifest.audit.permutation_invariance_checks
    );
    assert!(out_dir.join("manifest.json").exists());
    assert!(out_dir.join("dataset_audit.md").exists());

    // Read back shard 0 and confirm exact record count
    let shard0 = read_bincode_shard(&out_dir.join(&manifest.shards[0].file_name)).unwrap();
    assert_eq!(shard0.len(), 5);

    let _ = fs::remove_dir_all(&out_dir);
}

#[test]
fn replay_ingest_reconstructs_isomorphic_trajectories_dedups_and_rejects_tampered_replays() {
    let data = GameData::load_embedded().unwrap();
    let fp = compute_game_data_fingerprint(&data);

    let work_dir = std::env::temp_dir().join("xianarena_test_replay_ingest");
    let replays_dir = work_dir.join("raw_replays");
    let out_dir = work_dir.join("ingested");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&replays_dir).unwrap();

    // Generate 4 real 10v10 battles & persist their authoritative BattleReplay bytes
    let mut expected_digests = Vec::new();
    for i in 0..4u64 {
        let mcfg = ArenaMatchConfig::guild_war(
            i + 1,
            2026_1050 + i * 313,
            TeamCompPreset::FlexLingxu.build_team_specs(GearTierPreset::SafeLv6),
            TeamCompPreset::FlexTianjian.build_team_specs(GearTierPreset::SafeLv6),
        );
        let (traj, replay) = record_match_trajectory(
            &data,
            &mcfg,
            "prod_test",
            "safe_lv6",
            &fp,
            0.96,
            true,
        )
        .unwrap();
        assert_eq!(traj.replay_sha256_hex, replay.digest_hex());
        expected_digests.push(replay.digest_hex());

        let bytes = replay.to_bytes().unwrap();
        fs::write(replays_dir.join(format!("match_{i:02}.replay")), &bytes).unwrap();

        // Also drop 1 exact duplicate copy & 1 tampered replay with corrupted digest!
        if i == 0 {
            fs::write(replays_dir.join("match_00_dup.replay"), &bytes).unwrap();
            let mut tampered = replay.clone();
            tampered.final_digest[0] ^= 0xFF;
            let tampered_bytes = tampered.to_bytes().unwrap();
            fs::write(replays_dir.join("match_00_tampered.replay"), &tampered_bytes).unwrap();
        }
    }

    let icfg = ReplayIngestConfig {
        out_dir: out_dir.clone(),
        quality_tier: QualityTier::T3HighRankHuman,
        battles_per_shard: 16,
        ..ReplayIngestConfig::default()
    };

    let manifest = ingest_replay_directory(&data, &replays_dir, &icfg)
        .expect("replay directory ingest must succeed");

    assert_eq!(manifest.audit.battles_inspected, 6);
    assert_eq!(manifest.total_battles, 4);
    assert_eq!(manifest.audit.battles_rejected_duplicate, 1);
    assert_eq!(manifest.audit.battles_rejected_tampered_replay, 1);
    assert_eq!(
        manifest.audit.quality_tier_counts.get("T3-高段玩家").copied(),
        Some(4)
    );

    let ingested = read_bincode_shard(&out_dir.join(&manifest.shards[0].file_name)).unwrap();
    assert_eq!(ingested.len(), 4);
    for (traj, exp_digest) in ingested.iter().zip(expected_digests.iter()) {
        assert_eq!(&traj.replay_sha256_hex, exp_digest);
        assert!(traj.total_turns >= 2);
    }

    let _ = fs::remove_dir_all(&work_dir);
}
