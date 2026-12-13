//! 天剑阁 (6) animated skill VFX builders.

use std::collections::BTreeMap;
use std::f32::consts::{PI, TAU};

use crate::core::ir::{make_mesh_part, AssetModel, BonePose};
use crate::core::math3d::Vec3;
use crate::core::primitives::{
    make_box, make_crystal, make_diamond_blade, make_ribbon, make_sphere, make_torus, xform_verts,
};

use super::{ease_out_cubic, make_crescent_arc, VfxCtx};

pub(super) fn build_tianjian_vfx(
    vtype: &str,
    model: &mut AssetModel,
    ctx: &VfxCtx,
    poses: &mut Vec<BTreeMap<String, BonePose>>,
) -> bool {
    let VfxCtx { c_pri, c_sec, c_core, c_acc, mat_glow, mat_solid, mat_shell, mat_ink, n_frames, .. } = ctx;
    let n_frames = *n_frames;
    let (c_pri, c_sec, c_core, c_acc) = (*c_pri, *c_sec, *c_core, *c_acc);

    match vtype {
        // ==================== 天剑阁 · 千刃飞霜 (sword_rain) ====================
        "sword_rain" => {
            model.add_bone("array", Some("root"), [0.0, 1.05, 0.0], [0.0; 3]);
            model.add_bone("swords_a", Some("root"), [0.0, 0.56, 0.0], [0.0; 3]);
            model.add_bone("swords_b", Some("root"), [0.0, 0.70, 0.0], [0.0; 3]);
            model.add_bone("shockwave", Some("root"), [0.0, 0.06, 0.0], [0.0; 3]);

            let (v, f) = make_torus(0.68, 0.026, 24, 8, [0.0; 3], false);
            model.add_part(make_mesh_part("frost_sky_ring", "array", v, f, c_pri, mat_glow.clone(), 0.0, None, false));
            let offsets = [
                (0.0f32, 0.22f32, 0.0f32, 1.05f32, "swords_a"),
                (-0.30, 0.40, 0.16, 0.86, "swords_a"),
                (0.28, 0.36, -0.14, 0.86, "swords_a"),
                (-0.18, 0.52, -0.26, 0.80, "swords_b"),
                (0.22, 0.48, 0.24, 0.80, "swords_b"),
                (-0.42, 0.58, -0.04, 0.74, "swords_b"),
                (0.40, 0.55, 0.08, 0.74, "swords_b"),
                (0.02, 0.62, -0.38, 0.72, "swords_a"),
                (-0.04, 0.60, 0.38, 0.72, "swords_b"),
            ];
            for (idx, (ox, oy, oz, sc, bone)) in offsets.into_iter().enumerate() {
                let (v, f) = make_diamond_blade(0.62 * sc, 0.068 * sc, 0.048 * sc, 0.02 * sc, 0.0);
                let v = xform_verts(v, [ox, oy, oz], [172.0, 0.0, (idx as f32 - 4.0) * 3.0], [1.0; 3]);
                model.add_part(make_mesh_part(format!("rain_blade_{idx}"), bone, v, f, c_pri, mat_glow.clone(), 0.0, Some(c_core), false));
                let (v, f) = make_box(0.14 * sc, 0.028 * sc, 0.028 * sc, [ox, oy + 0.02, oz], 0.0);
                model.add_part(make_mesh_part(format!("rain_guard_{idx}"), bone, v, f, c_sec, mat_solid.clone(), 0.0, None, false));
            }
            let (v, f) = make_torus(0.60, 0.034, 24, 8, [0.0; 3], false);
            model.add_part(make_mesh_part("rain_shock", "shockwave", v, f, c_core, mat_glow.clone(), 0.0, None, false));
            for i in 0..6 {
                let a = (i as f32 * 60.0).to_radians();
                let (v, f) = make_crystal(0.06, 0.24, 4, [0.46 * a.cos(), 0.12, 0.46 * a.sin()]);
                model.add_part(make_mesh_part(format!("frost_shard_{i}"), "shockwave", v, f, c_core, mat_glow.clone(), 0.0, None, false));
            }

            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let drop_a = 0.52 * (1.0 - ease_out_cubic((t * 1.55).min(1.0)));
                let drop_b = 0.62 * (1.0 - ease_out_cubic(((t - 0.14).max(0.0) * 1.65).min(1.0)));
                let wave = if t > 0.25 { (0.25 + (t - 0.25) * 1.65).min(1.45) } else { 0.20 };
                let mut m = BTreeMap::new();
                m.insert("array".into(), BonePose { pos: [0.0; 3], rot: [0.0, t * 220.0, 0.0], scale: [0.6 + 0.55 * (PI * t).sin(), 1.0, 0.6 + 0.55 * (PI * t).sin()] });
                m.insert("swords_a".into(), BonePose::pos(0.0, drop_a, 0.0));
                m.insert("swords_b".into(), BonePose::pos(0.0, drop_b, 0.0));
                m.insert("shockwave".into(), BonePose { pos: [0.0; 3], rot: [0.0, t * 180.0, 0.0], scale: [wave, 0.8 + 0.5 * (PI * t).sin(), wave] });
                poses.push(m);
            }
            true
        }

        // ==================== 天剑阁 · 剑气三叠 (triple_slash) ====================
        "triple_slash" => {
            model.add_bone("slash_1", Some("root"), [0.0, 0.52, 0.0], [0.0; 3]);
            model.add_bone("slash_2", Some("root"), [0.0, 0.60, 0.0], [0.0; 3]);
            model.add_bone("slash_3", Some("root"), [0.0, 0.64, 0.0], [0.0; 3]);

            for (bone, rad, w, rx, rz, col) in [
                ("slash_1", 0.58f32, 0.20f32, 24.0f32, -28.0f32, c_pri),
                ("slash_2", 0.68, 0.24, -20.0, 32.0, c_sec),
                ("slash_3", 0.82, 0.30, 8.0, 0.0, c_core),
            ] {
                let (v, f) = make_crescent_arc(rad, w, -125.0, 125.0, 0.28, 18);
                let v = xform_verts(v, [0.0; 3], [rx, 0.0, rz], [1.0; 3]);
                model.add_part(make_mesh_part(format!("{bone}_arc"), bone, v, f, col, mat_glow.clone(), 0.0, Some(c_core), false));
                let (v, f) = make_crescent_arc(rad + 0.06, w * 1.25, -130.0, 130.0, 0.28, 14);
                let v = xform_verts(v, [0.0; 3], [rx, 0.0, rz], [1.0; 3]);
                model.add_part(make_mesh_part(format!("{bone}_ink"), bone, v, f, c_acc, mat_ink.clone(), 0.0, None, false));
            }
            let (v, f) = make_sphere(0.18, 0.18, 0.18, 8, 12, [0.0; 3]);
            model.add_part(make_mesh_part("slash_core", "slash_3", v, f, c_core, mat_glow.clone(), 0.0, None, false));

            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let s1 = ((t / 0.45).clamp(0.0, 1.0) * PI).sin();
                let s2 = (((t - 0.25) / 0.45).clamp(0.0, 1.0) * PI).sin();
                let s3 = (((t - 0.50) / 0.50).clamp(0.0, 1.0) * PI).sin();
                let mut m = BTreeMap::new();
                m.insert("slash_1".into(), BonePose { pos: [0.0; 3], rot: [0.0, t * 240.0, 0.0], scale: [0.2 + 1.05 * s1; 3] });
                m.insert("slash_2".into(), BonePose { pos: [0.0; 3], rot: [0.0, -t * 280.0 + 45.0, 0.0], scale: [0.2 + 1.15 * s2; 3] });
                m.insert("slash_3".into(), BonePose { pos: [0.0; 3], rot: [0.0, t * 320.0, 0.0], scale: [0.25 + 1.32 * s3; 3] });
                poses.push(m);
            }
            true
        }

        // ==================== 天剑阁 · 破空孤星 (pierce_star_lance) ====================
        "pierce_star_lance" => {
            model.add_bone("lance", Some("root"), [0.0, 0.56, 0.0], [0.0; 3]);
            model.add_bone("helix", Some("root"), [0.0, 0.56, 0.0], [0.0; 3]);

            let (v, f) = make_diamond_blade(1.25, 0.14, 0.09, 0.03, 0.0);
            let v = xform_verts(v, [0.0, 0.0, -0.45], [90.0, 0.0, 0.0], [1.0; 3]);
            model.add_part(make_mesh_part("star_lance_core", "lance", v, f, c_core, mat_glow.clone(), 0.0, Some(c_pri), false));
            for arm in 0..2 {
                let phase = arm as f32 * PI;
                let pts: Vec<Vec3> = (0..10)
                    .map(|k| {
                        let u = k as f32 / 9.0;
                        let a = phase + u * TAU * 1.8;
                        let r = 0.06 + (1.0 - u) * 0.30;
                        Vec3::new(r * a.cos(), r * a.sin(), -0.65 + u * 1.35)
                    })
                    .collect();
                let (v, f) = make_ribbon(&pts, &[0.015, 0.055, 0.045, 0.012], 0.008, 3);
                model.add_part(make_mesh_part(format!("star_helix_{arm}"), "helix", v, f, if arm == 0 { c_pri } else { c_sec }, mat_glow.clone(), 0.0, None, false));
            }
            let (v, f) = make_torus(0.46, 0.028, 20, 6, [0.0, 0.0, 0.25], false);
            let v = xform_verts(v, [0.0; 3], [90.0, 0.0, 0.0], [1.0; 3]);
            model.add_part(make_mesh_part("star_sonic_ring", "helix", v, f, c_sec, mat_glow.clone(), 0.0, None, false));

            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let surge = ease_out_cubic(t);
                let mut m = BTreeMap::new();
                m.insert("lance".into(), BonePose { pos: [0.0, 0.0, -0.35 + 0.72 * surge], rot: [0.0, 0.0, t * 420.0], scale: [1.0, 1.0, 0.75 + 0.55 * (PI * t).sin()] });
                m.insert("helix".into(), BonePose { pos: [0.0, 0.0, -0.25 + 0.55 * surge], rot: [0.0, 0.0, -t * 540.0], scale: [0.65 + 0.55 * (PI * t).sin(); 3] });
                poses.push(m);
            }
            true
        }

        // ==================== 天剑阁 · 藏锋蓄势 (sheathed_charge) ====================
        "sheathed_charge" => {
            model.add_bone("gather", Some("root"), [0.0, 0.45, 0.0], [0.0; 3]);
            model.add_bone("flash", Some("root"), [0.0, 0.62, 0.0], [0.0; 3]);

            for (idx, r) in [0.68f32, 0.48, 0.30].into_iter().enumerate() {
                let (v, f) = make_torus(r, 0.024, 24, 6, [0.0, idx as f32 * 0.14, 0.0], false);
                model.add_part(make_mesh_part(format!("charge_ring_{idx}"), "gather", v, f, if idx == 0 { c_pri } else { c_sec }, mat_glow.clone(), 0.0, None, false));
            }
            let (v, f) = make_diamond_blade(1.15, 0.12, 0.08, 0.024, 0.0);
            model.add_part(make_mesh_part("iaido_pillar", "flash", v, f, c_core, mat_glow.clone(), 0.0, Some(c_pri), false));
            let (v, f) = make_crescent_arc(0.76, 0.22, -95.0, 95.0, 0.12, 16);
            model.add_part(make_mesh_part("iaido_arc", "flash", v, f, c_sec, mat_glow.clone(), 0.0, None, false));

            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let pull = 1.30 - 0.72 * ease_out_cubic(t);
                let burst = if t > 0.55 { (((t - 0.55) / 0.45) * PI).sin() } else { 0.15 };
                let mut m = BTreeMap::new();
                m.insert("gather".into(), BonePose { pos: [0.0; 3], rot: [0.0, t * 340.0, 0.0], scale: [pull, 0.8 + 0.5 * t, pull] });
                m.insert("flash".into(), BonePose { pos: [0.0; 3], rot: [0.0, -t * 220.0, 0.0], scale: [0.35 + 1.15 * burst, 0.45 + 1.10 * burst, 0.35 + 1.15 * burst] });
                poses.push(m);
            }
            true
        }

        // ==================== 天剑阁 · 斩魂绝刃 (crimson_soul_cleave) ====================
        "crimson_soul_cleave" => {
            model.add_bone("cleave", Some("root"), [0.0, 0.58, 0.0], [0.0; 3]);
            model.add_bone("scar", Some("root"), [0.0, 0.52, 0.0], [0.0; 3]);

            let (v, f) = make_crescent_arc(0.84, 0.30, -135.0, 135.0, 0.40, 20);
            model.add_part(make_mesh_part("soul_cleave_arc", "cleave", v, f, c_pri, mat_glow.clone(), 0.0, Some(c_core), false));
            let (v, f) = make_crescent_arc(0.90, 0.38, -140.0, 140.0, 0.40, 14);
            model.add_part(make_mesh_part("soul_cleave_ink", "cleave", v, f, c_acc, mat_ink.clone(), 0.0, None, false));
            for (idx, rz) in [42.0f32, -42.0].into_iter().enumerate() {
                let (v, f) = make_crystal(0.065, 0.82, 4, [0.0; 3]);
                let v = xform_verts(v, [0.0; 3], [0.0, 0.0, rz], [1.0; 3]);
                model.add_part(make_mesh_part(format!("blood_scar_{idx}"), "scar", v, f, c_sec, mat_glow.clone(), 0.0, None, false));
            }

            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let s = (PI * t).sin();
                let mut m = BTreeMap::new();
                m.insert("cleave".into(), BonePose { pos: [0.0; 3], rot: [0.0, -90.0 + t * 240.0, 0.0], scale: [0.45 + 0.95 * s; 3] });
                m.insert("scar".into(), BonePose { pos: [0.0; 3], rot: [0.0, -t * 60.0, 0.0], scale: [0.4 + 0.85 * ease_out_cubic(t); 3] });
                poses.push(m);
            }
            true
        }

        // ==================== 天剑阁 · 剑心护体 (sword_ward_orbit) ====================
        "sword_ward_orbit" => {
            model.add_bone("orbit", Some("root"), [0.0, 0.56, 0.0], [0.0; 3]);
            model.add_bone("shell", Some("root"), [0.0, 0.56, 0.0], [0.0; 3]);

            for i in 0..6 {
                let a = (i as f32 * 60.0).to_radians();
                let (v, f) = make_diamond_blade(0.64, 0.065, 0.045, 0.018, 0.0);
                let v = xform_verts(v, [0.58 * a.cos(), -0.18, 0.58 * a.sin()], [12.0 * a.sin(), -(i as f32 * 60.0), -12.0 * a.cos()], [1.0; 3]);
                model.add_part(make_mesh_part(format!("ward_blade_{i}"), "orbit", v, f, c_pri, mat_glow.clone(), 0.0, Some(c_core), false));
            }
            let (v, f) = make_torus(0.60, 0.025, 24, 6, [0.0; 3], false);
            model.add_part(make_mesh_part("ward_ring", "shell", v, f, c_sec, mat_glow.clone(), 0.0, None, false));
            let (v, f) = make_sphere(0.54, 0.60, 0.54, 10, 14, [0.0; 3]);
            model.add_part(make_mesh_part("ward_dome", "shell", v, f, c_pri, mat_shell.clone(), 0.0, None, false));

            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let pulse = 0.94 + 0.14 * (TAU * t).sin();
                let mut m = BTreeMap::new();
                m.insert("orbit".into(), BonePose { pos: [0.0, 0.06 * (TAU * t).sin(), 0.0], rot: [0.0, t * 360.0, 0.0], scale: [1.0; 3] });
                m.insert("shell".into(), BonePose { pos: [0.0; 3], rot: [0.0, -t * 180.0, 0.0], scale: [pulse; 3] });
                poses.push(m);
            }
            true
        }

        _ => false,
    }
}
