//! Deterministic Battle Replay Archive & Director-Driven Playback Controls.

use shared_proto::{BattleEvent, BattleSide, BattleSnapshot};

use super::choreo_compiler::compile_turn_choreography;
use super::director::{create_director_state, director_action_progress, step_director};
use super::replay_stats::{
    accumulate_turn_tactical_stats, derive_turning_point_note, evaluate_side_win_prob_pct,
    MatchTacticalStats,
};
use super::{BattleClientState, PlaybackSpeedPreset};

#[derive(Debug, Clone)]
pub struct RecordedTurn {
    pub turn: u16,
    pub start_snapshot: BattleSnapshot,
    pub events: Vec<BattleEvent>,
    pub end_snapshot: BattleSnapshot,
    pub ally_win_prob_pct: f32,
    pub delta_v_pct: f32,
    pub turning_point_note: Option<String>,
}

#[derive(Debug, Clone)]
pub struct BattleReplayArchive {
    pub battle_id: u64,
    pub self_side: BattleSide,
    pub turns: Vec<RecordedTurn>,
}

#[derive(Debug, Clone)]
pub struct ReplayPlaybackState {
    pub active: bool,
    pub paused: bool,
    pub speed_mult: f32,
    pub current_turn_idx: usize,
    pub completed_turn_end: bool,
}

impl Default for ReplayPlaybackState {
    fn default() -> Self {
        Self {
            active: false,
            paused: false,
            speed_mult: 1.0,
            current_turn_idx: 0,
            completed_turn_end: false,
        }
    }
}

impl BattleClientState {
    pub(super) fn begin_replay_archive(&mut self, start_snap: &BattleSnapshot) {
        self.tactical_stats = MatchTacticalStats::default();
        self.replay_state = ReplayPlaybackState::default();
        self.replay_archive = Some(BattleReplayArchive {
            battle_id: start_snap.battle_id,
            self_side: self.self_unit_ref.side,
            turns: Vec::new(),
        });
    }

    pub(super) fn record_turn_for_replay(
        &mut self,
        turn: u16,
        events: &[BattleEvent],
        end_snapshot: &BattleSnapshot,
    ) {
        let self_side = self.self_unit_ref.side;
        accumulate_turn_tactical_stats(&mut self.tactical_stats, events, self_side);

        let start_snap = self
            .snapshot
            .clone()
            .unwrap_or_else(|| end_snapshot.clone());
        let prev_prob = self
            .replay_archive
            .as_ref()
            .and_then(|a| a.turns.last().map(|t| t.ally_win_prob_pct))
            .unwrap_or_else(|| evaluate_side_win_prob_pct(&start_snap, self_side));
        let end_prob = evaluate_side_win_prob_pct(end_snapshot, self_side);
        let delta_v = ((end_prob - prev_prob) * 10.0).round() / 10.0;
        let note = derive_turning_point_note(delta_v, turn);

        if let Some(archive) = self.replay_archive.as_mut() {
            archive.turns.push(RecordedTurn {
                turn,
                start_snapshot: start_snap,
                events: events.to_vec(),
                end_snapshot: end_snapshot.clone(),
                ally_win_prob_pct: (end_prob * 10.0).round() / 10.0,
                delta_v_pct: delta_v,
                turning_point_note: note,
            });
        }
    }

    pub fn replay_turn_count(&self) -> usize {
        self.replay_archive
            .as_ref()
            .map(|a| a.turns.len())
            .unwrap_or(0)
    }

    fn reset_transient_arena_visuals(&mut self) {
        self.active_vfx.clear();
        self.choreographer.clear();
        self.active_artifact_manifestations.clear();
        self.floating_texts.clear();
        self.unit_overrides.clear();
        self.unit_anim_sm.clear();
        self.unit_hit_flashes.clear();
        self.unit_squash.clear();
        self.recent_hit_combo.clear();
        self.acted_units_this_turn.clear();
        self.active_callout = None;
        self.active_cutin = None;
        self.active_dash = None;
        self.active_protector_step = None;
        self.active_playback_banner.clear();
        self.hitstop_remaining_sec = 0.0;
        self.unit_hitstops.clear();
        self.unit_local_clocks.clear();
        self.weapon_trails.clear();
        self.particle_pool.clear();
        self.impact_fx.clear();
        self.camera_rig.reset();
    }

    /// Enter deterministic post-battle replay mode at Turn 1 (reusing `BattleActionDirector`).
    pub fn enter_replay_mode(&mut self) -> bool {
        if self.replay_turn_count() == 0 {
            return false;
        }
        self.replay_state = ReplayPlaybackState {
            active: true,
            paused: false,
            speed_mult: 1.0,
            current_turn_idx: 0,
            completed_turn_end: false,
        };
        self.replay_jump_to_turn(0)
    }

    /// Exit replay mode cleanly back to final post-battle snapshot & settlement view.
    pub fn exit_replay_mode(&mut self) {
        if !self.replay_state.active {
            return;
        }
        self.replay_state.active = false;
        self.replay_state.paused = false;
        self.director = None;
        self.pending_snapshot_after_playback = None;
        self.reset_transient_arena_visuals();
        if let Some(last_snap) = self
            .replay_archive
            .as_ref()
            .and_then(|a| a.turns.last().map(|t| t.end_snapshot.clone()))
        {
            self.snapshot = Some(last_snap);
        }
    }

