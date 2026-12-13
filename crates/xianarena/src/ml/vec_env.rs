//! High-Throughput Parallel Vectorized 10v10 Self-Play Environment Engine & Binary IPC Server.
//!
//! Manages `N` independent 10v10 `BattleEngine` instances in parallel via `rayon`, supports
//! rich Domain Randomization (team comps, gear/gem tiers `C..Pot10`, stat/speed jitter, PVP
//! contexts), hot-swappable opponent policies (Legacy / Calibrated / Grandmaster / Random /
//! frozen `XAMODEL1` Neural League checkpoints / Both-Sides Self-Play), strict zero-leakage
//! `PartialObs` + CTDE `Omniscient` batch encoding, and a zero-JSON contiguous binary wire
//! protocol (`XAVEC001`) over stdio for Python/PyTorch RL loops.

use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::PathBuf;
use std::sync::Arc;

use game_ai::{
    BattlePolicy, DecisionBudget, DifficultyNpcPolicy, DifficultyTier, PartialBattleView,
    UtilityBattlePolicy,
};
use game_core::battle::{BattleEngine, BattleInitState};
use game_data::GameData;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use shared_proto::{BattleContext, BattleSide, TurnCommand, UnitRef};

use crate::dataset::schema::{
    compute_shaped_reward, compute_turn_attributions, compute_unit_legal_mask,
    extract_omniscient_state, extract_partial_obs, FogOfWarTracker, UnitLegalActionMask,
};
use crate::loadout::{build_hero_loadout, GearTierPreset, TeamCompPreset};
use crate::ml::inference::{NeuralCombatPolicy, NeuralPolicyMode, XamodelRuntime};
use crate::ml::tokenizer::{
    encode_omniscient, encode_partial_obs, unit_ref_to_entity_idx, EncodedActionIndex,
    SemanticCatalog, BENCH_DIM, ENTITY_DIM, GLOBAL_DIM, MAX_BENCH_TOKENS, NUM_ENTITY_TOKENS,
    SEMANTIC_DIM, TOKENIZER_SCHEMA_VERSION,
};

pub const VEC_ENV_MAGIC: &[u8; 8] = b"XAVEC001";
pub const VEC_FRAME_MAGIC: u32 = 0x5841_5643; // "XAVC"

pub const OP_RESET: u8 = 0x01;
pub const OP_STEP: u8 = 0x02;
pub const OP_SET_OPPONENT: u8 = 0x03;
pub const OP_SET_DOMAIN_RAND: u8 = 0x04;
pub const OP_CLOSE: u8 = 0xFF;

/// Opponent configuration for single-side RL rollouts (or full two-sided self-play).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VecOpponentKind {
    LegacyUtility,
    CalibratedUtility,
    GrandmasterNpc,
    RandomLegal,
    BothSidesSelfPlay,
    NeuralModel { path: String },
}

/// Domain Randomization configuration applied on every `reset()` / auto-reset.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct DomainRandConfig {
    /// Randomize team compositions across all 4 class archetypes (`true` by default).
    pub randomize_comps: bool,
    /// Randomize gear/gem tiers (`SafeLv6`..`PotentialLv10` or full `C`..`Pot10`).
    pub randomize_tiers: bool,
    /// Include lower StarterC / StandardB tiers in curriculum (`false` = competitive Safe6..Pot10).
    pub include_low_tiers: bool,
    /// Additive uniform ±stat/speed jitter percentage (`0.0` = exact canonical builds, e.g. `0.08` = ±8%).
    pub stat_jitter_pct: f32,
    /// Max turns per episode before HP tiebreak termination.
    pub max_turns: u16,
    /// Dense shaped turn reward weight (added to terminal `+1.0 / -1.0`).
    pub shaped_reward_weight: f32,
}

impl Default for DomainRandConfig {
    fn default() -> Self {
        Self {
            randomize_comps: true,
            randomize_tiers: true,
            include_low_tiers: false,
            stat_jitter_pct: 0.05,
            max_turns: 24,
            shaped_reward_weight: 0.15,
        }
    }
}

/// Configuration for `VecBattleEnvManager`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VecEnvConfig {
    pub num_envs: usize,
    pub seed: u64,
    pub opponent: VecOpponentKind,
    pub domain_rand: DomainRandConfig,
}

impl Default for VecEnvConfig {
    fn default() -> Self {
        Self {
            num_envs: 32,
            seed: 20262121,
            opponent: VecOpponentKind::CalibratedUtility,
            domain_rand: DomainRandConfig::default(),
        }
    }
}

