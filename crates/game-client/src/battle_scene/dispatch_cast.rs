//! Top-level `BattleEvent` visual dispatcher + TurnStarted / SkillCast / ArtifactCast choreography.

use game_data::{Grade, SkillKind};
use shared_proto::{BattleEvent, BattleSide};

use crate::vfx_choreo::{recipe_for_artifact, recipe_for_skill, ActiveArtifactManifestation};

use super::director::director_active_sequence;
use super::director_vfx_sync::resolve_cast_anim_clip;
use super::draws::artifact_to_vfx;
use super::{
    ActiveCastVisualContext, AnimMotionCurve, BattleClientState, FloatingTextKind,
    UnitAnimOverride,
};

impl BattleClientState {
    pub(super) fn dispatch_event_visuals(&mut self, ev: &BattleEvent) {
        match ev {
            BattleEvent::TurnStarted { turn } => {
                self.active_playback_banner = format!("第 {turn} 回合 · 招式结算开始");
                self.combat_log.push(format!("--- 第 {turn} 回合结算 ---"));
            }
            BattleEvent::SkillCast {
                actor,
                skill_id,
                mp_spent,
            } => {
                let actor_name = self.unit_display_name(*actor);
                let (sname, vfx_id, skill_kind, is_melee, _) =
                    if let Some(sk) = self.data.skill(skill_id) {
                        (
                            sk.name.clone(),
                            sk.vfx_asset_id.clone(),
                            sk.kind,
                            matches!(sk.kind, game_data::SkillKind::PhysicalAttack),
                            matches!(
                                sk.kind,
                                game_data::SkillKind::PhysicalAttack
                                    | game_data::SkillKind::MagicAttack
                                    | game_data::SkillKind::Seal
                                    | game_data::SkillKind::Debuff
                            ),
                        )
                    } else if let Some(v2) = self.data.pet_skills.find_skill(skill_id) {
                        let kind = v2
                            .active
                            .map(|a| a.kind)
                            .unwrap_or(game_data::SkillKind::MagicAttack);
                        (
                            v2.name.to_string(),
                            v2.vfx_asset_id.to_string(),
                            kind,
                            matches!(kind, game_data::SkillKind::PhysicalAttack),
                            matches!(
                                kind,
                                game_data::SkillKind::PhysicalAttack
                                    | game_data::SkillKind::MagicAttack
                                    | game_data::SkillKind::Seal
                                    | game_data::SkillKind::Debuff
                            ),
                        )
                    } else if let Some(ps) = self.data.pet_skill(skill_id) {
                        (
                            ps.name.clone(),
                            ps.vfx_asset_id.clone(),
                            ps.kind,
                            matches!(ps.kind, game_data::SkillKind::PhysicalAttack),
                            matches!(
                                ps.kind,
                                game_data::SkillKind::PhysicalAttack
                                    | game_data::SkillKind::MagicAttack
                                    | game_data::SkillKind::Seal
                                    | game_data::SkillKind::Debuff
                            ),
                        )
                    } else {
                        (
                            skill_id.clone(),
                            "vfx_lightning_strike".to_string(),
                            game_data::SkillKind::MagicAttack,
                            false,
                            true,
                        )
                    };
                self.mutate_live_unit(*actor, |u| {
                    u.mp = u.mp.saturating_sub(*mp_spent);
                });
                self.active_playback_banner = format!("【{actor_name}】施展【{sname}】");
                self.combat_log
                    .push(format!("【{actor_name}】释放技能【{sname}】（-{mp_spent} MP）"));
                let (pos, _) = self.unit_world_pos(*actor);
                let upcoming_targets = self.peek_upcoming_targets_for_actor(*actor);
                let windup_sec = self
                    .director
                    .as_ref()
                    .and_then(director_active_sequence)
                    .map(|s| s.profile.windup_sec)
                    .unwrap_or(0.50);
                // Phase-locked Windup: melee gathers in place (Approach phase handles the dash!),
                // while spells/seals step slightly forward in a casting stance across Windup+Approach.
                let (cast_anim, cast_step, cast_dur) = if matches!(skill_kind, SkillKind::ChargeUp) {
                    ("charge_iaido", [0.0, 0.0, 0.0], (windup_sec + 0.34).max(0.58))
                } else if matches!(skill_kind, SkillKind::CounterStance) {
                    ("guard", [0.0, 0.0, 0.0], (windup_sec + 0.30).max(0.54))
                } else if is_melee && upcoming_targets.len() > 1 {
                    let fwd = match actor.side {
                        BattleSide::TeamA => [-0.42, 0.0, -0.32],
                        BattleSide::TeamB => [0.42, 0.0, 0.32],
                    };
                    ("attack_aoe", fwd, (windup_sec + 0.45).max(0.66))
                } else if is_melee {
                    ("cast", [0.0, 0.0, 0.0], windup_sec.max(0.24))
                } else {
                    let fwd = match actor.side {
                        BattleSide::TeamA => [-0.36, 0.0, -0.26],
                        BattleSide::TeamB => [0.36, 0.0, 0.26],
                    };
                    (resolve_cast_anim_clip(skill_kind, false), fwd, (windup_sec + 0.42).max(0.65))
                };
                self.unit_overrides.insert(
                    *actor,
                    UnitAnimOverride::phased(cast_anim, cast_step, cast_dur, AnimMotionCurve::InPlace),
                );
                let target_positions: Vec<[f32; 3]> = if !upcoming_targets.is_empty() {
                    upcoming_targets
                        .iter()
                        .map(|t| self.unit_world_pos(*t).0)
                        .collect()
                } else {
                    // Offensive and supportive casts both snap the marker to the actor position.
                    vec![pos]
                };
                // Ultimate / signature skills get subtle focus zoom-punch + spotlight vignette + major Cut-in!
                let is_signature_ult = skill_id.starts_with("sp_")
                    || matches!(
                        skill_id.as_str(),
                        "lingxu_fengshen_seal"
                            | "lingxu_suomai_seal"
                            | "tianjian_triple_slash"
                            | "tianjian_frost_blades"
                            | "xuanlei_sky_thunder"
                            | "xuanlei_chiyang_lotus"
                            | "jishi_spring_rain"
                            | "jishi_revive_dew"
                            | "jishi_phys_ward"
                            | "jishi_lotus_wrath"
                    );
                let school_str = if skill_id.starts_with("lingxu") {
                    "lingxu"
                } else if skill_id.starts_with("tianjian") {
                    "tianjian"
                } else if skill_id.starts_with("xuanlei") {
                    "xuanlei"
                } else {
                    "jishi"
                };
                let hero_asset = self
                    .unit_snapshot(*actor)
                    .map(|u| u.asset_id.clone())
                    .unwrap_or_else(|| "hero_jianxiake".to_string());
                let kind_sub = match skill_kind {
                    SkillKind::Seal => "玄篆封印",
                    SkillKind::PhysicalAttack => "绝锋剑意",
                    SkillKind::MagicAttack => "九霄神雷",
                    SkillKind::Heal => "济世甘霖",
                    SkillKind::Revive => "回春复生",
                    SkillKind::Buff => "护道秘印",
                    SkillKind::Debuff => "蚀骨破阵",
                    SkillKind::Cleanse => "澄心净世",
                    SkillKind::ChargeUp => "聚气蓄势",
                    SkillKind::CounterStance => "剑心防反",
                };
                self.trigger_cutin(
                    sname.clone(),
                    actor_name.clone(),
                    format!("{actor_name} · {kind_sub}"),
                    school_str,
                    skill_id.clone(),
                    false,
                    hero_asset,
                    None,
                    is_signature_ult,
                );
                if is_signature_ult {
                    let focus = target_positions.first().copied().unwrap_or(pos);
                    self.camera_rig.trigger_zoom_punch(0.055, focus, 0.48, 0.28);
                }
                let actor_weapon_family = self
                    .unit_snapshot(*actor)
                    .and_then(|u| u.class_id)
                    .map(|cid| match cid {
                        game_data::ClassId::Tianjian => "sword",
                        game_data::ClassId::Xuanlei => "spear",
                        game_data::ClassId::Lingxu => "fan",
                        game_data::ClassId::Jishi => "orb",
                    });
                let is_melee_skill = matches!(skill_kind, game_data::SkillKind::PhysicalAttack);
                let audio_plan = xianforge_core::audio::resolve_three_beat_audio(
                    &vfx_id,
                    actor_weapon_family,
                    false,
                    None,
                    is_melee_skill,
                );
                let main_sfx = audio_plan.impact_sfx.to_string();
                let recipe = recipe_for_skill(skill_id, &vfx_id, skill_kind);
                let has_director_beats = self
                    .director
                    .as_ref()
                    .and_then(director_active_sequence)
                    .is_some_and(|s| !s.sequence.impact_beats.is_empty());

                // Phase 1 (`Windup`) ONLY at t=0; Phases 2-4 are strictly driven by Director cues!
                self.choreographer.spawn_phase_anticipation(
                    &recipe,
                    &vfx_id,
                    pos,
                    windup_sec,
                    &self.catalog,
                );
                if !has_director_beats {
                    // Self-only stance/charge-up without separate impact beats resolves directly on self.
                    self.choreographer.spawn_ritual_impact(skill_id, pos, 0);
                    self.choreographer.spawn_phase_impact_beat(
                        &recipe,
                        &vfx_id,
                        pos,
                        pos,
                        0,
                        0,
                        &self.catalog,
                    );
                }
                self.active_cast_visual = Some(ActiveCastVisualContext {
                    actor: *actor,
                    caster_pos: pos,
                    id: skill_id.clone(),
                    vfx_asset_id: vfx_id.clone(),
                    is_artifact: false,
                    is_major_artifact: false,
                    skill_kind,
                    main_sfx: main_sfx.clone(),
                    tail_sfx: audio_plan.tail_sfx.map(str::to_string),
                    target_units: upcoming_targets,
                    travel_wave0_spawned: false,
                    afterglow_emitted: false,
                    major_art_impact_fired: false,
                });
                if self.catalog.has_visual(&vfx_id) {
                    self.vfx_history.push(vfx_id.clone());
                }
                // 3-beat SFX: Windup plays `windup_sfx` (charge/weapon whoosh); Impact plays `impact_sfx` at `HitFrame`!
                if matches!(skill_kind, game_data::SkillKind::ChargeUp) || has_director_beats {
                    self.push_sfx(audio_plan.windup_sfx);
                } else {
                    self.push_sfx(&main_sfx);
                }
            }
            BattleEvent::ArtifactCast {
                actor,
                artifact_id,
                rage_spent,
                pvp_charge_consumed,
                remaining_charges,
            } => {
                self.total_artifacts_cast += 1;
                let actor_name = self.unit_display_name(*actor);
                let aname = self
                    .data
                    .artifact(artifact_id)
                    .map(|a| a.name.clone())
                    .unwrap_or_else(|| artifact_id.clone());
                self.mutate_live_unit(*actor, |u| {
                    u.rage = u.rage.saturating_sub(*rage_spent);
                });
                self.active_playback_banner = format!("【{actor_name}】祭出法器【{aname}】");
                let (pos, _) = self.unit_world_pos(*actor);
                let step_fwd = match actor.side {
                    BattleSide::TeamA => [-0.42, 0.0, -0.32],
                    BattleSide::TeamB => [0.42, 0.0, 0.32],
                };
                self.unit_overrides.insert(
                    *actor,
                    UnitAnimOverride::phased("cast_artifact", step_fwd, 0.96, AnimMotionCurve::InPlace),
                );
                let vfx = artifact_to_vfx(artifact_id);
                let upcoming_targets = self.peek_upcoming_targets_for_actor(*actor);
                let target_positions: Vec<[f32; 3]> = if !upcoming_targets.is_empty() {
                    upcoming_targets
                        .iter()
                        .map(|t| self.unit_world_pos(*t).0)
                        .collect()
                } else {
                    vec![pos]
                };
                let active_seq_window = self
                    .director
                    .as_ref()
                    .and_then(director_active_sequence)
                    .map(|s| {
                        (
                            s.profile.windup_sec,
                            s.profile.windup_sec
                                + s.profile.approach_sec
                                + s.profile.impact_window_sec
                                + s.profile.recovery_sec,
                            !s.sequence.impact_beats.is_empty(),
                        )
                    });
                let art_windup_sec = active_seq_window.map(|(w, _, _)| w).unwrap_or(0.72);
                let art_total_dur = active_seq_window
                    .map(|(_, d, _)| d)
                    .unwrap_or(1.45);
                let has_art_beats = active_seq_window.map(|(_, _, b)| b).unwrap_or(false);

                // Summon the actual 3D artifact model aloft locked to Director's active sequence window!
                if let Some(spec) = self.data.artifact(artifact_id) {
                    let grade = if *actor == self.self_unit_ref {
                        self.equipped_artifacts
                            .iter()
                            .find(|s| s.artifact_id == *artifact_id)
                            .map(|s| s.grade)
                            .unwrap_or(spec.max_grade)
                    } else {
                        spec.max_grade
                    };
                    let manifest = ActiveArtifactManifestation::new(
                        artifact_id,
                        &spec.asset_id,
                        grade,
                        spec.category,
                        pos,
                        target_positions.first().copied(),
                        *pvp_charge_consumed,
                    )
                    .with_duration(art_total_dur);
                    self.active_artifact_manifestations.push(manifest);
                }
                let art_recipe = recipe_for_artifact(artifact_id);
                self.choreographer.spawn_phase_anticipation(
                    &art_recipe,
                    vfx,
                    pos,
                    art_windup_sec,
                    &self.catalog,
                );
                if !has_art_beats {
                    self.choreographer.spawn_phase_impact_beat(
                        &art_recipe,
                        vfx,
                        pos,
                        target_positions.first().copied().unwrap_or(pos),
                        0,
                        0,
                        &self.catalog,
                    );
                }
                if self.catalog.has_visual(vfx) {
                    self.vfx_history.push(vfx.to_string());
                }
                // Major / Jia-grade artifacts show spotlight zoom during Windup; heavy shake + hitstop
                // fire right on the first `ImpactBeatTriggered` (not 900ms early at t=0!).
                let mut is_major_art_flag = false;
                let art_meta = self
                    .data
                    .artifact(artifact_id)
                    .map(|spec| (spec.asset_id.clone(), spec.category, spec.max_grade));
                if let Some((art_asset_id, art_category, art_max_grade)) = art_meta {
                    let grade = if *actor == self.self_unit_ref {
                        self.equipped_artifacts
                            .iter()
                            .find(|s| s.artifact_id == *artifact_id)
                            .map(|s| s.grade)
                            .unwrap_or(art_max_grade)
                    } else {
                        art_max_grade
                    };
                    let is_major_art = matches!(art_category, game_data::ArtifactCategory::MajorTactic)
                        || matches!(grade, Grade::Yi | Grade::Jia);
                    is_major_art_flag = matches!(art_category, game_data::ArtifactCategory::MajorTactic)
                        || art_max_grade == Grade::Jia;
                    let hero_asset = self
                        .unit_snapshot(*actor)
                        .map(|u| u.asset_id.clone())
                        .unwrap_or_else(|| "hero_jianxiake".to_string());
                    self.trigger_cutin(
                        aname.clone(),
                        actor_name.clone(),
                        format!("{actor_name} · {}战术法器", grade.zh_title()),
                        "artifact",
                        art_asset_id,
                        true,
                        hero_asset,
                        Some(grade.zh_name().to_string()),
                        is_major_art,
                    );
                    if is_major_art_flag {
                        self.camera_rig.trigger_zoom_punch(0.052, [0.0, 0.5, 0.0], art_windup_sec.max(0.55), 0.30);
                        if !has_art_beats {
                            self.camera_rig.trigger_shake(0.14, 0.28, 24.0);
                            self.trigger_hitstop(0.045);
                        }
                    }
                }
                let art_audio = xianforge_core::audio::resolve_three_beat_audio(
                    vfx,
                    None,
                    true,
                    Some(artifact_id),
                    false,
                );
                self.active_cast_visual = Some(ActiveCastVisualContext {
                    actor: *actor,
                    caster_pos: pos,
                    id: artifact_id.clone(),
                    vfx_asset_id: vfx.to_string(),
                    is_artifact: true,
                    is_major_artifact: is_major_art_flag,
                    skill_kind: SkillKind::Buff,
                    main_sfx: art_audio.impact_sfx.to_string(),
                    tail_sfx: art_audio.tail_sfx.map(str::to_string),
                    target_units: upcoming_targets,
                    travel_wave0_spawned: false,
                    afterglow_emitted: false,
                    major_art_impact_fired: !has_art_beats,
                });
                self.push_sfx_with_duck(art_audio.windup_sfx, is_major_art_flag, 1.04);
                if !has_art_beats {
                    self.sfx_scheduler.schedule(art_audio.impact_sfx, 0.18);
                }

                if *pvp_charge_consumed {
                    self.total_pvp_charges_consumed += 1;
                    self.push_floating_text(
                        [pos[0], 2.05, pos[2]],
                        format!("【{aname}】PVP充能 -1 (余{remaining_charges})"),
                        FloatingTextKind::PvpChargeDelta,
                        0,
                        0,
                        "crimson",
                        1.15,
                    );
                    // Sync live 10-slot artifact dock count + trigger `-1` badge animation for self!
                    if *actor == self.self_unit_ref {
                        for (idx, slot) in self.equipped_artifacts.iter_mut().enumerate() {
                            if slot.artifact_id == *artifact_id {
                                slot.charges = *remaining_charges;
                                let slot_idx = slot.equipped_slot.unwrap_or(idx as u8);
                                self.artifact_charge_anims.insert(slot_idx, (-1, 1.0));
                                break;
                            }
                        }
                    }
                }
                self.combat_log.push(format!(
                    "【{actor_name}】祭出法器【{aname}】（-{rage_spent} 战意，余 {remaining_charges} 充能）"
                ));
            }
            BattleEvent::DamageDealt { .. }
            | BattleEvent::Healed { .. }
            | BattleEvent::MpChanged { .. }
            | BattleEvent::RageChanged { .. }
            | BattleEvent::Revived { .. } => self.dispatch_combat_event(ev),
            _ => self.dispatch_status_and_misc_event(ev),
        }
    }
}
