//! Sculpted Guofeng human-anime face geometry & procedural combat facial expressions.
//!
//! Zero-shader-change expression switching across CPU Studio rasterizer, WebGL2 preview,
//! and WGPU real-time game client:
//! - `face_normal` (`visible_anims: None`): default serene/heroic face (rest/portrait/GLB).
//! - `face_fierce` (`attack`, `dash`): sharpened battle eyes, furrowed sword-brows, kiai shout.
//! - `face_wince` (`hit`, `sealed`, `weak_idle`): tight `> <` wincing eyes, pain brows, grimace.
//! - `face_ko` (`dead`): downward-curved unconscious closed eyelids, slack brows & mouth.
//! - `face_happy` (`victory`): high-arched `^ ^` joyful crescent smiling eyes, rosy flush & smile.

use std::collections::BTreeMap;
use std::f32::consts::PI;

use crate::core::data::Value;
use crate::core::ir::{make_mesh_part, AssetModel, MaterialSpec};
use crate::core::math3d::Vec3;
use crate::core::palette::{adjust_rgb, hex_to_rgb, mix_rgb};
use crate::core::primitives::{deform_human_head_local, make_almond_patch, make_face_arc, make_human_nose, make_tube};

use super::appearance_custom::lip_color_for_index;

pub const FACE_EXPR_BONES: [&str; 6] = [
    "face_normal",
    "face_ko",
    "face_wince",
    "face_happy",
    "face_fierce",
    "face_chant",
];

/// Canonical animation -> active facial expression bone mapping shared across all renderers.
pub fn expression_bone_for_anim(anim_name: &str) -> &'static str {
    match anim_name {
        "dead" => "face_ko",
        "hit" | "hit_light" | "hit_heavy" | "guard_hit" | "sealed" | "weak_idle" => "face_wince",
        "victory" => "face_happy",
        "cast"
        | "cast_aoe"
        | "cast_seal"
        | "cast_heal"
        | "cast_buff"
        | "cast_magic_aoe"
        | "cast_artifact"
        | "summon_pet"
        | "use_item" => "face_chant",
        "attack"
        | "summon_in"
        | "attack_combo_1"
        | "attack_combo_2"
        | "attack_combo_3"
        | "attack_aoe"
        | "attack_pierce"
        | "charge_iaido"
        | "counter_attack"
        | "dash" => "face_fierce",
        _ => "face_normal",
    }
}

/// Natural pseudo-random `idle` blink schedule (3.2–4.8s cycle, exact `120ms` closed-eyelid blink).
/// Guarantees `false` at `t = 0.0` so rest/portrait captures always open eyes cleanly.
pub fn is_idle_blink_window(time_sec: f32, phase_offset_sec: f32) -> bool {
    let t = (time_sec + phase_offset_sec).max(0.0);
    if t < 3.0 {
        return false;
    }
    let cycle_idx = (t / 4.0).floor() as u32;
    let hash = ((cycle_idx.wrapping_mul(1664525).wrapping_add(1013904223) >> 16) & 0xFF) as f32 / 255.0;
    let blink_start = (cycle_idx as f32) * 4.0 + 3.25 + hash * 0.58;
    t >= blink_start && t <= blink_start + 0.120
}

/// Resolve active expression bone including natural `idle` blinking (`face_ko` closed lids for 120ms).
pub fn resolve_active_face_bone(anim_name: &str, time_sec: f32, phase_offset_sec: f32) -> &'static str {
    let base = expression_bone_for_anim(anim_name);
    if base == "face_normal"
        && matches!(anim_name, "idle" | "ride_idle")
        && is_idle_blink_window(time_sec, phase_offset_sec)
    {
        return "face_ko";
    }
    base
}

pub fn is_face_expression_bone(bone_name: &str) -> bool {
    FACE_EXPR_BONES.contains(&bone_name)
}

