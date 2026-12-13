//! Frame tick loop, hitstop, target lookahead, melee dash geometry & live unit mutation.

use shared_proto::{BattleSide, BattleUnitSnapshot, UnitRef};

use crate::battle_camera::CameraMotionPreset;

use super::director::{director_active_sequence, step_director};
use super::{BattleClientState, FloatingTextKind};

impl BattleClientState {
    /// Trigger local hitstop targeting `attacker` (pose freeze at blade peak) & `victim`
    /// (pose freeze + 45Hz strike-axis vibration), leaving bystanders, sparks & camera unblocked!
    pub(super) fn trigger_local_hitstop(
        &mut self,
        attacker: Option<UnitRef>,
        victim: UnitRef,
        strike_axis_xz: [f32; 2],
        duration_sec: f32,
        victim_vibe_amp: f32,
    ) {
        self.unit_hitstops.trigger_pair(
            self.camera_rig.preset,
            attacker,
            victim,
            strike_axis_xz,
            duration_sec,
            victim_vibe_amp,
        );
        self.hitstop_remaining_sec = self.unit_hitstops.max_remaining_sec();
    }

    /// Context-aware hitstop helper for major artifacts / legacy call sites: freezes active cast
    /// actor & current targets locally instead of stalling the entire 20-unit battlefield.
    pub(super) fn trigger_hitstop(&mut self, duration_sec: f32) {
        if let Some(ctx) = self.active_cast_visual.clone() {
            let actor = self.active_playback_telemetry().0;
            if ctx.target_units.is_empty() {
                if let Some(a) = actor {
                    self.trigger_local_hitstop(None, a, [0.707, 0.707], duration_sec, 0.0);
                }
            } else {
                for tgt in ctx.target_units {
                    let (tp, _) = self.unit_world_pos(tgt);
                    let axis = [tp[0] - ctx.caster_pos[0], tp[2] - ctx.caster_pos[2]];
                    self.trigger_local_hitstop(actor, tgt, axis, duration_sec, 0.032);
                }
            }
            return;
        }
        match self.camera_rig.preset {
            CameraMotionPreset::Standard => {
                self.hitstop_remaining_sec =
                    self.hitstop_remaining_sec.max(duration_sec.clamp(0.020, 0.095));
            }
            CameraMotionPreset::Reduced => {
                self.hitstop_remaining_sec = self
                    .hitstop_remaining_sec
                    .max((duration_sec * 0.40).clamp(0.0, 0.045));
            }
            CameraMotionPreset::Static => {}
        }
    }

