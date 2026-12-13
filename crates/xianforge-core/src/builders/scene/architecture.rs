//! Guofeng architecture, bridges, ramparts, halls, pavilions, and town buildings (12 types).

use std::f32::consts::TAU;

use crate::core::ir::{make_mesh_part, AssetModel};
use crate::core::math3d::Vec3;
use crate::core::palette::{adjust_rgb, hex_to_rgb, mix_rgb};
use crate::core::primitives::{
    make_box, make_crystal, make_cylinder, make_lathe, make_sphere, make_torus, xform_verts,
};

use super::SceneCtx;

pub(super) fn build_architecture(stype: &str, model: &mut AssetModel, ctx: &SceneCtx<'_>) -> bool {
    let SceneCtx { c_pri, c_sec, c_acc, c_stone, c_glow, mat_stone, mat_wood, mat_roof, mat_gold, mat_glow, .. } = ctx;
    let (c_pri, c_sec, c_acc, c_stone, c_glow) = (*c_pri, *c_sec, *c_acc, *c_stone, *c_glow);

    match stype {
        "pavilion" => {
            let (v, f) = make_cylinder(0.86, 0.84, 0.14, 6, 1.0, 0.0, true, true);
            model.add_part(make_mesh_part("base_step1", "root", v, f, adjust_rgb(c_stone, 0.85), mat_stone.clone(), 0.0, None, true));
            let (v, f) = make_cylinder(0.76, 0.74, 0.12, 6, 1.0, 0.14, true, true);
            model.add_part(make_mesh_part("base_step2", "root", v, f, c_stone, mat_stone.clone(), 0.0, None, true));

            for i in 0..6 {
                let ang = (i as f32 * 60.0 + 30.0).to_radians();
                let (px, pz) = (0.56 * ang.cos(), 0.56 * ang.sin());
                let (v, f) = make_cylinder(0.048, 0.044, 0.88, 10, 1.0, 0.26, true, true);
                let v = xform_verts(v, [px, 0.0, pz], [0.0; 3], [1.0; 3]);
                model.add_part(make_mesh_part(format!("pillar_{i}"), "root", v, f, c_pri, mat_wood.clone(), 0.18, None, false));
                let (v, f) = make_cylinder(0.072, 0.060, 0.08, 8, 1.0, 0.26, true, true);
                let v = xform_verts(v, [px, 0.0, pz], [0.0; 3], [1.0; 3]);
                model.add_part(make_mesh_part(format!("plinth_{i}"), "root", v, f, c_stone, mat_stone.clone(), 0.0, None, false));
            }
            let (v, f) = make_cylinder(0.60, 0.62, 0.11, 6, 1.0, 1.06, true, true);
            model.add_part(make_mesh_part("frieze", "root", v, f, c_pri, mat_wood.clone(), 0.0, None, true));

            let roof1_prof = [(1.02, 1.15), (0.94, 1.11), (0.72, 1.24), (0.48, 1.44)];
            let (v, f) = make_lathe(&roof1_prof, 6, 1.0, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part("roof_lower", "root", v, f, c_sec, mat_roof.clone(), 0.22, None, true));

            let roof2_prof = [(0.68, 1.46), (0.62, 1.43), (0.40, 1.56), (0.14, 1.76), (0.02, 1.82)];
            let (v, f) = make_lathe(&roof2_prof, 6, 1.0, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part("roof_upper", "root", v, f, mix_rgb(c_sec, Vec3::ONE, 0.08), mat_roof.clone(), 0.0, None, true));

            let finial_prof = [(0.06, 1.80), (0.085, 1.86), (0.04, 1.94), (0.055, 2.00), (0.008, 2.12)];
            let (v, f) = make_lathe(&finial_prof, 12, 1.0, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part("roof_finial", "root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));

            let (v, f) = make_sphere(0.11, 0.14, 0.11, 10, 14, [0.0, 0.92, 0.0]);
            model.add_part(make_mesh_part("pavilion_lantern", "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            true
        }

        "city_gate" => {
            // 仙城飞檐牌坊 / 主城朱红城门 (Grand 3-Bay Ceremonial Archway)
            for (idx, px) in [-1.18f32, -0.58, 0.58, 1.18].into_iter().enumerate() {
                let (v, f) = make_box(0.28, 0.24, 0.28, [px, 0.12, 0.0], 0.025);
                model.add_part(make_mesh_part(format!("gate_plinth_{idx}"), "root", v, f, c_stone, mat_stone.clone(), 0.0, None, true));
                let h = if idx == 1 || idx == 2 { 1.72 } else { 1.38 };
                let (v, f) = make_cylinder(0.088, 0.078, h, 12, 1.0, 0.24, true, true);
                let v = xform_verts(v, [px, 0.0, 0.0], [0.0; 3], [1.0; 3]);
                model.add_part(make_mesh_part(format!("gate_pillar_{idx}"), "root", v, f, c_pri, mat_wood.clone(), 0.18, None, false));
                if idx == 1 || idx == 2 {
                    let (v, f) = make_sphere(0.11, 0.14, 0.14, 8, 10, [px, 0.34, 0.16]);
                    model.add_part(make_mesh_part(format!("gate_drum_{idx}"), "root", v, f, adjust_rgb(c_stone, 0.92), mat_stone.clone(), 0.0, None, false));
                }
            }
            let (v, f) = make_box(2.58, 0.14, 0.20, [0.0, 1.54, 0.0], 0.016);
            model.add_part(make_mesh_part("gate_beam_low", "root", v, f, c_pri, mat_wood.clone(), 0.0, None, true));
            let (v, f) = make_box(1.36, 0.16, 0.22, [0.0, 1.90, 0.0], 0.016);
            model.add_part(make_mesh_part("gate_beam_high", "root", v, f, c_pri, mat_wood.clone(), 0.0, None, true));
            let (v, f) = make_box(0.68, 0.28, 0.06, [0.0, 1.72, 0.12], 0.012);
            model.add_part(make_mesh_part("gate_plaque_frame", "root", v, f, c_acc, mat_gold.clone(), 0.0, None, true));
            let (v, f) = make_box(0.56, 0.18, 0.07, [0.0, 1.72, 0.13], 0.006);
            model.add_part(make_mesh_part("gate_plaque_face", "root", v, f, adjust_rgb(c_sec, 0.55), mat_roof.clone(), 0.0, None, true));

            let (v, f) = make_box(1.64, 0.10, 0.62, [0.0, 2.02, 0.0], 0.02);
            model.add_part(make_mesh_part("gate_roof_center_base", "root", v, f, c_sec, mat_roof.clone(), 0.20, None, true));
            let (v, f) = make_box(1.34, 0.16, 0.40, [0.0, 2.14, 0.0], 0.02);
            model.add_part(make_mesh_part("gate_roof_center_top", "root", v, f, mix_rgb(c_sec, Vec3::ONE, 0.08), mat_roof.clone(), 0.0, None, true));
            let (v, f) = make_box(1.44, 0.07, 0.10, [0.0, 2.24, 0.0], 0.015);
            model.add_part(make_mesh_part("gate_ridge_center", "root", v, f, c_acc, mat_gold.clone(), 0.0, None, true));
            for (idx, side) in [-1.0f32, 1.0].into_iter().enumerate() {
                let (v, f) = make_box(0.84, 0.11, 0.48, [side * 0.96, 1.66, 0.0], 0.018);
                model.add_part(make_mesh_part(format!("gate_wing_roof_{idx}"), "root", v, f, c_sec, mat_roof.clone(), 0.0, None, true));
                let (v, f) = make_box(0.76, 0.06, 0.08, [side * 0.96, 1.75, 0.0], 0.012);
                model.add_part(make_mesh_part(format!("gate_wing_ridge_{idx}"), "root", v, f, c_acc, mat_gold.clone(), 0.0, None, true));
                let (v, f) = make_sphere(0.11, 0.14, 0.11, 10, 12, [side * 0.88, 1.24, 0.08]);
                model.add_part(make_mesh_part(format!("gate_lantern_{idx}"), "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            }
            true
        }

        "city_wall" => {
            // 仙城琉璃城墙段 (Modular Fortified Guofeng Rampart Segment)
            let (v, f) = make_box(1.62, 0.30, 0.62, [0.0, 0.15, 0.0], 0.02);
            model.add_part(make_mesh_part("wall_footing", "root", v, f, adjust_rgb(c_stone, 0.78), mat_stone.clone(), 0.22, None, true));
            let (v, f) = make_box(1.56, 0.92, 0.50, [0.0, 0.72, 0.0], 0.018);
            model.add_part(make_mesh_part("wall_body", "root", v, f, c_stone, mat_stone.clone(), 0.24, None, true));
            let (v, f) = make_box(1.64, 0.10, 0.58, [0.0, 1.22, 0.0], 0.015);
            model.add_part(make_mesh_part("wall_cornice", "root", v, f, c_sec, mat_roof.clone(), 0.0, None, true));
            for (idx, mx) in [-0.56f32, 0.0, 0.56].into_iter().enumerate() {
                let (v, f) = make_box(0.32, 0.26, 0.14, [mx, 1.38, 0.20], 0.012);
                model.add_part(make_mesh_part(format!("wall_merlon_f_{idx}"), "root", v, f, c_stone, mat_stone.clone(), 0.0, None, true));
                let (v, f) = make_box(0.35, 0.06, 0.18, [mx, 1.53, 0.20], 0.008);
                model.add_part(make_mesh_part(format!("wall_cap_f_{idx}"), "root", v, f, c_sec, mat_roof.clone(), 0.0, None, true));
                let (v, f) = make_box(0.32, 0.20, 0.12, [mx, 1.35, -0.20], 0.012);
                model.add_part(make_mesh_part(format!("wall_merlon_b_{idx}"), "root", v, f, adjust_rgb(c_stone, 0.9), mat_stone.clone(), 0.0, None, true));
            }
            let (v, f) = make_box(1.58, 0.07, 0.52, [0.0, 0.68, 0.0], 0.008);
            model.add_part(make_mesh_part("wall_trim", "root", v, f, c_pri, mat_wood.clone(), 0.0, None, true));
            let (v, f) = make_sphere(0.08, 0.10, 0.08, 8, 10, [0.0, 1.00, 0.30]);
            model.add_part(make_mesh_part("wall_sconce_glow", "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            true
        }

        "palace_hall" => {
            // 重檐歇山仙殿 / 宗门大殿 (Monumental Double-Eave Imperial Palace Hall)
            let (v, f) = make_box(2.36, 0.20, 1.56, [0.0, 0.10, 0.0], 0.025);
            model.add_part(make_mesh_part("hall_dais1", "root", v, f, adjust_rgb(c_stone, 0.86), mat_stone.clone(), 0.18, None, true));
            let (v, f) = make_box(2.14, 0.18, 1.36, [0.0, 0.29, 0.0], 0.022);
            model.add_part(make_mesh_part("hall_dais2", "root", v, f, c_stone, mat_stone.clone(), 0.0, None, true));
            let (v, f) = make_box(0.76, 0.26, 0.34, [0.0, 0.16, 0.82], 0.014);
            model.add_part(make_mesh_part("hall_steps", "root", v, f, mix_rgb(c_stone, Vec3::ONE, 0.12), mat_stone.clone(), 0.0, None, true));

            let (v, f) = make_box(1.76, 0.96, 1.02, [0.0, 0.86, 0.0], 0.02);
            model.add_part(make_mesh_part("hall_core", "root", v, f, adjust_rgb(c_pri, 0.82), mat_wood.clone(), 0.20, None, true));
            let (v, f) = make_box(0.48, 0.68, 0.08, [0.0, 0.72, 0.52], 0.01);
            model.add_part(make_mesh_part("hall_door", "root", v, f, c_acc, mat_gold.clone(), 0.0, None, true));
            for (idx, wx) in [-0.56f32, 0.56].into_iter().enumerate() {
                let (v, f) = make_box(0.32, 0.36, 0.08, [wx, 0.88, 0.51], 0.008);
                model.add_part(make_mesh_part(format!("hall_win_{idx}"), "root", v, f, c_glow, mat_glow.clone(), 0.0, None, true));
            }
            for (idx, px) in [-0.88f32, -0.34, 0.34, 0.88].into_iter().enumerate() {
                let (v, f) = make_cylinder(0.062, 0.056, 0.98, 10, 1.0, 0.38, true, true);
                let v = xform_verts(v, [px, 0.0, 0.58], [0.0; 3], [1.0; 3]);
                model.add_part(make_mesh_part(format!("hall_col_{idx}"), "root", v, f, c_pri, mat_wood.clone(), 0.0, None, false));
            }

            let (v, f) = make_box(2.44, 0.14, 1.62, [0.0, 1.40, 0.0], 0.03);
            model.add_part(make_mesh_part("hall_roof_l1", "root", v, f, c_sec, mat_roof.clone(), 0.22, None, true));
            let (v, f) = make_box(2.08, 0.18, 1.28, [0.0, 1.56, 0.0], 0.03);
            model.add_part(make_mesh_part("hall_roof_l2", "root", v, f, mix_rgb(c_sec, Vec3::ONE, 0.06), mat_roof.clone(), 0.0, None, true));
            let (v, f) = make_box(1.52, 0.32, 0.86, [0.0, 1.78, 0.0], 0.02);
            model.add_part(make_mesh_part("hall_clerestory", "root", v, f, c_pri, mat_wood.clone(), 0.0, None, true));
            let (v, f) = make_box(1.94, 0.14, 1.18, [0.0, 1.98, 0.0], 0.03);
            model.add_part(make_mesh_part("hall_roof_u1", "root", v, f, c_sec, mat_roof.clone(), 0.0, None, true));
            let (v, f) = make_box(1.48, 0.22, 0.78, [0.0, 2.14, 0.0], 0.03);
            model.add_part(make_mesh_part("hall_roof_u2", "root", v, f, mix_rgb(c_sec, Vec3::ONE, 0.10), mat_roof.clone(), 0.0, None, true));
            let (v, f) = make_box(1.56, 0.09, 0.12, [0.0, 2.28, 0.0], 0.018);
            model.add_part(make_mesh_part("hall_ridge", "root", v, f, c_acc, mat_gold.clone(), 0.0, None, true));
            for (idx, sx) in [-0.74f32, 0.74].into_iter().enumerate() {
                let (v, f) = make_crystal(0.07, 0.22, 5, [sx, 2.38, 0.0]);
                model.add_part(make_mesh_part(format!("hall_chiwen_{idx}"), "root", v, f, c_acc, mat_gold.clone(), 0.0, None, true));
            }
            let (v, f) = make_sphere(0.11, 0.14, 0.11, 10, 12, [0.0, 2.42, 0.0]);
            model.add_part(make_mesh_part("hall_finial_orb", "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            true
        }

        "stone_bridge" => {
            // 汉白玉拱桥 (Carved White-Marble Arched Guofeng Bridge)
            let segments = [
                (-0.78f32, 0.08f32, 12.0f32),
                (-0.40, 0.20, 7.0),
                (0.0, 0.26, 0.0),
                (0.40, 0.20, -7.0),
                (0.78, 0.08, -12.0),
            ];
            for (idx, (sx, sy, rz)) in segments.into_iter().enumerate() {
                let (v, f) = make_box(0.44, 0.12, 0.92, [0.0; 3], 0.015);
                let v = xform_verts(v, [sx, sy, 0.0], [0.0, 0.0, rz], [1.0; 3]);
                model.add_part(make_mesh_part(format!("bridge_deck_{idx}"), "root", v, f, c_stone, mat_stone.clone(), 0.16, None, true));
                for (sidx, sz) in [-0.42f32, 0.42].into_iter().enumerate() {
                    let (v, f) = make_box(0.44, 0.24, 0.07, [0.0; 3], 0.01);
                    let v = xform_verts(v, [sx, sy + 0.18, sz], [0.0, 0.0, rz], [1.0; 3]);
                    model.add_part(make_mesh_part(format!("bridge_rail_{idx}_{sidx}"), "root", v, f, mix_rgb(c_stone, Vec3::ONE, 0.10), mat_stone.clone(), 0.0, None, true));
                    let (v, f) = make_cylinder(0.048, 0.042, 0.34, 8, 1.0, 0.0, true, true);
                    let v = xform_verts(v, [sx, sy + 0.04, sz], [0.0; 3], [1.0; 3]);
                    model.add_part(make_mesh_part(format!("bridge_post_{idx}_{sidx}"), "root", v, f, c_stone, mat_stone.clone(), 0.0, None, false));
                    let (v, f) = make_sphere(0.056, 0.068, 0.056, 8, 10, [sx, sy + 0.41, sz]);
                    model.add_part(make_mesh_part(format!("bridge_bud_{idx}_{sidx}"), "root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
                }
            }
            for (idx, sx) in [-0.88f32, 0.88].into_iter().enumerate() {
                let (v, f) = make_box(0.28, 0.28, 0.96, [sx, -0.04, 0.0], 0.015);
                model.add_part(make_mesh_part(format!("bridge_abut_{idx}"), "root", v, f, adjust_rgb(c_stone, 0.80), mat_stone.clone(), 0.0, None, true));
            }
            true
        }

        "wood_bridge" => {
            // 九曲朱栏木栈桥 (Vermilion Lakeside Timber Bridge)
            let wood = hex_to_rgb("#8C5633");
            for i in 0..7 {
                let px = -0.84 + i as f32 * 0.28;
                let (v, f) = make_box(0.24, 0.08, 0.86, [px, 0.14, 0.0], 0.01);
                model.add_part(make_mesh_part(format!("wbridge_plank_{i}"), "root", v, f, adjust_rgb(wood, if i % 2 == 0 { 1.0 } else { 0.92 }), mat_wood.clone(), 0.18, None, true));
            }
            for (sidx, sz) in [-0.40f32, 0.40].into_iter().enumerate() {
                let (v, f) = make_box(1.92, 0.06, 0.06, [0.0, 0.48, sz], 0.008);
                model.add_part(make_mesh_part(format!("wbridge_toprail_{sidx}"), "root", v, f, c_pri, mat_wood.clone(), 0.0, None, true));
                let (v, f) = make_box(1.92, 0.05, 0.05, [0.0, 0.30, sz], 0.006);
                model.add_part(make_mesh_part(format!("wbridge_midrail_{sidx}"), "root", v, f, c_pri, mat_wood.clone(), 0.0, None, true));
                for (pidx, px) in [-0.86f32, 0.0, 0.86].into_iter().enumerate() {
                    let (v, f) = make_cylinder(0.045, 0.045, 0.72, 8, 1.0, -0.16, true, true);
                    let v = xform_verts(v, [px, 0.0, sz], [0.0; 3], [1.0; 3]);
                    model.add_part(make_mesh_part(format!("wbridge_post_{sidx}_{pidx}"), "root", v, f, c_pri, mat_wood.clone(), 0.0, None, false));
                    let (v, f) = make_sphere(0.055, 0.055, 0.055, 8, 10, [px, 0.58, sz]);
                    model.add_part(make_mesh_part(format!("wbridge_cap_{sidx}_{pidx}"), "root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
                }
            }
            true
        }

        "jade_railing" => {
            // 汉白玉雕花栏杆 (Plaza Terrace Balustrade — 1.28u span aligns seamlessly to 1.25u tile grid)
            let (v, f) = make_box(1.28, 0.12, 0.22, [0.0, 0.06, 0.0], 0.014);
            model.add_part(make_mesh_part("rail_base", "root", v, f, adjust_rgb(c_stone, 0.90), mat_stone.clone(), 0.14, None, true));
            let (v, f) = make_box(1.18, 0.34, 0.10, [0.0, 0.28, 0.0], 0.012);
            model.add_part(make_mesh_part("rail_panel", "root", v, f, c_stone, mat_stone.clone(), 0.0, None, true));
            let (v, f) = make_box(1.26, 0.08, 0.16, [0.0, 0.48, 0.0], 0.012);
            model.add_part(make_mesh_part("rail_hand", "root", v, f, mix_rgb(c_stone, Vec3::ONE, 0.12), mat_stone.clone(), 0.0, None, true));
            for (idx, px) in [-0.57f32, 0.0, 0.57].into_iter().enumerate() {
                let (v, f) = make_box(0.14, 0.56, 0.16, [px, 0.28, 0.0], 0.014);
                model.add_part(make_mesh_part(format!("rail_post_{idx}"), "root", v, f, c_stone, mat_stone.clone(), 0.0, None, true));
                let (v, f) = make_sphere(0.068, 0.085, 0.068, 8, 10, [px, 0.62, 0.0]);
                model.add_part(make_mesh_part(format!("rail_finial_{idx}"), "root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            }
            true
        }

        "stone_stairs" => {
            // 青玉石阶 (Carved 5-Step Marble Staircase ascending cleanly from +Z foot to -Z terrace top)
            // At scale=1.05: top step reaches y=0.40*1.05=0.420 (exact flush terrace height) and spans z=[-0.60,+0.60]
            for i in 0..5 {
                let t = i as f32;
                let h = 0.08 + t * 0.08;
                let pz = 0.45 - t * 0.225;
                let (v, f) = make_box(1.02, h, 0.245, [0.0, h * 0.5, pz], 0.01);
                let step_col = mix_rgb(c_stone, c_pri, 0.10 + t * 0.02);
                model.add_part(make_mesh_part(format!("stair_step_{i}"), "root", v, f, step_col, mat_stone.clone(), 0.14, None, true));
            }
            for (idx, sx) in [-0.55f32, 0.55].into_iter().enumerate() {
                // Stepped solid cheek wall plinths so cheeks never float above ground at the high -Z end
                for k in 0..5 {
                    let kt = k as f32;
                    let kh = 0.16 + kt * 0.08;
                    let kz = 0.45 - kt * 0.225;
                    let (v, f) = make_box(0.12, kh, 0.245, [sx, kh * 0.5, kz], 0.008);
                    model.add_part(make_mesh_part(format!("stair_cheek_base_{idx}_{k}"), "root", v, f, adjust_rgb(c_stone, 0.92), mat_stone.clone(), 0.0, None, true));
                }
                // Sloped marble coping rail: +19.5° around +X rises cleanly from +Z (low) to -Z (high)!
                let (v, f) = make_box(0.14, 0.10, 1.14, [0.0; 3], 0.012);
                let v = xform_verts(v, [sx, 0.38, 0.0], [19.5, 0.0, 0.0], [1.0; 3]);
                model.add_part(make_mesh_part(format!("stair_cheek_{idx}"), "root", v, f, mix_rgb(c_stone, Vec3::ONE, 0.12), mat_stone.clone(), 0.0, None, true));
                // Lower (+Z) newel post & golden orb
                let (v, f) = make_box(0.14, 0.26, 0.14, [sx, 0.13, 0.52], 0.012);
                model.add_part(make_mesh_part(format!("stair_post_lo_{idx}"), "root", v, f, c_stone, mat_stone.clone(), 0.0, None, true));
                let (v, f) = make_sphere(0.062, 0.075, 0.062, 8, 10, [sx, 0.31, 0.52]);
                model.add_part(make_mesh_part(format!("stair_newel_{idx}"), "root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
                // Upper (-Z) newel post & golden orb (aligns with terrace balustrade height!)
                let (v, f) = make_box(0.14, 0.62, 0.14, [sx, 0.31, -0.52], 0.012);
                model.add_part(make_mesh_part(format!("stair_post_hi_{idx}"), "root", v, f, c_stone, mat_stone.clone(), 0.0, None, true));
                let (v, f) = make_sphere(0.062, 0.075, 0.062, 8, 10, [sx, 0.67, -0.52]);
                model.add_part(make_mesh_part(format!("stair_newel_hi_{idx}"), "root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            }
            true
        }

        "inn_house" => {
            // 国风商铺/客栈屋宇 (2-Story Timber Guofeng Town Building)
            let plaster = hex_to_rgb("#E8E1D3");
            let (v, f) = make_box(1.56, 0.18, 1.18, [0.0, 0.09, 0.0], 0.02);
            model.add_part(make_mesh_part("inn_base", "root", v, f, c_stone, mat_stone.clone(), 0.0, None, true));
            let (v, f) = make_box(1.42, 0.84, 1.02, [0.0, 0.60, 0.0], 0.018);
            model.add_part(make_mesh_part("inn_floor1", "root", v, f, plaster, mat_stone.clone(), 0.18, None, true));
            for (idx, (sx, sz)) in [(-0.70f32, 0.50f32), (0.70, 0.50), (-0.70, -0.50), (0.70, -0.50)].into_iter().enumerate() {
                let (v, f) = make_cylinder(0.05, 0.05, 1.56, 8, 1.0, 0.18, true, true);
                let v = xform_verts(v, [sx, 0.0, sz], [0.0; 3], [1.0; 3]);
                model.add_part(make_mesh_part(format!("inn_timber_{idx}"), "root", v, f, c_pri, mat_wood.clone(), 0.0, None, false));
            }
            let (v, f) = make_box(0.38, 0.56, 0.06, [0.0, 0.46, 0.52], 0.008);
            model.add_part(make_mesh_part("inn_door", "root", v, f, c_pri, mat_wood.clone(), 0.0, None, true));
            let (v, f) = make_box(1.58, 0.08, 0.44, [0.0; 3], 0.014);
            let v = xform_verts(v, [0.0, 0.96, 0.66], [16.0, 0.0, 0.0], [1.0; 3]);
            model.add_part(make_mesh_part("inn_awning", "root", v, f, c_sec, mat_roof.clone(), 0.0, None, true));
            let (v, f) = make_box(1.36, 0.66, 0.96, [0.0, 1.32, 0.0], 0.018);
            model.add_part(make_mesh_part("inn_floor2", "root", v, f, mix_rgb(plaster, c_pri, 0.12), mat_wood.clone(), 0.0, None, true));
            for (idx, wx) in [-0.36f32, 0.36].into_iter().enumerate() {
                let (v, f) = make_box(0.28, 0.28, 0.06, [wx, 1.34, 0.49], 0.006);
                model.add_part(make_mesh_part(format!("inn_win_{idx}"), "root", v, f, c_glow, mat_glow.clone(), 0.0, None, true));
            }
            let (v, f) = make_box(1.76, 0.14, 1.28, [0.0, 1.70, 0.0], 0.025);
            model.add_part(make_mesh_part("inn_roof1", "root", v, f, c_sec, mat_roof.clone(), 0.20, None, true));
            let (v, f) = make_box(1.38, 0.20, 0.84, [0.0, 1.86, 0.0], 0.025);
            model.add_part(make_mesh_part("inn_roof2", "root", v, f, mix_rgb(c_sec, Vec3::ONE, 0.08), mat_roof.clone(), 0.0, None, true));
            let (v, f) = make_box(1.44, 0.07, 0.10, [0.0, 1.98, 0.0], 0.012);
            model.add_part(make_mesh_part("inn_ridge", "root", v, f, c_acc, mat_gold.clone(), 0.0, None, true));
            let (v, f) = make_sphere(0.095, 0.12, 0.095, 8, 10, [0.60, 0.72, 0.74]);
            model.add_part(make_mesh_part("inn_lantern", "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            true
        }

        "bell_tower" => {
            // 仙城钟鼓观星楼 (2-Story Octagonal Belfry & Observatory Spire)
            let (v, f) = make_cylinder(0.88, 0.82, 0.36, 8, 1.0, 0.0, true, true);
            model.add_part(make_mesh_part("tower_plinth", "root", v, f, c_stone, mat_stone.clone(), 0.18, None, true));
            let (v, f) = make_cylinder(0.66, 0.62, 0.82, 8, 1.0, 0.36, true, true);
            model.add_part(make_mesh_part("tower_story1", "root", v, f, adjust_rgb(c_pri, 0.84), mat_wood.clone(), 0.18, None, true));
            let roof1_prof = [(1.04, 1.18), (0.94, 1.15), (0.64, 1.38)];
            let (v, f) = make_lathe(&roof1_prof, 8, 1.0, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part("tower_eave1", "root", v, f, c_sec, mat_roof.clone(), 0.20, None, true));
            for i in 0..6 {
                let a = (i as f32 * 60.0).to_radians();
                let (v, f) = make_cylinder(0.044, 0.040, 0.76, 8, 1.0, 1.34, true, true);
                let v = xform_verts(v, [0.46 * a.cos(), 0.0, 0.46 * a.sin()], [0.0; 3], [1.0; 3]);
                model.add_part(make_mesh_part(format!("tower_col_{i}"), "root", v, f, c_pri, mat_wood.clone(), 0.0, None, false));
            }
            let bell_prof = [(0.24, 1.48), (0.20, 1.66), (0.16, 1.88), (0.06, 1.98)];
            let (v, f) = make_lathe(&bell_prof, 16, 1.0, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part("tower_bell", "root", v, f, c_acc, mat_gold.clone(), 0.16, None, false));
            let roof2_prof = [(0.86, 2.08), (0.76, 2.05), (0.42, 2.32), (0.08, 2.58)];
            let (v, f) = make_lathe(&roof2_prof, 8, 1.0, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part("tower_spire", "root", v, f, c_sec, mat_roof.clone(), 0.0, None, true));
            let (v, f) = make_torus(0.30, 0.022, 22, 6, [0.0, 2.66, 0.0], true);
            model.add_part(make_mesh_part("tower_astro_ring", "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            true
        }

        "guild_hall" => {
            // 帮派聚义金殿 (Wide Grand Double-Eave Guild Manor Hall)
            let (v, f) = make_box(2.56, 0.30, 1.72, [0.0, 0.15, 0.0], 0.03);
            model.add_part(make_mesh_part("gh_base", "root", v, f, c_stone, mat_stone.clone(), 0.20, None, true));
            let (v, f) = make_box(2.12, 1.12, 1.32, [0.0, 0.86, 0.0], 0.02);
            model.add_part(make_mesh_part("gh_walls", "root", v, f, c_pri, mat_wood.clone(), 0.16, None, true));
            let (v, f) = make_box(2.68, 0.32, 1.82, [0.0, 1.54, 0.0], 0.04);
            model.add_part(make_mesh_part("gh_roof1", "root", v, f, c_acc, mat_gold.clone(), 0.14, None, true));
            let (v, f) = make_box(1.94, 0.44, 1.18, [0.0, 1.96, 0.0], 0.05);
            model.add_part(make_mesh_part("gh_roof2", "root", v, f, c_sec, mat_roof.clone(), 0.14, None, true));
            let (v, f) = make_box(0.76, 0.26, 0.08, [0.0, 1.28, 0.70], 0.01);
            model.add_part(make_mesh_part("gh_plaque", "root", v, f, c_acc, mat_gold.clone(), 0.0, None, true));
            true
        }

        "citadel_gatehouse" => {
            // 双层城门楼 (Monumental Two-Story Fortress Gatehouse & Watchtower)
            for (idx, side) in [-1.0f32, 1.0].into_iter().enumerate() {
                let (v, f) = make_box(0.84, 1.38, 1.12, [side * 0.96, 0.69, 0.0], 0.03);
                model.add_part(make_mesh_part(format!("cgh_bastion_{idx}"), "root", v, f, c_stone, mat_stone.clone(), 0.24, None, true));
            }
            let (v, f) = make_box(2.76, 0.44, 1.16, [0.0, 1.48, 0.0], 0.03);
            model.add_part(make_mesh_part("cgh_bridge", "root", v, f, adjust_rgb(c_stone, 0.88), mat_stone.clone(), 0.22, None, true));
            let (v, f) = make_box(1.96, 0.78, 0.92, [0.0, 2.08, 0.0], 0.02);
            model.add_part(make_mesh_part("cgh_tower", "root", v, f, c_pri, mat_wood.clone(), 0.16, None, true));
            let (v, f) = make_box(2.42, 0.34, 1.34, [0.0, 2.62, 0.0], 0.04);
            model.add_part(make_mesh_part("cgh_roof", "root", v, f, c_sec, mat_roof.clone(), 0.16, None, true));
            true
        }

        _ => false,
    }
}
