//! Skeletal Cross-Fade Pose Blending & Modern Turn-Based Combat Animation State Machine.
//!
//! Eliminates hard frame-snapping between combat clips (`idle <-> dash <-> attack <-> hit <->
//! dead -> revive -> weak_idle / sealed / guard / victory`) using smoothstep per-bone pose
//! interpolation while keeping facial expression bones crisply gated without shrinking artifacts.

use std::collections::BTreeMap;

use shared_proto::{BattleSide, BattleUnitSnapshot};
use xianforge_core::builders::face::{is_face_expression_bone, resolve_active_face_bone};
use xianforge_core::core::ir::{AssetModel, BonePose};
use xianforge_core::core::math3d::Mat4;
use xianforge_core::slerp_euler_zyx_deg;

use super::anim_additive::{
    apply_additive_overlay, ActiveAdditiveChannel, AdditivePoseOverlay,
};
use super::spring_bone::{
    apply_spring_bone_overlay, evaluate_procedural_spring_offsets, SpringWindField,
};
use crate::render_core::{mat4_to_col_major, BonePaletteUniform, MAX_GPU_BONES};

/// Optional cross-fade source state + additive upper-body layer attached to a `SceneDrawRequest`.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimBlendRequest {
    pub from_anim: String,
    pub from_time_sec: f32,
    /// Linear transition progress in `[0.0, 1.0]` (`0` = 100% `from_anim`, `1` = 100% target anim).
    pub weight: f32,
    /// Optional masked additive pose layer (e.g. upper-body hit flinch / guard brace recoil).
    pub additive: Option<AdditivePoseOverlay>,
}

/// Per-unit animation cross-fade state machine updated each frame inside `BattleClientState::tick`.
#[derive(Debug, Clone, Default)]
pub struct UnitAnimStateMachine {
    pub current_anim: String,
    pub current_time_sec: f32,
    pub prev_anim: Option<String>,
    pub prev_time_sec: f32,
    pub blend_elapsed_sec: f32,
    pub blend_duration_sec: f32,
    pub active_additive: Option<ActiveAdditiveChannel>,
}

impl UnitAnimStateMachine {
    /// Trigger an upper-body hit flinch layered cleanly atop the active base animation.
    pub fn trigger_hit_flinch(&mut self, intensity: f32, yaw_bias_deg: f32, duration_sec: f32) {
        self.active_additive = Some(ActiveAdditiveChannel {
            is_guard_brace: false,
            intensity: intensity.clamp(0.15, 1.5),
            yaw_bias_deg: yaw_bias_deg.clamp(-24.0, 24.0),
            elapsed_sec: 0.0,
            duration_sec: duration_sec.clamp(0.14, 0.55),
        });
    }

    /// Trigger a compact upper-body guard-brace recoil without wiping the grounded `guard` stance.
    pub fn trigger_guard_brace(&mut self, intensity: f32, duration_sec: f32) {
        self.active_additive = Some(ActiveAdditiveChannel {
            is_guard_brace: true,
            intensity: intensity.clamp(0.2, 1.5),
            yaw_bias_deg: 0.0,
            elapsed_sec: 0.0,
            duration_sec: duration_sec.clamp(0.14, 0.45),
        });
    }

    /// Advance the state machine toward `(target_anim, target_time_sec)` by `dt_sec`.
    pub fn update(&mut self, target_anim: &str, target_time_sec: f32, dt_sec: f32) {
        let dt = dt_sec.max(0.0);
        if let Some(ref mut add) = self.active_additive {
            add.elapsed_sec += dt;
            if add.elapsed_sec >= add.duration_sec {
                self.active_additive = None;
            }
        }
        if self.current_anim.is_empty() {
            self.current_anim = target_anim.to_string();
            self.current_time_sec = target_time_sec;
            return;
        }
        if self.current_anim != target_anim {
            let dur = transition_duration_sec(&self.current_anim, target_anim);
            self.prev_anim = Some(self.current_anim.clone());
            self.prev_time_sec = self.current_time_sec;
            self.blend_elapsed_sec = 0.0;
            self.blend_duration_sec = dur;
            self.current_anim = target_anim.to_string();
            self.current_time_sec = target_time_sec;
        } else {
            self.current_time_sec = target_time_sec;
        }

        if self.prev_anim.is_some() {
            self.blend_elapsed_sec += dt;
            self.prev_time_sec += dt * 0.5;
            if self.blend_elapsed_sec >= self.blend_duration_sec {
                self.prev_anim = None;
                self.blend_elapsed_sec = 0.0;
                self.blend_duration_sec = 0.0;
            }
        }
    }