    /// Advance turn countdown, sequential `BattleEvent` playback, VFX timelines, floating text,
    /// unit dash/hit animations, and PVP `-1` charge badges by `dt_sec`.
    pub fn tick(&mut self, dt_sec: f32) {
        let dt = dt_sec.max(0.0);

        // 0. Always advance non-blocking camera rig, beat-synced SFX & per-unit local hitstop timers!
        self.camera_rig.tick(dt);
        self.unit_hitstops.tick(dt);
        self.hitstop_remaining_sec = self.unit_hitstops.max_remaining_sec();
        let mut due_sfx = Vec::new();
        self.sfx_scheduler.tick_and_drain(dt, &mut due_sfx);
        for sfx_id in due_sfx {
            self.push_sfx(&sfx_id);
        }

        // Smooth local time dilation (`1.0 -> 0.25 -> 1.0` on KO / major artifact / lethal crit).
        // Local Hitstop NEVER stalls global `anim_dt`: uninvolved units, burst sparks, shockwaves
        // and camera recoil stay 60fps smooth while ONLY attacker+victim freeze locally!
        let time_scale = self.camera_rig.current_time_scale();
        let anim_dt = dt * time_scale;

        // 1. Turn 99s countdown when actively waiting for player commands (paused during playback / submission)
        let awaiting_input = self.snapshot.is_some()
            && self.settlement.is_none()
            && !self.is_playing_events()
            && self.submitted_turn != self.snapshot.as_ref().map(|s| s.turn);
        if awaiting_input {
            self.turn_countdown_secs = (self.turn_countdown_secs - dt).max(0.0);
        }

        // 2. Advance unified MengHuan/ShenWu BattleActionDirector (live OR deterministic replay!)
        if self.replay_state.active {
            self.tick_replay_director(anim_dt);
        } else if let Some(dir) = self.director.take() {
            let is_pvp = self.is_pvp_battle();
            let (next_dir, cues) = step_director(dir, anim_dt, is_pvp);
            self.director = if next_dir.finished {
                None
            } else {
                Some(next_dir)
            };
            for cue in cues {
                self.apply_director_cue(cue);
            }
        } else if self.pending_snapshot_after_playback.is_some() {
            self.finish_turn_playback_and_commit_snapshot();
        }

        // 3. Advance active procedural VFX overlays, 4-stage choreography & floating 3D artifact manifestations
        for v in &mut self.active_vfx {
            v.elapsed_sec += anim_dt;
        }
        self.active_vfx.retain(|v| v.elapsed_sec < v.duration_sec);
        let mut burn_spark_positions = Vec::new();
        for m in &mut self.active_artifact_manifestations {
            m.elapsed_sec += anim_dt;
            let burn_trigger_sec = (m.duration_sec * 0.62).min(0.62);
            if m.pvp_charge_consumed
                && !m.burn_sparks_emitted
                && m.elapsed_sec >= burn_trigger_sec
            {
                m.burn_sparks_emitted = true;
                burn_spark_positions.push(m.current_pos());
            }
        }
        self.active_artifact_manifestations
            .retain(|m| m.elapsed_sec < m.duration_sec);
        for bp in burn_spark_positions {
            self.choreographer.spawn_pvp_charge_burn_sparks(bp);
        }
        self.choreographer.tick(anim_dt);
        self.weapon_trails.tick(anim_dt);
        self.particle_pool.tick(anim_dt);
        self.impact_fx.tick(anim_dt);

        // 4. Advance parabolic floating combat text (paused while victim is in local hitstop!),
        //    Cut-in banner & per-unit hit-flash pulses (held at full brilliance during victim hitstop!)
        for ft in &mut self.floating_texts {
            if ft
                .target_unit
                .is_some_and(|u| self.unit_hitstops.is_frozen(u))
            {
                continue;
            }
            ft.elapsed_sec += dt;
            ft.world_pos[0] += ft.velocity[0] * dt;
            ft.world_pos[1] += ft.velocity[1] * dt;
            ft.world_pos[2] += ft.velocity[2] * dt;
            let gravity = match ft.kind {
                FloatingTextKind::Damage
                | FloatingTextKind::CritDamage
                | FloatingTextKind::MagicCombo
                | FloatingTextKind::ShieldBreak => 3.35,
                FloatingTextKind::PvpChargeDelta | FloatingTextKind::MedicineResistance => 1.45,
                FloatingTextKind::Heal | FloatingTextKind::Revive | FloatingTextKind::Status => 0.42,
            };
            ft.velocity[1] -= gravity * dt;
            ft.velocity[0] *= (1.0 - dt * 1.8).clamp(0.0, 1.0);
            ft.velocity[2] *= (1.0 - dt * 1.8).clamp(0.0, 1.0);
        }
        self.floating_texts.retain(|ft| ft.elapsed_sec < ft.duration_sec);
        self.recent_hit_combo.retain(|_, (_, ttl)| {
            *ttl -= dt;
            *ttl > 0.0
        });
        if let Some(ref mut callout) = self.active_callout {
            callout.elapsed_sec += dt;
            if callout.elapsed_sec >= callout.duration_sec {
                self.active_callout = None;
            }
        }
        if let Some(ref mut cutin) = self.active_cutin {
            cutin.elapsed_sec += dt;
            if cutin.elapsed_sec >= cutin.duration_sec {
                self.active_cutin = None;
            }
        }
        self.unit_hit_flashes.retain(|uref, fl| {
            if !self.unit_hitstops.is_frozen(*uref) {
                fl.elapsed_sec += dt;
            }
            fl.elapsed_sec < fl.duration_sec
        });

        // 5. Advance per-unit clocks, overrides & cross-fade state machines (frozen units get u_dt = 0)
        self.battle_clock_sec += anim_dt;
        if let Some(snap) = &self.snapshot {
            for u in &snap.units {
                let u_dt = self.unit_hitstops.unit_dt(u.unit_ref, anim_dt);
                *self.unit_local_clocks.entry(u.unit_ref).or_insert(0.0) += u_dt;
                self.unit_squash.tick_unit(u.unit_ref, u_dt);
            }
        }
        if self.settlement.is_some() {
            self.victory_elapsed_sec += dt;
        }
        self.unit_overrides.retain(|uref, ov| {
            let u_dt = self.unit_hitstops.unit_dt(*uref, anim_dt);
            ov.elapsed_sec += u_dt;
            ov.remaining_sec -= u_dt;
            ov.update_curve();
            ov.remaining_sec > 0.0
        });
        self.sync_unit_anim_state_machines(anim_dt);
        self.sample_active_weapon_trails(anim_dt);

        // 6. Advance PVP artifact `-1` charge animation badges
        self.artifact_charge_anims.retain(|_, (_, rem)| {
            *rem -= dt;
            *rem > 0.0
        });
    }

    pub(super) fn finish_turn_playback_and_commit_snapshot(&mut self) {
        self.active_playback_banner.clear();
        self.active_callout = None;
        self.acted_units_this_turn.clear();
        self.active_dash = None;
        self.active_protector_step = None;
        self.active_cast_visual = None;
        if let Some(next_snap) = self.pending_snapshot_after_playback.take() {
            self.turn_countdown_secs = next_snap.turn_deadline_secs.max(1) as f32;
            self.submitted_turn = None;
            self.snapshot = Some(next_snap);
            let sel_alive = self
                .selected_target
                .and_then(|t| self.unit_snapshot(t))
                .is_some_and(|u| u.alive);
            if !sel_alive {
                self.selected_target = self.default_enemy_target();
            }
            self.active_command_unit = self
                .controllable_units()
                .into_iter()
                .next()
                .or(Some(self.self_unit_ref));
        }
    }

