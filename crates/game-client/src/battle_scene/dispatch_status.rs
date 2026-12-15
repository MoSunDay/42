//! Status, Medicine, PetSummoned, Defeated & BattleFinished visual playback handlers.

use game_data::MedicineCategory;
use shared_proto::{BattleEvent, StatusEffectView};

use crate::battle_camera::UnitHitFlash;
use crate::camera_kinematics::CinematicCameraPreset;
use crate::screen_fx::ImpactFrameStyle;

use super::battle_mech_fx::medicine_category_visuals;
use super::draws::{status_to_vfx, vfx_to_sfx};
use super::{
    format_status_badge, BattleClientState, BattleSettlementView,
    FloatingTextKind, UnitAnimOverride,
};

/// Pure classifier mapping all engine `ActionSkipped` reason codes to Chinese combat feedback,
/// floating-text theme, micro-ripple color, and subtle blocked shudder flag.
pub fn resolve_action_skipped_feedback(reason: &str) -> (&'static str, &'static str, [f32; 3], bool) {
    match reason {
        "resting" => ("调息休息", "heal", [0.46, 0.92, 0.78], false),
        "sealed_both" => ("双封无法行动", "seal", [0.42, 0.84, 1.0], true),
        "sealed_magic" => ("封法无法施法", "seal", [0.72, 0.38, 1.0], true),
        "sealed_artifact" => ("禁器无法祭宝", "seal", [0.96, 0.64, 0.24], true),
        "sealed_medicine" => ("封药无法服药", "seal", [0.68, 0.34, 0.92], true),
        "dazed_interrupted" => ("眩晕打断行动!", "gold", [1.0, 0.84, 0.28], true),
        "target_stealthed" => ("目标隐身·落空", "frost", [0.42, 0.74, 1.0], false),
        "chaos_no_target" => ("混乱失焦·无目标", "seal", [0.86, 0.36, 0.98], true),
        "insufficient_mp" => ("法力不足", "frost", [0.36, 0.66, 1.0], false),
        "insufficient_rage" => ("战意不足", "fire", [1.0, 0.46, 0.22], false),
        "artifact_out_of_charges" => ("法器充能耗尽", "crimson", [0.96, 0.30, 0.28], false),
        "undying_wraith_unhealable" => ("幽冥禁疗·无效", "crimson", [0.68, 0.22, 0.84], true),
        "no_dead_ally_to_revive" => ("无可复活友军", "heal", [0.56, 0.90, 0.76], false),
        "cannot_retreat_in_pvp" => ("对决不可撤退", "crimson", [1.0, 0.34, 0.28], true),
        r if r.starts_with("skill_on_cooldown") => ("技能冷却中", "frost", [0.52, 0.78, 1.0], false),
        _ => ("行动受阻", "seal", [0.78, 0.70, 0.96], true),
    }
}