/// Contiguous batch observation & transition buffers returned after `reset()` / `step()`.
#[derive(Debug, Clone)]
pub struct VecStepBatch {
    pub step_seq: u32,
    pub batch_slots: usize,
    pub catalog_size: usize,
    pub total_illegal_repairs: u32,
    /// `[B, 16]`
    pub global_ctx: Vec<f32>,
    /// `[B, 20, 64]`
    pub partial_entities: Vec<f32>,
    /// `[B, 20, 64]`
    pub omniscient_entities: Vec<f32>,
    /// `[B, 10, 16]`
    pub bench_pets: Vec<f32>,
    /// `[B, 10, C]`
    pub legal_catalog_mask: Vec<u8>,
    /// `[B, 10, 20]`
    pub legal_target_mask: Vec<u8>,
    /// `[B]`
    pub rewards: Vec<f32>,
    /// `[B]` (`1` if episode ended on this step before auto-reset)
    pub dones: Vec<u8>,
    /// `[B]` (`+1` win, `-1` loss, `0` ongoing/draw)
    pub outcomes: Vec<i8>,
    /// `[B]` current turn (post-reset = 1)
    pub turns: Vec<u16>,
    /// `[B]` monotonically increasing episode id per env
    pub episode_ids: Vec<u32>,
}

struct EnvSlot {
    env_idx: usize,
    episode_id: u32,
    engine: BattleEngine,
    fog_a: FogOfWarTracker,
    fog_b: FogOfWarTracker,
    scratch: Vec<shared_proto::BattleEvent>,
}

struct PerSlotOutput {
    global_a: [f32; GLOBAL_DIM],
    partial_a: Vec<f32>,
    omni_a: Vec<f32>,
    bench_a: Vec<f32>,
    lcat_a: Vec<u8>,
    ltgt_a: Vec<u8>,
    reward_a: f32,
    outcome_a: i8,

    // Only populated in BothSidesSelfPlay mode
    global_b: [f32; GLOBAL_DIM],
    partial_b: Vec<f32>,
    omni_b: Vec<f32>,
    bench_b: Vec<f32>,
    lcat_b: Vec<u8>,
    ltgt_b: Vec<u8>,
    reward_b: f32,
    outcome_b: i8,

    done: u8,
    turn: u16,
    episode_id: u32,
    repairs: u32,
}

/// High-throughput Rayon-parallel manager of `N` 10v10 `BattleEngine` instances.
pub struct VecBattleEnvManager {
    data: GameData,
    catalog: SemanticCatalog,
    config: VecEnvConfig,
    envs: Vec<EnvSlot>,
    step_seq: u32,
    neural_opp: Option<Arc<XamodelRuntime>>,
}

impl VecBattleEnvManager {
    pub fn new(data: GameData, config: VecEnvConfig) -> Result<Self, String> {
        let catalog = SemanticCatalog::compile(&data);
        let neural_opp = match &config.opponent {
            VecOpponentKind::NeuralModel { path } => {
                Some(Arc::new(XamodelRuntime::load(&PathBuf::from(path))?))
            }
            _ => None,
        };
        let mut mgr = Self {
            data,
            catalog,
            config,
            envs: Vec::new(),
            step_seq: 0,
            neural_opp,
        };
        mgr.init_all_envs(mgr.config.seed);
        Ok(mgr)
    }

    pub fn config(&self) -> &VecEnvConfig {
        &self.config
    }

    pub fn catalog(&self) -> &SemanticCatalog {
        &self.catalog
    }

    pub fn both_sides(&self) -> bool {
        matches!(self.config.opponent, VecOpponentKind::BothSidesSelfPlay)
    }

    pub fn batch_slots(&self) -> usize {
        if self.both_sides() {
            self.config.num_envs * 2
        } else {
            self.config.num_envs
        }
    }

    pub fn set_opponent(&mut self, opp: VecOpponentKind) -> Result<(), String> {
        let rt = match &opp {
            VecOpponentKind::NeuralModel { path } => {
                Some(Arc::new(XamodelRuntime::load(&PathBuf::from(path))?))
            }
            _ => None,
        };
        self.neural_opp = rt;
        self.config.opponent = opp;
        Ok(())
    }

    pub fn set_domain_rand(&mut self, dr: DomainRandConfig) {
        self.config.domain_rand = dr;
    }

    fn init_all_envs(&mut self, base_seed: u64) {
        let n = self.config.num_envs.max(1);
        let dr = self.config.domain_rand;
        let data = &self.data;
        self.envs = (0..n)
            .into_par_iter()
            .map(|idx| spawn_env_slot(data, idx, 1, base_seed, dr))
            .collect();
    }

    /// Deterministically reset all `N` parallel 10v10 environments and return initial batch tensors.
    pub fn reset(&mut self, seed: u64) -> VecStepBatch {
        self.config.seed = seed;
        self.step_seq = 0;
        self.init_all_envs(seed);

        let data = &self.data;
        let catalog = &self.catalog;
        let both = self.both_sides();

        let outputs: Vec<PerSlotOutput> = self
            .envs
            .par_iter_mut()
            .map(|slot| encode_slot_obs(data, catalog, slot, both, 0.0, 0.0, 0, 0, 0, 0))
            .collect();

        assemble_batch(0, catalog.len(), both, outputs)
    }

