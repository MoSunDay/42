use std::path::PathBuf;
use std::sync::Arc;

use clap::{Parser, Subcommand, ValueEnum};
use game_core::battle::{BattleEngine, BattleInitState, BattleRecorder, BattleReplay};
use game_data::GameData;
use shared_proto::{BattleContext, BattleSide, BattleSnapshot};
use xianarena::arena::{run_batch_10v10, ArenaMatchConfig};
use xianarena::balance::ab_test::{run_multi_patch_ab, AbEvalMode};
use xianarena::balance::advisor::{run_full_balance_diagnostic, BalanceReportConfig};
use xianarena::balance::meta_solver::{run_meta_analysis, MetaSolverConfig};
use xianarena::balance::neural_ci::{
    run_balance_regression_ci, BalanceCiConfig, PolicySuiteMember,
};
use xianarena::balance::patch::{apply_balance_patch, load_patch_from_file};
use xianarena::balance::sensitivity::{run_sensitivity_scan, SensitivityConfig};
use xianarena::bench::{run_throughput_bench, BenchConfig};
use xianarena::canary::{run_npc_canary_and_fleet_stress, CanaryFleetConfig};
use xianarena::dataset::ingest::{
    ingest_replay_directory, QualityTier, ReplayIngestConfig, ShardFormat,
};
use xianarena::dataset::mining::{
    calibrate_utility_weights, mine_dataset_directory, CalibrationConfig,
};
use xianarena::dataset::recorder::{collect_dataset_shards, CollectorConfig};
use xianarena::loadout::{build_hero_loadout, GearTierPreset, TeamCompPreset};
use xianarena::mechanics::{audit_pet_mechanics, build_mechanics_catalog};
use xianarena::ml::{
    evaluate_external_h2h_crn, evaluate_neural_h2h_crn, export_teacher_shards_to_tensors,
    run_skill_and_patch_transfer_benchmark, DomainRandConfig, ExternalHttpPolicy,
    ExternalNeuralMctsPolicy, NeuralCombatPolicy, NeuralPolicyMode, VecBattleEnvManager,
    VecEnvConfig, VecOpponentKind, XamodelRuntime,
};
use xianarena::oracle::{
    OracleHttpConfig, OracleHttpServer, OraclePerspective, ReplayCoachConfig, TacticalOracle,
};
use xianarena::scenario::{builtin_scenarios, resolve_scenario, run_scenario};
use xianarena::search::{
    evaluate_neural_mcts_scaling_curve, evaluate_puzzle_suite, export_puzzle_suite_manifest,
    generate_teacher_dataset, reanalyze_dataset_shards, reanalyze_trajectories_with_neural_mcts,
    BanditAlgorithm, NeuralGuidanceContext, NeuralReanalyzeConfig, NeuralSmMctsConfig,
    PuzzleEvalPolicy, ReanalyzeConfig, TeacherGenConfig, TeacherSolverMode,
};

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliTier {
    C,
    B,
    Safe6,
    Pot7,
    Pot8,
    Pot9,
    Pot10,
}