struct FaceCtx {
    head_c: [f32; 3],
    rf: [f32; 3],
    eye_phi: f32,
    eye_w: f32,
    eye_h: f32,
    eye_spacing: f32,
    eye_tilt_extra: f32,
    brow_tilt_mul: f32,
    lip_hue_idx: u8,
    is_cute: bool,
    c_skin: Vec3,
    c_eye: Vec3,
    c_eye_hi: Vec3,
    c_eye_dark: Vec3,
    c_eye_glow: Vec3,
    c_blush: Vec3,
    c_lash: Vec3,
    c_lid_soft: Vec3,
    c_white: Vec3,
    c_crease: Vec3,
    brow_col: Vec3,
    brow_style: String,
    mouth_style: String,
    mat_face: MaterialSpec,
}

impl FaceCtx {
    fn conform_to_head(&self, verts: &mut [Vec3], layer: f32, z_boost: f32) {
        let clearance = ((layer - 1.0).max(0.0) * 0.36 + z_boost.max(0.0) * 0.25) + 0.0028;
        let [cx, cy, cz] = self.head_c;
        for v in verts.iter_mut() {
            let local = Vec3::new(v.x - cx, v.y - cy, v.z - cz);
            let d = deform_human_head_local(local, self.rf[1], self.rf[2]);
            let len = (d.x * d.x + d.y * d.y + d.z * d.z).sqrt().max(1e-5);
            let nx = d.x / len;
            let ny = d.y / len;
            let nz = d.z / len;
            *v = Vec3::new(
                cx + d.x + nx * clearance,
                cy + d.y + ny * clearance,
                cz + d.z + nz * clearance,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn add_patch(
        &self,
        model: &mut AssetModel,
        name: impl Into<String>,
        bone: &str,
        layer: f32,
        th: f32,
        w: f32,
        phi: f32,
        h: f32,
        almond: f32,
        tilt: f32,
        color: Vec3,
        top_tint: Option<Vec3>,
        anims: Option<&[&str]>,
    ) {
        let (mut v, f) = make_almond_patch(
            self.rf[0],
            self.rf[1],
            self.rf[2],
            th,
            w,
            phi,
            h,
            almond,
            tilt,
            self.head_c,
        );
        self.conform_to_head(&mut v, layer, 0.0);
        let mut p = make_mesh_part(name, bone, v, f, color, self.mat_face.clone(), 0.0, top_tint, false);
        p.visible_anims = anims.map(|a| a.iter().map(|s| (*s).to_string()).collect());
        model.add_part(p);
    }

    #[allow(clippy::too_many_arguments)]
    fn add_arc(
        &self,
        model: &mut AssetModel,
        name: impl Into<String>,
        bone: &str,
        layer: f32,
        z_boost: f32,
        th0: f32,
        th1: f32,
        phi: f32,
        arch: f32,
        thick: f32,
        tilt: f32,
        color: Vec3,
        anims: Option<&[&str]>,
    ) {
        let (mut v, f) = make_face_arc(
            self.rf[0],
            self.rf[1],
            self.rf[2],
            th0,
            th1,
            phi,
            arch,
            thick,
            tilt,
            self.head_c,
        );
        self.conform_to_head(&mut v, layer, z_boost);
        let mut p = make_mesh_part(name, bone, v, f, color, self.mat_face.clone(), 0.0, None, false);
        p.visible_anims = anims.map(|a| a.iter().map(|s| (*s).to_string()).collect());
        model.add_part(p);
    }
}

fn build_normal_expression(model: &mut AssetModel, ctx: &FaceCtx, eye_style: &str) {
    let b = "face_normal";
    for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
        let th = PI * 0.5 + side * ctx.eye_spacing;
        let tilt = side * (if ctx.is_cute { 0.03 } else { 0.08 } + ctx.eye_tilt_extra);

        if eye_style == "closed_meditate" {
            ctx.add_arc(model, format!("eye_wise_{tag}"), b, 1.014, 0.0, th - 0.160, th + 0.160, ctx.eye_phi + 0.010, 0.064, 0.036, 0.0, ctx.c_lash, None);
        } else {
            ctx.add_patch(model, format!("eye_sclera_{tag}"), b, 1.006, th, ctx.eye_w, ctx.eye_phi, ctx.eye_h, 0.34, tilt, ctx.c_white, None, None);
            let (ith, iphi) = (th - side * 0.010, ctx.eye_phi + 0.004);
            ctx.add_patch(model, format!("eye_limbal_{tag}"), b, 1.011, ith, ctx.eye_w * 0.68, iphi, ctx.eye_h * 0.96, 0.06, 0.0, ctx.c_eye_dark, None, None);
            ctx.add_patch(model, format!("eye_iris_{tag}"), b, 1.015, ith, ctx.eye_w * 0.58, iphi + 0.006, ctx.eye_h * 0.84, 0.05, 0.0, ctx.c_eye_glow, Some(adjust_rgb(ctx.c_eye, 0.44)), None);
            ctx.add_patch(model, format!("eye_pupil_{tag}"), b, 1.019, ith, ctx.eye_w * 0.32, iphi - 0.002, ctx.eye_h * 0.46, 0.0, 0.0, ctx.c_lash, None, None);
            ctx.add_patch(model, format!("eye_hi1_{tag}"), b, 1.026, ith + 0.050, ctx.eye_w * 0.22, iphi - 0.042, ctx.eye_h * 0.30, 0.0, 0.0, ctx.c_white, None, None);
            ctx.add_patch(model, format!("eye_hi2_{tag}"), b, 1.026, ith - 0.048, ctx.eye_w * 0.11, iphi + 0.046, ctx.eye_h * 0.16, 0.0, 0.0, ctx.c_eye_hi, None, None);
            let lw = if ctx.is_cute { 0.056 } else { 0.048 };
            ctx.add_arc(model, format!("eye_lash_{tag}"), b, 1.023, 0.0, th - ctx.eye_w * 0.56, th + ctx.eye_w * 0.56, ctx.eye_phi - ctx.eye_h * 0.10, ctx.eye_h * 0.35, lw, -side * 0.024, ctx.c_lash, None);
            ctx.add_arc(model, format!("eye_crease_{tag}"), b, 1.012, 0.0, th - ctx.eye_w * 0.42, th + ctx.eye_w * 0.42, ctx.eye_phi - ctx.eye_h * 0.46, 0.032, 0.012, -side * 0.010, ctx.c_crease, None);
            ctx.add_arc(model, format!("eye_lower_{tag}"), b, 1.012, 0.0, th - ctx.eye_w * 0.40, th + ctx.eye_w * 0.40, ctx.eye_phi + ctx.eye_h * 0.46, -0.015, 0.014, 0.0, ctx.c_lid_soft, None);
        }

        let brow_tilt = match ctx.brow_style.as_str() {
            "stern" => -side * 0.062,
            "heroic" => -side * 0.042,
            "gentle" => side * 0.018,
            "elder" => side * 0.024,
            _ => -side * 0.014,
        } * ctx.brow_tilt_mul;
        let brow_thick = if matches!(ctx.brow_style.as_str(), "stern" | "elder") { 0.044 } else if ctx.brow_style == "gentle" { 0.025 } else { 0.032 };
        ctx.add_arc(model, format!("brow_{tag}"), b, 1.018, 0.0, th - 0.160, th + 0.160, PI * 0.414, 0.032, brow_thick, brow_tilt, ctx.brow_col, None);
    }

    if ctx.mouth_style != "hidden" {
        let m_col = lip_color_for_index(ctx.lip_hue_idx, &ctx.mouth_style);
        let arch = if ctx.mouth_style == "smile" {
            -0.048
        } else if ctx.mouth_style == "calm" {
            -0.024
        } else {
            0.008
        };
        let span = if ctx.mouth_style == "smile" { 0.235 } else if ctx.mouth_style == "serious" { 0.172 } else { 0.188 };
        ctx.add_arc(model, "mouth", b, 1.018, 0.004, PI * 0.5 - span * 0.5, PI * 0.5 + span * 0.5, PI * 0.684, arch, 0.036, 0.0, m_col, None);
        ctx.add_arc(model, "lip_shadow", b, 1.014, 0.002, PI * 0.5 - span * 0.28, PI * 0.5 + span * 0.28, PI * 0.724, -0.012, 0.018, 0.0, mix_rgb(ctx.c_skin, Vec3::new(0.76, 0.42, 0.44), 0.44), None);
    }
}

/// Battle-focus expression (`attack*`, `dash`): sharp open eyes, furrowed sword-brows, kiai shout.
fn build_fierce_expression(model: &mut AssetModel, ctx: &FaceCtx) {
    let (b, anims) = (
        "face_fierce",
        Some(&[
            "attack", "attack_combo_1", "attack_combo_2", "attack_combo_3",
            "attack_aoe", "attack_pierce", "charge_iaido", "counter_attack", "dash",
        ][..]),
    );
    let eh = ctx.eye_h * 0.80;
    for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
        let (th, ith) = (PI * 0.5 + side * 0.348, PI * 0.5 + side * 0.334);
        ctx.add_patch(model, format!("face_fierce_sclera_{tag}"), b, 1.006, th, ctx.eye_w * 1.02, ctx.eye_phi, eh, 0.42, side * 0.14, ctx.c_white, None, anims);
        ctx.add_patch(model, format!("face_fierce_iris_{tag}"), b, 1.012, ith, ctx.eye_w * 0.60, ctx.eye_phi + 0.002, eh * 0.94, 0.08, 0.0, ctx.c_eye_glow, Some(adjust_rgb(ctx.c_eye, 0.36)), anims);
        ctx.add_patch(model, format!("face_fierce_pupil_{tag}"), b, 1.018, ith, ctx.eye_w * 0.28, ctx.eye_phi, eh * 0.44, 0.0, 0.0, ctx.c_lash, None, anims);
        ctx.add_patch(model, format!("face_fierce_hi_{tag}"), b, 1.024, ith + 0.044, ctx.eye_w * 0.20, ctx.eye_phi - 0.032, eh * 0.28, 0.0, 0.0, ctx.c_white, None, anims);
        ctx.add_arc(model, format!("face_fierce_lash_{tag}"), b, 1.024, 0.0, th - ctx.eye_w * 0.58, th + ctx.eye_w * 0.58, ctx.eye_phi - eh * 0.14, eh * 0.24, 0.058, -side * 0.055, ctx.c_lash, anims);
        ctx.add_arc(model, format!("face_fierce_brow_{tag}"), b, 1.022, 0.0, th - 0.175, th + 0.175, PI * 0.436, 0.018, 0.046, -side * 0.098, ctx.brow_col, anims);
    }
    if ctx.mouth_style != "hidden" {
        ctx.add_patch(model, "face_fierce_mouth_in", b, 1.018, PI * 0.5, 0.205, PI * 0.694, 0.102, 0.18, 0.0, Vec3::new(0.46, 0.13, 0.18), None, anims);
        ctx.add_arc(model, "face_fierce_teeth", b, 1.022, 0.004, PI * 0.5 - 0.082, PI * 0.5 + 0.082, PI * 0.676, 0.010, 0.022, 0.0, ctx.c_white, anims);
        ctx.add_arc(model, "face_fierce_lip", b, 1.020, 0.004, PI * 0.5 - 0.115, PI * 0.5 + 0.115, PI * 0.666, 0.024, 0.024, 0.0, Vec3::new(0.74, 0.30, 0.32), anims);
    }
}

/// Pain / hit-recoil / sealed / weak expression (`hit*`, `guard_hit`, `sealed`, `weak_idle`): tight `> <` eyes.
fn build_wince_expression(model: &mut AssetModel, ctx: &FaceCtx) {
    let (b, anims) = (
        "face_wince",
        Some(&["hit", "hit_light", "hit_heavy", "guard_hit", "sealed", "weak_idle"][..]),
    );
    for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
        let th = PI * 0.5 + side * 0.348;
        ctx.add_arc(model, format!("face_wince_eye_top_{tag}"), b, 1.022, 0.0, th - 0.158, th + 0.158, ctx.eye_phi - 0.036, 0.012, 0.044, -side * 0.078, ctx.c_lash, anims);
        ctx.add_arc(model, format!("face_wince_eye_bot_{tag}"), b, 1.022, 0.0, th - 0.158, th + 0.158, ctx.eye_phi + 0.036, -0.012, 0.044, side * 0.078, ctx.c_lash, anims);
        ctx.add_arc(model, format!("face_wince_brow_{tag}"), b, 1.020, 0.0, th - 0.155, th + 0.155, PI * 0.422, 0.018, 0.036, side * 0.064, ctx.brow_col, anims);
    }
    if ctx.mouth_style != "hidden" {
        ctx.add_patch(model, "face_wince_mouth_in", b, 1.018, PI * 0.5, 0.150, PI * 0.696, 0.088, 0.12, 0.0, Vec3::new(0.54, 0.19, 0.23), None, anims);
        ctx.add_arc(model, "face_wince_mouth", b, 1.020, 0.004, PI * 0.5 - 0.105, PI * 0.5 + 0.105, PI * 0.678, 0.036, 0.030, 0.0, Vec3::new(0.76, 0.32, 0.34), anims);
    }
}

