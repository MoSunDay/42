//! Battle mode 2D HUD overlay projection (units, speed estimates, skills, artifacts, cut-ins).

use game_data::ClassId;
use xianforge_core::core::math3d::Vec3;

use crate::battle_scene::{
    format_status_badge, medicine_resistance_badge, party_effect_visual, ActionPhase,
    FloatingTextKind, PlaybackSpeedPreset,
};
use crate::render_core::Camera25D;

use super::WasmBrowserClient;

impl WasmBrowserClient {
    pub(super) fn build_battle_overlay_json(&self, w: u32, h: u32) -> String {
        let cam = self
            .battle_state
            .camera_rig
            .apply_to_camera(Camera25D::battle_turn_based());
        let mut units_out = Vec::new();
        if let Some(snap) = &self.battle_state.snapshot {
            for u in &snap.units {
                let (mut pos, _) = self.battle_state.unit_world_pos(u.unit_ref);
                if let Some(ov) = self.battle_state.unit_overrides.get(&u.unit_ref) {
                    pos[0] += ov.world_offset[0];
                    pos[1] += ov.world_offset[1];
                    pos[2] += ov.world_offset[2];
                }
                let head_h = if u.is_pet { 1.35 } else { 2.05 };
                let screen = cam
                    .project_to_norm(Vec3::new(pos[0], head_h, pos[2]), w, h)
                    .unwrap_or([0.5, 0.5]);
                let statuses: Vec<_> = u
                    .statuses
                    .iter()
                    .map(|s| {
                        let b = format_status_badge(s);
                        serde_json::json!({
                            "key": b.key,
                            "label": b.short_label,
                            "turns": b.remaining_turns,
                            "negative": b.is_negative,
                        })
                    })
                    .collect();
                let mut speed_est: u32 = if u.unit_ref == self.battle_state.self_unit_ref {
                    self.self_char_cache
                        .as_ref()
                        .map(|c| c.stats.spd)
                        .unwrap_or(320)
                } else if u.is_pet {
                    if u.unit_ref.side == self.battle_state.self_unit_ref.side {
                        self.self_char_cache
                            .as_ref()
                            .and_then(|c| c.pets.iter().find(|p| p.name == u.name))
                            .map(|p| p.stats.spd)
                            .unwrap_or(if u.asset_id.contains("dahaigui") { 110 } else { 360 })
                    } else if u.asset_id.contains("dahaigui") {
                        110
                    } else if u.asset_id.contains("paopao") {
                        365
                    } else {
                        275
                    }
                } else if let Some(cid) = u.class_id {
                    let base_spd = self.game_data.classes.base_stat_constants.spd_per_aptitude
                        * (self.game_data.classes.character_base_aptitude as f32);
                    self.game_data
                        .class(cid)
                        .map(|cs| {
                            let bonus = 1.0 + cs.passive.speed_bonus_pct / 100.0;
                            (base_spd * cs.stat_weights.spd * bonus).round() as u32
                        })
                        .unwrap_or(300)
                } else {
                    290
                };
                if !u.is_pet {
                    let mods = game_core::resolve_party_effect_modifiers(
                        &self.game_data,
                        u.party_effect,
                        false,
                    );
                    speed_est = ((speed_est as f32) * mods.spd_mult).round().max(1.0) as u32;
                }
                for st in &u.statuses {
                    let b = format_status_badge(st);
                    if b.short_label.contains("速") {
                        speed_est = if b.is_negative {
                            (speed_est as f32 * 0.85) as u32
                        } else {
                            (speed_est as f32 * 1.15) as u32
                        };
                    }
                }
                let effect_vis = if u.is_pet {
                    None
                } else {
                    party_effect_visual(u.party_effect)
                };
                let pet_meta = u.pet_meta.as_ref();
                units_out.push(serde_json::json!({
                    "side": u.unit_ref.side,
                    "slot": u.unit_ref.slot,
                    "is_pet": u.is_pet,
                    "class_id": u.class_id,
                    "asset_id": u.asset_id,
                    "name": u.name,
                    "pet_skills": pet_meta.map(|m| m.skills.as_slice()).unwrap_or(&[]),
                    "pet_grade": pet_meta.and_then(|m| m.grade),
                    "pet_rating_score": pet_meta.map(|m| m.rating_score).unwrap_or(0),
                    "pet_burn_active": pet_meta.is_some_and(|m| m.burn_active),
                    "speed_est": speed_est,
                    "formation_pos": u.formation_pos,
                    "party_effect": u.party_effect,
                    "effect_tag": effect_vis.map(|v| v.0),
                    "effect_color": effect_vis.map(|v| v.1),
                    "hp": u.hp,
                    "max_hp": u.max_hp,
                    "mp": u.mp,
                    "max_mp": u.max_mp,
                    "rage": u.rage,
                    "max_rage": u.max_rage,
                    "shield": u.shield,
                    "alive": u.alive,
                    "summons_used": u.summons_used,
                    "medicines_used": u.medicines_used,
                    "turn_medicines_taken": u.turn_medicines_taken,
                    "med_warn": medicine_resistance_badge(u.turn_medicines_taken),
                    "statuses": statuses,
                    "is_self": u.unit_ref == self.battle_state.self_unit_ref,
                    "is_selected": Some(u.unit_ref) == self.battle_state.selected_target,
                    "is_active_actor": Some(u.unit_ref) == self.battle_state.active_command_unit,
                    "u": screen[0],
                    "v": screen[1],
                }));
            }
        }

        let floats_out: Vec<_> = self
            .battle_state
            .floating_texts
            .iter()
            .filter_map(|ft| {
                let [su, sv] = cam.project_to_norm(
                    Vec3::new(ft.world_pos[0], ft.world_pos[1], ft.world_pos[2]),
                    w,
                    h,
                )?;
                let kind = match ft.kind {
                    FloatingTextKind::Damage => "dmg",
                    FloatingTextKind::CritDamage => "crit",
                    FloatingTextKind::MagicCombo => "combo",
                    FloatingTextKind::ShieldBreak => "shield_break",
                    FloatingTextKind::Heal => "heal",
                    FloatingTextKind::Revive => "revive",
                    FloatingTextKind::Status => "status",
                    FloatingTextKind::PvpChargeDelta => "charge",
                    FloatingTextKind::MedicineResistance => "resist",
                };
                let progress = (ft.elapsed_sec / ft.duration_sec.max(0.1)).clamp(0.0, 1.0);
                Some(serde_json::json!({
                    "id": ft.id,
                    "text": ft.text,
                    "kind": kind,
                    "u": su,
                    "v": sv,
                    "progress": progress,
                    "alpha": (1.0 - progress * progress * progress).clamp(0.0, 1.0),
                    "combo_index": ft.combo_index,
                    "shield_absorbed": ft.shield_absorbed,
                    "element_theme": ft.element_theme,
                }))
            })
            .collect();

        let serialize_skill = |s: crate::battle_scene::SkillButtonView| {
            let class_str = match s.class_id {
                ClassId::Lingxu => "lingxu",
                ClassId::Tianjian => "tianjian",
                ClassId::Xuanlei => "xuanlei",
                ClassId::Jishi => "jishi",
            };
            serde_json::json!({
                "id": s.skill_id,
                "name": s.name,
                "class_id": class_str,
                "kind": s.kind,
                "mp_cost": s.mp_cost,
                "max_targets": s.max_targets,
                "base_max_targets": s.base_max_targets,
                "hits": s.hits,
                "power_pct": s.power_pct,
                "speed_factor_pct": s.speed_factor_pct,
                "ignore_def_pct": s.ignore_def_pct,
                "rest_after_use": s.rest_after_use,
                "status_effect": s.status_effect,
                "status_turns": s.status_turns,
                "is_talent_unlocked": s.is_talent_unlocked,
                "talent_bonuses": s.talent_bonuses,
                "vfx_asset_id": s.vfx_asset_id,
                "description": s.description,
                "target_hint": s.target_hint,
                "enabled": s.enabled,
                "disabled_reason": s.disabled_reason,
                "disabled_kind": s.disabled_kind,
            })
        };

        let skills: Vec<_> = self
            .battle_state
            .skill_buttons()
            .into_iter()
            .map(&serialize_skill)
            .collect();
        let artifacts: Vec<_> = self
            .battle_state
            .artifact_dock_buttons()
            .into_iter()
            .map(|a| {
                serde_json::json!({
                    "slot_idx": a.slot_idx,
                    "artifact_id": a.artifact_id,
                    "name": a.name,
                    "grade": a.grade,
                    "rage_cost": a.rage_cost,
                    "charges": a.charges,
                    "max_charges": a.max_charges,
                    "is_pvp_cost": a.is_pvp_cost,
                    "enabled": a.enabled,
                    "disabled_reason": a.disabled_reason,
                })
            })
            .collect();
        let medicines: Vec<_> = self
            .battle_state
            .medicine_buttons(self.battle_state.selected_target)
            .into_iter()
            .map(|m| {
                serde_json::json!({
                    "id": m.medicine_id,
                    "name": m.name,
                    "category": m.category,
                    "grade": m.grade,
                    "count": m.count,
                    "next_resistance_pct": m.next_resistance_pct,
                    "enabled": m.enabled,
                    "disabled_reason": m.disabled_reason,
                })
            })
            .collect();
        let pets: Vec<_> = self
            .battle_state
            .pet_summon_buttons()
            .into_iter()
            .map(|p| {
                serde_json::json!({
                    "loadout_slot": p.loadout_slot,
                    "pet_id": p.pet_id,
                    "archetype_id": p.archetype_id,
                    "name": p.name,
                    "role": p.role,
                    "grade": p.grade,
                    "aptitude": p.aptitude,
                    "hp": p.hp,
                    "patk": p.patk,
                    "matk": p.matk,
                    "spd": p.spd,
                    "skills": p.skills,
                    "burn_active": p.burn_active,
                    "is_active": p.is_active,
                    "enabled": p.enabled,
                    "disabled_reason": p.disabled_reason,
                })
            })
            .collect();

        let controllable_units = self.battle_state.controllable_units();
        let mut unit_skills_map = serde_json::Map::new();
        for &uref in &controllable_units {
            let key = format!("{:?}:{}", uref.side, uref.slot);
            let sks: Vec<_> = self
                .battle_state
                .skill_buttons_for_unit(uref)
                .into_iter()
                .map(&serialize_skill)
                .collect();
            unit_skills_map.insert(key, serde_json::Value::Array(sks));
        }

        let active_pet_info = self
            .battle_state
            .active_command_unit
            .and_then(|ur| self.battle_state.unit_snapshot(ur))
            .and_then(|u| self.battle_state.resolve_pet_archetype(u))
            .map(|arch| {
                serde_json::json!({
                    "id": arch.id,
                    "name": arch.name,
                    "role": arch.role,
                    "traits": arch.traits,
                    "lore": arch.lore,
                })
            });

        let active_actor_class = self
            .battle_state
            .active_command_unit
            .and_then(|ur| self.battle_state.unit_snapshot(ur))
            .and_then(|u| u.class_id)
            .unwrap_or(self.battle_state.self_class);
        let active_passive = self.game_data.class(active_actor_class).map(|cls| {
            let class_str = match active_actor_class {
                ClassId::Lingxu => "lingxu",
                ClassId::Tianjian => "tianjian",
                ClassId::Xuanlei => "xuanlei",
                ClassId::Jishi => "jishi",
            };
            serde_json::json!({
                "id": cls.passive.id,
                "name": cls.passive.name,
                "description": cls.passive.description,
                "class_id": class_str,
                "class_name": cls.name,
                "role_label": cls.role_label,
            })
        });

        let snap = self.battle_state.snapshot.as_ref();
        let log_len = self.battle_state.combat_log.len();
        let recent_logs: Vec<_> = self.battle_state.combat_log
            [log_len.saturating_sub(14)..]
            .to_vec();
        let settlement = if !self.battle_state.is_playing_events() && !self.battle_state.replay_state.active {
            self.battle_state.settlement.as_ref().map(|st| {
                serde_json::json!({
                    "battle_id": st.battle_id,
                    "self_won": st.self_won,
                    "winner": st.winner,
                    "total_turns": st.total_turns,
                    "total_damage_events": st.total_damage_events,
                    "total_heal_events": st.total_heal_events,
                    "total_artifacts_cast": st.total_artifacts_cast,
                    "total_pvp_charges_consumed": st.total_pvp_charges_consumed,
                    "rewards_summary": st.rewards_summary,
                })
            })
        } else {
            None
        };

        let pre_aim = self.battle_state.resolve_pre_aim_preview().map(|p| {
            serde_json::json!({
                "skill_id": p.skill_id,
                "theme": p.theme.as_str(),
                "max_targets": p.max_targets,
                "primary": p.primary_target,
                "secondaries": p.secondary_targets,
            })
        });
        let active_cutin = self.battle_state.active_cutin.as_ref().map(|c| {
            serde_json::json!({
                "seq_id": c.seq_id,
                "title": c.title,
                "actor_name": c.actor_name,
                "subtitle": c.subtitle,
                "school": c.school,
                "icon_id": c.icon_id,
                "is_artifact": c.is_artifact,
                "hero_asset_id": c.hero_asset_id,
                "grade": c.grade,
                "is_major": c.is_major,
                "progress": (c.elapsed_sec / c.duration_sec.max(0.05)).clamp(0.0, 1.0),
            })
        });

        let active_callout = self.battle_state.active_callout.as_ref().and_then(|cb| {
            let (mut pos, _) = self.battle_state.unit_world_pos(cb.actor);
            if let Some(ov) = self.battle_state.unit_overrides.get(&cb.actor) {
                pos[0] += ov.world_offset[0];
                pos[1] += ov.world_offset[1];
                pos[2] += ov.world_offset[2];
            }
            let head_h = if cb.actor.slot >= 5 { 1.72 } else { 2.48 };
            let [cu, cv] = cam.project_to_norm(Vec3::new(pos[0], head_h, pos[2]), w, h)?;
            Some(serde_json::json!({
                "seq_id": cb.seq_id,
                "side": cb.actor.side,
                "slot": cb.actor.slot,
                "label": cb.label,
                "category": cb.category,
                "u": cu,
                "v": cv,
                "progress": (cb.elapsed_sec / cb.duration_sec.max(0.05)).clamp(0.0, 1.0),
            }))
        });
        let (acting_unit_ref, action_phase_opt, (act_cur, act_total), eff_speed) =
            self.battle_state.active_playback_telemetry();
        let action_phase_str = action_phase_opt.map(|p| match p {
            ActionPhase::Windup => "windup",
            ActionPhase::Approach => "approach",
            ActionPhase::ImpactBeats => "impact",
            ActionPhase::ReactionSubBeats => "reaction",
            ActionPhase::Recovery => "recovery",
            ActionPhase::InterActionBeat => "breath",
        });
        let speed_preset_str = match self.battle_state.playback_speed {
            PlaybackSpeedPreset::Classic1x => "1.0x",
            PlaybackSpeedPreset::Brisk135x => "1.35x",
            PlaybackSpeedPreset::Swift175x => "1.75x",
        };
        let acted_unit_keys: Vec<String> = self
            .battle_state
            .acted_units_this_turn
            .iter()
            .map(|r| format!("{:?}:{}", r.side, r.slot))
            .collect();

        let ts = &self.battle_state.tactical_stats;
        let battle_stats = serde_json::json!({
            "ally": {
                "damage": ts.ally.damage_dealt,
                "heal": ts.ally.heal_done,
                "seals_attempted": ts.ally.seals_attempted,
                "seals_landed": ts.ally.seals_landed,
                "artifacts": ts.ally.artifacts_cast,
                "med_resisted": ts.ally.med_resisted,
            },
            "enemy": {
                "damage": ts.enemy.damage_dealt,
                "heal": ts.enemy.heal_done,
                "seals_attempted": ts.enemy.seals_attempted,
                "seals_landed": ts.enemy.seals_landed,
                "artifacts": ts.enemy.artifacts_cast,
                "med_resisted": ts.enemy.med_resisted,
            },
        });
        let (rep_turn_idx, rep_total_turns, rep_act_cur, rep_act_tot) =
            self.battle_state.replay_telemetry_summary();
        let replay_turns_json: Vec<_> = self
            .battle_state
            .replay_archive
            .as_ref()
            .map(|arch| {
                arch.turns
                    .iter()
                    .map(|t| {
                        serde_json::json!({
                            "turn": t.turn,
                            "ally_win_prob_pct": t.ally_win_prob_pct,
                            "delta_v_pct": t.delta_v_pct,
                            "turning_point_note": t.turning_point_note,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let replay_json = serde_json::json!({
            "available": rep_total_turns > 0,
            "active": self.battle_state.replay_state.active,
            "paused": self.battle_state.replay_state.paused,
            "speed": self.battle_state.replay_state.speed_mult,
            "current_turn_idx": rep_turn_idx,
            "total_turns": rep_total_turns,
            "current_action": rep_act_cur,
            "total_actions": rep_act_tot,
            "completed": self.battle_state.replay_state.completed_turn_end,
            "turns": replay_turns_json,
        });

        serde_json::json!({
            "mode": "battle",
            "battle_id": snap.map(|s| s.battle_id).unwrap_or(0),
            "turn": snap.map(|s| s.turn).unwrap_or(1),
            "turn_deadline_secs": snap.map(|s| s.turn_deadline_secs).unwrap_or(99),
            "is_pvp": self.battle_state.is_pvp_battle(),
            "playing_events": self.battle_state.is_playing_events(),
            "active_playback_banner": self.battle_state.active_playback_banner,
            "active_callout": active_callout,
            "acting_unit_ref": acting_unit_ref,
            "acted_unit_keys": acted_unit_keys,
            "action_phase": action_phase_str,
            "action_progress": { "current": act_cur, "total": act_total },
            "playback_speed": {
                "preset": speed_preset_str,
                "effective": eff_speed,
                "pvp_locked": self.battle_state.is_pvp_battle(),
            },
            "active_cutin": active_cutin,
            "pre_aim": pre_aim,
            "submitted": self.battle_state.submitted_turn == snap.map(|s| s.turn),
            "countdown": self.battle_state.turn_countdown_secs.ceil() as u32,
            "self_unit_ref": self.battle_state.self_unit_ref,
            "active_command_unit": self.battle_state.active_command_unit,
            "controllable_units": controllable_units,
            "selected_target": self.battle_state.selected_target,
            "units": units_out,
            "floating_texts": floats_out,
            "skills": skills,
            "unit_skills": unit_skills_map,
            "active_passive": active_passive,
            "active_pet_info": active_pet_info,
            "artifacts": artifacts,
            "medicines": medicines,
            "pets": pets,
            "combat_log": recent_logs,
            "battle_stats": battle_stats,
            "replay": replay_json,
            "settlement": settlement,
        })
        .to_string()
    }
}