impl From<CliTier> for GearTierPreset {
    fn from(t: CliTier) -> Self {
        match t {
            CliTier::C => Self::StarterC,
            CliTier::B => Self::StandardB,
            CliTier::Safe6 => Self::SafeLv6,
            CliTier::Pot7 => Self::PotentialLv7,
            CliTier::Pot8 => Self::PotentialLv8,
            CliTier::Pot9 => Self::PotentialLv9,
            CliTier::Pot10 => Self::PotentialLv10,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliAbMode {
    Scenario,
    HeadToHead,
}

impl From<CliAbMode> for AbEvalMode {
    fn from(m: CliAbMode) -> Self {
        match m {
            CliAbMode::Scenario => Self::ScenarioGlobal,
            CliAbMode::HeadToHead => Self::HeadToHeadGear,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliShardFormat {
    Bincode,
    Jsonl,
}

impl From<CliShardFormat> for ShardFormat {
    fn from(f: CliShardFormat) -> Self {
        match f {
            CliShardFormat::Bincode => Self::Bincode,
            CliShardFormat::Jsonl => Self::Jsonl,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliQualityTier {
    T1,
    T2,
    T3,
    T4,
    T5,
}

impl From<CliQualityTier> for QualityTier {
    fn from(t: CliQualityTier) -> Self {
        match t {
            CliQualityTier::T1 => Self::T1BasicRules,
            CliQualityTier::T2 => Self::T2CalibratedNpc,
            CliQualityTier::T3 => Self::T3HighRankHuman,
            CliQualityTier::T4 => Self::T4SearchSolver,
            CliQualityTier::T5 => Self::T5StrongModelSelfPlay,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliPuzzlePolicy {
    Legacy,
    Calibrated,
    Grandmaster,
    SmMcts,
    IsMcts,
    All,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliTeacherSolver {
    SmMcts,
    IsMcts,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliBanditAlgo {
    RegretMatching,
    Exp3Uct,
    DecoupledPuct,
}

#[derive(Parser, Debug)]
#[command(
    name = "xianarena",
    about = "XianArena: 10v10 complex combat simulation, balance evaluation & decision model workbench"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Dump structured catalog of hero skills, pet active skills, traits, artifacts & medicines
    Catalog {
        #[arg(long)]
        json: bool,
    },
    /// Verify all 5 summon pet archetypes, 15 traits & 10 active skills against redlines
    AuditPets,
    /// Run a quick full-mechanics 10v10 batch simulation across gear tiers
    Simulate {
        #[arg(long, default_value_t = 32)]
        battles: usize,
        #[arg(long, value_enum, default_value_t = CliTier::Safe6)]
        tier: CliTier,
        #[arg(long, default_value_t = 28)]
        max_turns: u16,
        #[arg(long, default_value_t = 4)]
        verify_replays: usize,
        #[arg(long, default_value_t = 20261210)]
        seed: u64,
        #[arg(long)]
        json: bool,
    },
    /// List all 12 built-in declarative 10v10 combat scenarios
    Scenarios {
        #[arg(long)]
        json: bool,
    },
    /// Execute any built-in scenario preset or external TOML scenario file
    Run {
        #[arg(long)]
        scenario: String,
        #[arg(long)]
        battles: Option<usize>,
        #[arg(long)]
        seed: Option<u64>,
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Benchmark multi-core 10v10 throughput, per-turn p99 latency, engine clone speed & determinism
    Bench {
        #[arg(long, default_value_t = 512)]
        battles: usize,
        #[arg(long)]
        threads: Option<usize>,
        #[arg(long, value_enum, default_value_t = CliTier::Safe6)]
        tier: CliTier,
        #[arg(long, default_value_t = 28)]
        max_turns: u16,
        #[arg(long)]
        headless: bool,
        #[arg(long, default_value_t = 20264004)]
        seed: u64,
        #[arg(long)]
        json: bool,
    },
    /// Run CRN paired A/B evaluation for one or more declarative BalancePatch TOML/JSON files
    Ab {
        #[arg(long, default_value = "guild_war_safe_lv6")]
        scenario: String,
        #[arg(long = "patch", required = true)]
        patches: Vec<PathBuf>,
        #[arg(long, value_enum, default_value_t = CliAbMode::HeadToHead)]
        mode: CliAbMode,
        #[arg(long, default_value_t = 128)]
        battles: usize,
        #[arg(long, default_value_t = 20265005)]
        seed: u64,
        #[arg(long)]
        strict_redlines: bool,
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Scan 10-stat marginal elasticity, per-class equivalent weights, speed breakpoints & potential curves
    Sensitivity {
        #[arg(long, default_value = "guild_war_safe_lv6")]
        scenario: String,
        #[arg(long, value_enum, value_delimiter = ',', default_values_t = vec![CliTier::Safe6, CliTier::Pot8, CliTier::Pot10])]
        tiers: Vec<CliTier>,
        #[arg(long, value_delimiter = ',', default_values_t = vec![3.0, 6.0, 10.0])]
        perturb_pcts: Vec<f64>,
        #[arg(long, default_value_t = 64)]
        battles: usize,
        #[arg(long)]
        skip_class_matrix: bool,
        #[arg(long)]
        skip_speed: bool,
        #[arg(long)]
        skip_potential: bool,
        #[arg(long, default_value_t = 20266006)]
        seed: u64,
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Run evolutionary loadout explorer & game-theoretic Meta analysis (Elo / Nash / AlphaRank)
    Meta {
        #[arg(long, value_enum, default_value_t = CliTier::Safe6)]
        tier: CliTier,
        #[arg(long)]
        patch: Option<PathBuf>,
        #[arg(long, default_value_t = 3)]
        generations: usize,
        #[arg(long, default_value_t = 8)]
        top_k: usize,
        #[arg(long, default_value_t = 32)]
        rr_battles: usize,
        #[arg(long, default_value_t = 20267007)]
        seed: u64,
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Generate complete TuningAdvisor diagnostic report (Markdown + JSON + offline HTML dashboard + archive)
    Report {
        #[arg(long, default_value = "guild_war_safe_lv6")]
        scenario: String,
        #[arg(long, value_enum, value_delimiter = ',', default_values_t = vec![CliTier::Safe6, CliTier::Pot8, CliTier::Pot10])]
        tiers: Vec<CliTier>,
        #[arg(long = "patch")]
        patches: Vec<PathBuf>,
        #[arg(long, default_value_t = 64)]
        battles: usize,
        #[arg(long, default_value_t = 2)]
        meta_generations: usize,
        #[arg(long, default_value_t = 8)]
        meta_top_k: usize,
        #[arg(long, default_value_t = 32)]
        meta_rr_battles: usize,
        #[arg(long, default_value_t = 20268008)]
        seed: u64,
        #[arg(long, default_value = "data/sim_runs/latest")]
        out: PathBuf,
        #[arg(long)]
        archive_root: Option<PathBuf>,
        #[arg(long)]
        run_id: Option<String>,
    },
    /// Stream-collect sharded 10v10 dual-perspective decision trajectories with governance audit
    Collect {
        #[arg(long, value_delimiter = ',', default_values_t = vec![
            "guild_war_safe_lv6".to_string(),
            "guild_war_potential_lv8".to_string(),
            "star_mansion_elite_trial".to_string(),
            "hexagram_sovereign_challenge".to_string(),
        ])]
        scenarios: Vec<String>,
        #[arg(long, default_value_t = 256)]
        battles_per_scenario: usize,
        #[arg(long, default_value_t = 256)]
        shard_size: usize,
        #[arg(long, default_value_t = 1.0)]
        sample_rate: f64,
        #[arg(long, default_value_t = 0.0)]
        min_excitement: f32,
        #[arg(long, value_enum, default_value_t = CliShardFormat::Bincode)]
        format: CliShardFormat,
        #[arg(long, default_value_t = 20261010)]
        seed: u64,
        #[arg(long, default_value = "data/datasets/sim_v1")]
        out: PathBuf,
    },
    /// Verify and reconstruct production BattleReplay (.replay/.bin) files into governed shards
    Ingest {
        #[arg(long)]
        replays_dir: PathBuf,
        #[arg(long, value_enum, default_value_t = CliQualityTier::T3)]
        quality_tier: CliQualityTier,
        #[arg(long, default_value_t = 256)]
        shard_size: usize,
        #[arg(long, value_enum, default_value_t = CliShardFormat::Bincode)]
        format: CliShardFormat,
        #[arg(long, default_value = "data/datasets/ingested_replays")]
        out: PathBuf,
    },
    /// Mine high-winrate human+pet tactical patterns & anti-patterns from a sharded dataset
    Mine {
        #[arg(long, default_value = "data/datasets/xianarena_1m_v1")]
        dataset: PathBuf,
        #[arg(long)]
        max_shards: Option<usize>,
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Run offline evolutionary calibration for game-ai UtilityWeights with held-out CRN validation
    Calibrate {
        #[arg(long, value_enum, default_value_t = CliTier::Safe6)]
        tier: CliTier,
        #[arg(long, default_value_t = 4)]
        generations: usize,
        #[arg(long, default_value_t = 8)]
        pop_size: usize,
        #[arg(long, default_value_t = 32)]
        eval_battles: usize,
        #[arg(long, default_value_t = 128)]
        val_battles: usize,
        #[arg(long, default_value_t = 20261111)]
        seed: u64,
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Evaluate any policy on the 60-puzzle 10v10 tactical optimal-play benchmark suite
    EvalPuzzles {
        #[arg(long, value_enum, default_value_t = CliPuzzlePolicy::IsMcts)]
        policy: CliPuzzlePolicy,
        #[arg(long)]
        limit: Option<usize>,
        #[arg(long, default_value_t = 20261515)]
        seed: u64,
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Parallel resumable SM-MCTS / IS-MCTS Teacher trajectory factory (s, π_MCTS, Q, V)
    TeacherGen {
        #[arg(long, value_enum, default_value_t = CliTeacherSolver::SmMcts)]
        solver: CliTeacherSolver,
        #[arg(long, value_enum, default_value_t = CliBanditAlgo::DecoupledPuct)]
        algo: CliBanditAlgo,
        #[arg(long, default_value_t = 64)]
        battles: usize,
        #[arg(long, default_value_t = 32)]
        shard_size: usize,
        #[arg(long, default_value_t = 24)]
        max_turns: u16,
        #[arg(long, default_value_t = 24)]
        iters: u32,
        #[arg(long, default_value_t = 200)]
        max_ms: u64,
        #[arg(long, default_value_t = 3)]
        worlds: usize,
        #[arg(long, default_value_t = 1)]
        rollout_depth: u8,
        #[arg(long, value_enum, default_value_t = CliShardFormat::Bincode)]
        format: CliShardFormat,
        #[arg(long)]
        no_resume: bool,
        #[arg(long, default_value_t = 20261601)]
        seed: u64,
        #[arg(long, default_value = "data/datasets/teacher_mcts_v1")]
        out: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// MuZero-style Search Reanalysis over existing governed XATRJ001 trajectory shards
    Reanalyze {
        #[arg(long, default_value = "data/datasets/xianarena_1m_v1")]
        input: PathBuf,
        #[arg(long, default_value_t = 128)]
        max_battles: usize,
        #[arg(long, default_value_t = 1)]
        stride: usize,
        #[arg(long, default_value_t = 24)]
        iters: u32,
        #[arg(long, value_enum, default_value_t = CliShardFormat::Bincode)]
        format: CliShardFormat,
        #[arg(long, default_value_t = 20261650)]
        seed: u64,
        #[arg(long, default_value = "data/datasets/teacher_reanalyzed_v1")]
        out: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Export sharded XATRJ001 Teacher trajectories to compact cross-language ML binary tensors
    ExportTensors {
        #[arg(long, default_value = "data/datasets/teacher_mcts_v1")]
        input: PathBuf,
        #[arg(long, default_value = "data/tensors/teacher_mcts_v1")]
        out: PathBuf,
        #[arg(long, default_value_t = 25000)]
        max_samples: usize,
        #[arg(long)]
        json: bool,
    },
    /// Evaluate a trained XAMODEL1 neural policy on the 60-puzzle tactical benchmark suite
    EvalNeural {
        #[arg(long, default_value = "data/models/pretrained_v1/model_fp32.xamodel")]
        model: PathBuf,
        #[arg(long, default_value = "policy-value")]
        mode: String,
        #[arg(long)]
        limit: Option<usize>,
        #[arg(long, default_value_t = 20261515)]
        seed: u64,
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Run 16-probe Human+Pet skill understanding, ±15% unseen BalancePatch zero-shot transfer & interpretability diagnostics
    EvalSkillTransfer {
        #[arg(long, default_value = "data/models/pretrained_v1/model_fp32.xamodel")]
        model: PathBuf,
        #[arg(long, default_value_t = 32)]
        battles_per_patch: usize,
        #[arg(long, default_value_t = 20262020)]
        seed: u64,
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Evaluate an external HTTP neural policy (e.g. frozen DynaReason) on 60 puzzles or 10v10 mirror CRN H2H
    EvalExternal {
        #[arg(long, default_value = "127.0.0.1:18917")]
        endpoint: String,
        #[arg(long, default_value = "DynaReason-v2-MetaRL")]
        label: String,
        #[arg(long, default_value = "puzzles")]
        mode: String,
        #[arg(long, default_value = "legacy")]
        opponent: String,
        #[arg(long, default_value_t = 32)]
        battles: usize,
        #[arg(long)]
        limit: Option<usize>,
        #[arg(long, default_value_t = 20261919)]
        seed: u64,
        #[arg(long)]
        patch: Option<PathBuf>,
        #[arg(long, default_value_t = 0)]
        sims: usize,
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Run paired 10v10 mirror CRN head-to-head evaluation of a XAMODEL1 checkpoint vs another model or baseline AI
    EvalH2h {
        #[arg(long)]
        model_a: PathBuf,
        #[arg(long, default_value = "calibrated")]
        model_b: String,
        #[arg(long, default_value = "macro-rerank")]
        mode: String,
        #[arg(long, default_value_t = 64)]
        battles: usize,
        #[arg(long, default_value_t = 20262222)]
        seed: u64,
        #[arg(long)]
        json: bool,
    },
    /// Run high-throughput binary IPC vectorized 10v10 self-play environment server (`XAVEC001`)
    VecEnvServer {
        #[arg(long, default_value_t = 32)]
        num_envs: usize,
        #[arg(long, default_value = "calibrated")]
        opponent: String,
        #[arg(long)]
        opponent_model: Option<PathBuf>,
        #[arg(long, default_value_t = 0.05)]
        stat_jitter: f32,
        #[arg(long, default_value_t = 24)]
        max_turns: u16,
        #[arg(long, default_value_t = 20262121)]
        seed: u64,
    },
    /// Benchmark Neural-Guided SM-MCTS time-strength scaling curve (Direct <10ms / 48 sims / 512 sims) + 60 puzzles
    EvalNeuralMcts {
        #[arg(long, default_value = "data/models/league_psro_v1/main_agent_fp32.xamodel")]
        model: PathBuf,
        #[arg(long, default_value_t = 32)]
        battles: usize,
        #[arg(long, default_value_t = 48)]
        light_sims: u32,
        #[arg(long, default_value_t = 512)]
        deep_sims: u32,
        #[arg(long, default_value_t = 20262424)]
        seed: u64,
        #[arg(long, default_value = "benchmarks/neural_mcts")]
        out: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Run MuZero-style Neural-Guided SM-MCTS offline Reanalyze over historical trajectory shards
    NeuralReanalyze {
        #[arg(long, default_value = "data/datasets/teacher_mcts_v1")]
        in_dir: PathBuf,
        #[arg(long, default_value = "data/datasets/neural_reanalyzed_v1")]
        out_dir: PathBuf,
        #[arg(long, default_value = "data/models/league_psro_v1/main_agent_fp32.xamodel")]
        model: PathBuf,
        #[arg(long, default_value_t = 64)]
        sims: u32,
        #[arg(long, default_value_t = 32)]
        max_battles: usize,
        #[arg(long, default_value_t = 2)]
        turn_stride: usize,
        #[arg(long, default_value_t = 20262425)]
        seed: u64,
        #[arg(long)]
        json: bool,
    },
    /// Solve single-turn "Current Optimal Solution" (V(s), Top-3 10-unit plans, PV & Chinese commentary)
    AnalyzeTurn {
        /// Optional BattleSnapshot JSON path (omit to analyze a built-in 10v10 GuildWar demo board)
        #[arg(long)]
        snapshot: Option<PathBuf>,
        #[arg(long, default_value = "data/models/deploy_v1/combat_model_int8.xamodel")]
        model: PathBuf,
        #[arg(long, default_value = "team_a")]
        side: String,
        #[arg(long, default_value = "omniscient")]
        perspective: String,
        #[arg(long, default_value_t = 64)]
        sims: u32,
        #[arg(long, default_value_t = 20262601)]
        seed: u64,
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Coach a full 10v10 BattleReplay: win-rate curve, Turning Points, Blunders (ΔV <= -8%) & JSON/MD/HTML
    AnalyzeReplay {
        /// Optional BattleReplay JSON or .bin path (omit to generate & coach a live 10v10 GuildWar demo)
        #[arg(long)]
        replay: Option<PathBuf>,
        #[arg(long, default_value = "data/models/deploy_v1/combat_model_int8.xamodel")]
        model: PathBuf,
        #[arg(long, default_value = "team_a")]
        side: String,
        #[arg(long, default_value = "omniscient")]
        perspective: String,
        #[arg(long, default_value_t = 48)]
        sims: u32,
        #[arg(long, default_value_t = 8.0)]
        blunder_pct: f32,
        #[arg(long, default_value_t = 20262602)]
        seed: u64,
        #[arg(long, default_value = "data/oracle_reports/latest")]
        out: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Serve lightweight pure-Rust HTTP/1.1 Tactical Oracle & Replay Coach API
    OracleServe {
        #[arg(long, default_value = "127.0.0.1:8095")]
        bind: String,
        #[arg(long, default_value = "data/models/deploy_v1/combat_model_int8.xamodel")]
        model: PathBuf,
    },
    /// Run 5-mode Smart NPC canary rollout, 1,000-agent concurrent SLA stress & replay feedback loop
    CanaryFleet {
        #[arg(long, default_value = "data/models/deploy_v1/combat_model_int8.xamodel")]
        model: PathBuf,
        #[arg(long, default_value = "deploy_v1_int8")]
        version: String,
        #[arg(long, default_value_t = 8)]
        battles_per_mode: usize,
        #[arg(long, default_value_t = 1000)]
        agents: usize,
        #[arg(long, default_value_t = 2)]
        waves: usize,
        #[arg(long, default_value_t = 20262701)]
        seed: u64,
        #[arg(long, default_value = "data/canary_reports/latest")]
        out: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Run Strong-Model + Exploiter + Rule-AI equipment balance regression CI closed loop
    BalanceCi {
        #[arg(long)]
        patch: PathBuf,
        #[arg(long, default_value = "rule,model,exploiter")]
        policy_suite: String,
        #[arg(long, default_value = "data/models/league_psro_v1/main_agent_fp32.xamodel")]
        champion: PathBuf,
        #[arg(long, default_value = "data/models/league_psro_v1/main_exploiter_fp32.xamodel")]
        exploiter: PathBuf,
        #[arg(long, value_enum, default_value_t = CliTier::Pot8)]
        tier: CliTier,
        #[arg(long, default_value_t = 8)]
        battles_per_pair: usize,
        #[arg(long, default_value_t = 24)]
        ab_battles: usize,
        #[arg(long)]
        fast_adapt: bool,
        #[arg(long, default_value_t = 12)]
        fast_adapt_steps: usize,
        #[arg(long)]
        strict_exit: bool,
        #[arg(long, default_value_t = 20262801)]
        seed: u64,
        #[arg(long, default_value = "data/balance_ci/latest")]
        out: PathBuf,
        #[arg(long)]
        json: bool,
    },
}

fn main() {
    let cli = Cli::parse();
    let data = GameData::load_embedded().expect("embedded GameData must pass validation");

    match cli.command {
        Commands::Catalog { json } => {
            let cat = build_mechanics_catalog(&data);
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&cat).expect("serialize catalog")
                );
            } else {
                println!(
                    "XianArena Combat Mechanics Catalog:\n  Heroes: {} classes | {} active skills | {} talents\n  Pets:   {} archetypes | {} active skills | {}/{} traits\n  Items:  {} tactical artifacts | {} medicines",
                    cat.hero_classes,
                    cat.hero_active_skills,
                    cat.hero_talents,
                    cat.pet_archetypes,
                    cat.pet_active_skills,
                    cat.declared_pet_traits,
                    cat.canonical_pet_traits,
                    cat.artifacts,
                    cat.medicines,
                );
                for ps in &cat.pet_skills {
                    println!(
                        "  - [{}] {} ({}) | {:?} {:?}x{} | MP={} CD={} | power={:.0}% | tags={:?}",
                        ps.archetype_name,
                        ps.skill_name,
                        ps.skill_id,
                        ps.kind,
                        ps.target,
                        ps.max_targets,
                        ps.mp_cost,
                        ps.cooldown_turns,
                        ps.power_pct,
                        ps.semantic_tags,
                    );
                }
            }
        }
        Commands::AuditPets => match audit_pet_mechanics(&data) {
            Ok(cat) => {
                println!(
                    "OK: {} pet archetypes, {} active pet skills, {}/{} canonical traits verified.",
                    cat.pet_archetypes,
                    cat.pet_active_skills,
                    cat.declared_pet_traits,
                    cat.canonical_pet_traits
                );
            }
            Err(errs) => {
                eprintln!("Pet mechanics audit failed:");
                for e in errs {
                    eprintln!("  - {e}");
                }
                std::process::exit(1);
            }
        },
        Commands::Simulate {
            battles,
            tier,
            max_turns,
            verify_replays,
            seed,
            json,
        } => {
            let gear_tier: GearTierPreset = tier.into();
            let comps = [
                TeamCompPreset::FlexLingxu,
                TeamCompPreset::FlexTianjian,
                TeamCompPreset::FlexXuanlei,
                TeamCompPreset::FlexJishi,
            ];
            let mut configs = Vec::with_capacity(battles);
            for i in 0..battles {
                let comp_a = comps[(i / 4) % 4];
                let comp_b = comps[i % 4];
                let mut cfg = ArenaMatchConfig::guild_war(
                    i as u64 + 1,
                    seed.wrapping_add(i as u64 * 7919),
                    comp_a.build_team_specs(gear_tier),
                    comp_b.build_team_specs(gear_tier),
                );
                cfg.max_turns = max_turns;
                if i < verify_replays {
                    cfg.record_replay = true;
                    cfg.verify_replay = true;
                }
                configs.push(cfg);
            }

            let (report, _) = run_batch_10v10(&data, &configs).expect("10v10 batch simulation");
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report).expect("serialize report")
                );
            } else {
                println!(
                    "XianArena 10v10 Simulation [{}]\n  Battles: {} (A={} / B={} / Draw={}) | TeamA WR: {:.2}% | Avg Turns: {:.2} | First Kill: T{:.2}\n  Hero Skills/Battle: {:.1} | Pet Skills/Battle: {:.1} | Artifacts/Battle: {:.1} | Medicines/Battle: {:.1} (ResTriggers: {:.2})\n  In-Battle Pet Summons: {:.2} | Blessed Revives: {:.2} | Pet Dmg Share: {:.2}% | Seal Hit: {:.2}% | SHA-256 Replays Verified: {}",
                    gear_tier.label(),
                    report.battles_simulated,
                    report.team_a_wins,
                    report.team_b_wins,
                    report.draws,
                    report.team_a_winrate_pct,
                    report.avg_turns,
                    report.avg_first_kill_turn,
                    report.avg_hero_skills_per_battle,
                    report.avg_pet_skills_per_battle,
                    report.avg_artifacts_per_battle,
                    report.avg_medicines_per_battle,
                    report.avg_medicine_resistance_triggers,
                    report.avg_in_battle_pet_summons,
                    report.avg_blessed_revives_per_battle,
                    report.avg_pet_damage_share_pct,
                    report.seal_hit_rate_pct,
                    report.replays_verified,
                );
            }
        }
        Commands::Scenarios { json } => {
            let list = builtin_scenarios();
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&list).expect("serialize scenarios")
                );
            } else {
                println!("Built-in XianArena Scenarios ({}):", list.len());
                for s in &list {
                    println!(
                        "  - {:<30} | mirror={} | {} vs {} | {}",
                        s.id,
                        s.mirror_swap,
                        s.policy_a.label(),
                        s.policy_b.label(),
                        s.name
                    );
                }
            }
        }
        Commands::Run {
            scenario,
            battles,
            seed,
            out,
            json,
        } => {
            let spec = resolve_scenario(&scenario).unwrap_or_else(|e| {
                eprintln!("Error loading scenario '{scenario}': {e}");
                std::process::exit(1);
            });
            let (report, _) = run_scenario(&data, &spec, battles, seed).unwrap_or_else(|e| {
                eprintln!("Error running scenario '{}': {e}", spec.id);
                std::process::exit(1);
            });
            if let Some(dir) = out {
                report.write_artifacts(&dir).unwrap_or_else(|e| {
                    eprintln!("Error writing artifacts to {}: {e}", dir.display());
                    std::process::exit(1);
                });
            }
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report).expect("serialize scenario report")
                );
            } else {
                println!("{}", report.render_markdown());
            }
        }
        Commands::Bench {
            battles,
            threads,
            tier,
            max_turns,
            headless,
            seed,
            json,
        } => {
            let mut bcfg = BenchConfig {
                battles,
                tier: tier.into(),
                max_turns,
                headless,
                seed,
                ..BenchConfig::default()
            };
            if let Some(t) = threads {
                bcfg.threads = t;
            }

            let rep = run_throughput_bench(&data, &bcfg).unwrap_or_else(|e| {
                eprintln!("Benchmark failed: {e}");
                std::process::exit(1);
            });
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&rep).expect("serialize bench report")
                );
            } else {
                println!(
                    "XianArena 10v10 Throughput Benchmark [{} | {} threads | headless={}]\n  Battles: {} in {:.2} ms => {:.1} battles/sec ({:.0} battles/min) [>=10k/min: {}]\n  Turns:   {} total ({:.2}/battle) => {:.1} turns/sec | Turn Latency p50={:.1}us p95={:.1}us p99={:.1}us\n  Clone:   {:.0} BattleEngine::clone()/sec ({:.2} us/clone)\n  Gate:    {}/{} fast-vs-full SHA-256 determinism checks PASSED",
                    rep.tier,
                    rep.threads,
                    rep.headless,
                    rep.battles,
                    rep.elapsed_ms,
                    rep.battles_per_sec,
                    rep.battles_per_min,
                    rep.target_10k_per_min_pass,
                    rep.total_turns,
                    rep.avg_turns_per_battle,
                    rep.turns_per_sec,
                    rep.turn_latency_us_p50,
                    rep.turn_latency_us_p95,
                    rep.turn_latency_us_p99,
                    rep.engine_clones_per_sec,
                    rep.engine_clone_us,
                    rep.determinism_checks_passed,
                    bcfg.determinism_checks.min(bcfg.battles),
                );
            }
        }
        Commands::Ab {
            scenario,
            patches,
            mode,
            battles,
            seed,
            strict_redlines,
            out,
            json,
        } => {
            let sc = resolve_scenario(&scenario).unwrap_or_else(|e| {
                eprintln!("Error resolving scenario '{scenario}': {e}");
                std::process::exit(1);
            });
            let mut loaded = Vec::with_capacity(patches.len());
            for p in &patches {
                match load_patch_from_file(p) {
                    Ok(bp) => loaded.push(bp),
                    Err(e) => {
                        eprintln!("Error loading patch '{}': {e}", p.display());
                        std::process::exit(1);
                    }
                }
            }
            let report = run_multi_patch_ab(
                &data,
                &loaded,
                &sc,
                mode.into(),
                battles,
                seed,
                strict_redlines,
            )
            .unwrap_or_else(|e| {
                eprintln!("Error running A/B evaluation: {e}");
                std::process::exit(1);
            });
            if let Some(dir) = out {
                report.write_artifacts(&dir).unwrap_or_else(|e| {
                    eprintln!("Error writing A/B artifacts to {}: {e}", dir.display());
                    std::process::exit(1);
                });
            }
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report).expect("serialize AB report")
                );
            } else {
                println!("{}", report.render_markdown());
            }
        }
        Commands::Sensitivity {
            scenario,
            tiers,
            perturb_pcts,
            battles,
            skip_class_matrix,
            skip_speed,
            skip_potential,
            seed,
            out,
            json,
        } => {
            let sc = resolve_scenario(&scenario).unwrap_or_else(|e| {
                eprintln!("Error resolving scenario '{scenario}': {e}");
                std::process::exit(1);
            });
            let scfg = SensitivityConfig {
                tiers: tiers.into_iter().map(Into::into).collect(),
                perturb_pcts,
                battles_per_point: battles,
                run_class_matrix: !skip_class_matrix,
                run_speed_breakpoints: !skip_speed,
                run_potential_curve: !skip_potential,
                seed,
                ..SensitivityConfig::default()
            };

            let report = run_sensitivity_scan(&data, &sc, &scfg).unwrap_or_else(|e| {
                eprintln!("Error running sensitivity scan: {e}");
                std::process::exit(1);
            });
            if let Some(dir) = out {
                report.write_artifacts(&dir).unwrap_or_else(|e| {
                    eprintln!("Error writing sensitivity artifacts to {}: {e}", dir.display());
                    std::process::exit(1);
                });
            }
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report).expect("serialize sensitivity report")
                );
            } else {
                println!("{}", report.render_markdown());
            }
        }
        Commands::Meta {
            tier,
            patch,
            generations,
            top_k,
            rr_battles,
            seed,
            out,
            json,
        } => {
            let active_data = if let Some(patch_path) = patch {
                let bp = load_patch_from_file(&patch_path).unwrap_or_else(|e| {
                    eprintln!("Error loading patch '{}': {e}", patch_path.display());
                    std::process::exit(1);
                });
                let applied = apply_balance_patch(&data, &bp, false).unwrap_or_else(|e| {
                    eprintln!("Error applying patch '{}': {e}", bp.id);
                    std::process::exit(1);
                });
                applied.data
            } else {
                data.clone()
            };

            let mcfg = MetaSolverConfig {
                tier: tier.into(),
                generations,
                top_k,
                rr_battles_per_pair: rr_battles,
                seed,
                ..MetaSolverConfig::default()
            };

            let report = run_meta_analysis(&active_data, &mcfg).unwrap_or_else(|e| {
                eprintln!("Error running meta analysis: {e}");
                std::process::exit(1);
            });
            if let Some(dir) = out {
                report.write_artifacts(&dir).unwrap_or_else(|e| {
                    eprintln!("Error writing meta artifacts to {}: {e}", dir.display());
                    std::process::exit(1);
                });
            }
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report).expect("serialize meta report")
                );
            } else {
                println!("{}", report.render_markdown());
            }
        }
        Commands::Report {
            scenario,
            tiers,
            patches,
            battles,
            meta_generations,
            meta_top_k,
            meta_rr_battles,
            seed,
            out,
            archive_root,
            run_id,
        } => {
            let mut loaded_patches = Vec::with_capacity(patches.len());
            for p in &patches {
                match load_patch_from_file(p) {
                    Ok(bp) => loaded_patches.push(bp),
                    Err(e) => {
                        eprintln!("Error loading patch '{}': {e}", p.display());
                        std::process::exit(1);
                    }
                }
            }
            let tier_list: Vec<GearTierPreset> = tiers.into_iter().map(Into::into).collect();
            let primary_tier = tier_list.first().copied().unwrap_or(GearTierPreset::SafeLv6);

            let mut rcfg = BalanceReportConfig {
                scenario_id: scenario,
                ..BalanceReportConfig::default()
            };
            rcfg.sensitivity.tiers = tier_list;
            rcfg.sensitivity.battles_per_point = battles;
            rcfg.sensitivity.seed = seed;
            rcfg.meta.tier = primary_tier;
            rcfg.meta.generations = meta_generations;
            rcfg.meta.top_k = meta_top_k;
            rcfg.meta.rr_battles_per_pair = meta_rr_battles;
            rcfg.meta.seed = seed ^ 0x7007;
            rcfg.candidate_patches = loaded_patches;
            rcfg.ab_battles = battles;
            rcfg.run_id_override = run_id;

            let bundle =
                run_full_balance_diagnostic(&data, &rcfg, archive_root.as_deref()).unwrap_or_else(
                    |e| {
                        eprintln!("Error running balance diagnostic report: {e}");
                        std::process::exit(1);
                    },
                );
            let paths = bundle
                .write_bundle(&out, archive_root.as_deref())
                .unwrap_or_else(|e| {
                    eprintln!("Error writing diagnostic bundle: {e}");
                    std::process::exit(1);
                });

            println!(
                "XianArena Balance Diagnostic Complete [{}]\n  Health Score: {:.1} / 100 | Recommendations: {} | Meta N_eff: {:.2}\n  Markdown:  {}\n  Metrics:   {}\n  Dashboard: {}\n  Patch:     {}",
                bundle.metadata.run_id,
                bundle.health_score,
                bundle.recommendations.len(),
                bundle.meta.effective_archetypes,
                paths.md_path.display(),
                paths.json_path.display(),
                paths.html_path.display(),
                paths.patch_toml_path.display(),
            );
            if let Some(idx) = paths.archive_index_path {
                println!("  Archive:   {}", idx.display());
            }
        }
        Commands::Collect {
            scenarios,
            battles_per_scenario,
            shard_size,
            sample_rate,
            min_excitement,
            format,
            seed,
            out,
        } => {
            let mut ccfg = CollectorConfig {
                scenarios,
                battles_per_scenario,
                battles_per_shard: shard_size,
                sample_rate,
                format: format.into(),
                seed,
                out_dir: out.clone(),
                ..CollectorConfig::default()
            };
            ccfg.filter.min_excitement = min_excitement;

            let manifest = collect_dataset_shards(&data, &ccfg).unwrap_or_else(|e| {
                eprintln!("Error collecting dataset shards: {e}");
                std::process::exit(1);
            });
            println!(
                "XianArena Trajectory Collection Complete [{}]\n  Battles: {} accepted / {} inspected | Turn Steps: {} | Single-Unit Decision Steps: {}\n  Shards:  {} ({:.2} MiB) | Avg Turns: {:.2} | Avg Excitement: {:.1}/100 | Action Entropy: {:.3}\n  Coverage: Classes={}/4 | HeroSkills={}/{} | PetSkills={}/{} | Artifacts={}/{} | PermInv={}/{}\n  Manifest: {}",
                out.display(),
                manifest.total_battles,
                manifest.audit.battles_inspected,
                manifest.total_turn_steps,
                manifest.total_unit_decision_steps,
                manifest.shards.len(),
                manifest.total_bytes as f64 / (1024.0 * 1024.0),
                manifest.audit.avg_turns,
                manifest.audit.avg_excitement,
                manifest.audit.action_entropy_normalized,
                manifest.audit.classes_observed,
                manifest.audit.hero_skills_observed,
                manifest.audit.hero_skills_total,
                manifest.audit.pet_skills_observed,
                manifest.audit.pet_skills_total,
                manifest.audit.artifacts_observed,
                manifest.audit.artifacts_total,
                manifest.audit.permutation_invariance_passed,
                manifest.audit.permutation_invariance_checks,
                out.join("manifest.json").display(),
            );
        }
        Commands::Ingest {
            replays_dir,
            quality_tier,
            shard_size,
            format,
            out,
        } => {
            let icfg = ReplayIngestConfig {
                out_dir: out.clone(),
                quality_tier: quality_tier.into(),
                battles_per_shard: shard_size,
                format: format.into(),
                ..ReplayIngestConfig::default()
            };

            let manifest = ingest_replay_directory(&data, &replays_dir, &icfg).unwrap_or_else(|e| {
                eprintln!("Error ingesting replays from {}: {e}", replays_dir.display());
                std::process::exit(1);
            });
            println!(
                "XianArena Replay Ingest Complete [{} -> {}]\n  Accepted: {} / {} (Duplicates: {}, Tampered Rejected: {})\n  Turn Steps: {} | Unit Decision Steps: {} | Manifest: {}",
                replays_dir.display(),
                out.display(),
                manifest.total_battles,
                manifest.audit.battles_inspected,
                manifest.audit.battles_rejected_duplicate,
                manifest.audit.battles_rejected_tampered_replay,
                manifest.total_turn_steps,
                manifest.total_unit_decision_steps,
                out.join("manifest.json").display(),
            );
        }
        Commands::Mine {
            dataset,
            max_shards,
            out,
            json,
        } => {
            let report = mine_dataset_directory(&dataset, max_shards).unwrap_or_else(|e| {
                eprintln!("Error mining dataset '{}': {e}", dataset.display());
                std::process::exit(1);
            });
            if let Some(dir) = out {
                report.write_artifacts(&dir).unwrap_or_else(|e| {
                    eprintln!("Error writing mining artifacts to {}: {e}", dir.display());
                    std::process::exit(1);
                });
            }
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report).expect("serialize mining report")
                );
            } else {
                println!("{}", report.render_markdown());
            }
        }
        Commands::Calibrate {
            tier,
            generations,
            pop_size,
            eval_battles,
            val_battles,
            seed,
            out,
            json,
        } => {
            let ccfg = CalibrationConfig {
                tier: tier.into(),
                generations,
                population_size: pop_size,
                eval_battles,
                validation_battles: val_battles,
                seed,
                ..CalibrationConfig::default()
            };

            let report = calibrate_utility_weights(&data, &ccfg).unwrap_or_else(|e| {
                eprintln!("Error calibrating UtilityWeights: {e}");
                std::process::exit(1);
            });
            if let Some(dir) = out {
                report.write_artifacts(&dir).unwrap_or_else(|e| {
                    eprintln!("Error writing calibration artifacts to {}: {e}", dir.display());
                    std::process::exit(1);
                });
            }
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report).expect("serialize calibration report")
                );
            } else {
                println!("{}", report.render_markdown());
            }
        }
        Commands::EvalPuzzles {
            policy,
            limit,
            seed,
            out,
            json,
        } => {
            if let Some(ref dir) = out {
                let _ = export_puzzle_suite_manifest(&data, dir);
            }
            let targets: Vec<(&str, PuzzleEvalPolicy)> = match policy {
                CliPuzzlePolicy::Legacy => vec![("legacy", PuzzleEvalPolicy::Legacy)],
                CliPuzzlePolicy::Calibrated => vec![("calibrated", PuzzleEvalPolicy::Calibrated)],
                CliPuzzlePolicy::Grandmaster => vec![("grandmaster", PuzzleEvalPolicy::Grandmaster)],
                CliPuzzlePolicy::SmMcts => vec![("sm_mcts", PuzzleEvalPolicy::SmMcts)],
                CliPuzzlePolicy::IsMcts => vec![("is_mcts", PuzzleEvalPolicy::IsMcts)],
                CliPuzzlePolicy::All => vec![
                    ("legacy", PuzzleEvalPolicy::Legacy),
                    ("calibrated", PuzzleEvalPolicy::Calibrated),
                    ("grandmaster", PuzzleEvalPolicy::Grandmaster),
                    ("is_mcts", PuzzleEvalPolicy::IsMcts),
                ],
            };
            let mut reports = Vec::with_capacity(targets.len());
            for (tag, pol) in targets {
                let rep = evaluate_puzzle_suite(&data, pol, limit, seed);
                if let Some(ref dir) = out {
                    rep.write_artifacts(dir, tag).unwrap_or_else(|e| {
                        eprintln!("Error writing puzzle eval artifacts: {e}");
                        std::process::exit(1);
                    });
                }
                reports.push(rep);
            }
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&reports).expect("serialize puzzle reports")
                );
            } else {
                for rep in &reports {
                    println!("{}", rep.render_markdown());
                }
            }
        }
        Commands::TeacherGen {
            solver,
            algo,
            battles,
            shard_size,
            max_turns,
            iters,
            max_ms,
            worlds,
            rollout_depth,
            format,
            no_resume,
            seed,
            out,
            json,
        } => {
            let tcfg = TeacherGenConfig {
                solver_mode: match solver {
                    CliTeacherSolver::SmMcts => TeacherSolverMode::SmMcts,
                    CliTeacherSolver::IsMcts => TeacherSolverMode::IsMcts,
                },
                algorithm: match algo {
                    CliBanditAlgo::RegretMatching => BanditAlgorithm::RegretMatching,
                    CliBanditAlgo::Exp3Uct => BanditAlgorithm::Exp3Uct,
                    CliBanditAlgo::DecoupledPuct => BanditAlgorithm::DecoupledPuct,
                },
                total_battles: battles,
                shard_size,
                max_turns,
                mcts_iterations: iters,
                max_duration_ms: max_ms,
                is_mcts_worlds: worlds,
                rollout_depth,
                root_candidates: 10,
                gamma: 0.96,
                format: format.into(),
                resume: !no_resume,
                seed,
                out_dir: out,
            };
            let manifest = generate_teacher_dataset(&data, &tcfg).unwrap_or_else(|e| {
                eprintln!("Error generating teacher dataset: {e}");
                std::process::exit(1);
            });
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&manifest).expect("serialize teacher manifest")
                );
            } else {
                println!("{}", manifest.render_markdown());
            }
        }
        Commands::Reanalyze {
            input,
            max_battles,
            stride,
            iters,
            format,
            seed,
            out,
            json,
        } => {
            let rcfg = ReanalyzeConfig {
                input_dir: input,
                out_dir: out,
                max_battles,
                turn_stride: stride,
                mcts_iterations: iters,
                max_duration_ms: 200,
                rollout_depth: 1,
                format: format.into(),
                seed,
            };
            let manifest = reanalyze_dataset_shards(&data, &rcfg).unwrap_or_else(|e| {
                eprintln!("Error reanalyzing shards: {e}");
                std::process::exit(1);
            });
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&manifest).expect("serialize reanalyze manifest")
                );
            } else {
                println!("{}", manifest.render_markdown());
            }
        }
        Commands::ExportTensors {
            input,
            out,
            max_samples,
            json,
        } => {
            let report = export_teacher_shards_to_tensors(&data, &input, &out, max_samples)
                .unwrap_or_else(|e| {
                    eprintln!("Error exporting tensors from '{}': {e}", input.display());
                    std::process::exit(1);
                });
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report).expect("serialize tensor report")
                );
            } else {
                println!(
                    "XianArena Semantic Tensor Export Complete [v{}]\n  Input:   {}\n  Output:  {}\n  Samples: {} unit decisions across {} turn-groups ({} battles)\n  Catalog: {} x {} | Global: [{}] | Entities: {:?} | Bench: {:?} | SoftK={} | Aux={}",
                    report.schema_version,
                    report.input_dir,
                    report.out_dir,
                    report.samples_exported,
                    report.turn_groups_exported,
                    report.battles_processed,
                    report.semantic_shape[0],
                    report.semantic_shape[1],
                    report.global_dim,
                    report.entity_shape,
                    report.bench_shape,
                    report.soft_policy_k,
                    report.aux_target_dim,
                );
            }
        }
        Commands::EvalNeural {
            model,
            mode,
            limit,
            seed,
            out,
            json,
        } => {
            let rt = std::sync::Arc::new(XamodelRuntime::load(&model).unwrap_or_else(|e| {
                eprintln!("Error loading XAMODEL1 '{}': {e}", model.display());
                std::process::exit(1);
            }));
            let nmode = match mode.as_str() {
                "direct-ar" => NeuralPolicyMode::DirectAr,
                "macro-rerank" => NeuralPolicyMode::NeuralMacroRerank,
                "policy-value" => NeuralPolicyMode::NeuralPolicyValue,
                other => {
                    eprintln!("Unknown neural mode '{other}' (use direct-ar | macro-rerank | policy-value)");
                    std::process::exit(1);
                }
            };
            let label = format!("Neural({mode})");
            let data_cl = data.clone();
            let rep = xianarena::search::evaluate_puzzle_suite_with_factory(
                &data,
                &label,
                move || {
                    Box::new(NeuralCombatPolicy::new(
                        "neural_cli",
                        std::sync::Arc::clone(&rt),
                        &data_cl,
                        nmode,
                    ))
                },
                limit,
                seed,
            );
            if let Some(dir) = out {
                rep.write_artifacts(&dir, "neural_v1_sl").unwrap_or_else(|e| {
                    eprintln!("Error writing neural puzzle eval artifacts: {e}");
                    std::process::exit(1);
                });
            }
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&rep).expect("serialize neural puzzle report")
                );
            } else {
                println!("{}", rep.render_markdown());
            }
        }
        Commands::EvalSkillTransfer {
            model,
            battles_per_patch,
            seed,
            out,
            json,
        } => {
            let rep =
                run_skill_and_patch_transfer_benchmark(&data, &model, battles_per_patch, seed)
                    .unwrap_or_else(|e| {
                        eprintln!("Error running skill & patch transfer benchmark: {e}");
                        std::process::exit(1);
                    });
            if let Some(dir) = out {
                rep.write_artifacts(&dir).unwrap_or_else(|e| {
                    eprintln!("Error writing skill transfer artifacts: {e}");
                    std::process::exit(1);
                });
            }
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&rep).expect("serialize skill transfer report")
                );
            } else {
                println!("{}", rep.render_markdown());
            }
        }
        Commands::EvalExternal {
            endpoint,
            label,
            mode,
            opponent,
            battles,
            limit,
            seed,
            patch,
            sims,
            out,
            json,
        } => {
            let eff_data = if let Some(p_path) = patch {
                let bp = load_patch_from_file(&p_path).unwrap_or_else(|e| {
                    eprintln!("Error loading BalancePatch '{}': {e}", p_path.display());
                    std::process::exit(1);
                });
                apply_balance_patch(&data, &bp, false)
                    .unwrap_or_else(|e| {
                        eprintln!("Error applying BalancePatch: {e}");
                        std::process::exit(1);
                    })
                    .data
            } else {
                data.clone()
            };
            if mode == "puzzles" {
                let ep = endpoint.clone();
                let lb = label.clone();
                let rep = xianarena::search::evaluate_puzzle_suite_with_factory(
                    &eff_data,
                    &label,
                    move || -> Box<dyn game_ai::BattlePolicy> {
                        if sims > 0 {
                            Box::new(ExternalNeuralMctsPolicy::new(lb.clone(), ep.clone(), sims))
                        } else {
                            Box::new(ExternalHttpPolicy::new(lb.clone(), ep.clone()))
                        }
                    },
                    limit,
                    seed,
                );
                if let Some(dir) = out {
                    let _ = rep.write_artifacts(&dir, "dynareason_external");
                }
                if json {
                    println!("{}", serde_json::to_string_pretty(&rep).unwrap());
                } else {
                    println!("{}", rep.render_markdown());
                }
            } else {
                let rep = evaluate_external_h2h_crn(
                    &eff_data, &endpoint, &label, &opponent, battles, seed, sims,
                )
                .unwrap_or_else(|e| {
                    eprintln!("Error running external H2H eval: {e}");
                    std::process::exit(1);
                });
                if json {
                    println!("{}", serde_json::to_string_pretty(&rep).unwrap());
                } else {
                    println!(
                        "XianArena External H2H [{}]\n  A: {}\n  B: {}\n  Battles: {} | A Wins: {:.1} ({:.2}%) | Elo Δ: {:+.1} | Avg Turns: {:.2} | Latency A: {}us",
                        rep.mode, rep.model_a, rep.model_b, rep.battles,
                        rep.model_a_wins, rep.model_a_winrate_pct, rep.elo_delta,
                        rep.avg_turns, rep.avg_turn_us_a,
                    );
                }
            }
        }
        Commands::EvalH2h {
            model_a,
            model_b,
            mode,
            battles,
            seed,
            json,
        } => {
            let nmode = match mode.as_str() {
                "direct-ar" => NeuralPolicyMode::DirectAr,
                "macro-rerank" => NeuralPolicyMode::NeuralMacroRerank,
                "policy-value" => NeuralPolicyMode::NeuralPolicyValue,
                other => {
                    eprintln!("Unknown mode '{other}'");
                    std::process::exit(1);
                }
            };
            let rep = evaluate_neural_h2h_crn(&data, &model_a, &model_b, nmode, battles, seed)
                .unwrap_or_else(|e| {
                    eprintln!("Error running H2H eval: {e}");
                    std::process::exit(1);
                });
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&rep).expect("serialize h2h report")
                );
            } else {
                println!(
                    "XianArena Neural H2H [{}]\n  A: {}\n  B: {}\n  Battles: {} | A Wins: {:.1} ({:.2}%) | Elo Δ: {:+.1} | Avg Turns: {:.2} | Latency A: {}us",
                    rep.mode,
                    rep.model_a,
                    rep.model_b,
                    rep.battles,
                    rep.model_a_wins,
                    rep.model_a_winrate_pct,
                    rep.elo_delta,
                    rep.avg_turns,
                    rep.avg_turn_us_a,
                );
            }
        }
        Commands::VecEnvServer {
            num_envs,
            opponent,
            opponent_model,
            stat_jitter,
            max_turns,
            seed,
        } => {
            let opp = match opponent.as_str() {
                "legacy" => VecOpponentKind::LegacyUtility,
                "calibrated" => VecOpponentKind::CalibratedUtility,
                "grandmaster" => VecOpponentKind::GrandmasterNpc,
                "random" => VecOpponentKind::RandomLegal,
                "self-play" | "both-sides" => VecOpponentKind::BothSidesSelfPlay,
                "neural" => VecOpponentKind::NeuralModel {
                    path: opponent_model
                        .unwrap_or_else(|| PathBuf::from("data/models/pretrained_v1/model_fp32.xamodel"))
                        .display()
                        .to_string(),
                },
                other => {
                    eprintln!("Unknown opponent '{other}'");
                    std::process::exit(1);
                }
            };
            let cfg = VecEnvConfig {
                num_envs,
                seed,
                opponent: opp,
                domain_rand: DomainRandConfig {
                    stat_jitter_pct: stat_jitter,
                    max_turns,
                    ..DomainRandConfig::default()
                },
            };
            let mut mgr = VecBattleEnvManager::new(data, cfg).unwrap_or_else(|e| {
                eprintln!("Error initializing VecBattleEnvManager: {e}");
                std::process::exit(1);
            });
            if let Err(e) = mgr.serve_stdio() {
                eprintln!("VecEnvServer I/O terminated: {e}");
                std::process::exit(1);
            }
        }
        Commands::EvalNeuralMcts {
            model,
            battles,
            light_sims,
            deep_sims,
            seed,
            out,
            json,
        } => {
            let rep = evaluate_neural_mcts_scaling_curve(
                &data,
                &model,
                battles,
                light_sims,
                deep_sims,
                seed,
                Some(&out),
            )
            .unwrap_or_else(|e| {
                eprintln!("Error evaluating Neural-MCTS scaling curve: {e}");
                std::process::exit(1);
            });
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&rep).expect("serialize scaling report")
                );
            } else {
                println!("{}", rep.render_markdown());
            }
        }
        Commands::NeuralReanalyze {
            in_dir,
            out_dir,
            model,
            sims,
            max_battles,
            turn_stride,
            seed,
            json,
        } => {
            let guidance = NeuralGuidanceContext::from_model_path(&model, &data).unwrap_or_else(
                |e| {
                    eprintln!("Error loading neural guidance model '{}': {e}", model.display());
                    std::process::exit(1);
                },
            );
            let mut mcts_cfg = NeuralSmMctsConfig::light_realtime(seed);
            mcts_cfg.max_iterations = sims;
            mcts_cfg.max_duration_ms = (sims as u64 * 4).clamp(120, 1200);
            let rcfg = NeuralReanalyzeConfig {
                in_dir,
                out_dir,
                mcts_cfg,
                max_battles,
                turn_stride,
                format: ShardFormat::Bincode,
            };
            let label = model
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("neural_model");
            let rep = reanalyze_trajectories_with_neural_mcts(&data, &guidance, label, &rcfg)
                .unwrap_or_else(|e| {
                    eprintln!("Error running Neural Reanalyze: {e}");
                    std::process::exit(1);
                });
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&rep).expect("serialize reanalyze report")
                );
            } else {
                println!("{}", rep.render_markdown());
            }
        }
        Commands::AnalyzeTurn {
            snapshot,
            model,
            side,
            perspective,
            sims,
            seed,
            out,
            json,
        } => {
            let guidance = NeuralGuidanceContext::from_model_path(&model, &data).unwrap_or_else(
                |e| {
                    eprintln!("Error loading oracle model '{}': {e}", model.display());
                    std::process::exit(1);
                },
            );
            let target_side = match side.as_str() {
                "team_b" | "TeamB" | "b" => BattleSide::TeamB,
                _ => BattleSide::TeamA,
            };
            let persp = match perspective.as_str() {
                "fog" | "fog_of_war" => OraclePerspective::FogOfWar,
                _ => OraclePerspective::Omniscient,
            };
            let rep = if let Some(sp) = snapshot {
                let raw = std::fs::read_to_string(&sp).unwrap_or_else(|e| {
                    eprintln!("Error reading snapshot '{}': {e}", sp.display());
                    std::process::exit(1);
                });
                let snap: BattleSnapshot = serde_json::from_str(&raw).unwrap_or_else(|e| {
                    eprintln!("Error parsing BattleSnapshot JSON: {e}");
                    std::process::exit(1);
                });
                TacticalOracle::analyze_snapshot(&snap, &data, &guidance, target_side, persp, sims, seed)
                    .unwrap_or_else(|e| {
                        eprintln!("Oracle analysis failed: {e}");
                        std::process::exit(1);
                    })
            } else {
                let engine = build_demo_oracle_engine(&data, seed);
                TacticalOracle::analyze_engine_turn(
                    &engine,
                    &data,
                    &guidance,
                    target_side,
                    persp,
                    sims,
                    seed,
                )
            };
            if let Some(dir) = out {
                let _ = std::fs::create_dir_all(&dir);
                let _ = std::fs::write(
                    dir.join("turn_oracle.json"),
                    serde_json::to_string_pretty(&rep).unwrap(),
                );
                let _ = std::fs::write(dir.join("turn_oracle.md"), rep.render_markdown());
            }
            if json {
                println!("{}", serde_json::to_string_pretty(&rep).unwrap());
            } else {
                println!("{}", rep.render_markdown());
            }
        }
        Commands::AnalyzeReplay {
            replay,
            model,
            side,
            perspective,
            sims,
            blunder_pct,
            seed,
            out,
            json,
        } => {
            let guidance = NeuralGuidanceContext::from_model_path(&model, &data).unwrap_or_else(
                |e| {
                    eprintln!("Error loading oracle model '{}': {e}", model.display());
                    std::process::exit(1);
                },
            );
            let target_side = match side.as_str() {
                "team_b" | "TeamB" | "b" => BattleSide::TeamB,
                _ => BattleSide::TeamA,
            };
            let persp = match perspective.as_str() {
                "fog" | "fog_of_war" => OraclePerspective::FogOfWar,
                _ => OraclePerspective::Omniscient,
            };
            let loaded_replay = if let Some(rp) = replay {
                let bytes = std::fs::read(&rp).unwrap_or_else(|e| {
                    eprintln!("Error reading replay '{}': {e}", rp.display());
                    std::process::exit(1);
                });
                if rp.extension().and_then(|s| s.to_str()) == Some("json") {
                    serde_json::from_slice::<BattleReplay>(&bytes).unwrap_or_else(|e| {
                        eprintln!("Error parsing BattleReplay JSON: {e}");
                        std::process::exit(1);
                    })
                } else {
                    BattleReplay::from_bytes(&bytes).unwrap_or_else(|e| {
                        eprintln!("Error decoding BattleReplay binary: {e}");
                        std::process::exit(1);
                    })
                }
            } else {
                build_demo_oracle_replay(&data, seed)
            };

            let cfg = ReplayCoachConfig {
                focus_side: target_side,
                perspective: persp,
                simulations_per_turn: sims,
                blunder_threshold_pct: blunder_pct,
                seed,
            };
            let rep = TacticalOracle::analyze_replay(&loaded_replay, &data, &guidance, &cfg)
                .unwrap_or_else(|e| {
                    eprintln!("Replay Coach failed: {e}");
                    std::process::exit(1);
                });
            let paths = rep.write_bundle(&out).unwrap_or_else(|e| {
                eprintln!("Failed to write coach report bundle: {e}");
                std::process::exit(1);
            });
            if json {
                println!("{}", serde_json::to_string_pretty(&rep).unwrap());
            } else {
                println!("{}", rep.render_markdown());
                eprintln!(
                    "Saved Replay Coach bundle:\n  JSON: {}\n  MD:   {}\n  HTML: {}",
                    paths.json_path.display(),
                    paths.md_path.display(),
                    paths.html_path.display()
                );
            }
        }
        Commands::OracleServe { bind, model } => {
            let guidance = Arc::new(
                NeuralGuidanceContext::from_model_path(&model, &data).unwrap_or_else(|e| {
                    eprintln!("Error loading oracle model '{}': {e}", model.display());
                    std::process::exit(1);
                }),
            );
            let label = model
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("oracle_model")
                .to_string();
            let cfg = OracleHttpConfig {
                bind_addr: bind,
                model_label: label,
            };
            if let Err(e) = OracleHttpServer::serve_blocking(Arc::new(data), guidance, cfg) {
                eprintln!("Oracle HTTP server error: {e}");
                std::process::exit(1);
            }
        }
        Commands::CanaryFleet {
            model,
            version,
            battles_per_mode,
            agents,
            waves,
            seed,
            out,
            json,
        } => {
            let cfg = CanaryFleetConfig {
                model_path: model,
                model_version: version,
                battles_per_mode,
                concurrent_agents: agents,
                turns_per_agent_wave: waves,
                micro_batch_size: 16,
                seed,
                out_dir: out,
            };
            let rep = run_npc_canary_and_fleet_stress(&data, &cfg).unwrap_or_else(|e| {
                eprintln!("Canary & Fleet SLA benchmark failed: {e}");
                std::process::exit(1);
            });
            if json {
                println!("{}", serde_json::to_string_pretty(&rep).unwrap());
            } else {
                println!("{}", rep.render_markdown());
            }
            if !rep.all_gates_passed {
                eprintln!("ERROR: One or more Smart NPC Canary / 1,000-Agent SLA gates failed!");
                std::process::exit(1);
            }
        }
        Commands::BalanceCi {
            patch,
            policy_suite,
            champion,
            exploiter,
            tier,
            battles_per_pair,
            ab_battles,
            fast_adapt,
            fast_adapt_steps,
            strict_exit,
            seed,
            out,
            json,
        } => {
            let bp = load_patch_from_file(&patch).unwrap_or_else(|e| {
                eprintln!("Error loading balance patch '{}': {e}", patch.display());
                std::process::exit(1);
            });
            let bcfg = BalanceCiConfig {
                champion_model_path: champion,
                exploiter_model_path: exploiter,
                policy_suite: PolicySuiteMember::parse_list(&policy_suite),
                gear_tier: tier.into(),
                battles_per_pair,
                ab_battles,
                enable_fast_adapt: fast_adapt,
                fast_adapt_steps,
                seed,
                out_dir: out.clone(),
                ..BalanceCiConfig::default()
            };

            let rep = run_balance_regression_ci(&data, &bp, &bcfg).unwrap_or_else(|e| {
                eprintln!("Balance Regression CI failed: {e}");
                std::process::exit(1);
            });
            if json {
                println!("{}", serde_json::to_string_pretty(&rep).unwrap());
            } else {
                println!("{}", rep.render_markdown());
                eprintln!(
                    "Saved Balance CI bundle:\n  JSON: {}\n  MD:   {}\n  HTML: {}",
                    out.join("balance_ci_report.json").display(),
                    out.join("balance_ci_report.md").display(),
                    out.join("balance_ci_report.html").display()
                );
            }
            if strict_exit && !rep.ci_passed {
                std::process::exit(2);
            }
        }
    }
}

