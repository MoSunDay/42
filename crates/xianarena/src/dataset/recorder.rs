//! Parallel streaming simulation trajectory collector with automatic sharding,
//! excitement/quality governance, and `manifest.json` indexing.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;

use game_core::battle::{BattleInitState, BattleRecorder, BattleReplay};
use game_data::GameData;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use shared_proto::BattleSide;

use crate::arena::ArenaMatchConfig;
use crate::dataset::ingest::{
    flush_shard, track_allowed_artifacts, write_manifest_and_audit, DatasetAuditAccumulator,
    DatasetManifest, GovernanceFilter, QualityTier, ShardFormat, ShardMeta,
};
use crate::dataset::schema::{
    compute_game_data_fingerprint, compute_turn_attributions, compute_unit_legal_mask,
    extract_omniscient_state, extract_partial_obs, verify_zero_leakage, BattleTrajectory,
    DatasetError, FogOfWarTracker, JointTeamAction, PolicySource, StepValueTarget, TurnStepRecord,
    UnitDecisionRecord, TRAJECTORY_SCHEMA_VERSION,
};
use crate::loadout::build_hero_loadout;
use crate::opponents::{ArenaController, PolicySpec};
use crate::scenario::{expand_scenario_matches, resolve_scenario};

/// Configuration for streaming parallel simulation trajectory collection.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CollectorConfig {
    /// Scenario IDs or TOML file paths sampled across the collection run.
    pub scenarios: Vec<String>,
    /// Number of battles simulated per scenario.
    pub battles_per_scenario: usize,
    /// Maximum accepted battles persisted into each shard file (bounds peak RAM).
    pub battles_per_shard: usize,
    /// Deterministic sampling rate in `(0.0, 1.0]` applied before recording.
    pub sample_rate: f64,
    pub format: ShardFormat,
    pub gamma: f32,
    pub verify_zero_leakage: bool,
    pub filter: GovernanceFilter,
    pub seed: u64,
    pub out_dir: PathBuf,
}

impl Default for CollectorConfig {
    fn default() -> Self {
        Self {
            scenarios: vec![
                "guild_war_safe_lv6".into(),
                "guild_war_potential_lv8".into(),
                "star_mansion_elite_trial".into(),
                "hexagram_sovereign_challenge".into(),
            ],
            battles_per_scenario: 256,
            battles_per_shard: 256,
            sample_rate: 1.0,
            format: ShardFormat::Bincode,
            gamma: 0.96,
            verify_zero_leakage: true,
            filter: GovernanceFilter::default(),
            seed: 2026_1010,
            out_dir: PathBuf::from("data/datasets/sim_v1"),
        }
    }
}

/// Convert `PolicySpec` into its structured dataset provenance `PolicySource`.
pub fn policy_spec_to_source(spec: &PolicySpec) -> PolicySource {
    match spec {
        PolicySpec::UtilityGuildWar => PolicySource::UtilityAi {
            profile: "guild_war".into(),
        },
        PolicySpec::UtilityCalibratedGuildWar => PolicySource::SmartNpc {
            tier: "calibrated_guild_war_v1".into(),
        },
        PolicySpec::UtilityBalanced => PolicySource::UtilityAi {
            profile: "balanced".into(),
        },
        PolicySpec::UtilityConservative => PolicySource::UtilityAi {
            profile: "conservative".into(),
        },
        PolicySpec::UtilityFocus { .. } => PolicySource::UtilityAi {
            profile: "focus".into(),
        },
        PolicySpec::StarMansion { formation } => PolicySource::SmartNpc {
            tier: format!("star_mansion_{formation:?}").to_ascii_lowercase(),
        },
        PolicySpec::HexagramSovereign => PolicySource::SmartNpc {
            tier: "hexagram_sovereign".into(),
        },
        PolicySpec::NpcDifficulty { tier } => PolicySource::SmartNpc {
            tier: format!("npc_difficulty_{tier:?}").to_ascii_lowercase(),
        },
        PolicySpec::SmMcts { max_iterations, .. } => PolicySource::MctsTeacher {
            simulations: *max_iterations,
        },
        PolicySpec::IsMcts {
            num_worlds,
            per_world_iterations,
        } => PolicySource::MctsTeacher {
            simulations: (*num_worlds as u32).saturating_mul(*per_world_iterations),
        },
        PolicySpec::RandomLegal => PolicySource::RandomLegal,
    }
}