    /// Step all `N` parallel 10v10 environments forward by 1 turn using packed `(cat_idx, tgt_idx)`
    /// actions of length `batch_slots * 10 * 2`. Auto-resets finished episodes cleanly.
    pub fn step(&mut self, flat_actions: &[i32]) -> VecStepBatch {
        self.step_seq = self.step_seq.wrapping_add(1);
        let step_seq = self.step_seq;
        let both = self.both_sides();
        let expected = self.batch_slots() * 10 * 2;
        assert_eq!(
            flat_actions.len(),
            expected,
            "flat_actions length mismatch: got {}, expected {}",
            flat_actions.len(),
            expected
        );

        let data = &self.data;
        let catalog = &self.catalog;
        let opp_kind = &self.config.opponent;
        let neural_opp = self.neural_opp.as_ref();
        let base_seed = self.config.seed;
        let dr = self.config.domain_rand;
        let stride = if both { 40 } else { 20 }; // 20 i32s per team (10 units * 2)

        let outputs: Vec<PerSlotOutput> = self
            .envs
            .par_iter_mut()
            .enumerate()
            .map(|(i, slot)| {
                let act_slice = &flat_actions[i * stride..(i + 1) * stride];
                let act_a = &act_slice[0..20];

                let mut repairs = 0u32;
                // 1. Decode & submit TeamA actions (with strict legality sanitization)
                let cmds_a = decode_team_actions_sanitized(
                    &slot.engine,
                    data,
                    catalog,
                    BattleSide::TeamA,
                    act_a,
                    &mut repairs,
                );
                for (u, cmd) in cmds_a {
                    let _ = slot.engine.submit_command(u, cmd);
                }

                // 2. Decode TeamB actions OR run Rust-side opponent policy
                let cmds_b = if both {
                    decode_team_actions_sanitized(
                        &slot.engine,
                        data,
                        catalog,
                        BattleSide::TeamB,
                        &act_slice[20..40],
                        &mut repairs,
                    )
                } else {
                    decide_builtin_opponent(
                        &slot.engine,
                        data,
                        BattleSide::TeamB,
                        opp_kind,
                        neural_opp,
                        base_seed
                            .wrapping_add(slot.env_idx as u64 * 1009)
                            .wrapping_add(step_seq as u64 * 37),
                    )
                };
                for (u, cmd) in cmds_b {
                    let _ = slot.engine.submit_command(u, cmd);
                }

                // 3. Authoritative 10v10 turn resolution (zero rule divergence!)
                let mut reward_a = 0.0f32;
                let mut reward_b = 0.0f32;
                let mut done = 0u8;
                let mut outcome_a = 0i8;
                let mut outcome_b = 0i8;

                match slot.engine.resolve_turn_headless(data, &mut slot.scratch) {
                    Ok(summary) => {
                        let (attr_a, attr_b) = compute_turn_attributions(&slot.scratch);
                        slot.fog_a.observe_turn_events(&slot.engine, &slot.scratch);
                        slot.fog_b.observe_turn_events(&slot.engine, &slot.scratch);

                        let shaped_a = compute_shaped_reward(&attr_a) * dr.shaped_reward_weight;
                        let shaped_b = compute_shaped_reward(&attr_b) * dr.shaped_reward_weight;
                        reward_a += shaped_a;
                        reward_b += shaped_b;

                        if summary.finished || slot.engine.is_finished() {
                            done = 1;
                            let winner = summary
                                .winner
                                .or_else(|| hp_tiebreak(&slot.engine));
                            match winner {
                                Some(BattleSide::TeamA) => {
                                    outcome_a = 1;
                                    outcome_b = -1;
                                    reward_a += 1.0;
                                    reward_b -= 1.0;
                                }
                                Some(BattleSide::TeamB) => {
                                    outcome_a = -1;
                                    outcome_b = 1;
                                    reward_a -= 1.0;
                                    reward_b += 1.0;
                                }
                                None => {
                                    outcome_a = 0;
                                    outcome_b = 0;
                                }
                            }
                        }
                    }
                    Err(_) => {
                        done = 1;
                    }
                }

                // 4. Auto-reset finished environment cleanly for continuous RL rollouts
                if done == 1 {
                    let next_ep = slot.episode_id.wrapping_add(1);
                    *slot = spawn_env_slot(data, slot.env_idx, next_ep, base_seed, dr);
                }

                encode_slot_obs(
                    data, catalog, slot, both, reward_a, reward_b, done, outcome_a, outcome_b,
                    repairs,
                )
            })
            .collect();

        assemble_batch(step_seq, catalog.len(), both, outputs)
    }