/// Knocked-out / unconscious expression (`dead`): downward-curved closed eyelids & slack brows.
fn build_ko_expression(model: &mut AssetModel, ctx: &FaceCtx) {
    let (b, anims) = ("face_ko", Some(&["dead"][..]));
    for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
        let th = PI * 0.5 + side * 0.348;
        ctx.add_arc(model, format!("face_ko_lid_{tag}"), b, 1.020, 0.0, th - 0.168, th + 0.168, ctx.eye_phi + 0.020, -0.056, 0.044, side * 0.016, ctx.c_lash, anims);
        ctx.add_arc(model, format!("face_ko_crease_{tag}"), b, 1.014, 0.0, th - 0.145, th + 0.145, ctx.eye_phi - 0.038, 0.020, 0.018, 0.0, ctx.c_crease, anims);
        ctx.add_arc(model, format!("face_ko_brow_{tag}"), b, 1.018, 0.0, th - 0.155, th + 0.155, PI * 0.438, 0.010, 0.030, side * 0.028, ctx.brow_col, anims);
    }
    if ctx.mouth_style != "hidden" {
        ctx.add_arc(model, "face_ko_mouth", b, 1.018, 0.004, PI * 0.5 - 0.088, PI * 0.5 + 0.088, PI * 0.692, 0.014, 0.030, 0.0, Vec3::new(0.68, 0.36, 0.38), anims);
    }
}

