//! DamageDealt, Healed, MpChanged, RageChanged & Revived visual playback handlers.

use game_data::ClassId;
use shared_proto::BattleEvent;

use crate::camera_kinematics::CinematicCameraPreset;
use crate::screen_fx::ImpactFrameStyle;
use crate::vfx_choreo::{ParticleEmitParams, ParticleEmitterShape};

use super::hit_feedback::{
    resolve_damage_element_theme, resolve_hit_reaction, HitFeedbackTier,
};
use super::local_hitstop::classify_impact_tier;
use super::{BattleClientState, FloatingTextKind, UnitAnimOverride};

impl BattleClientState {
    pub(super) fn dispatch_combat_event(&mut self, ev: &BattleEvent) {
        match ev {
            BattleEvent::DamageDealt {
                actor,
                target,
                amount,
                shield_absorbed,
                is_crit,
                is_magic_combo,
                protected_by,
            } => {
                self.total_damage_events += 1;
                let actor_name = self.unit_display_name(*actor);
                let target_name = self.unit_display_name(*target);
                let (pos, _) = self.unit_world_pos(*target);

                if *actor == *target {
                    self.active_playback_banner = format!("【{target_name}】持续灼烧伤害 (-{amount})");
                } else if self.active_playback_banner.is_empty() {
                    self.active_playback_banner = format!("【{actor_name}】攻击【{target_name}】(-{amount})");
                }

                // Live HP & shield decrement right on hit!
                let mut target_hp_after = 1u32;
                let mut target_max_hp = 1000u32;
                self.mutate_live_unit(*target, |u| {
                    u.shield = u.shield.saturating_sub(*shield_absorbed);
                    u.hp = u.hp.saturating_sub(*amount);
                    target_hp_after = u.hp;
                    target_max_hp = u.max_hp;
                });
                let (apos, _) = self.unit_world_pos(*actor);

                // Vector-weighted tiered hit reaction (`Dodge / Guard / Light / Medium / HeavyCrit`)
                let plan = resolve_hit_reaction(
                    apos,
                    pos,
                    target.side,
                    *amount,
                    *shield_absorbed,
                    target_max_hp,
                    *is_crit,
                    self.defending_units.contains(target),
                    *is_magic_combo,
                );
                match plan.tier {
                    HitFeedbackTier::Dodge => {}
                    HitFeedbackTier::Guard => {
                        self.unit_anim_sm
                            .entry(*target)
                            .or_default()
                            .trigger_guard_brace(plan.additive_intensity, 0.26);
                    }
                    HitFeedbackTier::Light | HitFeedbackTier::Medium | HitFeedbackTier::HeavyCrit => {
                        self.unit_anim_sm
                            .entry(*target)
                            .or_default()
                            .trigger_hit_flinch(plan.additive_intensity, 10.0, 0.28);
                    }
                }
                let mut hit_ov = UnitAnimOverride::new(
                    plan.clip_name,
                    plan.recoil_offset,
                    plan.duration_sec,
                    true,
                );
                hit_ov.update_curve();
                self.unit_overrides.insert(*target, hit_ov);
                self.unit_squash.trigger_custom(
                    self.camera_rig.preset,
                    *target,
                    plan.initial_scale_xyz,
                    plan.squash_rebound_vel_y,
                );
                if let Some(flash) = plan.flash {
                    self.unit_hit_flashes.insert(*target, flash);
                }

                if let Some(guard) = protected_by {
                    let gname = self.unit_display_name(*guard);
                    let already_stepped = self
                        .active_protector_step
                        .is_some_and(|(p, _)| p == *guard);
                    if !already_stepped {
                        let mut g_ov = UnitAnimOverride::new("guard", [0.0; 3], 0.65, false);
                        g_ov.update_curve();
                        self.unit_overrides.insert(*guard, g_ov);
                    }
                    self.spawn_vfx("vfx_buff_shield", [pos[0], 0.45, pos[2]], 0.48, 1.08);
                    self.play_protector_guard_spark(*guard, *target);
                    self.combat_log
                        .push(format!("【{gname}】挺身保护【{target_name}】分担伤害！"));
                }

                let shield_broken = *shield_absorbed > 0 && *amount > 0;
                let is_ko = target_hp_after == 0 && *amount > 0;
                let strike_axis_xz = [pos[0] - apos[0], pos[2] - apos[2]];
                let impact_spec = if *amount > 0 || *shield_absorbed > 0 {
                    let spec = classify_impact_tier(
                        self.active_cast_visual.as_ref().map(|c| c.id.as_str()),
                        self.active_beat_strike_index,
                        self.active_beat_is_multi_hit,
                        *is_crit,
                        shield_broken,
                        is_ko,
                    );
                    self.trigger_local_hitstop(
                        if *actor != *target { Some(*actor) } else { None },
                        *target,
                        strike_axis_xz,
                        spec.hitstop_sec,
                        spec.victim_vibe_amp,
                    );
                    self.camera_rig.trigger_shake(
                        spec.shake_amp,
                        spec.shake_dur_sec,
                        spec.shake_freq_hz,
                    );
                    let is_sky_strike = self.active_cast_visual.as_ref().is_some_and(|c| {
                        c.id.contains("thunder") || c.id.contains("frost_blades") || c.id.contains("meteor")
                    });
                    let kick_dir = if is_sky_strike {
                        [strike_axis_xz[0] * 0.25, -1.0, strike_axis_xz[1] * 0.25]
                    } else {
                        [strike_axis_xz[0], -0.18, strike_axis_xz[1]]
                    };
                    if is_ko {
                        self.camera_rig.trigger_cinematic_preset(CinematicCameraPreset::KillFinisher, pos, kick_dir);
                    } else if self.active_beat_is_multi_hit && self.active_beat_strike_index >= 2 {
                        self.camera_rig.trigger_cinematic_preset(CinematicCameraPreset::ComboFinisher, pos, kick_dir);
                    } else if *is_crit {
                        self.camera_rig.trigger_cinematic_preset(CinematicCameraPreset::CritImpact, pos, kick_dir);
                    } else {
                        self.camera_rig.trigger_directional_kick(kick_dir, (spec.shake_amp * 22.0).clamp(0.85, 2.2));
                    }
                    if let Some((min_s, dur)) = spec.time_dilation {
                        self.camera_rig.trigger_time_dilation(min_s, dur);
                    }
                    Some(spec)
                } else {
                    None
                };

                let is_combo_finisher =
                    self.active_beat_is_multi_hit && self.active_beat_strike_index >= 2;
                let is_major_art_hit = self
                    .active_cast_visual
                    .as_ref()
                    .is_some_and(|c| c.is_major_artifact);
                let (text, kind) = if plan.tier == HitFeedbackTier::Dodge {
                    self.push_sfx("sfx_dodge_whoosh");
                    ("闪避".into(), FloatingTextKind::Status)
                } else if *is_crit {
                    self.push_sfx_with_duck("sfx_crit_burst", true, 1.06);
                    self.camera_rig.trigger_shockwave(pos, 0.34, 0.065, 0.024, 0.28);
                    self.camera_rig.trigger_chromatic_pulse(4.5, 0.012, pos, 0.095);
                    if is_ko {
                        self.camera_rig
                            .trigger_impact_frame(ImpactFrameStyle::DarkGold, 0.032);
                        self.sfx_scheduler.schedule("sfx_unit_ko", 0.06);
                    }
                    // Trigger 天剑阁被动「剑意凌霄」暴击剑魂流光
                    if self.unit_snapshot(*actor).and_then(|u| u.class_id) == Some(ClassId::Tianjian) {
                        self.spawn_vfx("vfx_passive_tianjian", [apos[0], 0.42, apos[2]], 0.56, 1.15);
                    }
                    (format!("暴击 -{amount}!"), FloatingTextKind::CritDamage)
                } else if *is_magic_combo {
                    if is_major_art_hit {
                        self.push_sfx_with_duck("sfx_hit_impact", true, 1.04);
                    } else {
                        self.push_sfx("sfx_hit_impact");
                    }
                    if is_ko {
                        self.sfx_scheduler.schedule("sfx_unit_ko", 0.06);
                    }
                    self.camera_rig.trigger_shockwave(pos, 0.28, 0.055, 0.018, 0.25);
                    self.camera_rig.trigger_chromatic_pulse(2.8, 0.007, pos, 0.075);
                    // Trigger 玄雷殿被动「雷火交感」双环法连共振
                    self.spawn_vfx("vfx_passive_xuanlei", [apos[0], 0.45, apos[2]], 0.58, 1.18);
                    (format!("法连 -{amount}"), FloatingTextKind::MagicCombo)
                } else {
                    if *actor == *target {
                        let has_poison = self
                            .unit_snapshot(*target)
                            .is_some_and(|u| u.statuses.iter().any(|s| s.key == "poison"));
                        self.push_sfx(if has_poison { "sfx_poison_tick" } else { "sfx_burn_tick" });
                    } else if plan.tier == HitFeedbackTier::Guard {
                        self.push_sfx("sfx_guard_block");
                    } else if is_combo_finisher || is_major_art_hit {
                        self.push_sfx_with_duck("sfx_hit_impact", true, 1.05);
                    } else {
                        self.push_sfx("sfx_hit_impact");
                    }
                    if is_ko {
                        self.sfx_scheduler.schedule("sfx_unit_ko", 0.06);
                    }
                    let _ = impact_spec;
                    (format!("-{amount}"), FloatingTextKind::Damage)
                };
                if shield_broken {
                    // Shield broke under impact -> crisp shatter SFX + flash + shockwave + dedicated 破盾 float!
                    self.sfx_scheduler.schedule("sfx_shield_break", 0.03);
                    self.camera_rig.trigger_shockwave(pos, 0.30, 0.060, 0.022, 0.26);
                    self.camera_rig.trigger_chromatic_pulse(3.4, 0.008, pos, 0.080);
                    self.push_floating_text_for_unit(
                        [pos[0], 1.95, pos[2]],
                        format!("破盾! (-{shield_absorbed})"),
                        FloatingTextKind::ShieldBreak,
                        0,
                        *shield_absorbed,
                        "gold",
                        1.05,
                        Some(*target),
                    );
                }
                let combo_entry = self.recent_hit_combo.entry(*target).or_insert((0, 0.0));
                combo_entry.0 = combo_entry.0.saturating_add(1);
                combo_entry.1 = 1.15;
                let combo_idx = combo_entry.0;
                let elem_theme = resolve_damage_element_theme(
                    self.active_cast_visual.as_ref(),
                    *is_crit,
                    *is_magic_combo,
                );
                self.push_floating_text_for_unit(
                    [pos[0], 1.55, pos[2]],
                    text,
                    kind,
                    combo_idx,
                    *shield_absorbed,
                    elem_theme,
                    if *is_crit { 1.12 } else { 0.98 },
                    Some(*target),
                );
                self.choreographer.spawn_hit_feedback_burst(
                    pos,
                    *is_crit,
                    *is_magic_combo,
                    *shield_absorbed,
                );
                // Directed velocity-stretched sparks jetting along attacker->target slash normal + Hit Spark Cross!
                if *amount > 0 || *shield_absorbed > 0 {
                    let dx = pos[0] - apos[0];
                    let dz = pos[2] - apos[2];
                    let dlen = (dx * dx + dz * dz).sqrt().max(0.01);
                    let dir = [dx / dlen, 0.42, dz / dlen];
                    let (c0, c1) = if *is_crit {
                        ([1.0, 0.88, 0.34], [1.0, 0.38, 0.14])
                    } else if *is_magic_combo {
                        ([0.62, 0.44, 1.0], [0.42, 0.90, 1.0])
                    } else {
                        ([1.0, 0.92, 0.62], [0.32, 0.86, 1.0])
                    };
                    self.particle_pool.emit(ParticleEmitParams {
                        origin: [pos[0], 0.58, pos[2]],
                        shape: ParticleEmitterShape::ConeDirected {
                            dir,
                            half_angle_rad: if *is_crit { 0.62 } else { 0.48 },
                            speed_min: 2.2,
                            speed_max: if *is_crit { 6.0 } else { 4.4 },
                        },
                        count: if *is_crit { 22 } else { 12 },
                        density: 1.0,
                        color_start: c0,
                        color_end: c1,
                        size: if *is_crit { 0.085 } else { 0.065 },
                        lifetime_sec: 0.42,
                        gravity: 9.2,
                        bounce_restitution: 0.42,
                        velocity_stretch: 0.085,
                    });
                    if *is_crit || *is_magic_combo || *shield_absorbed > 0 || *amount >= 280 {
                        self.impact_fx.spawn_hit_spark(pos, c0, [1.0, 0.98, 0.90], 1.05, *is_crit);
                    }
                    if *is_crit {
                        self.particle_pool.emit(ParticleEmitParams {
                            origin: [pos[0], 0.05, pos[2]],
                            shape: ParticleEmitterShape::RingBurst { radius: 0.22, speed_min: 1.8, speed_max: 3.4 },
                            count: 14, density: 1.0, color_start: [0.95, 0.85, 0.65], color_end: [0.55, 0.45, 0.35],
                            size: 0.09, lifetime_sec: 0.38, gravity: 3.5, bounce_restitution: 0.25, velocity_stretch: 0.04,
                        });
                    }
                }
                // Trigger pet combat passive micro-feedback (洞虚破隐 / 镇邪驱魔 / 断生 / 潜袭)
                if *amount > 0 && *actor != *target {
                    let tgt_stealthed = self.unit_snapshot(*target).is_some_and(|u| u.statuses.iter().any(|s| s.key == "stealth"));
                    if tgt_stealthed && self.unit_has_pet_skill_prefix(*actor, "p_perception") {
                        self.trigger_pet_passive_micro_fx(*actor, "p_perception");
                    } else if self.unit_has_pet_skill_prefix(*target, "p_undying_wraith") && self.unit_has_pet_skill_prefix(*actor, "p_exorcism") {
                        self.trigger_pet_passive_micro_fx(*actor, "p_exorcism");
                    } else if self.unit_has_pet_skill_prefix(*actor, "p_judgment") && self.unit_has_pet_skill_prefix(*target, "p_revive_lotus") {
                        self.trigger_pet_passive_micro_fx(*actor, "p_judgment");
                    }
                }
                if *shield_absorbed > 0 {
                    self.spawn_vfx("vfx_buff_shield", [pos[0], 0.4, pos[2]], 0.45, 1.0);
                }
            }
            BattleEvent::Healed {
                actor,
                target,
                amount,
            } => {
                self.total_heal_events += 1;
                let actor_name = self.unit_display_name(*actor);
                let target_name = self.unit_display_name(*target);
                self.mutate_live_unit(*target, |u| {
                    u.hp = u.hp.saturating_add(*amount).min(u.max_hp);
                });
                self.active_playback_banner = format!("【{actor_name}】治疗【{target_name}】(+{amount})");
                let (pos, _) = self.unit_world_pos(*target);
                self.spawn_vfx("vfx_heal_aura", [pos[0], 0.3, pos[2]], 0.55, 1.05);
                self.particle_pool.emit(ParticleEmitParams {
                    origin: [pos[0], 0.12, pos[2]],
                    shape: ParticleEmitterShape::HelixRise { radius: 0.52, angular_vel: 5.5, rise_speed: 1.9 },
                    count: 16,
                    density: 1.0,
                    color_start: [0.24, 0.96, 0.68],
                    color_end: [1.0, 0.94, 0.56],
                    size: 0.075,
                    lifetime_sec: 0.62,
                    gravity: 0.0,
                    bounce_restitution: 0.0,
                    velocity_stretch: 0.05,
                });
                self.push_sfx("sfx_heal_aura");
                if *actor == *target && self.unit_snapshot(*actor).is_some_and(|u| u.is_pet) {
                    if self.unit_has_pet_skill_prefix(*actor, "p_lifesteal") {
                        self.trigger_pet_passive_micro_fx(*actor, "p_lifesteal");
                    } else if self.unit_has_pet_skill_prefix(*actor, "p_regen") {
                        self.trigger_pet_passive_micro_fx(*actor, "p_regen");
                    }
                }
                self.push_floating_text(
                    [pos[0], 1.60, pos[2]],
                    format!("+{amount}"),
                    FloatingTextKind::Heal,
                    0,
                    0,
                    "heal",
                    0.98,
                );
            }
            BattleEvent::MpChanged { target, delta } => {
                self.mutate_live_unit(*target, |u| {
                    if *delta >= 0 {
                        u.mp = u.mp.saturating_add(*delta as u32).min(u.max_mp);
                    } else {
                        u.mp = u.mp.saturating_sub(delta.unsigned_abs());
                    }
                });
            }
            BattleEvent::RageChanged { target, delta } => {
                self.mutate_live_unit(*target, |u| {
                    if *delta >= 0 {
                        u.rage = u.rage.saturating_add(*delta as u16).min(u.max_rage);
                    } else {
                        u.rage = u.rage.saturating_sub(delta.unsigned_abs());
                    }
                });
            }
            BattleEvent::Revived {
                actor,
                target,
                hp_restored,
            } => {
                if *actor == *target {
                    self.play_blessed_revive_fx(*target, *hp_restored);
                    return;
                }
                let actor_name = self.unit_display_name(*actor);
                let target_name = self.unit_display_name(*target);
                self.mutate_live_unit(*target, |u| {
                    u.alive = true;
                    u.hp = (*hp_restored).min(u.max_hp).max(1);
                });
                self.active_playback_banner = format!("【{actor_name}】拉起【{target_name}】(+{hp_restored})");
                let mut rev_ov = UnitAnimOverride::new("revive", [0.0; 3], 0.85, false);
                rev_ov.update_curve();
                self.unit_overrides.insert(*target, rev_ov);
                let (pos, _) = self.unit_world_pos(*target);
                let covered_by_revive_cast = self
                    .active_cast_visual
                    .as_ref()
                    .is_some_and(|ctx| ctx.actor == *actor && ctx.id == "jishi_revive_dew");
                if !covered_by_revive_cast {
                    self.spawn_vfx("vfx_revive_lotus", [pos[0], 0.3, pos[2]], 0.70, 1.25);
                    self.choreographer.spawn_volumetric_pillar(
                        pos,
                        "revive",
                        [1.0, 0.84, 0.30],
                        [0.44, 0.98, 0.74],
                        0.76,
                        1.18,
                    );
                }
                self.particle_pool.emit(ParticleEmitParams {
                    origin: [pos[0], 0.10, pos[2]],
                    shape: ParticleEmitterShape::HelixRise { radius: 0.56, angular_vel: 6.2, rise_speed: 2.3 },
                    count: 18, density: 1.0, color_start: [1.0, 0.88, 0.34], color_end: [0.42, 0.98, 0.74],
                    size: 0.08, lifetime_sec: 0.72, gravity: 0.0, bounce_restitution: 0.0, velocity_stretch: 0.06,
                });
                self.push_sfx("sfx_revive_dew");
                self.push_floating_text(
                    [pos[0], 1.75, pos[2]],
                    format!("复生 +{hp_restored}"),
                    FloatingTextKind::Revive,
                    0,
                    0,
                    "gold",
                    1.12,
                );
            }
            _ => {}
        }
    }
}