    /// Run a binary framed stdio IPC server loop (`XAVEC001`) driven by `ml/combat_model/vec_env.py`.
    pub fn serve_stdio(&mut self) -> io::Result<()> {
        let stdin = io::stdin();
        let stdout = io::stdout();
        let mut reader = BufReader::with_capacity(256 * 1024, stdin.lock());
        let mut writer = BufWriter::with_capacity(1024 * 1024, stdout.lock());

        // Handshake
        let meta = serde_json::json!({
            "schema_version": TOKENIZER_SCHEMA_VERSION,
            "num_envs": self.config.num_envs,
            "batch_slots": self.batch_slots(),
            "both_sides": self.both_sides(),
            "catalog_size": self.catalog.len(),
            "semantic_dim": SEMANTIC_DIM,
            "global_dim": GLOBAL_DIM,
            "num_entities": NUM_ENTITY_TOKENS,
            "entity_dim": ENTITY_DIM,
            "num_bench": MAX_BENCH_TOKENS,
            "bench_dim": BENCH_DIM,
        });
        let meta_bytes = serde_json::to_vec(&meta).expect("serialize vec env handshake");
        writer.write_all(VEC_ENV_MAGIC)?;
        writer.write_all(&(meta_bytes.len() as u32).to_le_bytes())?;
        writer.write_all(&meta_bytes)?;
        write_f32_slice(&mut writer, &self.catalog.feature_matrix_flat())?;
        writer.flush()?;

        let mut op_buf = [0u8; 1];
        let mut act_raw = Vec::new();

        loop {
            if let Err(e) = reader.read_exact(&mut op_buf) {
                if e.kind() == io::ErrorKind::UnexpectedEof {
                    break;
                }
                return Err(e);
            }
            match op_buf[0] {
                OP_RESET => {
                    let mut s_buf = [0u8; 8];
                    reader.read_exact(&mut s_buf)?;
                    let seed = u64::from_le_bytes(s_buf);
                    let batch = self.reset(seed);
                    write_step_batch(&mut writer, &batch)?;
                    writer.flush()?;
                }
                OP_STEP => {
                    let count = self.batch_slots() * 10 * 2;
                    act_raw.resize(count * 4, 0);
                    reader.read_exact(&mut act_raw)?;
                    let actions: Vec<i32> = act_raw
                        .as_chunks::<4>().0.iter()
                        .map(|c| i32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                        .collect();
                    let batch = self.step(&actions);
                    write_step_batch(&mut writer, &batch)?;
                    writer.flush()?;
                }
                OP_SET_OPPONENT => {
                    let mut tag = [0u8; 1];
                    let mut plen_b = [0u8; 4];
                    reader.read_exact(&mut tag)?;
                    reader.read_exact(&mut plen_b)?;
                    let plen = u32::from_le_bytes(plen_b) as usize;
                    let mut pbuf = vec![0u8; plen];
                    if plen > 0 {
                        reader.read_exact(&mut pbuf)?;
                    }
                    let opp = match tag[0] {
                        0 => VecOpponentKind::LegacyUtility,
                        1 => VecOpponentKind::CalibratedUtility,
                        2 => VecOpponentKind::GrandmasterNpc,
                        3 => VecOpponentKind::RandomLegal,
                        4 => VecOpponentKind::BothSidesSelfPlay,
                        5 => VecOpponentKind::NeuralModel {
                            path: String::from_utf8_lossy(&pbuf).to_string(),
                        },
                        _ => VecOpponentKind::CalibratedUtility,
                    };
                    let ok: u8 = if self.set_opponent(opp).is_ok() { 1 } else { 0 };
                    writer.write_all(&[ok])?;
                    writer.flush()?;
                }
                OP_SET_DOMAIN_RAND => {
                    let mut buf = [0u8; 12];
                    reader.read_exact(&mut buf)?;
                    let jitter = f32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]);
                    let shaped = f32::from_le_bytes([buf[4], buf[5], buf[6], buf[7]]);
                    let max_turns = u16::from_le_bytes([buf[8], buf[9]]);
                    let flags = buf[10];
                    self.set_domain_rand(DomainRandConfig {
                        randomize_comps: (flags & 1) != 0,
                        randomize_tiers: (flags & 2) != 0,
                        include_low_tiers: (flags & 4) != 0,
                        stat_jitter_pct: jitter.clamp(0.0, 0.25),
                        max_turns: max_turns.clamp(4, 60),
                        shaped_reward_weight: shaped.clamp(0.0, 1.0),
                    });
                    writer.write_all(&[1u8])?;
                    writer.flush()?;
                }
                OP_CLOSE => break,
                other => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!("unknown XAVEC001 opcode: {other}"),
                    ));
                }
            }
        }
        Ok(())
    }
}

// ============================================================================
// Internal Helpers: Domain Randomization, Legal Decoding & Binary Framing
// ============================================================================

fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

