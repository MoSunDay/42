//! 济世谷 (8) animated skill VFX builders.

use std::collections::BTreeMap;
use std::f32::consts::PI;

use crate::core::ir::{make_mesh_part, AssetModel, BonePose};
use crate::core::math3d::Vec3;
use crate::core::primitives::{
    make_box, make_crystal, make_cylinder, make_ribbon, make_sphere, make_torus, xform_verts,
};

use super::{add_lotus_tier, ease_out_cubic, make_crescent_arc, VfxCtx};

pub(super) fn build_jishi_vfx(
    vtype: &str,
    model: &mut AssetModel,
    ctx: &VfxCtx,
    poses: &mut Vec<BTreeMap<String, BonePose>>,
) -> bool {
    let VfxCtx { c_pri, c_sec, c_core, mat_glow, mat_aura, mat_solid, mat_shell, n_frames, .. } = ctx;
    let n_frames = *n_frames;
    let (c_pri, c_sec, c_core) = (*c_pri, *c_sec, *c_core);

    match vtype {
        // ==================== 济世谷 · 春风化雨 (heal_aura) ====================
        "heal_aura" => {
            model.add_bone("pillar", Some("root"), [0.0; 3], [0.0; 3]);
            model.add_bone("spiral", Some("root"), [0.0, 0.15, 0.0], [0.0; 3]);
            model.add_bone("rain", Some("root"), [0.0, 0.95, 0.0], [0.0; 3]);

            let (v, f) = make_cylinder(0.48, 0.40, 1.20, 20, 1.0, 0.04, false, false);
            model.add_part(make_mesh_part("heal_beam", "pillar", v, f, c_pri, mat_aura.clone(), 0.0, None, false));
            let (v, f) = make_torus(0.54, 0.026, 24, 8, [0.0, 0.08, 0.0], false);
            model.add_part(make_mesh_part("heal_ring", "pillar", v, f, c_sec, mat_glow.clone(), 0.0, None, false));

            for (i, side) in [-1.0f32, 1.0f32].iter().enumerate() {
                let mut pts = Vec::with_capacity(9);
                for k in 0..9 {
                    let a = k as f32 * 0.85 + if *side > 0.0 { 0.0 } else { PI };
                    pts.push(Vec3::new(0.46 * a.cos(), k as f32 * 0.14, 0.46 * a.sin()));
                }
                let (v, f) = make_ribbon(&pts, &[0.02, 0.052, 0.048, 0.014], 0.008, 3);
                model.add_part(make_mesh_part(format!("heal_ribbon_{i}"), "spiral", v, f, c_core, mat_glow.clone(), 0.0, None, false));
            }
            for i in 0..8 {
                let a = (i as f32 * 45.0).to_radians();
                let r = 0.24 + (i % 2) as f32 * 0.22;
                let (v, f) = make_crystal(0.032, 0.16, 4, [r * a.cos(), (i % 3) as f32 * 0.18, r * a.sin()]);
                model.add_part(make_mesh_part(format!("rain_drop_{i}"), "rain", v, f, c_pri, mat_glow.clone(), 0.0, Some(c_core), false));
            }

            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let s = (PI * t).sin();
                let mut m = BTreeMap::new();
                m.insert("pillar".into(), BonePose { pos: [0.0; 3], rot: [0.0; 3], scale: [0.8 + 0.34 * s, 0.5 + 0.68 * s, 0.8 + 0.34 * s] });
                m.insert("spiral".into(), BonePose { pos: [0.0, 0.22 * t, 0.0], rot: [0.0, t * 320.0, 0.0], scale: [1.0; 3] });
                m.insert("rain".into(), BonePose { pos: [0.0, -0.78 * t, 0.0], rot: [0.0, -t * 90.0, 0.0], scale: [1.0; 3] });
                poses.push(m);
            }
            true
        }

        // ==================== 济世谷 · 玄元甘露 (revive_lotus) ====================
        "revive_lotus" => {
            model.add_bone("lotus", Some("root"), [0.0, 0.14, 0.0], [0.0; 3]);
            model.add_bone("beam", Some("root"), [0.0; 3], [0.0; 3]);
            model.add_bone("orbs", Some("root"), [0.0, 0.35, 0.0], [0.0; 3]);

            add_lotus_tier(model, "revive_outer", "lotus", 8, 0.0, 0.34, 0.50, 0.12, 0.36, 0.14, c_sec, c_core, mat_glow);
            add_lotus_tier(model, "revive_inner", "lotus", 6, 30.0, 0.20, 0.30, 0.16, 0.42, 0.10, c_pri, c_core, mat_solid);
            let (v, f) = make_cylinder(0.40, 0.24, 1.48, 20, 1.0, 0.08, false, false);
            model.add_part(make_mesh_part("revive_pillar", "beam", v, f, c_pri, mat_aura.clone(), 0.0, None, false));
            let (v, f) = make_sphere(0.18, 0.18, 0.18, 10, 14, [0.0, 0.38, 0.0]);
            model.add_part(make_mesh_part("revive_orb", "lotus", v, f, c_core, mat_glow.clone(), 0.0, None, false));
            for i in 0..4 {
                let a = (i as f32 * 90.0).to_radians();
                let (v, f) = make_sphere(0.065, 0.065, 0.065, 6, 8, [0.42 * a.cos(), i as f32 * 0.14, 0.42 * a.sin()]);
                model.add_part(make_mesh_part(format!("revive_mote_{i}"), "orbs", v, f, c_sec, mat_glow.clone(), 0.0, None, false));
            }

            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let s = 0.60 + 0.56 * (PI * t).sin();
                let mut m = BTreeMap::new();
                m.insert("lotus".into(), BonePose { pos: [0.0, 0.22 * ease_out_cubic(t), 0.0], rot: [0.0, t * 220.0, 0.0], scale: [s, s, s] });
                m.insert("beam".into(), BonePose { pos: [0.0; 3], rot: [0.0; 3], scale: [0.75 + 0.42 * (PI * t).sin(), 1.0, 0.75 + 0.42 * (PI * t).sin()] });
                m.insert("orbs".into(), BonePose { pos: [0.0, 0.58 * t, 0.0], rot: [0.0, -t * 320.0, 0.0], scale: [1.0; 3] });
                poses.push(m);
            }
            true
        }

        // ==================== 济世谷 · 圣手护心 (jade_heart_shield) ====================
        "jade_heart_shield" => {
            model.add_bone("dome", Some("root"), [0.0, 0.56, 0.0], [0.0; 3]);
            model.add_bone("orbit", Some("root"), [0.0, 0.56, 0.0], [0.0; 3]);

            let (v, f) = make_sphere(0.58, 0.64, 0.58, 12, 16, [0.0; 3]);
            model.add_part(make_mesh_part("heart_dome", "dome", v, f, c_pri, mat_shell.clone(), 0.0, Some(c_core), false));
            let (v, f) = make_sphere(0.16, 0.18, 0.16, 8, 12, [0.0; 3]);
            model.add_part(make_mesh_part("heart_sigil", "dome", v, f, c_sec, mat_glow.clone(), 0.0, None, false));
            for i in 0..2 {
                let phase = i as f32 * PI;
                let pts: Vec<Vec3> = (0..9)
                    .map(|k| {
                        let a = phase + k as f32 * 0.78;
                        Vec3::new(0.62 * a.cos(), (k as f32 - 4.0) * 0.11, 0.62 * a.sin())
                    })
                    .collect();
                let (v, f) = make_ribbon(&pts, &[0.015, 0.048, 0.045, 0.014], 0.008, 3);
                model.add_part(make_mesh_part(format!("heart_rib_{i}"), "orbit", v, f, c_core, mat_glow.clone(), 0.0, None, false));
            }

            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let pulse = 0.85 + 0.24 * (PI * t).sin();
                let mut m = BTreeMap::new();
                m.insert("dome".into(), BonePose { pos: [0.0; 3], rot: [0.0; 3], scale: [pulse; 3] });
                m.insert("orbit".into(), BonePose::rot(0.0, t * 320.0, 0.0));
                poses.push(m);
            }
            true
        }

        // ==================== 济世谷 · 青莲净世 (pure_lotus_cleanse) ====================
        "pure_lotus_cleanse" => {
            model.add_bone("lotus", Some("root"), [0.0, 0.14, 0.0], [0.0; 3]);
            model.add_bone("wave", Some("root"), [0.0, 0.16, 0.0], [0.0; 3]);

            add_lotus_tier(model, "cleanse_petal", "lotus", 8, 0.0, 0.34, 0.48, 0.14, 0.40, 0.12, c_pri, c_core, mat_glow);
            let (v, f) = make_torus(0.56, 0.030, 24, 8, [0.0; 3], false);
            model.add_part(make_mesh_part("cleanse_wave_ring", "wave", v, f, c_core, mat_glow.clone(), 0.0, None, false));
            let (v, f) = make_cylinder(0.46, 0.56, 0.72, 18, 1.0, 0.04, false, false);
            model.add_part(make_mesh_part("cleanse_mist", "wave", v, f, c_sec, mat_aura.clone(), 0.0, None, false));

            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let bloom = (PI * t).sin();
                let mut m = BTreeMap::new();
                m.insert("lotus".into(), BonePose { pos: [0.0, 0.14 * t, 0.0], rot: [0.0, t * 200.0, 0.0], scale: [0.55 + 0.65 * bloom; 3] });
                m.insert("wave".into(), BonePose { pos: [0.0, 0.42 * t, 0.0], rot: [0.0, -t * 160.0, 0.0], scale: [0.55 + 0.85 * ease_out_cubic(t), 1.0, 0.55 + 0.85 * ease_out_cubic(t)] });
                poses.push(m);
            }
            true
        }

        // ==================== 济世谷 · 磐石护道印 (rock_ward_seal) ====================
        "rock_ward_seal" => {
            model.add_bone("slabs", Some("root"), [0.0, 0.16, 0.0], [0.0; 3]);
            model.add_bone("base", Some("root"), [0.0, 0.08, 0.0], [0.0; 3]);

            for i in 0..4 {
                let a = (i as f32 * 90.0 + 45.0).to_radians();
                let (v, f) = make_box(0.24, 0.56, 0.06, [0.48 * a.cos(), 0.28, 0.48 * a.sin()], 0.01);
                let v = xform_verts(v, [0.0; 3], [0.0, -(i as f32 * 90.0 + 45.0), 0.0], [1.0; 3]);
                model.add_part(make_mesh_part(format!("panshi_slab_{i}"), "slabs", v, f, c_pri, mat_solid.clone(), 0.0, Some(c_sec), false));
            }
            let (v, f) = make_torus(0.56, 0.036, 8, 8, [0.0; 3], false);
            model.add_part(make_mesh_part("panshi_oct", "base", v, f, c_sec, mat_glow.clone(), 0.0, None, false));

            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let rise = ease_out_cubic(t);
                let mut m = BTreeMap::new();
                m.insert("slabs".into(), BonePose { pos: [0.0, -0.22 + 0.34 * rise, 0.0], rot: [0.0, t * 140.0, 0.0], scale: [0.85 + 0.22 * (PI * t).sin(); 3] });
                m.insert("base".into(), BonePose { pos: [0.0; 3], rot: [0.0, -t * 160.0, 0.0], scale: [0.6 + 0.55 * rise, 1.0, 0.6 + 0.55 * rise] });
                poses.push(m);
            }
            true
        }

        // ==================== 济世谷 · 玄灵启明阵 (starlight_enlighten) ====================
        "starlight_enlighten" => {
            model.add_bone("constellation", Some("root"), [0.0, 0.16, 0.0], [0.0; 3]);
            model.add_bone("spires", Some("root"), [0.0, 0.26, 0.0], [0.0; 3]);

            let (v, f) = make_torus(0.60, 0.024, 24, 6, [0.0; 3], false);
            model.add_part(make_mesh_part("qiming_ring", "constellation", v, f, c_pri, mat_glow.clone(), 0.0, None, false));
            for i in 0..6 {
                let a = (i as f32 * 60.0).to_radians();
                let (v, f) = make_crystal(0.055, 0.42, 4, [0.46 * a.cos(), 0.24, 0.46 * a.sin()]);
                model.add_part(make_mesh_part(format!("star_spire_{i}"), "spires", v, f, c_core, mat_glow.clone(), 0.0, Some(c_sec), false));
            }
            let (v, f) = make_sphere(0.16, 0.16, 0.16, 8, 12, [0.0, 0.42, 0.0]);
            model.add_part(make_mesh_part("qiming_orb", "spires", v, f, c_sec, mat_glow.clone(), 0.0, None, false));

            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let mut m = BTreeMap::new();
                m.insert("constellation".into(), BonePose { pos: [0.0; 3], rot: [0.0, t * 240.0, 0.0], scale: [0.65 + 0.50 * (PI * t).sin(), 1.0, 0.65 + 0.50 * (PI * t).sin()] });
                m.insert("spires".into(), BonePose { pos: [0.0, 0.26 * t, 0.0], rot: [0.0, -t * 180.0, 0.0], scale: [1.0; 3] });
                poses.push(m);
            }
            true
        }

        // ==================== 济世谷专精 · 磐岳御兵盾 (aegis_monolith) ====================
        "aegis_monolith" => {
            model.add_bone("aegis", Some("root"), [0.0, 0.68, 0.0], [0.0; 3]);
            model.add_bone("rings", Some("root"), [0.0, 0.56, 0.0], [0.0; 3]);

            for i in 0..4 {
                let a = (i as f32 * 90.0).to_radians();
                let (v, f) = make_box(0.46, 0.86, 0.055, [0.56 * a.cos(), 0.0, 0.56 * a.sin()], 0.015);
                let v = xform_verts(v, [0.0; 3], [0.0, -(i as f32 * 90.0), 0.0], [1.0; 3]);
                model.add_part(make_mesh_part(format!("aegis_wall_{i}"), "aegis", v, f, c_pri, mat_shell.clone(), 0.0, Some(c_core), false));
            }
            for (idx, py) in [-0.36f32, 0.0, 0.36].into_iter().enumerate() {
                let (v, f) = make_torus(0.64, 0.032, 8, 8, [0.0, py, 0.0], false);
                model.add_part(make_mesh_part(format!("aegis_band_{idx}"), "rings", v, f, c_sec, mat_glow.clone(), 0.0, None, false));
            }

            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let drop = 0.42 * (1.0 - ease_out_cubic(t));
                let mut m = BTreeMap::new();
                m.insert("aegis".into(), BonePose { pos: [0.0, drop, 0.0], rot: [0.0, t * 90.0, 0.0], scale: [0.85 + 0.22 * (PI * t).sin(); 3] });
                m.insert("rings".into(), BonePose { pos: [0.0; 3], rot: [0.0, -t * 220.0, 0.0], scale: [0.75 + 0.35 * ease_out_cubic(t); 3] });
                poses.push(m);
            }
            true
        }

        // ==================== 济世谷专精 · 青莲业浪 (jade_lotus_surge) ====================
        "jade_lotus_surge" => {
            model.add_bone("surge", Some("root"), [0.0, 0.16, 0.0], [0.0; 3]);
            model.add_bone("lotus", Some("root"), [0.0, 0.24, 0.0], [0.0; 3]);

            // Turquoise-jade wrathful lotus tidal wave (100% distinct from crimson fire_lotus!)
            let (v, f) = make_crescent_arc(0.76, 0.36, -125.0, 125.0, 0.32, 20);
            model.add_part(make_mesh_part("jade_wave_outer", "surge", v, f, c_pri, mat_glow.clone(), 0.0, Some(c_core), false));
            let (v, f) = make_crescent_arc(0.52, 0.24, -105.0, 105.0, -0.22, 16);
            model.add_part(make_mesh_part("jade_wave_inner", "surge", v, f, c_sec, mat_glow.clone(), 0.0, None, false));
            add_lotus_tier(model, "wrath_jade_petal", "lotus", 8, 22.5, 0.36, 0.56, 0.16, 0.48, 0.13, c_pri, c_core, mat_glow);
            let (v, f) = make_torus(0.62, 0.032, 22, 6, [0.0; 3], false);
            model.add_part(make_mesh_part("jade_surge_ring", "surge", v, f, c_core, mat_glow.clone(), 0.0, None, false));

            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let s = (PI * t).sin();
                let mut m = BTreeMap::new();
                m.insert("surge".into(), BonePose { pos: [0.0; 3], rot: [0.0, t * 240.0, 0.0], scale: [0.5 + 0.92 * ease_out_cubic(t), 0.7 + 0.6 * s, 0.5 + 0.92 * ease_out_cubic(t)] });
                m.insert("lotus".into(), BonePose { pos: [0.0, 0.20 * s, 0.0], rot: [0.0, -t * 280.0, 0.0], scale: [0.45 + 0.85 * s; 3] });
                poses.push(m);
            }
            true
        }

        _ => false,
    }
}