    pub(super) fn peek_upcoming_targets_for_actor(&self, actor: UnitRef) -> Vec<UnitRef> {
        let mut out = Vec::new();
        if let Some(active) = self.director.as_ref().and_then(director_active_sequence) {
            for beat in &active.sequence.impact_beats {
                if beat.target != actor && !out.contains(&beat.target) {
                    out.push(beat.target);
                }
            }
            if out.is_empty() {
                for beat in &active.sequence.impact_beats {
                    if !out.contains(&beat.target) {
                        out.push(beat.target);
                    }
                }
            }
        }
        out
    }

    pub(super) fn compute_melee_dash_offset(&self, actor: UnitRef, target: UnitRef) -> [f32; 3] {
        let (a_pos, _) = self.unit_world_pos(actor);
        let (t_pos, _) = self.unit_world_pos(target);
        let dx = t_pos[0] - a_pos[0];
        let dz = t_pos[2] - a_pos[2];
        let dist = (dx * dx + dz * dz).sqrt();
        if dist < 1.25 {
            match actor.side {
                BattleSide::TeamA => [-0.85, 0.0, -0.65],
                BattleSide::TeamB => [0.85, 0.0, 0.65],
            }
        } else {
            let travel = (dist - 1.15).max(0.6);
            [(dx / dist) * travel, 0.0, (dz / dist) * travel]
        }
    }

    pub(super) fn sample_active_weapon_trails(&mut self, anim_dt: f32) {
        if anim_dt <= 0.0 {
            return;
        }
        let Some(snap) = &self.snapshot else {
            return;
        };
        let mut to_sample = Vec::new();
        for u in &snap.units {
            let Some(ov) = self.unit_overrides.get(&u.unit_ref) else {
                continue;
            };
            let (anim, anim_t) = ov.effective_anim_and_time();
            let is_swing = anim.starts_with("attack") || anim.starts_with("counter");
            let offset_sq = ov.world_offset[0] * ov.world_offset[0]
                + ov.world_offset[2] * ov.world_offset[2];
            let is_dash = offset_sq > 0.08 && (is_swing || anim == "dash" || anim == "run" || anim == "walk");
            if !is_swing && !is_dash {
                continue;
            }
            let (mut pos, mut yaw) = self.unit_world_pos(u.unit_ref);
            pos[0] += ov.world_offset[0];
            pos[1] += ov.world_offset[1];
            pos[2] += ov.world_offset[2];
            yaw += ov.yaw_offset_deg;
            let asset_id = if self.catalog.has_visual(&u.asset_id) {
                u.asset_id.clone()
            } else {
                "hero_jianxiake".to_string()
            };
            let blend = self
                .unit_anim_sm
                .get(&u.unit_ref)
                .and_then(|sm| sm.active_blend(anim));
            let (pri, sec) = match u.class_id {
                Some(game_data::ClassId::Tianjian) => ([0.28, 0.90, 1.0], [1.0, 0.90, 0.44]),
                Some(game_data::ClassId::Xuanlei) => ([0.62, 0.40, 1.0], [1.0, 0.78, 0.34]),
                Some(game_data::ClassId::Lingxu) => ([0.52, 0.34, 0.98], [0.46, 0.94, 1.0]),
                Some(game_data::ClassId::Jishi) => ([0.22, 0.94, 0.66], [1.0, 0.92, 0.50]),
                None => ([1.0, 0.74, 0.30], [1.0, 0.96, 0.80]),
            };
            let side_ch = if u.unit_ref.side == BattleSide::TeamA { 'A' } else { 'B' };
            let key = format!("{side_ch}{}", u.unit_ref.slot);
            to_sample.push((
                key,
                asset_id,
                anim.to_string(),
                anim_t,
                blend,
                pos,
                yaw,
                if u.is_pet { 0.86 } else { 1.04 },
                pri,
                sec,
                is_swing,
                is_dash,
            ));
        }
        for (key, asset_id, anim, anim_t, blend, pos, yaw, scale, pri, sec, is_swing, is_dash) in
            to_sample
        {
            if is_swing {
                self.weapon_trails.sample_from_catalog(
                    &self.catalog,
                    &key,
                    &asset_id,
                    Some(&anim),
                    anim_t,
                    blend.as_ref(),
                    pos,
                    yaw,
                    scale,
                    pri,
                    sec,
                );
            }
            if is_dash {
                self.impact_fx.sample_dash_afterimage(
                    &key, &asset_id, pos, yaw, scale, &anim, anim_t, pri, anim_dt,
                );
            }
        }
    }

    pub(super) fn mutate_live_unit(&mut self, uref: UnitRef, f: impl FnOnce(&mut BattleUnitSnapshot)) {
        if let Some(snap) = self.snapshot.as_mut() {
            if let Some(u) = snap.units.iter_mut().find(|u| u.unit_ref == uref) {
                f(u);
            }
        }
    }

}