    /// Return the active cross-fade and/or additive layer specification for `target_anim`.
    pub fn active_blend(&self, target_anim: &str) -> Option<AnimBlendRequest> {
        let additive = self.active_additive.as_ref().map(|a| a.sample_overlay());
        if self.current_anim == target_anim {
            if let Some(from) = self.prev_anim.as_ref() {
                if self.blend_duration_sec > 1e-4 {
                    let weight = (self.blend_elapsed_sec / self.blend_duration_sec).clamp(0.0, 1.0);
                    if weight < 0.999 {
                        return Some(AnimBlendRequest {
                            from_anim: from.clone(),
                            from_time_sec: self.prev_time_sec,
                            weight,
                            additive,
                        });
                    }
                }
            }
        }
        additive.map(|add| AnimBlendRequest {
            from_anim: target_anim.to_string(),
            from_time_sec: self.current_time_sec,
            weight: 1.0,
            additive: Some(add),
        })
    }
}

/// Context-tuned cross-fade duration in seconds (60ms snappy combat hits -> 180ms smooth recovery).
pub fn transition_duration_sec(from: &str, to: &str) -> f32 {
    let from_atk = from.starts_with("attack") || from == "counter_attack" || from == "charge_iaido";
    let to_atk = to.starts_with("attack") || to == "counter_attack";
    let to_hit = to.starts_with("hit") || to == "dodge" || to == "guard_hit";
    if from == "dead" && to == "revive" {
        return 0.06;
    }
    if from == "dash" && to_atk {
        return 0.07;
    }
    if from_atk && to_atk {
        return 0.06;
    }
    if to_hit {
        return 0.06;
    }
    if to_atk || to == "dash" || to == "charge_iaido" {
        return 0.08;
    }
    if to == "dead" {
        return 0.08;
    }
    if from_atk && to == "walk" {
        return 0.10;
    }
    if matches!(to, "idle" | "weak_idle" | "sealed" | "guard")
        && (from_atk || from.starts_with("hit") || matches!(from, "cast" | "dodge" | "use_item" | "revive" | "guard_hit"))
    {
        return 0.18;
    }
    0.14
}

/// Resolve a requested animation clip name against `model.animations` with graceful fallbacks
/// so creatures/NPCs lacking extended clips never freeze in rest pose.
pub fn resolve_clip_name<'a>(model: &'a AssetModel, requested: &'a str) -> Option<&'a str> {
    if model.animations.contains_key(requested) {
        return Some(requested);
    }
    let fallbacks: &[&str] = match requested {
        "dash" => &["walk", "idle"],
        "dodge" => &["hit", "idle"],
        "use_item" => &["cast", "attack", "idle"],
        "cast" => &["attack", "idle"],
        "cast_magic_aoe" => &["cast_aoe", "cast", "attack", "idle"],
        "cast_aoe" => &["cast_magic_aoe", "cast", "attack", "idle"],
        "cast_seal" | "cast_heal" | "cast_buff" | "cast_artifact" | "summon_pet" => &["cast", "attack", "idle"],
        "summon_in" => &["attack", "idle"],
        "recall_out" => &["cast", "idle"],
        "attack_combo_1"
        | "attack_combo_2"
        | "attack_combo_3"
        | "attack_aoe"
        | "attack_pierce"
        | "counter_attack" => &["attack", "idle"],
        "charge_iaido" => &["cast", "guard", "idle"],
        "hit_light" | "hit_heavy" => &["hit", "idle"],
        "guard_hit" => &["guard", "hit", "idle"],
        "guard" | "sealed" | "weak_idle" | "revive" | "victory" => &["idle"],
        _ => &["idle"],
    };
    fallbacks
        .iter()
        .copied()
        .find(|cand| model.animations.contains_key(*cand))
}