    pub fn replay_set_paused(&mut self, paused: bool) {
        if self.replay_state.active {
            self.replay_state.paused = paused;
        }
    }

    pub fn replay_set_speed(&mut self, speed_mult: f32) -> f32 {
        let clamped = speed_mult.clamp(0.75, 2.0);
        self.replay_state.speed_mult = clamped;
        clamped
    }

    /// Deterministically jump to `turn_idx` with zero 3D/HP state drift.
    pub fn replay_jump_to_turn(&mut self, turn_idx: usize) -> bool {
        let Some(rec) = self
            .replay_archive
            .as_ref()
            .and_then(|a| a.turns.get(turn_idx))
            .cloned()
        else {
            return false;
        };
        self.reset_transient_arena_visuals();
        self.replay_state.active = true;
        self.replay_state.current_turn_idx = turn_idx;
        self.replay_state.completed_turn_end = false;
        self.snapshot = Some(rec.start_snapshot);
        let compiled = compile_turn_choreography(&rec.events, &self.data);
        self.director = if compiled.is_empty() {
            None
        } else {
            Some(create_director_state(compiled, PlaybackSpeedPreset::Classic1x))
        };
        self.pending_snapshot_after_playback = Some(rec.end_snapshot);
        true
    }

    /// Step forward (`delta > 0`) or backward (`delta < 0`) by 1 semantic action sequence deterministically.
    pub fn replay_step_action(&mut self, delta: i32) -> bool {
        if !self.replay_state.active {
            return false;
        }
        self.replay_state.paused = true;
        let cur_turn_idx = self.replay_state.current_turn_idx;
        let total_turns = self.replay_turn_count();

        if delta > 0 {
            if let Some(dir) = self.director.as_ref() {
                let target_idx = dir.active_idx + 1;
                let total_seqs = dir.sequences.len();
                let mut safety = 0usize;
                while let Some(d) = self.director.take() {
                    let (next_d, cues) = step_director(d, 0.05, false);
                    let reached = next_d.finished || next_d.active_idx >= target_idx.min(total_seqs);
                    self.director = if next_d.finished { None } else { Some(next_d) };
                    for cue in cues {
                        self.apply_director_cue(cue);
                    }
                    safety += 1;
                    if reached || safety > 400 {
                        break;
                    }
                }
                if self.director.is_none() {
                    self.finish_turn_playback_and_commit_snapshot();
                    self.replay_state.completed_turn_end = true;
                }
                return true;
            }
            if cur_turn_idx + 1 < total_turns {
                return self.replay_jump_to_turn(cur_turn_idx + 1);
            }
            return false;
        }

        let cur_action = self
            .director
            .as_ref()
            .map(|d| d.active_idx)
            .unwrap_or_else(|| {
                self.replay_archive
                    .as_ref()
                    .and_then(|a| a.turns.get(cur_turn_idx))
                    .map(|t| compile_turn_choreography(&t.events, &self.data).len())
                    .unwrap_or(0)
            });

        if cur_action == 0 {
            if cur_turn_idx > 0 {
                return self.replay_jump_to_turn(cur_turn_idx - 1);
            }
            return self.replay_jump_to_turn(0);
        }

        let target_idx = cur_action.saturating_sub(1);
        self.replay_jump_to_turn(cur_turn_idx);
        let mut safety = 0usize;
        while let Some(d) = self.director.take() {
            if d.active_idx >= target_idx {
                self.director = Some(d);
                break;
            }
            let (next_d, cues) = step_director(d, 0.05, false);
            self.director = if next_d.finished { None } else { Some(next_d) };
            for cue in cues {
                self.apply_director_cue(cue);
            }
            safety += 1;
            if safety > 600 {
                break;
            }
        }
        true
    }

    pub(super) fn tick_replay_director(&mut self, anim_dt: f32) {
        if self.replay_state.paused {
            return;
        }
        let scaled_dt = anim_dt * self.replay_state.speed_mult;
        let mut turn_finished_now = false;
        if let Some(dir) = self.director.take() {
            let (next_dir, cues) = step_director(dir, scaled_dt, false);
            turn_finished_now = next_dir.finished;
            self.director = if next_dir.finished {
                None
            } else {
                Some(next_dir)
            };
            for cue in cues {
                self.apply_director_cue(cue);
            }
        } else if !self.replay_state.completed_turn_end {
            turn_finished_now = true;
        }

        if turn_finished_now {
            if self.pending_snapshot_after_playback.is_some() {
                self.finish_turn_playback_and_commit_snapshot();
            }
            let next_turn_idx = self.replay_state.current_turn_idx + 1;
            if next_turn_idx < self.replay_turn_count() {
                self.replay_jump_to_turn(next_turn_idx);
            } else {
                self.replay_state.paused = true;
                self.replay_state.completed_turn_end = true;
            }
        }
    }

    pub fn replay_telemetry_summary(&self) -> (usize, usize, usize, usize) {
        let total_turns = self.replay_turn_count();
        let (act_cur, act_tot) = self
            .director
            .as_ref()
            .map(director_action_progress)
            .unwrap_or((0, 0));
        (self.replay_state.current_turn_idx, total_turns, act_cur, act_tot)
    }
}