/// Joyful battle-victory expression (`victory`): high-arched `^ ^` smiling eyes, rosy flush & wide smile.
fn build_happy_expression(model: &mut AssetModel, ctx: &FaceCtx) {
    let (b, anims) = ("face_happy", Some(&["victory"][..]));
    for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
        let th = PI * 0.5 + side * 0.348;
        ctx.add_arc(model, format!("face_happy_eye_{tag}"), b, 1.022, 0.0, th - 0.172, th + 0.172, ctx.eye_phi + 0.024, 0.098, 0.048, -side * 0.012, ctx.c_lash, anims);
        ctx.add_patch(model, format!("face_happy_blush_{tag}"), b, 1.008, th + side * 0.09, 0.24, ctx.eye_phi + 0.145, 0.092, 0.12, 0.0, mix_rgb(ctx.c_skin, ctx.c_blush, 0.64), None, anims);
        ctx.add_arc(model, format!("face_happy_brow_{tag}"), b, 1.018, 0.0, th - 0.155, th + 0.155, PI * 0.398, 0.042, 0.030, side * 0.018, ctx.brow_col, anims);
    }
    if ctx.mouth_style != "hidden" {
        ctx.add_patch(model, "face_happy_mouth_in", b, 1.018, PI * 0.5, 0.220, PI * 0.692, 0.096, 0.22, 0.0, Vec3::new(0.86, 0.34, 0.40), None, anims);
        ctx.add_arc(model, "face_happy_smile", b, 1.022, 0.004, PI * 0.5 - 0.135, PI * 0.5 + 0.135, PI * 0.676, -0.058, 0.032, 0.0, Vec3::new(0.76, 0.24, 0.30), anims);
    }
}