#[inline]
fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

#[inline]
fn smoothstep01(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Sample an interpolated bone pose map and normalized phase `[0, 1]` from a clip at `time_sec`.
pub fn sample_clip_pose<'a>(
    model: &'a AssetModel,
    anim_name: Option<&'a str>,
    time_sec: f32,
) -> (Option<BTreeMap<String, BonePose>>, f32, Option<&'a str>) {
    let Some(req_name) = anim_name else {
        return (None, 0.0, None);
    };
    let Some(resolved) = resolve_clip_name(model, req_name) else {
        return (None, 0.0, None);
    };
    let Some(clip) = model.animations.get(resolved) else {
        return (None, 0.0, None);
    };
    let total = clip.frame_poses.len();
    if total == 0 {
        return (None, 0.0, Some(resolved));
    }
    let fps = clip.fps.max(1) as f32;
    let fpos = time_sec.max(0.0) * fps;
    let (idx_a, idx_b, alpha) = if total == 1 {
        (0, 0, 0.0)
    } else if clip.loop_anim {
        let wrapped = fpos.rem_euclid(total as f32);
        let a = (wrapped.floor() as usize) % total;
        let b = (a + 1) % total;
        (a, b, wrapped - wrapped.floor())
    } else {
        let max_idx = (total - 1) as f32;
        let clamped = fpos.min(max_idx);
        let a = clamped.floor() as usize;
        let b = (a + 1).min(total - 1);
        (a, b, clamped - clamped.floor())
    };
    let norm_phase = (idx_a as f32 + alpha) / total as f32;
    if idx_a == idx_b || alpha <= 1e-4 {
        return (Some(clip.frame_poses[idx_a].clone()), norm_phase, Some(resolved));
    }
    let pose = blend_pose_maps(&clip.frame_poses[idx_a], &clip.frame_poses[idx_b], alpha);
    (Some(pose), norm_phase, Some(resolved))
}

/// Blend two skeletal pose maps using shortest-arc quaternion SLERP for rotations
/// (eliminating Euler gimbal twist on wide swings/turns) and linear interpolation for position/scale.
pub fn blend_pose_maps(
    pa: &BTreeMap<String, BonePose>,
    pb: &BTreeMap<String, BonePose>,
    alpha: f32,
) -> BTreeMap<String, BonePose> {
    let mut out = BTreeMap::new();
    for k in pa.keys().chain(pb.keys()) {
        if out.contains_key(k) {
            continue;
        }
        let a_p = pa.get(k).copied().unwrap_or_default();
        let b_p = pb.get(k).copied().unwrap_or_default();
        out.insert(
            k.clone(),
            BonePose {
                pos: lerp3(a_p.pos, b_p.pos, alpha),
                rot: slerp_euler_zyx_deg(a_p.rot, b_p.rot, alpha),
                scale: lerp3(a_p.scale, b_p.scale, alpha),
            },
        );
    }
    out
}

/// Evaluate GPU FK bone matrix palette with optional smooth cross-fade from a previous clip.
pub fn evaluate_blended_bone_palette(
    model: &AssetModel,
    bone_names: &[String],
    anim_name: Option<&str>,
    time_sec: f32,
    blend: Option<&AnimBlendRequest>,
) -> BonePaletteUniform {
    evaluate_blended_bone_palette_with_spring(
        model,
        bone_names,
        anim_name,
        time_sec,
        blend,
        None,
    )
}