impl BattleClientState {
    pub(super) fn dispatch_status_and_misc_event(&mut self, ev: &BattleEvent) {
        match ev {
            BattleEvent::StatusApplied {
                actor,
                target,
                status_key,
                turns,
                resisted,
            } => {
                let (pos, _) = self.unit_world_pos(*target);
                if !*resisted {
                    // Deduplicate: skip redundant `active_vfx` pop when active cast beat ALREADY spawned its ritual VFX!
                    let covered_by_cast = self
                        .active_cast_visual
                        .as_ref()
                        .is_some_and(|ctx| ctx.actor == *actor);
                    if !covered_by_cast {
                        let vfx = status_to_vfx(status_key);
                        self.spawn_vfx(vfx, [pos[0], 0.35, pos[2]], 0.50, 1.0);
                        let status_sfx = match status_key.as_str() {
                            "dazed" | "stun" => "sfx_daze_stun",
                            "stealth" => "sfx_stealth_vanish",
                            "poison" => "sfx_poison_tick",
                            "burn" | "pet_burn" => "sfx_burn_tick",
                            "pdef_down" | "mdef_down" | "def_down_major" => "sfx_debuff_shred",
                            _ => vfx_to_sfx(vfx),
                        };
                        self.sfx_scheduler.schedule(status_sfx, 0.02);
                    } else if matches!(status_key.as_str(), "dazed" | "stealth" | "poison") {
                        self.sfx_scheduler.schedule(
                            xianforge_core::audio::resolve_mechanism_sfx(status_key),
                            0.04,
                        );
                    }
                    let tint = match status_key.as_str() {
                        "burn" => Some([1.0, 0.38, 0.14]),
                        "seal_both" | "spd_down" | "enemy_spd_down" => Some([0.36, 0.86, 1.0]),
                        "seal_magic" | "seal_magic_and_shred" | "seal_magic_artifact_and_shred" | "chaos" => Some([0.72, 0.38, 1.0]),
                        "anti_heal" => Some([0.96, 0.22, 0.34]),
                        _ => None,
                    };
                    if let Some(col) = tint {
                        self.unit_hit_flashes.insert(*target, UnitHitFlash::elemental(col, 0.20));
                    }
                    if status_key == "poison" && self.unit_has_pet_skill_prefix(*actor, "p_venom") {
                        self.trigger_pet_passive_micro_fx(*target, "p_venom");
                    } else if status_key == "dazed" && self.unit_has_pet_skill_prefix(*actor, "p_daze") {
                        self.trigger_pet_passive_micro_fx(*target, "p_daze");
                    }
                    let sk = status_key.clone();
                    let rem = *turns;
                    self.mutate_live_unit(*target, |u| {
                        if let Some(ex) = u.statuses.iter_mut().find(|s| s.key == sk) {
                            ex.remaining_turns = rem;
                        } else {
                            u.statuses.push(StatusEffectView {
                                key: sk,
                                remaining_turns: rem,
                                value: 0,
                            });
                        }
                    });
                } else {
                    let mut dodge_ov = UnitAnimOverride::new("dodge", [0.0; 3], 0.46, false);
                    dodge_ov.update_curve();
                    self.unit_overrides.insert(*target, dodge_ov);
                    self.push_sfx("sfx_seal_resist");
                }
                let txt = if *resisted {
                    "抵抗!".to_string()
                } else {
                    format_status_badge(&StatusEffectView {
                        key: status_key.clone(),
                        remaining_turns: *turns,
                        value: 0,
                    })
                    .short_label
                };
                self.push_floating_text([pos[0], 1.85, pos[2]], txt, FloatingTextKind::Status, 0, 0, if *resisted { "gold" } else { "seal" }, 0.92);
            }
            BattleEvent::StatusCleansed { actor, target, removed_keys } => {
                let (pos, _) = self.unit_world_pos(*target);
                self.mutate_live_unit(*target, |u| { u.statuses.retain(|s| !removed_keys.contains(&s.key)); });
                self.choreographer.spawn_dissipation_burst(pos, true);
                let covered = self.active_cast_visual.as_ref().is_some_and(|ctx| ctx.actor == *actor);
                if !covered {
                    self.spawn_vfx("vfx_jishi_lotus_cleanse", [pos[0], 0.35, pos[2]], 0.45, 0.95);
                }
                self.push_sfx("sfx_cleanse_purify");
                self.push_floating_text([pos[0], 1.85, pos[2]], "净化解除".into(), FloatingTextKind::Heal, 0, 0, "heal", 0.90);
            }
            BattleEvent::SurvivedFatalOneHp { unit } => {
                let (pos, _) = self.unit_world_pos(*unit);
                self.mutate_live_unit(*unit, |u| { u.hp = 1; u.alive = true; });
                self.spawn_vfx("vfx_passive_jishi", [pos[0], 0.38, pos[2]], 0.70, 1.25);
                self.push_sfx_with_duck("sfx_shenyou_revive", true, 1.04);
                if self.unit_has_pet_skill_prefix(*unit, "p_last_stand") {
                    self.trigger_pet_passive_micro_fx(*unit, "p_last_stand");
                }
                self.push_floating_text([pos[0], 1.95, pos[2]], "神佑保命 1血!".into(), FloatingTextKind::Revive, 0, 0, "gold", 1.08);
            }
            BattleEvent::ActionSkipped { actor, reason } => {
                let actor_name = self.unit_display_name(*actor);
                let (pos, _) = self.unit_world_pos(*actor);
                let (label, theme, ripple_col, shudder) = resolve_action_skipped_feedback(reason);
                if shudder {
                    self.unit_anim_sm.entry(*actor).or_default().trigger_hit_flinch(0.36, 8.0, 0.24);
                }
                let skip_sfx = match reason.as_str() {
                    r if r.contains("immune") => Some("sfx_immune_deflect"),
                    r if r.contains("daze") || r.contains("stun") => Some("sfx_daze_stun"),
                    r if r.contains("resist") => Some("sfx_seal_resist"),
                    _ => None,
                };
                if let Some(sfx) = skip_sfx {
                    self.push_sfx(sfx);
                }
                self.particle_pool.emit(crate::vfx_choreo::ParticleEmitParams {
                    origin: [pos[0], 1.32, pos[2]],
                    shape: crate::vfx_choreo::ParticleEmitterShape::RingBurst { radius: 0.26, speed_min: 0.8, speed_max: 1.6 },
                    count: 8, density: 1.0, color_start: ripple_col, color_end: [1.0, 0.98, 0.94],
                    size: 0.055, lifetime_sec: 0.34, gravity: 0.0, bounce_restitution: 0.0, velocity_stretch: 0.03,
                });
                self.active_playback_banner = format!("【{actor_name}】{label}");
                self.push_floating_text([pos[0], 1.82, pos[2]], label.into(), FloatingTextKind::Status, 0, 0, theme, 0.92);
            }
            BattleEvent::UnitDefeated { unit } => {
                let uname = self.unit_display_name(*unit);
                let (dpos, _) = self.unit_world_pos(*unit);
                let is_pet_unit = self.unit_snapshot(*unit).is_some_and(|u| u.is_pet);
                self.mutate_live_unit(*unit, |u| {
                    u.hp = 0;
                    u.alive = false;
                    u.shield = 0;
                    u.statuses.clear();
                });
                self.choreographer.spawn_dissipation_burst(dpos, false);
                self.push_sfx("sfx_unit_ko");
                if is_pet_unit {
                    if self.unit_has_pet_skill_prefix(*unit, "sp_nirvana_ember") {
                        self.trigger_pet_passive_micro_fx(*unit, "sp_nirvana_ember");
                        self.spawn_vfx("vfx_pet_nirvana_ember", [dpos[0], 0.42, dpos[2]], 0.74, 1.38);
                    }
                    self.particle_pool.emit(crate::vfx_choreo::ParticleEmitParams {
                        origin: [dpos[0], 0.16, dpos[2]],
                        shape: crate::vfx_choreo::ParticleEmitterShape::HelixRise {
                            radius: 0.48,
                            angular_vel: 6.2,
                            rise_speed: 2.7,
                        },
                        count: 24,
                        density: 1.0,
                        color_start: [0.42, 0.90, 1.0],
                        color_end: [1.0, 0.90, 0.44],
                        size: 0.08,
                        lifetime_sec: 0.58,
                        gravity: 0.0,
                        bounce_restitution: 0.0,
                        velocity_stretch: 0.07,
                    });
                }
                self.camera_rig.trigger_shake(0.09, 0.22, 22.0);
                self.camera_rig.trigger_cinematic_preset(
                    CinematicCameraPreset::KillFinisher,
                    dpos,
                    [dpos[0], -0.35, dpos[2]],
                );
                self.camera_rig
                    .trigger_shockwave(dpos, 0.42, 0.075, 0.030, 0.34);
                self.camera_rig
                    .trigger_chromatic_pulse(5.5, 0.016, dpos, 0.100);
                self.camera_rig
                    .trigger_impact_frame(ImpactFrameStyle::InkPaper, 0.030);
                self.camera_rig.trigger_time_dilation(0.25, 0.22);
                self.active_playback_banner = format!("【{uname}】倒地退场！");
                let mut dead_ov = UnitAnimOverride::new("dead", [0.0, 0.0, 0.0], 1.5, false);
                dead_ov.update_curve();
                self.unit_overrides.insert(*unit, dead_ov);
                self.combat_log.push(format!("【{uname}】倒地退场"));
            }
            BattleEvent::MedicineApplied {
                actor,
                target,
                medicine_id,
                category,
                battle_count,
                turn_count,
                reduction_pct,
                effective_value,
                succeeded,
            } => {
                self.total_medicines_applied += 1;
                let actor_name = self.unit_display_name(*actor);
                let target_name = self.unit_display_name(*target);
                let target_was_dead = self.unit_snapshot(*target).is_some_and(|u| !u.alive);
                let mut use_ov = UnitAnimOverride::new("use_item", [0.0; 3], 0.68, false);
                use_ov.update_curve();
                self.unit_overrides.insert(*actor, use_ov);
                self.mutate_live_unit(*target, |u| {
                    u.medicines_used = *battle_count;
                    u.turn_medicines_taken = *turn_count;
                    match category {
                        MedicineCategory::HealHp => {
                            u.hp = u.hp.saturating_add(*effective_value).min(u.max_hp);
                            if u.hp > 0 {
                                u.alive = true;
                            }
                        }
                        MedicineCategory::RestoreMp => {
                            u.mp = u.mp.saturating_add(*effective_value).min(u.max_mp);
                        }
                        _ => {}
                    }
                });
                if target_was_dead && self.unit_snapshot(*target).is_some_and(|u| u.alive) {
                    let mut rev_ov = UnitAnimOverride::new("revive", [0.0; 3], 0.85, false);
                    rev_ov.update_curve();
                    self.unit_overrides.insert(*target, rev_ov);
                }
                let (pos, _) = self.unit_world_pos(*target);
                self.play_medicine_applied_fx(*target, *category);
                let (_, _, _, med_theme, _) = medicine_category_visuals(*category);
                let mname = self
                    .data
                    .medicines
                    .medicines
                    .iter()
                    .find(|m| m.id == *medicine_id)
                    .map(|m| m.name.clone())
                    .unwrap_or_else(|| medicine_id.clone());
                self.active_playback_banner = format!("【{actor_name}】为【{target_name}】服用【{mname}】");
                let (text, kind) = if *reduction_pct > 0 {
                    (
                        format!(
                            "药抗 -{reduction_pct}%! {mname} {}",
                            if *effective_value > 0 {
                                format!("+{effective_value}")
                            } else if *succeeded {
                                "生效".into()
                            } else {
                                "衰减".into()
                            }
                        ),
                        FloatingTextKind::MedicineResistance,
                    )
                } else {
                    let eff = match category {
                        MedicineCategory::HealHp => format!("回血 +{effective_value}"),
                        MedicineCategory::RestoreMp => format!("回蓝 +{effective_value}"),
                        MedicineCategory::CleanseSeal => "解封成功".into(),
                        MedicineCategory::CleanseDebuff => "净化异常".into(),
                    };
                    (format!("{mname} {eff}"), FloatingTextKind::Heal)
                };
                self.push_floating_text(
                    [pos[0], 1.95, pos[2]],
                    text,
                    kind,
                    0,
                    0,
                    if *reduction_pct > 0 { "crimson" } else { med_theme },
                    1.08,
                );
                if *actor == self.self_unit_ref || actor.side == self.self_unit_ref.side {
                    if let Some(st) = self
                        .medicines
                        .iter_mut()
                        .find(|m| m.medicine_id == *medicine_id)
                    {
                        st.count = st.count.saturating_sub(1);
                    }
                }
                self.combat_log.push(format!(
                    "【{actor_name}】对【{target_name}】服用【{mname}】（本场 {battle_count}/10，本回合第 {turn_count} 药，抗性 -{reduction_pct}%）"
                ));
            }
            BattleEvent::MedicineResisted {
                actor,
                target,
                medicine_id,
                turn_count,
                reduction_pct,
                fully_negated,
            } => {
                self.total_medicine_resisted += 1;
                let mut use_ov = UnitAnimOverride::new("use_item", [0.0; 3], 0.58, false);
                use_ov.update_curve();
                self.unit_overrides.insert(*actor, use_ov);
                let actor_name = self.unit_display_name(*actor);
                let target_name = self.unit_display_name(*target);
                let (pos, _) = self.unit_world_pos(*target);
                self.play_medicine_resisted_fx(*actor, *target);
                let text = if *fully_negated {
                    format!("药物免疫 (-100%)! 本回合第 {turn_count} 药无效")
                } else {
                    format!("药抗 -{reduction_pct}%! 本回合第 {turn_count} 药触发抗性")
                };
                self.active_playback_banner = format!("【{target_name}】触发药抗！");
                self.push_floating_text(
                    [pos[0], 2.10, pos[2]],
                    text.clone(),
                    FloatingTextKind::MedicineResistance,
                    0,
                    0,
                    "crimson",
                    1.18,
                );
                self.combat_log.push(format!(
                    "【{actor_name}】->【{target_name}】[{medicine_id}] {text}"
                ));
            }
            BattleEvent::PetSummoned {
                owner,
                pet_unit,
                pet_name,
                summons_used,
            } => {
                self.total_pets_summoned += 1;
                let mut sum_ov = UnitAnimOverride::new("summon_pet", [0.0; 3], 0.68, false);
                sum_ov.update_curve();
                self.unit_overrides.insert(*owner, sum_ov);
                let owner_name = self.unit_display_name(*owner);
                self.active_playback_banner = format!("【{owner_name}】召唤灵兽【{pet_name}】登阵！");
                // Materialize the summoned pet on the live battlefield immediately!
                if let Some(new_pet) = self
                    .pending_snapshot_after_playback
                    .as_ref()
                    .and_then(|s| s.units.iter().find(|u| u.unit_ref == *pet_unit))
                    .cloned()
                {
                    if let Some(snap) = self.snapshot.as_mut() {
                        if let Some(ex) = snap.units.iter_mut().find(|u| u.unit_ref == *pet_unit) {
                            *ex = new_pet;
                        } else {
                            snap.units.push(new_pet);
                        }
                    }
                }
                let (pos, _) = self.unit_world_pos(*pet_unit);
                self.play_pet_summoned_fx(*pet_unit);
                self.push_sfx("sfx_pet_summon");
                self.push_floating_text(
                    [pos[0], 1.85, pos[2]],
                    format!("召唤【{pet_name}】({summons_used}/5)"),
                    FloatingTextKind::Revive,
                    0,
                    0,
                    "gold",
                    1.05,
                );
                self.combat_log.push(format!(
                    "【{owner_name}】召唤灵兽【{pet_name}】登阵（已召 {summons_used}/5）"
                ));
            }
            BattleEvent::UnitDefended { unit } => {
                self.play_unit_defended_fx(*unit);
            }
            BattleEvent::UnitDodged { actor, target } => {
                self.play_unit_dodged_fx(*actor, *target);
            }
            BattleEvent::UnitRetreated { actor, side } => {
                self.play_unit_retreated_fx(*actor, *side);
            }
            BattleEvent::PetRecalled {
                owner,
                pet_unit,
                pet_name,
            } => {
                self.play_pet_recalled_fx(*owner, *pet_unit, pet_name);
            }
            BattleEvent::CaptureAttempted {
                actor,
                target,
                tool_item_def_id,
                rate_bps,
                success,
                escrowed_until_victory,
                pet_name,
                grade,
            } => {
                self.handle_capture_attempted(
                    *actor,
                    *target,
                    tool_item_def_id.as_deref(),
                    *rate_bps,
                    *success,
                    *escrowed_until_victory,
                    pet_name,
                    *grade,
                );
            }
            BattleEvent::UnitExitedField { unit, reason } => {
                let uname = self.unit_display_name(*unit);
                let (epos, _) = self.unit_world_pos(*unit);
                let (label, c_start, c_end) = match reason {
                    shared_proto::UnitExitReason::LinkedGroupWiped => (
                        "破阵退场",
                        [1.0, 0.84, 0.34],
                        [0.36, 0.96, 0.78],
                    ),
                    shared_proto::UnitExitReason::PhantomCollapsed => (
                        "幻影溃散",
                        [0.72, 0.42, 1.0],
                        [0.36, 0.88, 1.0],
                    ),
                    shared_proto::UnitExitReason::Exorcised => (
                        "镇邪击飞",
                        [1.0, 0.62, 0.24],
                        [1.0, 0.94, 0.56],
                    ),
                    shared_proto::UnitExitReason::Captured => (
                        "收服退场",
                        [0.30, 0.94, 0.74],
                        [1.0, 0.96, 0.72],
                    ),
                    shared_proto::UnitExitReason::Defeated => (
                        "退场",
                        [0.48, 0.88, 1.0],
                        [0.96, 0.98, 1.0],
                    ),
                };
                self.choreographer.spawn_dissipation_burst(epos, false);
                self.particle_pool.emit(crate::vfx_choreo::ParticleEmitParams {
                    origin: [epos[0], 0.36, epos[2]],
                    shape: crate::vfx_choreo::ParticleEmitterShape::HelixRise {
                        radius: 0.44,
                        angular_vel: 6.8,
                        rise_speed: 2.9,
                    },
                    count: 20,
                    density: 1.0,
                    color_start: c_start,
                    color_end: c_end,
                    size: 0.075,
                    lifetime_sec: 0.52,
                    gravity: 0.0,
                    bounce_restitution: 0.0,
                    velocity_stretch: 0.06,
                });
                self.push_floating_text(
                    [epos[0], 1.72, epos[2]],
                    format!("{label}"),
                    FloatingTextKind::Status,
                    0,
                    0,
                    "jade",
                    0.96,
                );
                self.active_playback_banner = format!("「{uname}」{label}");
                self.defending_units.remove(unit);
                self.unit_overrides.remove(unit);
                if let Some(snap) = self.snapshot.as_mut() {
                    snap.units.retain(|u| u.unit_ref != *unit);
                }
            }
            BattleEvent::MechanicTriggered {
                rule_id: _,
                banner,
                affected_units,
            } => {
                self.active_playback_banner = banner.clone();
                for &u in affected_units {
                    let (pos, _) = self.unit_world_pos(u);
                    self.particle_pool.emit(crate::vfx_choreo::ParticleEmitParams {
                        origin: [pos[0], 0.14, pos[2]],
                        shape: crate::vfx_choreo::ParticleEmitterShape::RingBurst {
                            radius: 0.42,
                            speed_min: 0.9,
                            speed_max: 1.9,
                        },
                        count: 14,
                        density: 1.0,
                        color_start: [1.0, 0.84, 0.32],
                        color_end: [0.36, 0.96, 0.80],
                        size: 0.065,
                        lifetime_sec: 0.46,
                        gravity: 0.0,
                        bounce_restitution: 0.0,
                        velocity_stretch: 0.04,
                    });
                }
            }
            BattleEvent::UnitSpawned { unit, reason: _ } => {
                let u_snap = (**unit).clone();
                let uref = u_snap.unit_ref;
                let uname = u_snap.name.clone();
                if let Some(snap) = self.snapshot.as_mut() {
                    if let Some(existing) = snap.units.iter_mut().find(|u| u.unit_ref == uref) {
                        *existing = u_snap;
                    } else {
                        snap.units.push(u_snap);
                    }
                }
                let (pos, _) = self.unit_world_pos(uref);
                self.particle_pool.emit(crate::vfx_choreo::ParticleEmitParams {
                    origin: [pos[0], 0.18, pos[2]],
                    shape: crate::vfx_choreo::ParticleEmitterShape::RingBurst {
                        radius: 0.46,
                        speed_min: 1.0,
                        speed_max: 2.1,
                    },
                    count: 18,
                    density: 1.0,
                    color_start: [1.0, 0.82, 0.28],
                    color_end: [1.0, 0.96, 0.78],
                    size: 0.07,
                    lifetime_sec: 0.48,
                    gravity: 0.0,
                    bounce_restitution: 0.0,
                    velocity_stretch: 0.04,
                });
                self.push_floating_text(
                    [pos[0], 1.75, pos[2]],
                    "降临".into(),
                    FloatingTextKind::Status,
                    0,
                    0,
                    "gold",
                    0.96,
                );
                self.active_playback_banner = format!("「{uname}」阵现战场！");
            }
            BattleEvent::TurnEnded { .. } => {
                self.defending_units.clear();
            }
            BattleEvent::BattleFinished {
                winner,
                total_turns,
            } => {
                self.defending_units.clear();
                self.victory_elapsed_sec = 0.0;
                self.active_playback_banner = if *winner == Some(self.self_unit_ref.side) {
                    format!("🏆 战斗胜利！（共 {total_turns} 回合）")
                } else {
                    format!("战斗结束（共 {total_turns} 回合）")
                };
                if self.settlement.is_none() {
                    self.settlement = Some(BattleSettlementView {
                        battle_id: self.snapshot.as_ref().map(|s| s.battle_id).unwrap_or(0),
                        winner: *winner,
                        self_won: *winner == Some(self.self_unit_ref.side),
                        total_turns: *total_turns,
                        total_damage_events: self.total_damage_events,
                        total_heal_events: self.total_heal_events,
                        total_artifacts_cast: self.total_artifacts_cast,
                        total_pvp_charges_consumed: self.total_pvp_charges_consumed,
                        rewards_summary: Vec::new(),
                    });
                }
                self.combat_log
                    .push(format!("=== 战斗结束（胜方：{winner:?}，共 {total_turns} 回合）==="));
            }
            _ => {}
        }
    }
}
