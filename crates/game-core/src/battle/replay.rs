//! Deterministic battle replay recording, binary serialization, FIPS 180-4 SHA-256 anti-cheat
//! verification (`replay_and_verify`), and Guild War Top Highlight replay store interface.

use std::collections::BTreeMap;

use game_data::GameData;
use serde::{Deserialize, Serialize};
use shared_proto::{
    BattleContext, BattleEvent, BattleSide, BattleSnapshot, GameErrorCode, TurnCommand, UnitRef,
    PROTOCOL_VERSION,
};

use crate::battle::engine::{unit_key, BattleEngine, BattleInitState, TurnResolutionResult};
use crate::CoreError;

/// Hard deserialization ceiling (2 MiB) to prevent memory exhaustion attacks on replay uploads.
pub const MAX_REPLAY_BYTES: usize = 2 * 1024 * 1024;

/// Canonically sorted per-turn command submission log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BattleTurnCommands {
    pub turn: u16,
    pub commands: Vec<(UnitRef, TurnCommand)>,
}

/// Complete self-contained deterministic battle replay suitable for disk storage,
/// offline client playback, and authoritative server anti-cheat recomputation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BattleReplay {
    pub proto_version: u16,
    pub seed: u64,
    pub init_state: BattleInitState,
    pub turn_commands: Vec<BattleTurnCommands>,
    pub final_digest: [u8; 32],
}

impl BattleReplay {
    /// Serialize replay into compact deterministic binary bytes.
    pub fn to_bytes(&self) -> Result<Vec<u8>, CoreError> {
        let bytes = bincode::serde::encode_to_vec(self, bincode::config::standard()).map_err(
            |e| CoreError::rejected(GameErrorCode::InternalError, format!("replay encode failed: {e}")),
        )?;
        if bytes.len() > MAX_REPLAY_BYTES {
            return Err(CoreError::rejected(
                GameErrorCode::BadRequest,
                format!("replay size {} exceeds max {} bytes", bytes.len(), MAX_REPLAY_BYTES),
            ));
        }
        Ok(bytes)
    }

    /// Deserialize replay bytes with strict anti-OOM size guard.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, CoreError> {
        if bytes.len() > MAX_REPLAY_BYTES {
            return Err(CoreError::rejected(
                GameErrorCode::BadRequest,
                format!("replay size {} exceeds max {} bytes", bytes.len(), MAX_REPLAY_BYTES),
            ));
        }
        let (replay, _len): (Self, usize) =
            bincode::serde::decode_from_slice(bytes, bincode::config::standard()).map_err(|e| {
                CoreError::rejected(GameErrorCode::BadRequest, format!("replay decode failed: {e}"))
            })?;
        Ok(replay)
    }

    pub fn digest_hex(&self) -> String {
        bytes_to_hex(&self.final_digest)
    }
}

/// Verified outcome & telemetry summary produced by `replay_and_verify`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BattleSummary {
    pub battle_id: u64,
    pub context: BattleContext,
    pub total_turns: u16,
    pub winner: Option<BattleSide>,
    pub team_a_alive: usize,
    pub team_b_alive: usize,
    pub total_damage_dealt: u64,
    pub total_healing_done: u64,
    pub total_artifacts_cast: u32,
    pub total_medicines_used: u32,
    pub total_pets_summoned: u32,
    pub total_revives: u32,
    pub excitement_score: u64,
    pub final_digest: [u8; 32],
    pub turn_results: Vec<TurnResolutionResult>,
}

/// Live battle recorder wrapping `BattleEngine` to capture every turn's commands & final digest.
#[derive(Debug, Clone)]
pub struct BattleRecorder {
    init_state: BattleInitState,
    engine: BattleEngine,
    current_turn_commands: BTreeMap<(u8, u8), (UnitRef, TurnCommand)>,
    recorded_turns: Vec<BattleTurnCommands>,
    all_events: Vec<BattleEvent>,
    last_winner: Option<BattleSide>,
    last_turn_resolved: u16,
}

impl BattleRecorder {
    pub fn new(init_state: BattleInitState, data: &GameData) -> Result<Self, CoreError> {
        let engine = BattleEngine::new(init_state.clone(), data)?;
        Ok(Self {
            init_state,
            engine,
            current_turn_commands: BTreeMap::new(),
            recorded_turns: Vec::new(),
            all_events: Vec::new(),
            last_winner: None,
            last_turn_resolved: 0,
        })
    }

