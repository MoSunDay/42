use std::collections::BTreeSet;
use std::fs;

use game_data::GameData;
use xianarena::dataset::ingest::ShardFormat;
use xianarena::dataset::schema::read_bincode_shard;
use xianarena::search::{
    generate_teacher_dataset, reanalyze_dataset_shards, BanditAlgorithm, ReanalyzeConfig,
    TeacherGenConfig, TeacherSolverMode,
};

#[test]
fn teacher_factory_generates_soft_pi_q_v_shards_resumes_cleanly_and_isolates_splits() {
    let data = GameData::load_embedded().unwrap();
    let out_dir = std::env::temp_dir().join("xianarena_test_teacher_factory");
    let _ = fs::remove_dir_all(&out_dir);

    let cfg = TeacherGenConfig {
        solver_mode: TeacherSolverMode::SmMcts,
        algorithm: BanditAlgorithm::DecoupledPuct,
        total_battles: 6,
        shard_size: 3,
        max_turns: 14,
        mcts_iterations: 16,
        max_duration_ms: 250,
        is_mcts_worlds: 2,
        rollout_depth: 1,
        root_candidates: 8,
        gamma: 0.96,
        format: ShardFormat::Bincode,
        resume: true,
        seed: 2026_1610,
        out_dir: out_dir.clone(),
    };

    let m1 = generate_teacher_dataset(&data, &cfg).expect("teacher factory must succeed");
    assert_eq!(m1.shards.len(), 2);
    assert_eq!(m1.audit.battles_total, 6);
    assert!(m1.audit.unit_decision_steps_total > 0);
    assert_eq!(
        m1.audit.unit_steps_with_soft_pi,
        m1.audit.unit_decision_steps_total,
        "100% of teacher unit decisions must carry soft π_MCTS/Q targets"
    );
    assert_eq!(
        m1.audit.turn_steps_with_mcts_value,
        m1.audit.turn_steps_total * 2,
        "100% of turn-sides must carry V_MCTS value labels"
    );
    assert_eq!(m1.audit.unique_hero_classes, 4);

    // Strict battle-isolated Train / Val / Test split disjointness
    let tr: BTreeSet<u64> = m1.splits.train_battle_ids.iter().copied().collect();
    let va: BTreeSet<u64> = m1.splits.val_battle_ids.iter().copied().collect();
    let te: BTreeSet<u64> = m1.splits.test_battle_ids.iter().copied().collect();
    assert!(tr.is_disjoint(&va));
    assert!(tr.is_disjoint(&te));
    assert!(va.is_disjoint(&te));
    assert_eq!(tr.len() + va.len() + te.len(), 6);

    // Read back shard 0 and verify soft policy_dist probabilities & Q values
    let shard0 = read_bincode_shard(&out_dir.join(&m1.shards[0].file_name)).unwrap();
    assert_eq!(shard0.len(), 3);
    for traj in &shard0 {
        assert_eq!(traj.replay_sha256_hex.len(), 64);
        for step in &traj.steps {
            assert!(step.value_team_a.search_value_estimate.is_some());
            for dec in &step.action_team_a.decisions {
                assert!(!dec.policy_dist.is_empty());
                let p_sum: f32 = dec.policy_dist.iter().map(|a| a.prob).sum();
                assert!((p_sum - 1.0).abs() < 1e-2, "unit π sum={p_sum}");
                assert!(dec.policy_dist[0].q_value.is_some());
            }
        }
    }

    // Resume check: calling again with resume=true loads completed shards identically
    let m2 = generate_teacher_dataset(&data, &cfg).expect("resumed teacher run must succeed");
    assert_eq!(m2.audit.unit_decision_steps_total, m1.audit.unit_decision_steps_total);
    assert!(out_dir.join("checkpoint.json").exists());
    assert!(out_dir.join("splits.json").exists());
    assert!(out_dir.join("teacher_audit.md").exists());

    // Reanalyze pipeline check over the generated shard directory
    let re_dir = std::env::temp_dir().join("xianarena_test_reanalyze_out");
    let _ = fs::remove_dir_all(&re_dir);
    let rcfg = ReanalyzeConfig {
        input_dir: out_dir.clone(),
        out_dir: re_dir.clone(),
        max_battles: 4,
        turn_stride: 1,
        mcts_iterations: 16,
        max_duration_ms: 200,
        rollout_depth: 1,
        format: ShardFormat::Bincode,
        seed: 2026_1660,
    };
    let rm = reanalyze_dataset_shards(&data, &rcfg).expect("reanalyze must succeed");
    assert_eq!(rm.audit.battles_total, 4);
    assert_eq!(rm.audit.unit_steps_with_soft_pi, rm.audit.unit_decision_steps_total);
    assert!(re_dir.join("teacher_manifest.json").exists());

    let _ = fs::remove_dir_all(&out_dir);
    let _ = fs::remove_dir_all(&re_dir);
}