fn spawn_env_slot(
    data: &GameData,
    env_idx: usize,
    episode_id: u32,
    base_seed: u64,
    dr: DomainRandConfig,
) -> EnvSlot {
    let ep_seed = splitmix64(
        base_seed
            ^ ((env_idx as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15))
            ^ ((episode_id as u64).wrapping_mul(0x517C_C1B7_2722_0A95)),
    );
    let comps = [
        TeamCompPreset::FlexLingxu,
        TeamCompPreset::FlexTianjian,
        TeamCompPreset::FlexXuanlei,
        TeamCompPreset::FlexJishi,
    ];
    let comp_a = if dr.randomize_comps {
        comps[(splitmix64(ep_seed ^ 1) as usize) % comps.len()]
    } else {
        TeamCompPreset::FlexTianjian
    };
    let comp_b = if dr.randomize_comps {
        comps[(splitmix64(ep_seed ^ 2) as usize) % comps.len()]
    } else {
        TeamCompPreset::FlexXuanlei
    };

    let tiers_comp = [
        GearTierPreset::SafeLv6,
        GearTierPreset::PotentialLv7,
        GearTierPreset::PotentialLv8,
        GearTierPreset::PotentialLv9,
        GearTierPreset::PotentialLv10,
    ];
    let tiers_all = [
        GearTierPreset::StarterC,
        GearTierPreset::StandardB,
        GearTierPreset::SafeLv6,
        GearTierPreset::PotentialLv7,
        GearTierPreset::PotentialLv8,
        GearTierPreset::PotentialLv9,
        GearTierPreset::PotentialLv10,
    ];
    let tier = if dr.randomize_tiers {
        let pool: &[GearTierPreset] = if dr.include_low_tiers {
            &tiers_all
        } else {
            &tiers_comp
        };
        pool[(splitmix64(ep_seed ^ 3) as usize) % pool.len()]
    } else {
        GearTierPreset::SafeLv6
    };

    let specs_a = comp_a.build_team_specs(tier);
    let specs_b = comp_b.build_team_specs(tier);
    let mut units = Vec::with_capacity(10);
    for (slot, spec) in specs_a.iter().enumerate() {
        let mut init = build_hero_loadout(
            data,
            BattleSide::TeamA,
            slot as u8,
            spec,
            splitmix64(ep_seed ^ (100 + slot as u64)),
        )
        .unwrap()
        .unit_init;
        apply_stat_jitter(&mut init.stats, dr.stat_jitter_pct, splitmix64(ep_seed ^ (200 + slot as u64)));
        units.push(init);
    }
    for (slot, spec) in specs_b.iter().enumerate() {
        let mut init = build_hero_loadout(
            data,
            BattleSide::TeamB,
            slot as u8,
            spec,
            splitmix64(ep_seed ^ (300 + slot as u64)),
        )
        .unwrap()
        .unit_init;
        apply_stat_jitter(&mut init.stats, dr.stat_jitter_pct, splitmix64(ep_seed ^ (400 + slot as u64)));
        units.push(init);
    }

    let ctx = if (splitmix64(ep_seed ^ 5) & 3) == 0 {
        BattleContext::PvpWild {
            map_id: "M06".to_string(),
        }
    } else {
        BattleContext::GuildWar {
            war_epoch: 1,
            map_id: "M08".to_string(),
        }
    };
    let mut init = BattleInitState::new(ep_seed, ctx, ep_seed, units);
    init.max_turns = dr.max_turns;
    let engine = BattleEngine::new(init, data).expect("create 10v10 engine");

    let mut fog_a = FogOfWarTracker::new(BattleSide::TeamA);
    let mut fog_b = FogOfWarTracker::new(BattleSide::TeamB);
    fog_a.observe_field_pets(&engine);
    fog_b.observe_field_pets(&engine);

    EnvSlot {
        env_idx,
        episode_id,
        engine,
        fog_a,
        fog_b,
        scratch: Vec::with_capacity(64),
    }
}

fn apply_stat_jitter(stats: &mut shared_proto::CombatStats, jitter_pct: f32, seed: u64) {
    if jitter_pct <= 0.0 {
        return;
    }
    let scale = |s: u64| -> f32 {
        let u = ((splitmix64(s) >> 40) as f32) / ((1u32 << 24) as f32); // [0, 1)
        1.0 + (u * 2.0 - 1.0) * jitter_pct
    };
    stats.hp = ((stats.hp as f32 * scale(seed ^ 1)).round() as u32).max(500);
    stats.patk = ((stats.patk as f32 * scale(seed ^ 2)).round() as u32).max(50);
    stats.pdef = ((stats.pdef as f32 * scale(seed ^ 3)).round() as u32).max(50);
    stats.matk = ((stats.matk as f32 * scale(seed ^ 4)).round() as u32).max(50);
    stats.mdef = ((stats.mdef as f32 * scale(seed ^ 5)).round() as u32).max(50);
    stats.spd = ((stats.spd as f32 * scale(seed ^ 6)).round() as u32).max(50);
}

#[allow(clippy::too_many_arguments)]
fn encode_slot_obs(
    data: &GameData,
    catalog: &SemanticCatalog,
    slot: &mut EnvSlot,
    both: bool,
    reward_a: f32,
    reward_b: f32,
    done: u8,
    outcome_a: i8,
    outcome_b: i8,
    repairs: u32,
) -> PerSlotOutput {
    let omni = extract_omniscient_state(&slot.engine);

    let obs_a = extract_partial_obs(&slot.engine, BattleSide::TeamA, &mut slot.fog_a);
    let pt_a = encode_partial_obs(&obs_a);
    let ot_a = encode_omniscient(&omni, BattleSide::TeamA);
    let (lcat_a, ltgt_a) = build_team_legal_masks(&slot.engine, data, catalog, BattleSide::TeamA, &obs_a);
    let mut global_a = [0.0f32; GLOBAL_DIM];
    global_a.copy_from_slice(&pt_a.global_ctx);

    let (global_b, partial_b, omni_b, bench_b, lcat_b, ltgt_b) = if both {
        let obs_b = extract_partial_obs(&slot.engine, BattleSide::TeamB, &mut slot.fog_b);
        let pt_b = encode_partial_obs(&obs_b);
        let ot_b = encode_omniscient(&omni, BattleSide::TeamB);
        let (lc, lt) = build_team_legal_masks(&slot.engine, data, catalog, BattleSide::TeamB, &obs_b);
        let mut gb = [0.0f32; GLOBAL_DIM];
        gb.copy_from_slice(&pt_b.global_ctx);
        (gb, pt_b.entities, ot_b.entities, pt_b.bench_pets, lc, lt)
    } else {
        ([0.0f32; GLOBAL_DIM], Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new())
    };

    PerSlotOutput {
        global_a,
        partial_a: pt_a.entities,
        omni_a: ot_a.entities,
        bench_a: pt_a.bench_pets,
        lcat_a,
        ltgt_a,
        reward_a,
        outcome_a,
        global_b,
        partial_b,
        omni_b,
        bench_b,
        lcat_b,
        ltgt_b,
        reward_b,
        outcome_b,
        done,
        turn: slot.engine.turn(),
        episode_id: slot.episode_id,
        repairs,
    }
}