    pub fn engine(&self) -> &BattleEngine {
        &self.engine
    }

    pub fn engine_mut(&mut self) -> &mut BattleEngine {
        &mut self.engine
    }

    pub fn submit_command(
        &mut self,
        unit_ref: UnitRef,
        command: TurnCommand,
    ) -> Result<(), CoreError> {
        self.engine.submit_command(unit_ref, command.clone())?;
        self.current_turn_commands
            .insert(unit_key(unit_ref), (unit_ref, command));
        Ok(())
    }

    pub fn submit_pair_commands(
        &mut self,
        owner: UnitRef,
        char_cmd: TurnCommand,
        pet_cmd: Option<TurnCommand>,
    ) -> Result<(), CoreError> {
        self.submit_command(owner, char_cmd)?;
        if let Some(pcmd) = pet_cmd {
            if let Some(pet_ref) = crate::battle::pet_slot_for_owner(owner) {
                if self.engine.unit(pet_ref).is_some_and(|u| u.alive) {
                    self.submit_command(pet_ref, pcmd)?;
                }
            }
        }
        Ok(())
    }

    pub fn resolve_turn(&mut self, data: &GameData) -> Result<TurnResolutionResult, CoreError> {
        let turn_num = self.engine.turn();
        let commands: Vec<(UnitRef, TurnCommand)> =
            self.current_turn_commands.values().cloned().collect();
        self.current_turn_commands.clear();

        let res = self.engine.resolve_turn(data)?;
        self.recorded_turns.push(BattleTurnCommands {
            turn: turn_num,
            commands,
        });
        self.all_events.extend(res.events.iter().cloned());
        self.last_turn_resolved = res.turn;
        self.last_winner = res.winner;
        Ok(res)
    }

    /// Seal the recorded match into a tamper-evident `BattleReplay`.
    pub fn finalize(&self) -> BattleReplay {
        let final_snapshot = self.engine.snapshot();
        let final_digest = compute_battle_digest(
            PROTOCOL_VERSION,
            self.init_state.seed,
            self.last_turn_resolved,
            self.last_winner,
            &final_snapshot,
            &self.all_events,
        );
        BattleReplay {
            proto_version: PROTOCOL_VERSION,
            seed: self.init_state.seed,
            init_state: self.init_state.clone(),
            turn_commands: self.recorded_turns.clone(),
            final_digest,
        }
    }
}

/// Pure deterministic verifier: replays every recorded turn from `replay.init_state` + `replay.seed`
/// and strictly checks `computed_digest == replay.final_digest`.
/// Any tampering with seed, initial stats, turn commands, or final digest fails immediately.
pub fn replay_and_verify(
    replay: &BattleReplay,
    data: &GameData,
) -> Result<BattleSummary, CoreError> {
    if replay.proto_version != PROTOCOL_VERSION {
        return Err(CoreError::rejected(
            GameErrorCode::BadRequest,
            format!(
                "replay protocol version mismatch: expected {}, got {}",
                PROTOCOL_VERSION, replay.proto_version
            ),
        ));
    }
    if replay.seed != replay.init_state.seed {
        return Err(CoreError::rejected(
            GameErrorCode::BadRequest,
            format!(
                "replay seed header {} mismatches init_state.seed {}",
                replay.seed, replay.init_state.seed
            ),
        ));
    }

    let mut engine = BattleEngine::new(replay.init_state.clone(), data)?;
    let mut turn_results = Vec::with_capacity(replay.turn_commands.len());
    let mut all_events = Vec::new();
    let mut last_winner = None;
    let mut last_turn_resolved = 0u16;

    for tc in &replay.turn_commands {
        if engine.is_finished() {
            return Err(CoreError::rejected(
                GameErrorCode::BadRequest,
                format!("replay contains trailing turn {} after battle finished", tc.turn),
            ));
        }
        if tc.turn != engine.turn() {
            return Err(CoreError::rejected(
                GameErrorCode::BadRequest,
                format!(
                    "replay turn sequence mismatch: expected turn {}, got {}",
                    engine.turn(),
                    tc.turn
                ),
            ));
        }
        for (unit_ref, cmd) in &tc.commands {
            engine.submit_command(*unit_ref, cmd.clone())?;
        }
        let res = engine.resolve_turn(data)?;
        all_events.extend(res.events.iter().cloned());
        last_turn_resolved = res.turn;
        last_winner = res.winner;
        turn_results.push(res);
    }

    let final_snapshot = engine.snapshot();
    let computed_digest = compute_battle_digest(
        replay.proto_version,
        replay.seed,
        last_turn_resolved,
        last_winner,
        &final_snapshot,
        &all_events,
    );

    if computed_digest != replay.final_digest {
        return Err(CoreError::rejected(
            GameErrorCode::BadRequest,
            format!(
                "replay anti-cheat verification failed: digest mismatch (expected {}, computed {})",
                bytes_to_hex(&replay.final_digest),
                bytes_to_hex(&computed_digest)
            ),
        ));
    }

    Ok(build_summary(
        &replay.init_state,
        last_turn_resolved,
        last_winner,
        &final_snapshot,
        &all_events,
        computed_digest,
        turn_results,
    ))
}