/// Focused casting/chanting expression (`cast*`, `summon_pet`, `use_item`): serene narrowed
/// meditation eyes with subtle mystic iris shimmer, calm furrowed brows & parted chanting lips.
fn build_chant_expression(model: &mut AssetModel, ctx: &FaceCtx) {
    let (b, anims) = (
        "face_chant",
        Some(&[
            "cast", "cast_seal", "cast_heal", "cast_buff",
            "cast_magic_aoe", "cast_artifact", "summon_pet", "use_item",
        ][..]),
    );
    let eh = ctx.eye_h * 0.44;
    for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
        let (th, ith) = (PI * 0.5 + side * 0.348, PI * 0.5 + side * 0.338);
        ctx.add_patch(model, format!("face_chant_sclera_{tag}"), b, 1.006, th, ctx.eye_w * 0.96, ctx.eye_phi + 0.008, eh, 0.38, side * 0.04, ctx.c_white, None, anims);
        ctx.add_patch(model, format!("face_chant_iris_{tag}"), b, 1.014, ith, ctx.eye_w * 0.52, ctx.eye_phi + 0.010, eh * 0.92, 0.06, 0.0, ctx.c_eye_glow, Some(ctx.c_eye_hi), anims);
        ctx.add_arc(model, format!("face_chant_lid_{tag}"), b, 1.024, 0.0, th - ctx.eye_w * 0.58, th + ctx.eye_w * 0.58, ctx.eye_phi - eh * 0.20, 0.042, 0.046, -side * 0.018, ctx.c_lash, anims);
        ctx.add_arc(model, format!("face_chant_brow_{tag}"), b, 1.020, 0.0, th - 0.165, th + 0.165, PI * 0.422, 0.028, 0.034, -side * 0.042, ctx.brow_col, anims);
    }
    if ctx.mouth_style != "hidden" {
        ctx.add_patch(model, "face_chant_mouth_in", b, 1.018, PI * 0.5, 0.118, PI * 0.692, 0.066, 0.24, 0.0, Vec3::new(0.56, 0.22, 0.28), None, anims);
        ctx.add_arc(model, "face_chant_lip", b, 1.021, 0.004, PI * 0.5 - 0.095, PI * 0.5 + 0.095, PI * 0.676, 0.016, 0.022, 0.0, Vec3::new(0.78, 0.36, 0.40), anims);
    }
}