fn build_demo_oracle_engine(data: &GameData, seed: u64) -> BattleEngine {
    let specs_a = TeamCompPreset::FlexLingxu.build_team_specs(GearTierPreset::PotentialLv8);
    let specs_b = TeamCompPreset::FlexTianjian.build_team_specs(GearTierPreset::PotentialLv8);
    let mut units = Vec::with_capacity(10);
    for (slot, spec) in specs_a.iter().enumerate() {
        units.push(
            build_hero_loadout(data, BattleSide::TeamA, slot as u8, spec, seed + slot as u64)
                .expect("demo hero A")
                .unit_init,
        );
    }
    for (slot, spec) in specs_b.iter().enumerate() {
        units.push(
            build_hero_loadout(
                data,
                BattleSide::TeamB,
                slot as u8,
                spec,
                seed + 100 + slot as u64,
            )
            .expect("demo hero B")
            .unit_init,
        );
    }
    let init = BattleInitState::new(
        26_001,
        BattleContext::GuildWar {
            war_epoch: 1,
            map_id: "M08".into(),
        },
        seed,
        units,
    );
    BattleEngine::new(init, data).expect("demo engine")
}

fn build_demo_oracle_replay(data: &GameData, seed: u64) -> BattleReplay {
    let specs_a = TeamCompPreset::FlexLingxu.build_team_specs(GearTierPreset::PotentialLv8);
    let specs_b = TeamCompPreset::FlexTianjian.build_team_specs(GearTierPreset::PotentialLv8);
    let mut units = Vec::with_capacity(10);
    for (slot, spec) in specs_a.iter().enumerate() {
        units.push(
            build_hero_loadout(data, BattleSide::TeamA, slot as u8, spec, seed + slot as u64)
                .expect("hero A")
                .unit_init,
        );
    }
    for (slot, spec) in specs_b.iter().enumerate() {
        units.push(
            build_hero_loadout(
                data,
                BattleSide::TeamB,
                slot as u8,
                spec,
                seed + 100 + slot as u64,
            )
            .expect("hero B")
            .unit_init,
        );
    }
    let mut init = BattleInitState::new(
        26_002,
        BattleContext::GuildWar {
            war_epoch: 1,
            map_id: "M08".into(),
        },
        seed,
        units,
    );
    init.max_turns = 10;
    let mut rec = BattleRecorder::new(init, data).expect("recorder");
    let strat_a = game_ai::StrategyConfig::from_profile(game_ai::CombatProfile::GuildWarAllIn);
    let strat_b = game_ai::StrategyConfig::calibrated(game_ai::CombatProfile::GuildWarAllIn);
    for _ in 0..10 {
        if rec.engine().is_finished() {
            break;
        }
        let pa = game_ai::TeamDecisionPlanner::decide_team_turn_with_strategy(
            rec.engine(),
            data,
            BattleSide::TeamA,
            &strat_a,
        );
        let pb = game_ai::TeamDecisionPlanner::decide_team_turn_with_strategy(
            rec.engine(),
            data,
            BattleSide::TeamB,
            &strat_b,
        );
        for (u, a) in pa.decisions {
            let _ = rec.submit_command(u, a.command);
        }
        for (u, a) in pb.decisions {
            let _ = rec.submit_command(u, a.command);
        }
        if rec.resolve_turn(data).is_err() {
            break;
        }
    }
    rec.finalize()
}
