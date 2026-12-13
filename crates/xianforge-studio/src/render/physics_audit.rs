//! Automated 3D physical pose, skeletal health, GLB skinning & 8-dir sprite border audit gate.
//!
//! Enforces production-grade quality invariants across all `character`, `creature`, and `mount`
//! assets inside `xianforge audit`:
//! 1. `dead` final frame stays grounded (`min_y >= -0.065`) and origin-centered (`|x|,|z|`).
//! 2. All non-dead/non-revive animation frames avoid severe underground clipping (`min_y >= -0.10`).
//! 3. Inter-frame angular velocity spike detector catches single-frame cloth/hair/tail snapping.
//! 4. All 12 creature skeleton families have zero frozen articulated bones and zero 360° tail spins.
//! 5. Knocked-down humanoid weapons rest flat, `revive` is continuous, 5-face rig is exclusive.
//! 6. Exported `.glb` passes glTF 2.0 skinning (`skins`/`joints`/`IBM`) & animation integrity check.

use std::path::Path;

use crate::builders::compile_blueprint;
use crate::core::blueprint::{load_blueprint, resolve_blueprint_path};
use crate::core::ir::AssetModel;
use crate::render::glb::export_glb_bytes;
use crate::render::glb_validate::validate_glb_bytes;
use crate::render::RgbaImage;
use xianforge_core::builders::face::is_face_expression_bone;