/// Evaluate skeletal `BonePaletteUniform` with optional real-time pure-functional SpringBone
/// wind & motion sway overlaid cleanly onto `hair_tail*`, `ribbon_*`, and `skirt_*` chains.
pub fn evaluate_blended_bone_palette_with_spring(
    model: &AssetModel,
    bone_names: &[String],
    anim_name: Option<&str>,
    time_sec: f32,
    blend: Option<&AnimBlendRequest>,
    spring_world_pos: Option<[f32; 3]>,
) -> BonePaletteUniform {
    let (to_pose, norm_phase, resolved_to) = sample_clip_pose(model, anim_name, time_sec);

    let (mut final_pose, active_face_anim) = if let Some(br) = blend {
        let smooth_w = smoothstep01(br.weight);
        if smooth_w < 0.999 {
            let (from_pose, _, _) = sample_clip_pose(model, Some(br.from_anim.as_str()), br.from_time_sec);
            let empty = BTreeMap::new();
            let blended = blend_pose_maps(
                from_pose.as_ref().unwrap_or(&empty),
                to_pose.as_ref().unwrap_or(&empty),
                smooth_w,
            );
            // Switch facial expression crisply at 35% blend progress so eyes never shrink mid-fade.
            let face_src = if smooth_w < 0.35 {
                Some(br.from_anim.as_str())
            } else {
                anim_name
            };
            (Some(blended), face_src)
        } else {
            (to_pose, anim_name)
        }
    } else {
        (to_pose, anim_name)
    };

    let active_face = active_face_anim
        .map(|a| resolve_active_face_bone(a, time_sec, 0.0))
        .unwrap_or("face_normal");
    if let Some(add_overlay) = blend.and_then(|b| b.additive.as_ref()) {
        let pose_map = final_pose.get_or_insert_with(BTreeMap::new);
        apply_additive_overlay(pose_map, add_overlay);
    }
    if let Some(wpos) = spring_world_pos {
        if model.bones.contains_key("hair_tail") || model.bones.contains_key("ribbon_l") {
            let wind = SpringWindField::default();
            let offsets = evaluate_procedural_spring_offsets(wpos, time_sec, anim_name, &wind);
            let pose_map = final_pose.get_or_insert_with(BTreeMap::new);
            apply_spring_bone_overlay(pose_map, &offsets);
        }
    }
    if let Some(ref mut pose) = final_pose {
        // Never allow keyframe scale-hiding or cross-fade lerping to shrink facial expression bones.
        for fb in xianforge_core::builders::face::FACE_EXPR_BONES {
            pose.remove(fb);
        }
    }

    build_palette_from_pose(model, bone_names, final_pose.as_ref(), resolved_to, norm_phase, active_face, false)
}

/// Evaluate GPU 4-bone LBS skinning palette (`M_anim[j] * inv(M_bind[j])`) for bind-space GPU meshes.
pub fn evaluate_gpu_skinning_palette_with_spring(
    model: &AssetModel,
    bone_names: &[String],
    anim_name: Option<&str>,
    time_sec: f32,
    blend: Option<&AnimBlendRequest>,
    spring_world_pos: Option<[f32; 3]>,
) -> BonePaletteUniform {
    let (to_pose, norm_phase, resolved_to) = sample_clip_pose(model, anim_name, time_sec);
    let (mut final_pose, active_face_anim) = if let Some(br) = blend {
        let smooth_w = smoothstep01(br.weight);
        if smooth_w < 0.999 {
            let (from_pose, _, _) = sample_clip_pose(model, Some(br.from_anim.as_str()), br.from_time_sec);
            let empty = BTreeMap::new();
            let blended = blend_pose_maps(from_pose.as_ref().unwrap_or(&empty), to_pose.as_ref().unwrap_or(&empty), smooth_w);
            (Some(blended), if smooth_w < 0.35 { Some(br.from_anim.as_str()) } else { anim_name })
        } else { (to_pose, anim_name) }
    } else { (to_pose, anim_name) };
    let active_face = active_face_anim.map(|a| resolve_active_face_bone(a, time_sec, 0.0)).unwrap_or("face_normal");
    if let Some(add_overlay) = blend.and_then(|b| b.additive.as_ref()) {
        apply_additive_overlay(final_pose.get_or_insert_with(BTreeMap::new), add_overlay);
    }
    if let Some(wpos) = spring_world_pos {
        if model.bones.contains_key("hair_tail") || model.bones.contains_key("ribbon_l") {
            let offsets = evaluate_procedural_spring_offsets(wpos, time_sec, anim_name, &SpringWindField::default());
            apply_spring_bone_overlay(final_pose.get_or_insert_with(BTreeMap::new), &offsets);
        }
    }
    if let Some(ref mut pose) = final_pose {
        for fb in xianforge_core::builders::face::FACE_EXPR_BONES { pose.remove(fb); }
    }
    build_palette_from_pose(model, bone_names, final_pose.as_ref(), resolved_to, norm_phase, active_face, true)
}