fn build_team_legal_masks(
    engine: &BattleEngine,
    data: &GameData,
    catalog: &SemanticCatalog,
    side: BattleSide,
    obs: &crate::dataset::schema::PartialObsState,
) -> (Vec<u8>, Vec<u8>) {
    let cat_len = catalog.len();
    let mut lcat_all = vec![0u8; 10 * cat_len];
    let mut ltgt_all = vec![0u8; 10 * NUM_ENTITY_TOKENS];

    for slot in 0..10u8 {
        let uref = UnitRef { side, slot };
        let mask = compute_unit_legal_mask(engine, uref, data);
        if !mask.can_act {
            continue;
        }
        let arts = obs
            .ally_units
            .iter()
            .find(|u| u.unit_ref.slot == slot)
            .map(|u| u.artifacts.as_slice())
            .unwrap_or(&[]);
        let (lcat, _) = catalog.encode_legal_masks(side, uref, arts, &mask, None);
        let c_off = slot as usize * cat_len;
        lcat_all[c_off..c_off + cat_len].copy_from_slice(&lcat);

        // Union of all legal target entities across legal actions for this unit
        let t_off = slot as usize * NUM_ENTITY_TOKENS;
        let actor_ent = unit_ref_to_entity_idx(side, uref);
        if mask.can_defend || !mask.legal_summon_slots.is_empty() {
            ltgt_all[t_off + actor_ent] = 1;
        }
        for &t in &mask.legal_basic_attack_targets {
            ltgt_all[t_off + unit_ref_to_entity_idx(side, t)] = 1;
        }
        for &t in &mask.legal_protect_allies {
            ltgt_all[t_off + unit_ref_to_entity_idx(side, t)] = 1;
        }
        for sk in &mask.legal_skills {
            for &t in &sk.legal_targets {
                ltgt_all[t_off + unit_ref_to_entity_idx(side, t)] = 1;
            }
        }
        for art in &mask.legal_artifacts {
            for &t in &art.legal_targets {
                ltgt_all[t_off + unit_ref_to_entity_idx(side, t)] = 1;
            }
        }
        for med in &mask.legal_medicines {
            for &t in &med.legal_targets {
                ltgt_all[t_off + unit_ref_to_entity_idx(side, t)] = 1;
            }
        }
    }

    (lcat_all, ltgt_all)
}

fn decode_team_actions_sanitized(
    engine: &BattleEngine,
    data: &GameData,
    catalog: &SemanticCatalog,
    side: BattleSide,
    act_20: &[i32],
    repairs: &mut u32,
) -> Vec<(UnitRef, TurnCommand)> {
    let mut cmds = Vec::with_capacity(10);
    for slot in 0..10usize {
        let uref = UnitRef {
            side,
            slot: slot as u8,
        };
        let Some(u) = engine.unit(uref) else {
            continue;
        };
        if !u.alive {
            continue;
        }
        let mask = compute_unit_legal_mask(engine, uref, data);
        if !mask.can_act {
            continue;
        }
        let raw_cat = act_20[slot * 2];
        let raw_tgt = act_20[slot * 2 + 1];

        let mut arts = Vec::new();
        for idx in 0..10usize {
            if let Some(inst) = u.artifacts.get(idx) {
                arts.push(crate::dataset::schema::ArtifactSlotState {
                    slot: idx as u8,
                    artifact_id: inst.artifact_id.clone(),
                    grade: inst.grade,
                    charges: inst.charges,
                    max_charges: inst.max_charges,
                });
            }
        }

        let decoded_ok = if raw_cat >= 0
            && (raw_cat as usize) < catalog.len()
            && raw_tgt >= 0
            && (raw_tgt as usize) < NUM_ENTITY_TOKENS
        {
            let enc = EncodedActionIndex {
                catalog_idx: raw_cat as usize,
                target_entity_idx: raw_tgt as usize,
                artifact_slot: None,
            };
            catalog
                .decode_command(side, &arts, &enc)
                .and_then(|cmd| sanitize_or_snap_target(&mask, cmd))
        } else {
            None
        };

        match decoded_ok {
            Some(valid_cmd) => cmds.push((uref, valid_cmd)),
            None => {
                *repairs += 1;
                cmds.push((uref, fallback_legal_command(&mask)));
            }
        }
    }
    cmds
}