fn build_facial_hair(
    model: &mut AssetModel,
    head_c: [f32; 3],
    rz: f32,
    hs: f32,
    c_hair: Vec3,
    beard_style: &str,
) {
    let mat_beard = MaterialSpec::hair("beard");
    #[allow(clippy::type_complexity)]
    let (b_col, chin_pts, chin_rad, chin_name, m_prefix, m_pts, m_rad): (
        Vec3,
        Option<[Vec3; 3]>,
        [f32; 3],
        &str,
        &str,
        [Vec3; 3],
        [f32; 3],
    ) = match beard_style {
        "long_beard" => (
            Vec3::new(0.93, 0.94, 0.97),
            Some([
                Vec3::new(0.0, head_c[1] - 0.115 * hs, rz * 0.80),
                Vec3::new(0.0, head_c[1] - 0.260 * hs, rz * 0.88),
                Vec3::new(0.0, head_c[1] - 0.430 * hs, rz * 0.70),
            ]),
            [0.052, 0.042, 0.010],
            "beard_long",
            "mustache",
            [
                Vec3::new(0.012, head_c[1] - 0.068 * hs, rz * 0.92),
                Vec3::new(0.075, head_c[1] - 0.092 * hs, rz * 0.86),
                Vec3::new(0.132, head_c[1] - 0.138 * hs, rz * 0.72),
            ],
            [0.018, 0.016, 0.006],
        ),
        "short_beard" => (
            adjust_rgb(c_hair, 0.90),
            Some([
                Vec3::new(0.0, head_c[1] - 0.115 * hs, rz * 0.78),
                Vec3::new(0.0, head_c[1] - 0.180 * hs, rz * 0.82),
                Vec3::new(0.0, head_c[1] - 0.228 * hs, rz * 0.70),
            ]),
            [0.042, 0.034, 0.010],
            "beard_short",
            "smith_mustache",
            [
                Vec3::new(0.012, head_c[1] - 0.068 * hs, rz * 0.92),
                Vec3::new(0.066, head_c[1] - 0.084 * hs, rz * 0.85),
                Vec3::new(0.102, head_c[1] - 0.108 * hs, rz * 0.72),
            ],
            [0.015, 0.014, 0.005],
        ),
        "mustache" => (
            adjust_rgb(c_hair, 0.90),
            None,
            [0.0; 3],
            "",
            "mustache",
            [
                Vec3::new(0.010, head_c[1] - 0.066 * hs, rz * 0.92),
                Vec3::new(0.066, head_c[1] - 0.080 * hs, rz * 0.86),
                Vec3::new(0.108, head_c[1] - 0.105 * hs, rz * 0.74),
            ],
            [0.014, 0.013, 0.005],
        ),
        _ => return,
    };

    if let Some(pts) = chin_pts {
        let segs = if beard_style == "long_beard" { 10 } else { 8 };
        let (v, f) = make_tube(&pts, &chin_rad, segs, 4, 0.54, true);
        model.add_part(make_mesh_part(chin_name, "head", v, f, b_col, mat_beard.clone(), 0.15, None, false));
    }
    for side in [-1.0f32, 1.0] {
        let pts = [
            Vec3::new(side * m_pts[0].x, m_pts[0].y, m_pts[0].z),
            Vec3::new(side * m_pts[1].x, m_pts[1].y, m_pts[1].z),
            Vec3::new(side * m_pts[2].x, m_pts[2].y, m_pts[2].z),
        ];
        let (v, f) = make_tube(&pts, &m_rad, 7, 3, 1.0, true);
        model.add_part(make_mesh_part(format!("{m_prefix}_{side}"), "head", v, f, b_col, mat_beard.clone(), 0.0, None, false));
    }
}