fn build_summary(
    init: &BattleInitState,
    total_turns: u16,
    winner: Option<BattleSide>,
    final_snapshot: &BattleSnapshot,
    events: &[BattleEvent],
    final_digest: [u8; 32],
    turn_results: Vec<TurnResolutionResult>,
) -> BattleSummary {
    let mut total_damage_dealt = 0u64;
    let mut total_healing_done = 0u64;
    let mut total_artifacts_cast = 0u32;
    let mut total_medicines_used = 0u32;
    let mut total_pets_summoned = 0u32;
    let mut total_revives = 0u32;

    for ev in events {
        match ev {
            BattleEvent::DamageDealt {
                amount,
                shield_absorbed,
                ..
            } => {
                total_damage_dealt = total_damage_dealt
                    .saturating_add(*amount as u64)
                    .saturating_add(*shield_absorbed as u64);
            }
            BattleEvent::Healed { amount, .. } => {
                total_healing_done = total_healing_done.saturating_add(*amount as u64);
            }
            BattleEvent::ArtifactCast { .. } => total_artifacts_cast += 1,
            BattleEvent::MedicineApplied { .. } => total_medicines_used += 1,
            BattleEvent::PetSummoned { .. } => total_pets_summoned += 1,
            BattleEvent::Revived { hp_restored, .. } => {
                total_revives += 1;
                total_healing_done = total_healing_done.saturating_add(*hp_restored as u64);
            }
            _ => {}
        }
    }

    let team_a_alive = final_snapshot
        .units
        .iter()
        .filter(|u| u.unit_ref.side == BattleSide::TeamA && u.alive)
        .count();
    let team_b_alive = final_snapshot
        .units
        .iter()
        .filter(|u| u.unit_ref.side == BattleSide::TeamB && u.alive)
        .count();

    // Excitement heuristic for Guild War Top Replays leaderboard:
    // rewards multi-turn tension, artifact clashes, revives, pet replacements, and close finishes.
    let close_finish_bonus = if winner.is_some() && team_a_alive.abs_diff(team_b_alive) <= 2 {
        500u64
    } else {
        0u64
    };
    let excitement_score = (total_turns as u64) * 60
        + (total_artifacts_cast as u64) * 140
        + (total_revives as u64) * 220
        + (total_pets_summoned as u64) * 80
        + (total_damage_dealt / 100)
        + close_finish_bonus;

    BattleSummary {
        battle_id: init.battle_id,
        context: init.context.clone(),
        total_turns,
        winner,
        team_a_alive,
        team_b_alive,
        total_damage_dealt,
        total_healing_done,
        total_artifacts_cast,
        total_medicines_used,
        total_pets_summoned,
        total_revives,
        excitement_score,
        final_digest,
        turn_results,
    }
}

/// Guild War Top Highlight metadata returned when browsing archived match replays.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplayHighlightMeta {
    pub battle_id: u64,
    pub war_epoch: Option<u32>,
    pub map_id: Option<String>,
    pub winner: Option<BattleSide>,
    pub total_turns: u16,
    pub excitement_score: u64,
    pub final_digest_hex: String,
}