fn sanitize_or_snap_target(mask: &UnitLegalActionMask, cmd: TurnCommand) -> Option<TurnCommand> {
    if mask.is_command_legal(&cmd) {
        return Some(cmd);
    }
    // If the chosen skill/artifact/medicine is legal but its target index was off-scope,
    // cleanly snap to the first legal target for that exact skill so RL policy gradients stay smooth!
    match cmd {
        TurnCommand::BasicAttack { .. } => mask
            .legal_basic_attack_targets
            .first()
            .map(|&target| TurnCommand::BasicAttack { target }),
        TurnCommand::Protect { .. } => mask
            .legal_protect_allies
            .first()
            .map(|&ally| TurnCommand::Protect { ally }),
        TurnCommand::UseSkill { skill_id, .. } => mask
            .legal_skills
            .iter()
            .find(|s| s.skill_id == skill_id)
            .and_then(|s| s.legal_targets.first().copied())
            .map(|target| TurnCommand::UseSkill { skill_id, target }),
        TurnCommand::UseArtifact { artifact_slot, .. } => mask
            .legal_artifacts
            .iter()
            .find(|a| a.slot == artifact_slot)
            .and_then(|a| a.legal_targets.first().copied())
            .map(|target| TurnCommand::UseArtifact {
                artifact_slot,
                target,
            }),
        TurnCommand::UseMedicine { medicine_id, .. } => mask
            .legal_medicines
            .iter()
            .find(|m| m.medicine_id == medicine_id)
            .and_then(|m| m.legal_targets.first().copied())
            .map(|target| TurnCommand::UseMedicine {
                medicine_id,
                target,
            }),
        _ => None,
    }
}

fn fallback_legal_command(mask: &UnitLegalActionMask) -> TurnCommand {
    if let Some(&t) = mask.legal_basic_attack_targets.first() {
        TurnCommand::BasicAttack { target: t }
    } else if mask.can_defend {
        TurnCommand::Defend
    } else if let Some(&a) = mask.legal_protect_allies.first() {
        TurnCommand::Protect { ally: a }
    } else {
        TurnCommand::Defend
    }
}

fn decide_builtin_opponent(
    engine: &BattleEngine,
    data: &GameData,
    side: BattleSide,
    opp: &VecOpponentKind,
    neural_opp: Option<&Arc<XamodelRuntime>>,
    seed: u64,
) -> Vec<(UnitRef, TurnCommand)> {
    let budget = DecisionBudget::realtime_npc(seed);
    let view = PartialBattleView::new(engine, data, side, budget);
    match opp {
        VecOpponentKind::LegacyUtility => UtilityBattlePolicy::legacy_guild_war()
            .decide_team_turn(&view)
            .into_commands(),
        VecOpponentKind::CalibratedUtility => UtilityBattlePolicy::calibrated_guild_war()
            .decide_team_turn(&view)
            .into_commands(),
        VecOpponentKind::GrandmasterNpc => DifficultyNpcPolicy::new(DifficultyTier::Grandmaster)
            .decide_team_turn(&view)
            .into_commands(),
        VecOpponentKind::RandomLegal => {
            let mut cmds = Vec::with_capacity(10);
            for slot in 0..10u8 {
                let uref = UnitRef { side, slot };
                let mask = compute_unit_legal_mask(engine, uref, data);
                if !mask.can_act {
                    continue;
                }
                let mut pool: Vec<TurnCommand> = Vec::new();
                for &t in &mask.legal_basic_attack_targets {
                    pool.push(TurnCommand::BasicAttack { target: t });
                }
                for sk in &mask.legal_skills {
                    if let Some(&t) = sk.legal_targets.first() {
                        pool.push(TurnCommand::UseSkill {
                            skill_id: sk.skill_id.clone(),
                            target: t,
                        });
                    }
                }
                if mask.can_defend {
                    pool.push(TurnCommand::Defend);
                }
                if !pool.is_empty() {
                    let pick = (splitmix64(seed ^ (slot as u64 * 131)) as usize) % pool.len();
                    cmds.push((uref, pool.swap_remove(pick)));
                }
            }
            cmds
        }
        VecOpponentKind::NeuralModel { .. } => {
            if let Some(rt) = neural_opp {
                NeuralCombatPolicy::new(
                    "league_opp",
                    Arc::clone(rt),
                    data,
                    NeuralPolicyMode::DirectAr,
                )
                .decide_team_turn(&view)
                .into_commands()
            } else {
                UtilityBattlePolicy::calibrated_guild_war()
                    .decide_team_turn(&view)
                    .into_commands()
            }
        }
        VecOpponentKind::BothSidesSelfPlay => Vec::new(),
    }
}