/// Pure function: compute Smoothed Anime Spherical Face Normals (eliminating harsh nose/cheek
/// oblique light bands at any camera angle) & frontal orthographic UVs matching `face_canvas.rs`.
pub fn apply_smoothed_anime_face_normals_and_uv(
    part: &mut crate::core::ir::MeshPart,
    head_c: [f32; 3],
    head_r: [f32; 3],
) {
    let [cx, cy, cz] = head_c;
    let [rx, ry, rz] = [head_r[0].max(1e-4), head_r[1].max(1e-4), head_r[2].max(1e-4)];
    let mut normals = Vec::with_capacity(part.vertices.len());
    let mut uvs = Vec::with_capacity(part.vertices.len());
    for &v in &part.vertices {
        let nx = (v.x - cx) / rx;
        let ny = (v.y - cy) / ry;
        let nz = (v.z - cz) / rz;
        let sphere_n = Vec3::new(nx, ny, nz).normalized();
        // Gently bias front-hemisphere normals forward for painterly anime/Guofeng skin shading
        let front_w = nz.clamp(0.0, 1.0);
        let smooth_n = (sphere_n * (1.0 - front_w * 0.28)
            + Vec3::new(nx * 0.35, ny * 0.25 + 0.08, 0.94).normalized() * (front_w * 0.28))
            .normalized();
        normals.push(smooth_n);

        // Frontal orthographic projection aligning eye/brow/blush/lip/huadian coordinates
        let u = (0.5 + nx * 0.44).clamp(0.02, 0.98);
        let uv_v = (0.52 - ny * 0.46).clamp(0.02, 0.98);
        uvs.push([u, uv_v]);
    }
    part.normals = normals;
    part.uvs = uvs;
}

