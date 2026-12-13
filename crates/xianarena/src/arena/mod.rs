//! Full-mechanics 10v10 battle arena runner driving `game-core::BattleEngine` / `BattleRecorder`
//! and `game-ai::TeamDecisionPlanner`, with `rayon` parallel batch execution and optional
//! SHA-256 `replay_and_verify` proof checks.

use game_core::{
    replay_and_verify, BattleEngine, BattleInitState, BattleRecorder, BattleReplay, BattleSummary,
    CoreError,
};
use game_data::GameData;
use rayon::prelude::*;
use shared_proto::{BattleContext, BattleSide, UnitRef};
use thiserror::Error;

use crate::loadout::{build_hero_loadout, BuiltHeroLoadout, HeroLoadoutSpec};
use crate::opponents::{ArenaController, PolicySpec};
use crate::telemetry::{
    aggregate_batch_telemetry, ArenaBatchReport, SingleBattleTelemetry, TelemetryAccumulator,
};

#[derive(Debug, Error)]
pub enum ArenaError {
    #[error("team {side:?} has {count} heroes (expected 1..=5)")]
    InvalidTeamSize { side: BattleSide, count: usize },
    #[error("core battle error: {0}")]
    Core(#[from] CoreError),
}

/// Complete configuration for executing one deterministic 10v10 match.
#[derive(Debug, Clone)]
pub struct ArenaMatchConfig {
    pub battle_id: u64,
    pub seed: u64,
    pub context: BattleContext,
    pub max_turns: u16,
    pub team_a: Vec<HeroLoadoutSpec>,
    pub team_b: Vec<HeroLoadoutSpec>,
    pub policy_a: PolicySpec,
    pub policy_b: PolicySpec,
    pub record_replay: bool,
    pub verify_replay: bool,
}

impl ArenaMatchConfig {
    pub fn guild_war(
        battle_id: u64,
        seed: u64,
        team_a: Vec<HeroLoadoutSpec>,
        team_b: Vec<HeroLoadoutSpec>,
    ) -> Self {
        Self {
            battle_id,
            seed,
            context: BattleContext::GuildWar {
                war_epoch: 1,
                map_id: "M06".into(),
            },
            max_turns: 30,
            team_a,
            team_b,
            policy_a: PolicySpec::UtilityGuildWar,
            policy_b: PolicySpec::UtilityGuildWar,
            record_replay: false,
            verify_replay: false,
        }
    }