fn hp_tiebreak(engine: &BattleEngine) -> Option<BattleSide> {
    let mut a = 0u64;
    let mut b = 0u64;
    for slot in 0..5u8 {
        if let Some(u) = engine.unit(UnitRef {
            side: BattleSide::TeamA,
            slot,
        }) {
            a += u.hp as u64;
        }
        if let Some(u) = engine.unit(UnitRef {
            side: BattleSide::TeamB,
            slot,
        }) {
            b += u.hp as u64;
        }
    }
    if a > b {
        Some(BattleSide::TeamA)
    } else if b > a {
        Some(BattleSide::TeamB)
    } else {
        None
    }
}

fn assemble_batch(
    step_seq: u32,
    catalog_size: usize,
    both: bool,
    outputs: Vec<PerSlotOutput>,
) -> VecStepBatch {
    let n = outputs.len();
    let b = if both { n * 2 } else { n };

    let mut global_ctx = Vec::with_capacity(b * GLOBAL_DIM);
    let mut partial_entities = Vec::with_capacity(b * NUM_ENTITY_TOKENS * ENTITY_DIM);
    let mut omniscient_entities = Vec::with_capacity(b * NUM_ENTITY_TOKENS * ENTITY_DIM);
    let mut bench_pets = Vec::with_capacity(b * MAX_BENCH_TOKENS * BENCH_DIM);
    let mut legal_catalog_mask = Vec::with_capacity(b * 10 * catalog_size);
    let mut legal_target_mask = Vec::with_capacity(b * 10 * NUM_ENTITY_TOKENS);
    let mut rewards = Vec::with_capacity(b);
    let mut dones = Vec::with_capacity(b);
    let mut outcomes = Vec::with_capacity(b);
    let mut turns = Vec::with_capacity(b);
    let mut episode_ids = Vec::with_capacity(b);
    let mut total_repairs = 0u32;

    for o in outputs {
        total_repairs += o.repairs;
        global_ctx.extend_from_slice(&o.global_a);
        partial_entities.extend_from_slice(&o.partial_a);
        omniscient_entities.extend_from_slice(&o.omni_a);
        bench_pets.extend_from_slice(&o.bench_a);
        legal_catalog_mask.extend_from_slice(&o.lcat_a);
        legal_target_mask.extend_from_slice(&o.ltgt_a);
        rewards.push(o.reward_a);
        dones.push(o.done);
        outcomes.push(o.outcome_a);
        turns.push(o.turn);
        episode_ids.push(o.episode_id);

        if both {
            global_ctx.extend_from_slice(&o.global_b);
            partial_entities.extend_from_slice(&o.partial_b);
            omniscient_entities.extend_from_slice(&o.omni_b);
            bench_pets.extend_from_slice(&o.bench_b);
            legal_catalog_mask.extend_from_slice(&o.lcat_b);
            legal_target_mask.extend_from_slice(&o.ltgt_b);
            rewards.push(o.reward_b);
            dones.push(o.done);
            outcomes.push(o.outcome_b);
            turns.push(o.turn);
            episode_ids.push(o.episode_id);
        }
    }

    VecStepBatch {
        step_seq,
        batch_slots: b,
        catalog_size,
        total_illegal_repairs: total_repairs,
        global_ctx,
        partial_entities,
        omniscient_entities,
        bench_pets,
        legal_catalog_mask,
        legal_target_mask,
        rewards,
        dones,
        outcomes,
        turns,
        episode_ids,
    }
}

fn write_f32_slice<W: Write>(w: &mut W, data: &[f32]) -> io::Result<()> {
    // SAFETY: little-endian platform (x86_64/aarch64 Linux) contiguous f32 slice view
    #[cfg(target_endian = "little")]
    {
        let bytes = unsafe { std::slice::from_raw_parts(data.as_ptr() as *const u8, data.len() * 4) };
        w.write_all(bytes)
    }
    #[cfg(not(target_endian = "little"))]
    {
        for &v in data {
            w.write_all(&v.to_le_bytes())?;
        }
        Ok(())
    }
}

fn write_step_batch<W: Write>(w: &mut W, batch: &VecStepBatch) -> io::Result<()> {
    w.write_all(&VEC_FRAME_MAGIC.to_le_bytes())?;
    w.write_all(&batch.step_seq.to_le_bytes())?;
    w.write_all(&(batch.batch_slots as u32).to_le_bytes())?;
    w.write_all(&batch.total_illegal_repairs.to_le_bytes())?;

    write_f32_slice(w, &batch.global_ctx)?;
    write_f32_slice(w, &batch.partial_entities)?;
    write_f32_slice(w, &batch.omniscient_entities)?;
    write_f32_slice(w, &batch.bench_pets)?;
    w.write_all(&batch.legal_catalog_mask)?;
    w.write_all(&batch.legal_target_mask)?;
    write_f32_slice(w, &batch.rewards)?;
    w.write_all(&batch.dones)?;
    let out_u8: Vec<u8> = batch.outcomes.iter().map(|&v| v as u8).collect();
    w.write_all(&out_u8)?;
    for &t in &batch.turns {
        w.write_all(&t.to_le_bytes())?;
    }
    for &ep in &batch.episode_ids {
        w.write_all(&ep.to_le_bytes())?;
    }
    Ok(())
}