pub fn build_human_face(
    model: &mut AssetModel,
    head_c: [f32; 3],
    head_r: [f32; 3],
    head_scale: f32,
    palette: &BTreeMap<String, String>,
    appearance: &Value,
    enable_expressions: bool,
) {
    let [rx, ry, rz] = head_r;
    let c_skin = hex_to_rgb(palette.get("skin").map(|s| s.as_str()).unwrap_or("#FCE0CA"));
    let c_hair = hex_to_rgb(palette.get("hair").map(|s| s.as_str()).unwrap_or("#262130"));
    let c_eye = hex_to_rgb(palette.get("eye").map(|s| s.as_str()).unwrap_or("#2B568A"));
    let c_blush = hex_to_rgb(palette.get("blush").map(|s| s.as_str()).unwrap_or("#EE9CA0"));

    let eye_style = appearance.get_str("eye_style", "heroic").to_lowercase();
    let brow_style = appearance.get_str("brow_style", "heroic").to_lowercase();
    let mouth_style = appearance.get_str("mouth_style", "smile").to_lowercase();
    let beard_style = appearance.get_str("beard", "none").to_lowercase();
    let is_cute = matches!(eye_style.as_str(), "cute" | "bright");
    let eye_scale = (appearance.get_f32("eye_scale_pct", 100.0).clamp(82.0, 122.0)) / 100.0;
    let eye_spacing = 0.312 * (appearance.get_f32("eye_spacing_pct", 100.0).clamp(85.0, 115.0) / 100.0);
    let brow_tilt_mul = appearance.get_f32("brow_tilt_pct", 100.0).clamp(70.0, 130.0) / 100.0;
    let lip_hue_idx = appearance.get_i64("lip_hue_idx", 0).clamp(0, 4) as u8;
    let (base_w, base_h, eye_tilt_extra) = match eye_style.as_str() {
        "cute" | "bright" => (0.388, 0.278, 0.0),
        "sharp" => (0.372, 0.208, 0.046),
        "wise" => (0.366, 0.192, 0.024),
        "gentle" => (0.372, 0.248, -0.024),
        _ => (0.368, 0.232, 0.0),
    };

    let ctx = FaceCtx {
        head_c,
        rf: [rx, ry, rz],
        eye_phi: PI * 0.542,
        eye_w: base_w * eye_scale,
        eye_h: base_h * eye_scale,
        eye_spacing,
        eye_tilt_extra,
        brow_tilt_mul,
        lip_hue_idx,
        is_cute,
        c_skin,
        c_eye,
        c_eye_hi: mix_rgb(c_eye, Vec3::new(0.95, 0.99, 1.0), 0.56),
        c_eye_dark: adjust_rgb(c_eye, 0.30),
        c_eye_glow: mix_rgb(c_eye, Vec3::new(0.94, 0.99, 1.0), 0.65),
        c_blush,
        c_lash: Vec3::new(0.11, 0.09, 0.15),
        c_lid_soft: Vec3::new(0.46, 0.28, 0.29),
        c_white: Vec3::new(0.99, 0.99, 1.0),
        c_crease: mix_rgb(c_skin, Vec3::new(0.56, 0.34, 0.34), 0.44),
        brow_col: if brow_style == "elder" { Vec3::new(0.68, 0.72, 0.80) } else { adjust_rgb(c_hair, 0.85) },
        brow_style,
        mouth_style,
        mat_face: MaterialSpec::face_unlit("face_feature"),
    };

    // 1. Always-visible anatomy on "head" (3D nose, subtle cheek blush, facial hair)
    let (vn, fn_) = make_human_nose(head_scale * 0.84, [head_c[0], head_c[1] - 0.034 * head_scale, head_c[2] + rz * 0.922]);
    model.add_part(make_mesh_part("face_nose", "head", vn, fn_, adjust_rgb(c_skin, 1.01), MaterialSpec::skin("nose_skin"), 0.05, None, false));
    for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
        let th = PI * 0.5 + side * 0.348;
        ctx.add_patch(model, format!("blush_{tag}"), "head", 1.003, th + side * 0.11, 0.21, ctx.eye_phi + 0.158, 0.078, 0.12, 0.0, mix_rgb(c_skin, c_blush, 0.38), None, None);
    }
    build_facial_hair(model, head_c, rz, head_scale, c_hair, &beard_style);

    // 2. Default expression ("face_normal") + combat expression rig
    build_normal_expression(model, &ctx, &eye_style);
    if enable_expressions {
        build_fierce_expression(model, &ctx);
        build_wince_expression(model, &ctx);
        build_ko_expression(model, &ctx);
        build_happy_expression(model, &ctx);
        build_chant_expression(model, &ctx);
    }
}