    pub fn with_policies(mut self, policy_a: PolicySpec, policy_b: PolicySpec) -> Self {
        self.policy_a = policy_a;
        self.policy_b = policy_b;
        self
    }
}

/// Outcome of one full 10v10 simulation match.
#[derive(Debug, Clone)]
pub struct ArenaMatchResult {
    pub telemetry: SingleBattleTelemetry,
    pub team_a_built: Vec<BuiltHeroLoadout>,
    pub team_b_built: Vec<BuiltHeroLoadout>,
    pub replay: Option<BattleReplay>,
    pub verified_summary: Option<BattleSummary>,
}

/// Build `BattleInitState` for a 10v10 match and return both built team audit records.
pub fn build_match_init(
    data: &GameData,
    cfg: &ArenaMatchConfig,
) -> Result<(BattleInitState, Vec<BuiltHeroLoadout>, Vec<BuiltHeroLoadout>), ArenaError> {
    if cfg.team_a.is_empty() || cfg.team_a.len() > 5 {
        return Err(ArenaError::InvalidTeamSize {
            side: BattleSide::TeamA,
            count: cfg.team_a.len(),
        });
    }
    if cfg.team_b.is_empty() || cfg.team_b.len() > 5 {
        return Err(ArenaError::InvalidTeamSize {
            side: BattleSide::TeamB,
            count: cfg.team_b.len(),
        });
    }

    let mut team_a_built = Vec::with_capacity(cfg.team_a.len());
    let mut team_b_built = Vec::with_capacity(cfg.team_b.len());
    let mut units = Vec::with_capacity(cfg.team_a.len() + cfg.team_b.len());

    for (slot, spec) in cfg.team_a.iter().enumerate() {
        let unit_seed = cfg
            .seed
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
            .wrapping_add(slot as u64 * 97 + 1);
        let built = build_hero_loadout(data, BattleSide::TeamA, slot as u8, spec, unit_seed)?;
        units.push(built.unit_init.clone());
        team_a_built.push(built);
    }
    for (slot, spec) in cfg.team_b.iter().enumerate() {
        let unit_seed = cfg
            .seed
            .wrapping_mul(0xBF58_476D_1CE4_E5B9)
            .wrapping_add(slot as u64 * 131 + 501);
        let built = build_hero_loadout(data, BattleSide::TeamB, slot as u8, spec, unit_seed)?;
        units.push(built.unit_init.clone());
        team_b_built.push(built);
    }

    let mut init = BattleInitState::new(cfg.battle_id, cfg.context.clone(), cfg.seed, units);
    init.max_turns = cfg.max_turns.max(1);
    Ok((init, team_a_built, team_b_built))
}

/// Execute a single deterministic full-mechanics 10v10 match.
pub fn run_single_10v10_match(
    data: &GameData,
    cfg: &ArenaMatchConfig,
) -> Result<ArenaMatchResult, ArenaError> {
    let (init, team_a_built, team_b_built) = build_match_init(data, cfg)?;
    let need_recorder = cfg.record_replay || cfg.verify_replay;
    let mut acc = TelemetryAccumulator::new();
    let mut turns = 0u16;
    let mut winner: Option<BattleSide> = None;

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

    if need_recorder {
        let mut rec = BattleRecorder::new(init, data)?;
        for _ in 0..cfg.max_turns.max(1) {
            if rec.engine().is_finished() {
                break;
            }
            let cmds_a = ctrl_a.decide_turn(rec.engine(), data);
            let cmds_b = ctrl_b.decide_turn(rec.engine(), data);
            for (u, cmd) in cmds_a {
                let _ = rec.submit_command(u, cmd);
            }
            for (u, cmd) in cmds_b {
                let _ = rec.submit_command(u, cmd);
            }
            let res = rec.resolve_turn(data)?;
            turns = res.turn;
            ctrl_a.observe_turn(res.turn, &res.events);
            ctrl_b.observe_turn(res.turn, &res.events);
            acc.observe_turn(data, &res);
            if res.finished {
                winner = res.winner;
                break;
            }
        }
        let decided_by_turn_cap = winner.is_none() && turns >= cfg.max_turns;
        if winner.is_none() {
            winner = tiebreak_by_surviving_hp(rec.engine());
        }
        let replay = rec.finalize();
        let digest_hex = replay.digest_hex();
        let verified_summary = if cfg.verify_replay {
            let encoded = replay.to_bytes()?;
            let decoded = BattleReplay::from_bytes(&encoded)?;
            Some(replay_and_verify(&decoded, data)?)
        } else {
            None
        };
        let telemetry = acc.finalize(
            rec.engine(),
            cfg.battle_id,
            cfg.seed,
            turns,
            winner,
            decided_by_turn_cap,
            Some(digest_hex),
        );
        Ok(ArenaMatchResult {
            telemetry,
            team_a_built,
            team_b_built,
            replay: Some(replay),
            verified_summary,
        })
    } else {
        let mut engine = BattleEngine::new(init, data)?;
        let mut scratch_events = Vec::with_capacity(64);
        for _ in 0..cfg.max_turns.max(1) {
            if engine.is_finished() {
                break;
            }
            let cmds_a = ctrl_a.decide_turn(&engine, data);
            let cmds_b = ctrl_b.decide_turn(&engine, data);
            for (u, cmd) in cmds_a {
                let _ = engine.submit_command(u, cmd);
            }
            for (u, cmd) in cmds_b {
                let _ = engine.submit_command(u, cmd);
            }
            let summary = engine.resolve_turn_headless(data, &mut scratch_events)?;
            turns = summary.turn;
            ctrl_a.observe_turn(summary.turn, &scratch_events);
            ctrl_b.observe_turn(summary.turn, &scratch_events);
            acc.observe_events(data, summary.turn, &scratch_events, Some(&engine));
            if summary.finished {
                winner = summary.winner;
                break;
            }
        }
        let decided_by_turn_cap = winner.is_none() && turns >= cfg.max_turns;
        if winner.is_none() {
            winner = tiebreak_by_surviving_hp(&engine);
        }
        let telemetry = acc.finalize(
            &engine,
            cfg.battle_id,
            cfg.seed,
            turns,
            winner,
            decided_by_turn_cap,
            None,
        );
        Ok(ArenaMatchResult {
            telemetry,
            team_a_built,
            team_b_built,
            replay: None,
            verified_summary: None,
        })
    }
}

/// Ultra-lightweight headless 10v10 outcome (zero telemetry string maps, zero per-turn snapshot).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeadlessMatchOutcome {
    pub battle_id: u64,
    pub turns: u16,
    pub winner: Option<BattleSide>,
}

