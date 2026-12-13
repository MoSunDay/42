//! Frame-locked bridge translating `BattleActionDirector` cues into 3D unit motion,
//! protector forward-guards, multi-strike lunges, counter slashes, VFX, camera hitstop & HP updates.

use shared_proto::BattleEvent;

use super::choreo_compiler::{ActionSequenceKind, ReactionKind};
use super::director::{director_active_sequence, ActionPhase, DirectorCue};
use super::director_callout::resolve_sequence_callout;
use super::director_vfx_sync::resolve_melee_attack_clip;
use super::{
    ActiveCalloutBubble, AnimMotionCurve, BattleClientState,
    FloatingTextKind, UnitAnimOverride,
};

impl BattleClientState {
    pub(super) fn apply_director_cue(&mut self, cue: DirectorCue) {
        match cue {
            DirectorCue::SequenceStarted {
                kind,
                actor,
                total_duration_sec,
                preamble_events,
                ..
            } => {
                self.active_dash = None;
                self.active_protector_step = None;
                self.active_cast_visual = None;
                for ev in &preamble_events {
                    self.dispatch_event_visuals(ev);
                }
                if let Some((cb_actor, label, category, dur)) =
                    resolve_sequence_callout(&kind, total_duration_sec, &self.data)
                {
                    let seq_id = self.next_callout_seq;
                    self.next_callout_seq = self.next_callout_seq.wrapping_add(1).max(1);
                    self.active_callout = Some(ActiveCalloutBubble {
                        seq_id,
                        actor: cb_actor,
                        label,
                        category,
                        elapsed_sec: 0.0,
                        duration_sec: dur.clamp(0.85, 1.65),
                    });
                }
                match &kind {
                    ActionSequenceKind::MeleeSingle {
                        actor: a,
                        target: t,
                        is_basic_attack: true,
                        ..
                    }
                    | ActionSequenceKind::MeleeMultiHit {
                        actor: a,
                        target: t,
                        skill_id: None,
                        ..
                    } => {
                        let an = self.unit_display_name(*a);
                        let tn = self.unit_display_name(*t);
                        self.active_playback_banner = format!("【{an}】攻击【{tn}】");
                    }
                    ActionSequenceKind::SummonOrMedicine {
                        actor: a,
                        is_summon,
                        item_id,
                    } => {
                        let an = self.unit_display_name(*a);
                        if *is_summon {
                            self.active_playback_banner = format!("【{an}】掐诀召唤【{item_id}】");
                        } else {
                            let mname = self
                                .data
                                .medicine(item_id)
                                .map(|m| m.name.as_str())
                                .unwrap_or(item_id.as_str());
                            self.active_playback_banner = format!("【{an}】准备施药【{mname}】");
                        }
                        let item_clip = if *is_summon { "summon_pet" } else { "use_item" };
                        self.unit_overrides.insert(
                            *a,
                            UnitAnimOverride::phased(
                                item_clip,
                                [0.0; 3],
                                if *is_summon { 0.62 } else { 0.56 },
                                AnimMotionCurve::InPlace,
                            ),
                        );
                    }
                    _ => {
                        let _ = actor;
                    }
                }
            }
            DirectorCue::PhaseEntered {
                phase,
                phase_duration_sec,
                ..
            } => {
                self.handle_director_phase_entry(phase, phase_duration_sec);
            }
            DirectorCue::MagicComboCallout { actor, .. } => {
                if let Some(a) = actor {
                    let an = self.unit_display_name(a);
                    let (pos, _) = self.unit_world_pos(a);
                    self.active_playback_banner = format!("【{an}】触发「法术连击」！");
                    self.spawn_vfx("vfx_passive_xuanlei", [pos[0], 0.45, pos[2]], 0.60, 1.22);
                    self.push_sfx("sfx_charge_focus");
                    self.camera_rig.trigger_zoom_punch(0.045, pos, 0.32, 0.20);
                    self.push_floating_text(
                        [pos[0], 1.98, pos[2]],
                        "✦ 法术连击!".into(),
                        FloatingTextKind::MagicCombo,
                        0,
                        0,
                        "thunder",
                        1.05,
                    );
                }
                // Spawn Phase-2 Travel VFX for Wave 2 (`wave_index > 0`) synced to the 0.30s combo lead-in!
                self.spawn_cast_wave2_travel();
            }
            DirectorCue::MeleeSwingStarted {
                actor,
                strike_index,
                swing_duration_sec,
                ..
            } => {
                // Start the melee attack clip at Frame 0 (`elapsed_sec = 0.0`) so it reaches exact
                // `HitFrame` (+0.250s) right when `ImpactBeatTriggered` fires!
                let dash_target = self.active_dash.or_else(|| actor.map(|a| (a, [0.0; 3])));
                if let Some((a, dash)) = dash_target {
                    let (sid, is_multi) = self.active_melee_clip_context();
                    let clip = resolve_melee_attack_clip(sid.as_deref(), strike_index, is_multi);
                    let dur = swing_duration_sec.max(if strike_index >= 2 { 0.48 } else { 0.38 });
                    self.unit_overrides.insert(a, UnitAnimOverride::phased(clip, dash, dur, AnimMotionCurve::HoldStrikeLunge));
                    let weapon_family = self
                        .unit_snapshot(a)
                        .map(|u| match u.class_id {
                            Some(game_data::ClassId::Tianjian) => "sword",
                            Some(game_data::ClassId::Xuanlei) => "spear",
                            Some(game_data::ClassId::Lingxu) => "fan",
                            Some(game_data::ClassId::Jishi) => "orb",
                            None if u.asset_id.contains("golem") || u.asset_id.contains("axe") => "hammer",
                            None => "sword",
                        })
                        .unwrap_or("sword");
                    self.push_sfx(xianforge_core::audio::resolve_weapon_swing_sfx(weapon_family));
                }
            }
            DirectorCue::ImpactBeatTriggered {
                beat_index,
                beat,
                inline_reactions,
                ..
            } => {
                self.active_beat_strike_index = beat.strike_index;
                self.active_beat_is_multi_hit = self
                    .director
                    .as_ref()
                    .and_then(director_active_sequence)
                    .is_some_and(|s| {
                        matches!(s.sequence.kind, ActionSequenceKind::MeleeMultiHit { .. })
                            || s.sequence.impact_beats.iter().any(|b| b.strike_index > 0)
                    });
                let (tpos, _) = self.unit_world_pos(beat.target);
                // On melee strike contact (already at Frame 3 via `MeleeSwingStarted`), DO NOT reset
                // `elapsed_sec` back to 0! Only fallback-insert if override is missing (e.g. skipped swing).
                if let Some((actor, dash)) = self.active_dash {
                    let already_swinging = self
                        .unit_overrides
                        .get(&actor)
                        .is_some_and(|ov| ov.anim_name.starts_with("attack") || ov.anim_name == "counter_attack");
                    if !already_swinging {
                        let (sid, is_multi) = self.active_melee_clip_context();
                        let clip = resolve_melee_attack_clip(sid.as_deref(), beat.strike_index, is_multi);
                        let lunge_dur = if beat.strike_index >= 2 { 0.48 } else { 0.38 };
                        self.unit_overrides.insert(actor, UnitAnimOverride::phased(clip, dash, lunge_dur, AnimMotionCurve::HoldStrikeLunge));
                    }
                    if beat.strike_index >= 2 {
                        self.camera_rig.trigger_zoom_punch(0.055, tpos, 0.36, 0.24);
                    }
                    // For standalone basic attacks (no SkillCast VFX), spawn crisp single-blade slash (NOT vfx_triple_slash!)
                    let is_basic = self
                        .director
                        .as_ref()
                        .and_then(director_active_sequence)
                        .is_some_and(|s| {
                            matches!(
                                s.sequence.kind,
                                ActionSequenceKind::MeleeSingle { is_basic_attack: true, .. }
                                    | ActionSequenceKind::MeleeMultiHit { skill_id: None, .. }
                            )
                        });
                    if is_basic {
                        self.spawn_basic_attack_contact(actor, tpos);
                    }
                }

                // Phase 3 (`Impact`): spawn VFX + impact SFX on the EXACT same frame as damage/status/heal!
                self.spawn_cast_impact_beat(tpos, beat.strike_index, beat_index);

                // Inline reactions (ProtectorShare, ShieldOrResource, StatusChange) fire in lockstep
                for react in &inline_reactions {
                    for ev in &react.events {
                        self.dispatch_event_visuals(ev);
                    }
                }
                for ev in &beat.primary_events {
                    self.dispatch_event_visuals(ev);
                }
            }
            DirectorCue::ReactionSubBeatTriggered { reaction, .. } => {
                if reaction.kind == ReactionKind::BlessedRevive
                    && self.handle_blessed_revive_reaction(&reaction)
                {
                    return;
                }
                if reaction.kind == ReactionKind::ThornsOrCounter {
                    if let Some(BattleEvent::DamageDealt {
                        actor: retal_actor,
                        target: orig_actor,
                        ..
                    }) = reaction.events.first()
                    {
                        let half_dash = self.compute_counter_step_offset(*retal_actor, *orig_actor);
                        self.unit_overrides.insert(
                            *retal_actor,
                            UnitAnimOverride::phased(
                                "counter_attack",
                                half_dash,
                                0.44,
                                AnimMotionCurve::InPlace,
                            ),
                        );
                        let (rpos, _) = self.unit_world_pos(*retal_actor);
                        self.push_sfx("sfx_parry_counter");
                        if self.unit_has_pet_skill_prefix(*retal_actor, "p_thorns") {
                            self.trigger_pet_passive_micro_fx(*retal_actor, "p_thorns");
                        } else if self.unit_has_pet_skill_prefix(*retal_actor, "p_riposte") {
                            self.trigger_pet_passive_micro_fx(*retal_actor, "p_riposte");
                        }
                        self.push_floating_text(
                            [rpos[0], 1.95, rpos[2]],
                            "反击!".into(),
                            FloatingTextKind::Status,
                            0,
                            0,
                            "gold",
                            0.85,
                        );
                    }
                }
                for ev in &reaction.events {
                    self.dispatch_event_visuals(ev);
                }
            }
            DirectorCue::SequenceTrailing {
                trailing_events, ..
            } => {
                for ev in &trailing_events {
                    self.dispatch_event_visuals(ev);
                }
            }
            DirectorCue::SequenceCompleted { seq_index } => {
                if let Some(actor) = self
                    .director
                    .as_ref()
                    .and_then(|d| d.sequences.iter().find(|s| s.sequence.seq_index == seq_index))
                    .and_then(|s| s.sequence.actor)
                {
                    if !self.acted_units_this_turn.contains(&actor) {
                        self.acted_units_this_turn.push(actor);
                    }
                }
                self.active_dash = None;
                self.active_protector_step = None;
                self.active_cast_visual = None;
            }
            DirectorCue::TurnPlaybackFinished => {
                self.finish_turn_playback_and_commit_snapshot();
            }
        }
    }