#[derive(Debug, Default)]
pub struct PhysicsAuditOutcome {
    pub checked: bool,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

/// Run 3D skeletal physical invariants against the source YAML blueprint for `asset_id`.
pub fn audit_blueprint_3d_physics(asset_id: &str, cat: &str, assets_dir: &Path) -> PhysicsAuditOutcome {
    let mut out = PhysicsAuditOutcome::default();
    if !matches!(cat, "character" | "creature" | "mount") || !assets_dir.is_dir() {
        return out;
    }
    if resolve_blueprint_path(asset_id, assets_dir).is_err() {
        return out;
    }
    let Ok((bp, _)) = load_blueprint(asset_id, assets_dir) else {
        return out;
    };
    let Ok(model) = compile_blueprint(&bp) else {
        out.errors.push(format!("3D physics compile failed for '{asset_id}'"));
        return out;
    };
    audit_model_3d_physics(&model, cat)
}

/// Run all 3D skeletal, ground-clip, angular-velocity, zero-frozen-bone, and GLB skin/anim checks
/// directly on a compiled [`AssetModel`] (reusable for CI audit and negative-injection tests).
pub fn audit_model_3d_physics(model: &AssetModel, cat: &str) -> PhysicsAuditOutcome {
    let mut out = PhysicsAuditOutcome { checked: true, ..Default::default() };

    // 1. Mount saddle attachment height check + GLB check
    if cat == "mount" {
        if let Some(m) = model.evaluate_bone_matrices(None).get("saddle") {
            let sy = m.m[1][3];
            if !(0.20..=1.10).contains(&sy) {
                out.errors.push(format!("mount saddle bone height out of range: y={sy:.3}"));
            }
        } else {
            out.errors.push("mount missing 'saddle' attachment bone".into());
        }
        check_skinned_glb_integrity(model, &mut out.errors);
        return out;
    }

    // 2. Grounded & origin-centered knocked-down `dead` final pose + `revive` continuity
    if let Some(dead) = model.animations.get("dead") {
        if dead.loop_anim {
            out.errors.push("dead animation must have loop=false to hold knocked-down pose".into());
        }
        if dead.frames > 0 {
            let parts = model.posed_parts(Some("dead"), dead.frames - 1);
            let (mut min_y, mut min_x, mut max_x, mut min_z, mut max_z) =
                (f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY);
            let (mut wpn_min_y, mut wpn_max_y) = (f32::INFINITY, f32::NEG_INFINITY);
            for p in &parts {
                if p.bone.starts_with("vfx_") {
                    continue;
                }
                let is_wpn = p.bone == "weapon_r";
                for v in &p.vertices {
                    min_y = min_y.min(v.y);
                    min_x = min_x.min(v.x);
                    max_x = max_x.max(v.x);
                    min_z = min_z.min(v.z);
                    max_z = max_z.max(v.z);
                    if is_wpn {
                        wpn_min_y = wpn_min_y.min(v.y);
                        wpn_max_y = wpn_max_y.max(v.y);
                    }
                }
            }
            if min_y.is_finite() {
                if min_y < -0.065 {
                    out.errors.push(format!("dead pose sinks underground: min_y={min_y:.3} < -0.065"));
                }
                let xc = 0.5 * (min_x + max_x);
                let zc = 0.5 * (min_z + max_z);
                if xc.abs() > 0.30 || zc.abs() > 0.38 {
                    out.errors.push(format!("dead pose drifted off origin shadow: center=({xc:.2}, {zc:.2})"));
                }
            }
            if cat == "character" && wpn_max_y.is_finite() && (wpn_max_y > 0.48 || wpn_min_y < -0.065) {
                out.errors.push(format!("fallen weapon not flat on ground: y=[{wpn_min_y:.2}, {wpn_max_y:.2}]"));
            }
        }

        if let Some(revive) = model.animations.get("revive") {
            if let (Some(d_root), Some(r0), Some(r_last)) = (
                dead.frame_poses.last().and_then(|f| f.get("root")),
                revive.frame_poses.first().and_then(|f| f.get("root")),
                revive.frame_poses.last().and_then(|f| f.get("root")),
            ) {
                let start_err = (0..3).fold(0.0f32, |acc, i| {
                    acc.max((d_root.pos[i] - r0.pos[i]).abs()).max((d_root.rot[i] - r0.rot[i]).abs() * 0.01)
                });
                let end_err = (0..3).fold(0.0f32, |acc, i| {
                    acc.max(r_last.pos[i].abs()).max(r_last.rot[i].abs() * 0.01)
                });
                if start_err > 0.02 {
                    out.errors.push(format!("revive frame 0 does not match dead final pose (delta={start_err:.3})"));
                }
                if end_err > 0.02 {
                    out.errors.push(format!("revive final frame does not return upright (delta={end_err:.3})"));
                }
            }
        }
    }

    // 3. All non-dead / non-revive clips ground-clipping scan
    for (clip_name, clip) in &model.animations {
        if matches!(clip_name.as_str(), "dead" | "revive" | "ride_idle" | "ride_walk") {
            continue;
        }
        for fi in 0..clip.frames {
            let parts = model.posed_parts(Some(clip_name), fi);
            let mut min_y = f32::INFINITY;
            for p in &parts {
                if p.bone.starts_with("vfx_") || p.name.contains("ground") || p.name.contains("aura") {
                    continue;
                }
                for v in &p.vertices {
                    min_y = min_y.min(v.y);
                }
            }
            if min_y.is_finite() && min_y < -0.105 {
                out.errors.push(format!(
                    "ground-clip in '{clip_name}' frame {fi}: min_y={min_y:.3} < -0.105"
                ));
                break;
            }
        }
    }

    // 4. Inter-frame angular velocity spike detector (hair/ribbon/cloth/tail pops & extreme jumps)
    check_angular_velocity_spikes(model, &mut out.errors);

    // 5. Creature zero-frozen-bone & anti-helicopter-tail gate (covers all 12 pet skeleton families)
    if cat == "creature" {
        check_creature_bone_health(model, &mut out.errors);
    }

    // 6. Character 5-expression exclusivity check
    if cat == "character" && model.bones.contains_key("face_ko") {
        let checks = [
            ("idle", 0usize, "face_normal"),
            ("attack", 3, "face_fierce"),
            ("hit", 1, "face_wince"),
            ("dead", 5, "face_ko"),
            ("victory", 5, "face_happy"),
        ];
        for (anim, frame, expected) in checks {
            if !model.animations.contains_key(anim) {
                continue;
            }
            let parts = model.posed_parts(Some(anim), frame);
            let exprs: Vec<&str> = parts
                .iter()
                .filter(|p| is_face_expression_bone(&p.bone))
                .map(|p| p.bone.as_str())
                .collect();
            if exprs.is_empty() || !exprs.iter().all(|&b| b == expected) {
                out.errors.push(format!("expression mismatch in '{anim}': expected exclusively '{expected}'"));
            }
        }
    }

    // 7. Skinned & animated glTF 2.0 (.glb) export structural verification
    check_skinned_glb_integrity(model, &mut out.errors);

    out
}

fn check_angular_velocity_spikes(model: &AssetModel, errors: &mut Vec<String>) {
    for (clip_name, clip) in &model.animations {
        if clip.frame_poses.len() < 2 {
            continue;
        }
        for bname in model.bones.keys() {
            if bname == "root" || is_face_expression_bone(bname) || bname.starts_with("vfx_") {
                continue;
            }
            let is_secondary = bname.contains("hair")
                || bname.contains("ribbon")
                || bname.contains("sash")
                || bname.contains("tail")
                || bname.contains("skirt")
                || bname.contains("cape");
            let is_loco = matches!(clip_name.as_str(), "idle" | "walk" | "run" | "weak_idle" | "ride_idle" | "ride_walk");
            // Secondary cloth/hair/tail bones must never pop >95deg; idle/walk loops <=75deg;
            // high-velocity combat smear swings allow up to 190deg while still catching Euler flips (>190deg).
            let max_step_deg = if is_loco {
                75.0f32
            } else if is_secondary {
                95.0f32
            } else {
                190.0f32
            };
            for fi in 0..(clip.frame_poses.len() - 1) {
                let p0 = clip.frame_poses[fi].get(bname).copied().unwrap_or_default();
                let p1 = clip.frame_poses[fi + 1].get(bname).copied().unwrap_or_default();
                let step = (0..3)
                    .map(|ax| (p1.rot[ax] - p0.rot[ax]).abs())
                    .fold(0.0f32, f32::max);
                if step > max_step_deg {
                    errors.push(format!(
                        "angular velocity spike on '{bname}' in '{clip_name}' f{fi}->f{}: {step:.1}deg > {max_step_deg:.0}deg",
                        fi + 1
                    ));
                    break;
                }
            }
        }
    }
}

fn check_creature_bone_health(model: &AssetModel, errors: &mut Vec<String>) {
    let probe_clips = ["idle", "walk", "attack", "cast_aoe"];
    let available: Vec<&str> = probe_clips
        .iter()
        .copied()
        .filter(|c| model.animations.contains_key(*c))
        .collect();
    if available.is_empty() {
        return;
    }
    for bname in model.bones.keys() {
        if bname == "root" || bname.starts_with("face_") || bname.starts_with("vfx_") {
            continue;
        }
        let (mut min_r, mut max_r) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        let (mut min_p, mut max_p) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        for cname in &available {
            for fp in &model.animations[*cname].frame_poses {
                let p = fp.get(bname).copied().unwrap_or_default();
                for ax in 0..3 {
                    min_r[ax] = min_r[ax].min(p.rot[ax]);
                    max_r[ax] = max_r[ax].max(p.rot[ax]);
                    min_p[ax] = min_p[ax].min(p.pos[ax]);
                    max_p[ax] = max_p[ax].max(p.pos[ax]);
                }
            }
        }
        let rot_span = (0..3).map(|a| max_r[a] - min_r[a]).fold(0.0f32, f32::max);
        let pos_span = (0..3).map(|a| max_p[a] - min_p[a]).fold(0.0f32, f32::max);
        if rot_span < 4.0 && pos_span < 0.015 {
            errors.push(format!(
                "frozen creature bone '{}' on '{}': rot_span={rot_span:.2}deg, pos_span={pos_span:.4}",
                bname, model.asset_id
            ));
        }
    }
    // Anti-helicopter-tail guard across every clip for organic tails (excluding symmetric levitation rings)
    let is_levitation_ring = model
        .parts
        .iter()
        .any(|p| p.bone == "tail" && (p.name.contains("base_crystal") || p.name.contains("base_ring")));
    if model.bones.contains_key("tail") && !is_levitation_ring {
        for (cname, clip) in &model.animations {
            let (mut mn, mut mx) = (f32::INFINITY, f32::NEG_INFINITY);
            for fp in &clip.frame_poses {
                let y = fp.get("tail").copied().unwrap_or_default().rot[1];
                mn = mn.min(y);
                mx = mx.max(y);
            }
            if mx.is_finite() && (mx - mn) > 160.0 {
                errors.push(format!(
                    "helicopter tail spin on '{}' in '{cname}': yaw_span={:.1}deg > 160deg",
                    model.asset_id,
                    mx - mn
                ));
            }
        }
    }
}

fn check_skinned_glb_integrity(model: &AssetModel, errors: &mut Vec<String>) {
    match export_glb_bytes(model, None, 0).and_then(|b| validate_glb_bytes(&b)) {
        Ok(info) => {
            if info.skin_count != 1 {
                errors.push(format!("GLB skin_count={} (expected 1)", info.skin_count));
            }
            if info.joint_count != model.bones.len() {
                errors.push(format!("GLB joint_count={} != bones={}", info.joint_count, model.bones.len()));
            }
            if !info.has_joints_0 || !info.has_weights_0 || !info.has_inverse_bind_matrices {
                errors.push("GLB missing JOINTS_0, WEIGHTS_0, or inverseBindMatrices".into());
            }
            if info.animation_count != model.animations.len() {
                errors.push(format!("GLB animation_count={} != clips={}", info.animation_count, model.animations.len()));
            }
        }
        Err(e) => errors.push(format!("GLB export/validation failed: {e}")),
    }
}

/// Inspect per-cell outer borders of an exported multi-direction sprite sheet for severe edge slicing.
/// Returns `(severe_clipped_cells, worst_border_ratio)`.
pub fn audit_sheet_cell_borders(img: &RgbaImage, cell_w: u32, cell_h: u32) -> (usize, f32) {
    if cell_w < 16 || cell_h < 16 || img.width < cell_w || img.height < cell_h {
        return (0, 0.0);
    }
    let cols = img.width / cell_w;
    let rows = img.height / cell_h;
    let perim = (2 * (cell_w + cell_h)).max(1) as f32;
    let mut clipped_cells = 0usize;
    let mut worst_ratio = 0.0f32;
    for r in 0..rows {
        for c in 0..cols {
            let x0 = c * cell_w;
            let y0 = r * cell_h;
            let x1 = x0 + cell_w - 1;
            let y1 = y0 + cell_h - 1;
            let mut hits = 0u32;
            for x in x0..=x1 {
                if img.get_pixel(x, y0)[3] > 200 { hits += 1; }
                if img.get_pixel(x, y1)[3] > 200 { hits += 1; }
            }
            for y in y0..=y1 {
                if img.get_pixel(x0, y)[3] > 200 { hits += 1; }
                if img.get_pixel(x1, y)[3] > 200 { hits += 1; }
            }
            let ratio = hits as f32 / perim;
            if ratio > worst_ratio {
                worst_ratio = ratio;
            }
            if ratio > 0.28 {
                clipped_cells += 1;
            }
        }
    }
    (clipped_cells, worst_ratio)
}