/// Run a single 10v10 battle and record both a tamper-evident `BattleReplay` (SHA-256)
/// and an aligned dual-perspective `BattleTrajectory`.
#[allow(clippy::too_many_arguments)]
pub fn record_match_trajectory(
    data: &GameData,
    cfg: &ArenaMatchConfig,
    scenario_id: &str,
    tier_tag: &str,
    game_data_fingerprint: &str,
    gamma: f32,
    check_leakage: bool,
) -> Result<(BattleTrajectory, BattleReplay), DatasetError> {
    let mut units = Vec::with_capacity(cfg.team_a.len() + cfg.team_b.len());
    for (slot, spec) in cfg.team_a.iter().enumerate() {
        let unit_seed = cfg
            .seed
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
            .wrapping_add(slot as u64 * 97 + 1);
        let built = build_hero_loadout(data, BattleSide::TeamA, slot as u8, spec, unit_seed)
            .map_err(|e| DatasetError::InvalidShard(format!("build TeamA failed: {e}")))?;
        units.push(built.unit_init);
    }
    for (slot, spec) in cfg.team_b.iter().enumerate() {
        let unit_seed = cfg
            .seed
            .wrapping_mul(0xBF58_476D_1CE4_E5B9)
            .wrapping_add(slot as u64 * 131 + 501);
        let built = build_hero_loadout(data, BattleSide::TeamB, slot as u8, spec, unit_seed)
            .map_err(|e| DatasetError::InvalidShard(format!("build TeamB failed: {e}")))?;
        units.push(built.unit_init);
    }

    let mut init = BattleInitState::new(cfg.battle_id, cfg.context.clone(), cfg.seed, units);
    init.max_turns = cfg.max_turns.max(1);

    let mut recorder = BattleRecorder::new(init, data)
        .map_err(|e| DatasetError::InvalidShard(format!("init BattleRecorder failed: {e}")))?;
    let mut ctrl_a = ArenaController::new(
        cfg.policy_a.clone(),
        BattleSide::TeamA,
        cfg.seed ^ 0xA5A5_0001,
    );
    let mut ctrl_b = ArenaController::new(
        cfg.policy_b.clone(),
        BattleSide::TeamB,
        cfg.seed ^ 0x5A5A_0002,
    );

    let src_a = policy_spec_to_source(&cfg.policy_a);
    let src_b = policy_spec_to_source(&cfg.policy_b);

    let mut fog_a = FogOfWarTracker::new(BattleSide::TeamA);
    let mut fog_b = FogOfWarTracker::new(BattleSide::TeamB);
    let mut allowed_arts_a: BTreeMap<u8, BTreeSet<String>> = BTreeMap::new();
    let mut allowed_arts_b: BTreeMap<u8, BTreeSet<String>> = BTreeMap::new();

    let mut steps = Vec::with_capacity(cfg.max_turns as usize);
    let mut winner = None;
    let mut turns = 0u16;

    for _ in 0..cfg.max_turns.max(1) {
        if recorder.engine().is_finished() {
            break;
        }
        let turn = recorder.engine().turn();
        let omni = extract_omniscient_state(recorder.engine());
        let obs_a = extract_partial_obs(recorder.engine(), BattleSide::TeamA, &mut fog_a);
        let obs_b = extract_partial_obs(recorder.engine(), BattleSide::TeamB, &mut fog_b);
        if check_leakage {
            verify_zero_leakage(&obs_a, &omni, &allowed_arts_a)?;
            verify_zero_leakage(&obs_b, &omni, &allowed_arts_b)?;
        }

        let cmds_a = ctrl_a.decide_turn(recorder.engine(), data);
        let cmds_b = ctrl_b.decide_turn(recorder.engine(), data);

        let mut dec_a = Vec::with_capacity(cmds_a.len());
        for (u, cmd) in cmds_a {
            let mask = compute_unit_legal_mask(recorder.engine(), u, data);
            dec_a.push(UnitDecisionRecord {
                unit_ref: u,
                chosen: cmd.clone(),
                legal_mask: mask,
                policy_dist: Vec::new(),
            });
            let _ = recorder.submit_command(u, cmd);
        }

        let mut dec_b = Vec::with_capacity(cmds_b.len());
        for (u, cmd) in cmds_b {
            let mask = compute_unit_legal_mask(recorder.engine(), u, data);
            dec_b.push(UnitDecisionRecord {
                unit_ref: u,
                chosen: cmd.clone(),
                legal_mask: mask,
                policy_dist: Vec::new(),
            });
            let _ = recorder.submit_command(u, cmd);
        }

        let res = recorder
            .resolve_turn(data)
            .map_err(|e| DatasetError::InvalidShard(format!("resolve_turn failed: {e}")))?;
        turns = res.turn;
        ctrl_a.observe_turn(res.turn, &res.events);
        ctrl_b.observe_turn(res.turn, &res.events);
        fog_a.observe_turn_events(recorder.engine(), &res.events);
        fog_b.observe_turn_events(recorder.engine(), &res.events);
        if check_leakage {
            track_allowed_artifacts(&res.events, &mut allowed_arts_a, &mut allowed_arts_b);
        }

        let (attr_a, attr_b) = compute_turn_attributions(&res.events);
        steps.push(TurnStepRecord {
            turn,
            omniscient: omni,
            obs_team_a: obs_a,
            obs_team_b: obs_b,
            action_team_a: JointTeamAction {
                side: BattleSide::TeamA,
                policy_source: src_a.clone(),
                decisions: dec_a,
            },
            action_team_b: JointTeamAction {
                side: BattleSide::TeamB,
                policy_source: src_b.clone(),
                decisions: dec_b,
            },
            attribution_team_a: attr_a,
            attribution_team_b: attr_b,
            value_team_a: StepValueTarget {
                immediate_reward: 0.0,
                terminal_outcome: 0.0,
                discounted_return: 0.0,
                search_value_estimate: None,
            },
            value_team_b: StepValueTarget {
                immediate_reward: 0.0,
                terminal_outcome: 0.0,
                discounted_return: 0.0,
                search_value_estimate: None,
            },
        });

        if res.finished {
            winner = res.winner;
            break;
        }
    }

    let replay = recorder.finalize();
    let mut traj = BattleTrajectory {
        schema_version: TRAJECTORY_SCHEMA_VERSION,
        game_data_fingerprint: game_data_fingerprint.to_string(),
        battle_id: cfg.battle_id,
        seed: cfg.seed,
        context: cfg.context.clone(),
        tier_tag: tier_tag.to_string(),
        scenario_id: scenario_id.to_string(),
        policy_team_a: src_a,
        policy_team_b: src_b,
        replay_sha256_hex: replay.digest_hex(),
        total_turns: turns,
        winner,
        steps,
    };
    traj.backfill_value_targets(gamma);
    Ok((traj, replay))
}