fn build_palette_from_pose(
    model: &AssetModel,
    bone_names: &[String],
    final_pose: Option<&BTreeMap<String, BonePose>>,
    resolved_to: Option<&str>,
    norm_phase: f32,
    active_face: &str,
    apply_inv_bind: bool,
) -> BonePaletteUniform {
    let mats = model.evaluate_bone_matrices(final_pose);
    let rest_mats = if apply_inv_bind { Some(model.evaluate_bone_matrices(None)) } else { None };
    let mut palette = BonePaletteUniform::default();
    let is_attack_vfx_clip = resolved_to.is_some_and(|n| n.starts_with("attack") || n == "counter_attack");
    let hide_attack_vfx = !is_attack_vfx_clip || !(0.22..=0.72).contains(&norm_phase);
    let is_cast_vfx_clip = resolved_to.is_some_and(|n| n.starts_with("cast") || n == "summon_pet");
    let hide_cast_vfx = !is_cast_vfx_clip || !(0.12..=0.94).contains(&norm_phase);
    let zero_mat = mat4_to_col_major(&Mat4::scale(0.0, 0.0, 0.0));
    for (idx, bname) in bone_names.iter().take(MAX_GPU_BONES).enumerate() {
        let hide_face = is_face_expression_bone(bname) && bname.as_str() != active_face;
        if (hide_attack_vfx && bname == "vfx_root") || (hide_cast_vfx && bname == "vfx_cast") || hide_face {
            palette.bones[idx] = zero_mat;
        } else if let Some(m) = mats.get(bname) {
            let final_m = if let Some(rm) = rest_mats.as_ref().and_then(|rm| rm.get(bname)) {
                m.mul(&rm.inverse())
            } else { *m };
            palette.bones[idx] = mat4_to_col_major(&final_m);
        }
    }
    palette
}

/// Determine the persistent base combat animation for a unit when no transient action override plays.
///
/// Priority:
/// 1. `!alive` -> held `dead` pose (`t = 999.0`)
/// 2. Winning side after `BattleFinished` -> `victory` flourish held at `victory_time_sec`
/// 3. Active control debuff (`seal_*` / `chaos`) -> `sealed`
/// 4. Active defensive stance (`counter_stance` / `phys_immune` / `*_dmg_reduce` / `Defend`) -> `guard`
/// 5. Low HP (`<= 25%` of `max_hp`) -> `weak_idle`
/// 6. Default -> `idle`
pub fn resolve_unit_base_anim(
    unit: &BattleUnitSnapshot,
    winner: Option<BattleSide>,
    is_defending: bool,
    loop_time_sec: f32,
    victory_time_sec: f32,
) -> (String, f32) {
    if !unit.alive {
        return ("dead".to_string(), 999.0);
    }
    if winner.is_some() && winner == Some(unit.unit_ref.side) {
        return ("victory".to_string(), victory_time_sec.max(0.0));
    }
    let is_sealed = unit.statuses.iter().any(|s| {
        matches!(
            s.key.as_str(),
            "seal_magic"
                | "seal_magic_and_shred"
                | "seal_magic_artifact_and_shred"
                | "seal_both"
                | "seal_artifact"
                | "seal_medicine"
                | "chaos"
        )
    });
    if is_sealed {
        return ("sealed".to_string(), loop_time_sec);
    }
    let has_guard_status = is_defending
        || unit.statuses.iter().any(|s| {
            matches!(
                s.key.as_str(),
                "counter_stance" | "phys_immune" | "phys_dmg_reduce" | "magic_dmg_reduce"
            )
        });
    if has_guard_status {
        return ("guard".to_string(), loop_time_sec);
    }
    if unit.max_hp > 0 && unit.hp.saturating_mul(4) <= unit.max_hp {
        return ("weak_idle".to_string(), loop_time_sec);
    }
    ("idle".to_string(), loop_time_sec)
}