    fn handle_director_phase_entry(&mut self, phase: ActionPhase, phase_duration_sec: f32) {
        let active_info = self.director.as_ref().and_then(director_active_sequence).map(|s| {
            let prot_pair = s
                .sequence
                .impact_beats
                .iter()
                .find_map(|b| b.protector.map(|p| (p, b.target)));
            let first_beat_ev = s
                .sequence
                .impact_beats
                .first()
                .and_then(|b| b.primary_events.first())
                .cloned();
            (
                s.sequence.kind.clone(),
                prot_pair,
                s.profile.impact_window_sec,
                first_beat_ev,
            )
        });
        let Some((kind, prot_pair, impact_window_sec, first_beat_ev)) = active_info else {
            return;
        };

        match phase {
            ActionPhase::Approach => {
                let melee_pair = match &kind {
                    ActionSequenceKind::MeleeSingle { actor, target, .. }
                    | ActionSequenceKind::MeleeMultiHit { actor, target, .. } => {
                        Some((*actor, *target))
                    }
                    _ => None,
                };
                if let Some((actor, target)) = melee_pair {
                    let dash = self.compute_melee_dash_offset(actor, target);
                    self.active_dash = Some((actor, dash));
                    self.unit_overrides.insert(
                        actor,
                        UnitAnimOverride::phased(
                            "dash",
                            dash,
                            phase_duration_sec.max(0.12),
                            AnimMotionCurve::ApproachGlide,
                        ),
                    );
                    self.unit_squash.trigger_dash_stretch(self.camera_rig.preset, actor);
                }
                // Protector steps forward in front of guarded ally simultaneously during Approach with golden tether!
                if let Some((prot_ref, guarded_target)) = prot_pair {
                    let prot_off = self.compute_protector_step_offset(prot_ref, guarded_target);
                    self.active_protector_step = Some((prot_ref, prot_off));
                    self.unit_overrides.insert(
                        prot_ref,
                        UnitAnimOverride::phased(
                            "guard",
                            prot_off,
                            phase_duration_sec.max(0.16),
                            AnimMotionCurve::ApproachGlide,
                        ),
                    );
                    self.spawn_protector_tether_fx(prot_ref, guarded_target, phase_duration_sec.max(0.28));
                    let (tpos, _) = self.unit_world_pos(guarded_target);
                    self.spawn_vfx("vfx_buff_shield", [tpos[0], 0.45, tpos[2]], 0.60, 1.12);
                }
                // Summon star-array anticipation & color-coded parabolic medicine throwing orbs!
                if let ActionSequenceKind::SummonOrMedicine { is_summon, .. } = &kind {
                    match first_beat_ev {
                        Some(BattleEvent::PetSummoned { pet_unit, .. }) if *is_summon => {
                            self.spawn_summon_anticipation_array(pet_unit, phase_duration_sec);
                        }
                        Some(BattleEvent::MedicineApplied {
                            actor,
                            target,
                            category,
                            ..
                        }) => {
                            self.spawn_medicine_throw_orb(actor, target, category, phase_duration_sec);
                        }
                        Some(BattleEvent::MedicineResisted {
                            actor,
                            target,
                            medicine_id,
                            ..
                        }) => {
                            let cat = self
                                .data
                                .medicine(&medicine_id)
                                .map(|m| m.category)
                                .unwrap_or(game_data::MedicineCategory::HealHp);
                            self.spawn_medicine_throw_orb(actor, target, cat, phase_duration_sec);
                        }
                        _ => {}
                    }
                }
                // Phase 2 (`Travel`): for ranged spells/seals/AOE/artifacts, launch Wave 0 travel VFX
                if melee_pair.is_none() {
                    self.spawn_cast_wave0_travel(phase_duration_sec);
                }
            }
            ActionPhase::ImpactBeats => {
                // Melee attack clip is launched by `MeleeSwingStarted`; emit crisp landing dust on vault touchdown!
                if let Some((actor, dash)) = self.active_dash {
                    self.spawn_melee_landing_dust(actor, dash);
                }
                if let Some((prot_ref, prot_off)) = self.active_protector_step {
                    self.unit_overrides.insert(
                        prot_ref,
                        UnitAnimOverride::phased(
                            "guard",
                            prot_off,
                            impact_window_sec.max(0.32),
                            AnimMotionCurve::InPlace,
                        ),
                    );
                }
            }
            ActionPhase::ReactionSubBeats => {
                if let Some((actor, dash)) = self.active_dash {
                    self.unit_overrides.insert(
                        actor,
                        UnitAnimOverride::phased(
                            "attack",
                            dash,
                            phase_duration_sec.max(0.18),
                            AnimMotionCurve::InPlace,
                        ),
                    );
                }
            }
            ActionPhase::Recovery => {
                if let Some((actor, dash)) = self.active_dash.take() {
                    self.unit_overrides.insert(
                        actor,
                        UnitAnimOverride::phased(
                            "walk",
                            dash,
                            phase_duration_sec.max(0.14),
                            AnimMotionCurve::ReturnGlide,
                        ),
                    );
                }
                if let Some((prot_ref, prot_off)) = self.active_protector_step.take() {
                    self.unit_overrides.insert(
                        prot_ref,
                        UnitAnimOverride::phased(
                            "walk",
                            prot_off,
                            phase_duration_sec.max(0.14),
                            AnimMotionCurve::ReturnGlide,
                        ),
                    );
                }
                // Phase 4 (`Afterglow`): ground residue decals spawn smoothly during Recovery!
                self.spawn_cast_afterglow();
            }
            ActionPhase::InterActionBeat | ActionPhase::Windup => {}
        }
    }
}