/// Execute a single 10v10 match in pure headless rollout mode (maximum speed for MCTS/RL/bench).
pub fn run_headless_10v10_match(
    data: &GameData,
    cfg: &ArenaMatchConfig,
) -> Result<(HeadlessMatchOutcome, Vec<u64>), ArenaError> {
    let (init, _, _) = build_match_init(data, cfg)?;
    let mut engine = BattleEngine::new(init, data)?;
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
    let mut scratch_events = Vec::with_capacity(64);
    let mut turn_nanos = Vec::with_capacity(cfg.max_turns as usize);
    let mut turns = 0u16;
    let mut winner = None;

    for _ in 0..cfg.max_turns.max(1) {
        if engine.is_finished() {
            break;
        }
        let t0 = std::time::Instant::now();
        let cmds_a = ctrl_a.decide_turn(&engine, data);
        let cmds_b = ctrl_b.decide_turn(&engine, data);
        for (u, cmd) in cmds_a {
            let _ = engine.submit_command(u, cmd);
        }
        for (u, cmd) in cmds_b {
            let _ = engine.submit_command(u, cmd);
        }
        let summary = engine.resolve_turn_headless(data, &mut scratch_events)?;
        ctrl_a.observe_turn(summary.turn, &scratch_events);
        ctrl_b.observe_turn(summary.turn, &scratch_events);
        turn_nanos.push(t0.elapsed().as_nanos() as u64);
        turns = summary.turn;
        if summary.finished {
            winner = summary.winner;
            break;
        }
    }
    if winner.is_none() {
        winner = tiebreak_by_surviving_hp(&engine);
    }

    Ok((
        HeadlessMatchOutcome {
            battle_id: cfg.battle_id,
            turns,
            winner,
        },
        turn_nanos,
    ))
}

/// Run a batch of 10v10 matches in parallel via `rayon` and aggregate full telemetry.
pub fn run_batch_10v10(
    data: &GameData,
    configs: &[ArenaMatchConfig],
) -> Result<(ArenaBatchReport, Vec<SingleBattleTelemetry>), ArenaError> {
    let outcomes: Vec<Result<ArenaMatchResult, ArenaError>> = configs
        .par_iter()
        .map(|cfg| run_single_10v10_match(data, cfg))
        .collect();

    let mut telemetries = Vec::with_capacity(configs.len());
    let mut verified_count = 0usize;
    for res in outcomes {
        let m = res?;
        if m.verified_summary.is_some() {
            verified_count += 1;
        }
        telemetries.push(m.telemetry);
    }

    let report = aggregate_batch_telemetry(&telemetries, verified_count);
    Ok((report, telemetries))
}

fn tiebreak_by_surviving_hp(engine: &BattleEngine) -> Option<BattleSide> {
    let mut hp_a = 0.0f64;
    let mut hp_b = 0.0f64;
    for slot in 0..10u8 {
        if let Some(u) = engine.unit(UnitRef {
            side: BattleSide::TeamA,
            slot,
        }) {
            if u.alive {
                hp_a += u.hp as f64 / u.stats.hp.max(1) as f64;
            }
        }
        if let Some(u) = engine.unit(UnitRef {
            side: BattleSide::TeamB,
            slot,
        }) {
            if u.alive {
                hp_b += u.hp as f64 / u.stats.hp.max(1) as f64;
            }
        }
    }
    if (hp_a - hp_b).abs() > 0.01 {
        Some(if hp_a > hp_b {
            BattleSide::TeamA
        } else {
            BattleSide::TeamB
        })
    } else {
        None
    }
}