/// Stream-collect multi-scenario 10v10 simulation trajectories in parallel chunks, apply quality
/// governance & deduplication, persist shards, and write `manifest.json` + `dataset_audit.md`.
pub fn collect_dataset_shards(
    data: &GameData,
    cfg: &CollectorConfig,
) -> Result<DatasetManifest, DatasetError> {
    if cfg.scenarios.is_empty() {
        return Err(DatasetError::InvalidShard(
            "CollectorConfig.scenarios must not be empty".into(),
        ));
    }
    fs::create_dir_all(&cfg.out_dir)?;
    let fp = compute_game_data_fingerprint(data);
    let mut auditor = DatasetAuditAccumulator::new(data, cfg.filter.clone());
    let mut shards: Vec<ShardMeta> = Vec::new();
    let mut pending: Vec<(BattleTrajectory, f32, QualityTier)> = Vec::new();
    let shard_cap = cfg.battles_per_shard.max(1);
    let rate = cfg.sample_rate.clamp(0.0, 1.0);

    // Build chunked work queue across all configured scenarios
    let mut work: Vec<(ArenaMatchConfig, String, String)> = Vec::new();
    let mut global_battle_id = 1u64;
    for (s_idx, sc_ref) in cfg.scenarios.iter().enumerate() {
        let sc = resolve_scenario(sc_ref)
            .map_err(|e| DatasetError::InvalidShard(format!("resolve scenario '{sc_ref}': {e}")))?;
        let sc_seed = cfg.seed ^ ((s_idx as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let (mut cfgs, _) = expand_scenario_matches(&sc, Some(cfg.battles_per_scenario), Some(sc_seed));
        for mut c in cfgs.drain(..) {
            // Deterministic hash-based subsampling if sample_rate < 1.0
            if rate < 1.0 {
                let h = (c.seed.wrapping_mul(0xBF58_476D_1CE4_E5B9) >> 11) as f64
                    / ((1u64 << 53) as f64);
                if h > rate {
                    continue;
                }
            }
            c.battle_id = global_battle_id;
            global_battle_id += 1;
            let tier_tag = c
                .team_a
                .first()
                .map(|h| format!("{:?}", h.gear_tier).to_ascii_lowercase())
                .unwrap_or_else(|| "mixed".into());
            work.push((c, sc.id.clone(), tier_tag));
        }
    }

    // Stream-simulate in chunks matching shard_cap so memory stays strictly O(shard_cap)!
    for chunk in work.chunks(shard_cap) {
        let batch: Result<Vec<BattleTrajectory>, DatasetError> = chunk
            .par_iter()
            .map(|(mcfg, sc_id, tier_tag)| {
                let (traj, _) = record_match_trajectory(
                    data,
                    mcfg,
                    sc_id,
                    tier_tag,
                    &fp,
                    cfg.gamma,
                    cfg.verify_zero_leakage,
                )?;
                Ok(traj)
            })
            .collect();
        let batch = batch?;

        for traj in batch {
            if let Some((exc, tier)) = auditor.evaluate_and_accept(&traj, None) {
                pending.push((traj, exc, tier));
                if pending.len() >= shard_cap {
                    let meta = flush_shard(&cfg.out_dir, "sim", shards.len(), cfg.format, &pending)?;
                    shards.push(meta);
                    pending.clear();
                }
            }
        }
    }

    if !pending.is_empty() {
        let meta = flush_shard(&cfg.out_dir, "sim", shards.len(), cfg.format, &pending)?;
        shards.push(meta);
        pending.clear();
    }

    write_manifest_and_audit(&cfg.out_dir, fp, shards, auditor.finalize())
}