/// Storage & query trait for verified battle replays (implemented in memory for core/tests
/// and backed by DB/disk in `game-server`).
pub trait ReplayStore {
    fn save_verified_replay(
        &mut self,
        replay: BattleReplay,
        summary: &BattleSummary,
    ) -> Result<(), CoreError>;
    fn get_replay(&self, battle_id: u64) -> Option<&BattleReplay>;
    fn query_guild_war_highlights(
        &self,
        war_epoch: u32,
        limit: usize,
    ) -> Vec<ReplayHighlightMeta>;
}

/// Deterministic in-memory `ReplayStore` suitable for tests, client cache, and server warm tier.
#[derive(Debug, Default, Clone)]
pub struct InMemoryReplayStore {
    replays: BTreeMap<u64, BattleReplay>,
    highlights: BTreeMap<u64, ReplayHighlightMeta>,
}

impl InMemoryReplayStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.replays.len()
    }

    pub fn is_empty(&self) -> bool {
        self.replays.is_empty()
    }
}

impl ReplayStore for InMemoryReplayStore {
    fn save_verified_replay(
        &mut self,
        replay: BattleReplay,
        summary: &BattleSummary,
    ) -> Result<(), CoreError> {
        if replay.final_digest != summary.final_digest {
            return Err(CoreError::rejected(
                GameErrorCode::BadRequest,
                "cannot archive replay whose digest differs from verified summary",
            ));
        }
        let (war_epoch, map_id) = match &summary.context {
            BattleContext::GuildWar { war_epoch, map_id } => (Some(*war_epoch), Some(map_id.clone())),
            BattleContext::PvpWild { map_id } => (None, Some(map_id.clone())),
            BattleContext::PveActivity { .. } => (None, None),
            BattleContext::PetRealm { map_id, .. } => (None, Some(map_id.clone())),
        };
        let meta = ReplayHighlightMeta {
            battle_id: summary.battle_id,
            war_epoch,
            map_id,
            winner: summary.winner,
            total_turns: summary.total_turns,
            excitement_score: summary.excitement_score,
            final_digest_hex: bytes_to_hex(&summary.final_digest),
        };
        self.replays.insert(summary.battle_id, replay);
        self.highlights.insert(summary.battle_id, meta);
        Ok(())
    }

    fn get_replay(&self, battle_id: u64) -> Option<&BattleReplay> {
        self.replays.get(&battle_id)
    }

    fn query_guild_war_highlights(
        &self,
        war_epoch: u32,
        limit: usize,
    ) -> Vec<ReplayHighlightMeta> {
        let mut matches: Vec<ReplayHighlightMeta> = self
            .highlights
            .values()
            .filter(|m| m.war_epoch == Some(war_epoch))
            .cloned()
            .collect();
        matches.sort_by(|a, b| {
            b.excitement_score
                .cmp(&a.excitement_score)
                .then_with(|| a.battle_id.cmp(&b.battle_id))
        });
        matches.truncate(limit);
        matches
    }
}

// ============================================================================
// Canonical digest & zero-dependency FIPS 180-4 SHA-256 (Native + WASM identical)
// ============================================================================

#[derive(Serialize)]
struct DigestPayload<'a> {
    proto_version: u16,
    seed: u64,
    total_turns: u16,
    winner: Option<BattleSide>,
    final_snapshot: &'a BattleSnapshot,
    events: &'a [BattleEvent],
}

fn compute_battle_digest(
    proto_version: u16,
    seed: u64,
    total_turns: u16,
    winner: Option<BattleSide>,
    final_snapshot: &BattleSnapshot,
    events: &[BattleEvent],
) -> [u8; 32] {
    let payload = DigestPayload {
        proto_version,
        seed,
        total_turns,
        winner,
        final_snapshot,
        events,
    };
    let encoded = bincode::serde::encode_to_vec(&payload, bincode::config::standard())
        .expect("canonical battle digest payload serialization cannot fail");
    sha256(&encoded)
}

/// Pure-Rust FIPS 180-4 SHA-256 hash (bit-identical across Native & `wasm32-unknown-unknown`).
pub fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];

    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity((data.len() + 9).div_ceil(64) * 64);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 64];
    for chunk in padded.as_chunks::<64>().0 {
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

pub fn bytes_to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        s.push(HEX[(b >> 4) as usize] as char);
        s.push(HEX[(b & 0x0f) as usize] as char);
    }
    s
}
