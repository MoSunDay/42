//! Parametric Q-style 3D Pets & Monsters builder (仙灵泡泡 / 九尾灵狐 / 大海龟 / 灵渊小神龙 / 玄武墨玉机关灵兽).

use std::collections::BTreeMap;
use std::f32::consts::{PI, TAU};

use crate::core::data::Value;
use crate::core::ir::{make_mesh_part, AssetModel, MaterialSpec, ShaderType};
use crate::core::math3d::Vec3;
use crate::core::palette::{adjust_rgb, hex_to_rgb, mix_rgb};
use crate::core::primitives::{
    make_almond_patch, make_capsule, make_crystal, make_extruded_polygon, make_face_arc,
    make_lathe, make_sphere, make_torus, make_tube, xform_verts,
};

use crate::builders::animations::build_creature_animations;
use crate::builders::append_extra_parts;

pub fn build_creature(bp: &Value) -> AssetModel {
    let asset_id = bp.get_str("id", "pet_unknown");
    let name = bp.get_str("name", &asset_id);
    let cfg = bp.get("creature").cloned().unwrap_or_else(Value::empty_map);
    let archetype = cfg.get_str("archetype", "paopao").to_lowercase();

    let mut palette: BTreeMap<String, String> = [
        ("primary", "#FF9EC4"),
        ("secondary", "#FFF5FA"),
        ("accent", "#F7C948"),
        ("eye", "#2D2345"),
        ("blush", "#FF6B8B"),
        ("glow", "#7DD3FC"),
    ]
    .iter()
    .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
    .collect();
    if let Some(pm) = bp.get("palette").and_then(|v| v.as_map()) {
        for (k, v) in pm {
            if let Some(s) = v.as_str() {
                palette.insert(k.clone(), s.to_string());
            }
        }
    }

    let c_pri = hex_to_rgb(&palette["primary"]);
    let c_sec = hex_to_rgb(&palette["secondary"]);
    let c_acc = hex_to_rgb(&palette["accent"]);
    let c_eye = hex_to_rgb(&palette["eye"]);
    let c_blush = hex_to_rgb(&palette["blush"]);
    let c_glow = hex_to_rgb(&palette["glow"]);

    let mat_body = MaterialSpec { name: "creature_body".into(), shader: ShaderType::Cloth, roughness: 0.45, ..Default::default() };
    let mat_jade = MaterialSpec::jade("creature_jade", 0.08);
    let mat_face = MaterialSpec::face_unlit("creature_face");
    let mat_gold = MaterialSpec::gold("creature_gold");
    let mat_glow = MaterialSpec::glow("creature_glow", 0.82, 1.0, false);

    let mut model = AssetModel::new(&asset_id, name, "creature");
    model.description = bp.get_str("description", "");
    model.palette = palette.clone();
    model.render_meta = bp.get("render").cloned().unwrap_or_else(Value::empty_map);
    model.add_bone("root", None, [0.0; 3], [0.0; 3]);

    match archetype.as_str() {
        "paopao" => {
            model.add_bone("body", Some("root"), [0.0, 0.34, 0.0], [0.0; 3]);
            model.add_bone("wing_l", Some("body"), [0.30, 0.05, -0.04], [0.0; 3]);
            model.add_bone("wing_r", Some("body"), [-0.30, 0.05, -0.04], [0.0; 3]);
            model.add_bone("crown", Some("body"), [0.0, 0.29, 0.0], [0.0; 3]);

            let (rx, ry, rz) = (0.32f32, 0.29f32, 0.30f32);
            let (v, f) = make_sphere(rx, ry, rz, 18, 26, [0.0; 3]);
            model.add_part(make_mesh_part("paopao_body", "body", v, f, c_pri, mat_jade.clone(), 0.14, Some(mix_rgb(c_pri, c_sec, 0.55)), false));

            // Flush cream belly patch
            let (v, f) = make_almond_patch(rx + 0.005, ry + 0.005, rz + 0.005, PI * 0.5, 0.72, PI * 0.68, 0.45, 0.0, 0.0, [0.0; 3]);
            model.add_part(make_mesh_part("paopao_belly", "body", v, f, c_sec, mat_face.clone(), 0.0, None, false));

            // Big starry eyes + specular highlights + blush + cute smile arc
            for (side, tag) in [(-1.0f32, "r"), (1.0f32, "l")] {
                let th = PI * 0.5 + side * 0.36;
                let (v, f) = make_almond_patch(rx + 0.008, ry + 0.008, rz + 0.008, th, 0.26, PI * 0.48, 0.27, 0.12, 0.0, [0.0; 3]);
                model.add_part(make_mesh_part(format!("eye_{tag}"), "body", v, f, c_eye, mat_face.clone(), 0.0, None, false));
                let (v, f) = make_almond_patch(rx + 0.013, ry + 0.013, rz + 0.013, th + 0.05, 0.095, PI * 0.43, 0.10, 0.0, 0.0, [0.0; 3]);
                model.add_part(make_mesh_part(format!("eye_hi_{tag}"), "body", v, f, Vec3::ONE, mat_face.clone(), 0.0, None, false));
                let (v, f) = make_almond_patch(rx + 0.007, ry + 0.007, rz + 0.007, th + side * 0.17, 0.20, PI * 0.59, 0.10, 0.0, 0.0, [0.0; 3]);
                model.add_part(make_mesh_part(format!("blush_{tag}"), "body", v, f, c_blush, mat_face.clone(), 0.0, None, false));
            }
            let (v, f) = make_face_arc(rx + 0.010, ry + 0.010, rz + 0.010, PI * 0.5 - 0.09, PI * 0.5 + 0.09, PI * 0.57, -0.025, 0.026, 0.0, [0.0; 3]);
            model.add_part(make_mesh_part("mouth", "body", v, f, Vec3::new(0.76, 0.28, 0.38), mat_face.clone(), 0.0, None, false));

            // Stubby angel wings
            let wing_poly = [(0.0f32, 0.0f32), (0.14, 0.10), (0.20, 0.04), (0.15, -0.06), (0.04, -0.07)];
            for (side, bname) in [(1.0f32, "wing_l"), (-1.0f32, "wing_r")] {
                let mut poly: Vec<(f32, f32)> = wing_poly.iter().map(|&(x, y)| (side * x, y)).collect();
                if side < 0.0 {
                    poly.reverse();
                }
                let (v, f) = make_extruded_polygon(&poly, 0.032, 0.0);
                model.add_part(make_mesh_part(format!("{bname}_mesh"), bname, v, f, c_sec, mat_body.clone(), 0.0, None, false));
            }

            let (v, f) = make_torus(0.14, 0.022, 18, 8, [0.0, 0.06, 0.0], false);
            model.add_part(make_mesh_part("crown_halo", "crown", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_crystal(0.045, 0.10, 6, [0.0, 0.08, 0.0]);
            model.add_part(make_mesh_part("crown_gem", "crown", v, f, c_glow, mat_glow.clone(), 0.0, None, true));
        }

        "linghu" => {
            model.add_bone("body", Some("root"), [0.0, 0.30, 0.0], [0.0; 3]);
            model.add_bone("head", Some("body"), [0.0, 0.16, 0.22], [0.0; 3]);
            model.add_bone("ear_l", Some("head"), [0.12, 0.18, -0.02], [0.0; 3]);
            model.add_bone("ear_r", Some("head"), [-0.12, 0.18, -0.02], [0.0; 3]);
            model.add_bone("tail", Some("body"), [0.0, 0.06, -0.24], [0.0; 3]);
            model.add_bone("leg_fl", Some("body"), [0.11, -0.08, 0.15], [0.0; 3]);
            model.add_bone("leg_fr", Some("body"), [-0.11, -0.08, 0.15], [0.0; 3]);
            model.add_bone("leg_bl", Some("body"), [0.11, -0.08, -0.14], [0.0; 3]);
            model.add_bone("leg_br", Some("body"), [-0.11, -0.08, -0.14], [0.0; 3]);

            let (v, f) = make_sphere(0.19, 0.16, 0.27, 12, 18, [0.0; 3]);
            model.add_part(make_mesh_part("fox_torso", "body", v, f, c_pri, mat_body.clone(), 0.18, None, false));
            let (v, f) = make_sphere(0.17, 0.14, 0.14, 10, 14, [0.0, 0.02, 0.19]);
            model.add_part(make_mesh_part("fox_ruff", "body", v, f, c_sec, mat_body.clone(), 0.0, None, false));

            for bname in ["leg_fl", "leg_fr", "leg_bl", "leg_br"] {
                let (v, f) = make_capsule(0.052, 0.22, 10, -0.22, Some(0.058));
                model.add_part(make_mesh_part(format!("{bname}_mesh"), bname, v, f, c_pri, mat_body.clone(), 0.2, None, false));
                let (v, f) = make_sphere(0.056, 0.036, 0.068, 8, 10, [0.0, -0.19, 0.02]);
                model.add_part(make_mesh_part(format!("{bname}_paw"), bname, v, f, c_sec, mat_body.clone(), 0.0, None, false));
            }

            let hc = [0.0, 0.08, 0.02];
            let (v, f) = make_sphere(0.22, 0.19, 0.20, 14, 20, hc);
            model.add_part(make_mesh_part("fox_head", "head", v, f, c_pri, mat_body.clone(), 0.12, None, false));
            let (v, f) = make_sphere(0.095, 0.072, 0.11, 8, 12, [0.0, 0.02, 0.19]);
            model.add_part(make_mesh_part("fox_snout", "head", v, f, c_sec, mat_body.clone(), 0.0, None, false));
            let (v, f) = make_sphere(0.028, 0.022, 0.024, 6, 8, [0.0, 0.048, 0.285]);
            model.add_part(make_mesh_part("fox_nose", "head", v, f, Vec3::new(0.15, 0.12, 0.18), mat_face.clone(), 0.0, None, false));

            for (side, tag) in [(-1.0f32, "r"), (1.0f32, "l")] {
                let th = PI * 0.5 + side * 0.42;
                let (v, f) = make_almond_patch(0.226, 0.196, 0.206, th, 0.26, PI * 0.50, 0.24, 0.28, -side * 0.14, hc);
                model.add_part(make_mesh_part(format!("fox_eye_{tag}"), "head", v, f, c_eye, mat_face.clone(), 0.0, None, false));
                let (v, f) = make_almond_patch(0.232, 0.202, 0.212, th + 0.05, 0.09, PI * 0.45, 0.10, 0.0, 0.0, hc);
                model.add_part(make_mesh_part(format!("fox_eye_hi_{tag}"), "head", v, f, Vec3::ONE, mat_face.clone(), 0.0, None, false));
            }
            let (v, f) = make_almond_patch(0.226, 0.196, 0.206, PI * 0.5, 0.11, PI * 0.35, 0.17, 0.3, 0.0, hc);
            model.add_part(make_mesh_part("fox_mark", "head", v, f, c_acc, mat_face.clone(), 0.0, None, false));

            for (side, bname) in [(1.0f32, "ear_l"), (-1.0f32, "ear_r")] {
                let (v, f) = make_tube(
                    &[Vec3::ZERO, Vec3::new(side * 0.05, 0.13, 0.0), Vec3::new(side * 0.10, 0.25, -0.02)],
                    &[0.068, 0.048, 0.010],
                    8,
                    3,
                    0.55,
                    true,
                );
                model.add_part(make_mesh_part(format!("{bname}_outer"), bname, v, f, c_pri, mat_body.clone(), 0.0, Some(c_glow), false));
            }

            let tail_count = cfg.get_i64("tail_count", 3).clamp(1, 9) as usize;
            for ti in 0..tail_count {
                let spread = (ti as f32 - (tail_count as f32 - 1.0) * 0.5) * 0.22;
                let (v, f) = make_tube(
                    &[
                        Vec3::ZERO,
                        Vec3::new(spread * 0.7, 0.12, -0.18),
                        Vec3::new(spread * 1.4, 0.34, -0.32),
                        Vec3::new(spread * 1.6, 0.48, -0.22),
                    ],
                    &[0.052, 0.095, 0.105, 0.022],
                    10,
                    4,
                    1.0,
                    true,
                );
                model.add_part(make_mesh_part(
                    format!("fox_tail_{ti}"),
                    "tail",
                    v,
                    f,
                    c_pri,
                    mat_body.clone(),
                    0.0,
                    Some(mix_rgb(c_sec, c_glow, 0.5)),
                    false,
                ));
            }
        }

        "turtle" => {
            model.add_bone("body", Some("root"), [0.0, 0.24, 0.0], [0.0; 3]);
            model.add_bone("head", Some("body"), [0.0, 0.06, 0.28], [0.0; 3]);
            model.add_bone("tail", Some("body"), [0.0, -0.04, -0.28], [0.0; 3]);
            model.add_bone("leg_fl", Some("body"), [0.20, -0.08, 0.16], [0.0; 3]);
            model.add_bone("leg_fr", Some("body"), [-0.20, -0.08, 0.16], [0.0; 3]);
            model.add_bone("leg_bl", Some("body"), [0.19, -0.08, -0.15], [0.0; 3]);
            model.add_bone("leg_br", Some("body"), [-0.19, -0.08, -0.15], [0.0; 3]);

            let (mut v, f) = make_sphere(0.30, 0.22, 0.34, 12, 16, [0.0, 0.05, -0.02]);
            for p in &mut v {
                if p.y < -0.05 {
                    p.y = -0.05;
                }
            }
            model.add_part(make_mesh_part("turtle_shell", "body", v, f, c_pri, mat_jade.clone(), 0.20, Some(mix_rgb(c_pri, c_glow, 0.32)), false));
            let (v, f) = make_torus(0.295, 0.030, 22, 8, [0.0, -0.04, -0.02], false);
            let v = xform_verts(v, [0.0; 3], [0.0; 3], [1.0, 1.0, 1.12]);
            model.add_part(make_mesh_part("turtle_rim", "body", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_torus(0.14, 0.015, 6, 6, [0.0, 0.245, -0.02], false);
            model.add_part(make_mesh_part("turtle_shell_crest", "body", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_sphere(0.28, 0.08, 0.32, 8, 14, [0.0, -0.07, -0.02]);
            model.add_part(make_mesh_part("turtle_belly", "body", v, f, c_sec, mat_body.clone(), 0.0, None, false));

            let skin_c = mix_rgb(c_pri, c_sec, 0.45);
            let hc = [0.0, 0.05, 0.06];
            let (v, f) = make_sphere(0.16, 0.145, 0.17, 12, 18, hc);
            model.add_part(make_mesh_part("turtle_head", "head", v, f, skin_c, mat_body.clone(), 0.0, None, false));
            for (side, tag) in [(-1.0f32, "r"), (1.0f32, "l")] {
                let th = PI * 0.5 + side * 0.44;
                let (v, f) = make_almond_patch(0.166, 0.151, 0.176, th, 0.28, PI * 0.48, 0.28, 0.10, 0.0, hc);
                model.add_part(make_mesh_part(format!("turtle_eye_{tag}"), "head", v, f, c_eye, mat_face.clone(), 0.0, None, false));
                let (v, f) = make_almond_patch(0.171, 0.156, 0.181, th + 0.05, 0.10, PI * 0.43, 0.10, 0.0, 0.0, hc);
                model.add_part(make_mesh_part(format!("turtle_eye_hi_{tag}"), "head", v, f, Vec3::ONE, mat_face.clone(), 0.0, None, false));
                let (v, f) = make_almond_patch(0.165, 0.150, 0.175, th + side * 0.16, 0.18, PI * 0.58, 0.10, 0.0, 0.0, hc);
                model.add_part(make_mesh_part(format!("turtle_blush_{tag}"), "head", v, f, c_blush, mat_face.clone(), 0.0, None, false));
            }
            let (v, f) = make_face_arc(0.166, 0.151, 0.176, PI * 0.5 - 0.10, PI * 0.5 + 0.10, PI * 0.60, -0.025, 0.028, 0.0, hc);
            model.add_part(make_mesh_part("turtle_mouth", "head", v, f, Vec3::new(0.72, 0.30, 0.34), mat_face.clone(), 0.0, None, false));

            for bname in ["leg_fl", "leg_fr", "leg_bl", "leg_br"] {
                let (v, f) = make_sphere(0.088, 0.082, 0.105, 8, 12, [0.0, -0.075, 0.02]);
                model.add_part(make_mesh_part(format!("{bname}_mesh"), bname, v, f, skin_c, mat_body.clone(), 0.2, None, false));
            }
            let (v, f) = make_tube(&[Vec3::ZERO, Vec3::new(0.0, 0.01, -0.10), Vec3::new(0.0, 0.04, -0.16)], &[0.048, 0.032, 0.010], 8, 3, 1.0, true);
            model.add_part(make_mesh_part("turtle_tail", "tail", v, f, skin_c, mat_body.clone(), 0.0, None, false));
        }

        "dragon_baby" => {
            model.add_bone("body", Some("root"), [0.0, 0.44, 0.0], [0.0; 3]);
            model.add_bone("head", Some("body"), [0.0, 0.14, 0.18], [0.0; 3]);
            model.add_bone("tail", Some("body"), [0.0, -0.04, -0.12], [0.0; 3]);
            model.add_bone("wing_l", Some("body"), [0.16, 0.08, 0.0], [0.0; 3]);
            model.add_bone("wing_r", Some("body"), [-0.16, 0.08, 0.0], [0.0; 3]);

            let (v, f) = make_tube(
                &[Vec3::new(0.0, 0.10, 0.14), Vec3::new(0.0, -0.02, 0.02), Vec3::new(0.06, -0.10, -0.14)],
                &[0.135, 0.145, 0.115],
                12,
                4,
                1.0,
                true,
            );
            model.add_part(make_mesh_part("dragon_body", "body", v, f, c_pri, mat_body.clone(), 0.16, None, false));
            let (v, f) = make_tube(
                &[Vec3::new(0.06, -0.06, -0.02), Vec3::new(0.14, 0.02, -0.22), Vec3::new(0.02, 0.22, -0.34), Vec3::new(-0.10, 0.34, -0.24)],
                &[0.105, 0.085, 0.058, 0.016],
                10,
                5,
                1.0,
                true,
            );
            model.add_part(make_mesh_part("dragon_tail", "tail", v, f, c_pri, mat_body.clone(), 0.0, Some(c_glow), false));
            let (v, f) = make_sphere(0.08, 0.08, 0.08, 8, 10, [-0.10, 0.34, -0.24]);
            model.add_part(make_mesh_part("dragon_tail_tuft", "tail", v, f, c_acc, mat_gold.clone(), 0.0, None, false));

            let hc = [0.0, 0.08, 0.02];
            let (v, f) = make_sphere(0.21, 0.185, 0.22, 14, 20, hc);
            model.add_part(make_mesh_part("dragon_head", "head", v, f, c_pri, mat_body.clone(), 0.0, None, false));
            let (v, f) = make_sphere(0.12, 0.085, 0.12, 10, 14, [0.0, 0.03, 0.20]);
            model.add_part(make_mesh_part("dragon_snout", "head", v, f, c_sec, mat_body.clone(), 0.0, None, false));
            for (side, tag) in [(-1.0f32, "r"), (1.0f32, "l")] {
                let th = PI * 0.5 + side * 0.42;
                let (v, f) = make_almond_patch(0.216, 0.191, 0.226, th, 0.26, PI * 0.46, 0.26, 0.22, -side * 0.12, hc);
                model.add_part(make_mesh_part(format!("dragon_eye_{tag}"), "head", v, f, c_eye, mat_face.clone(), 0.0, None, false));
                let (v, f) = make_almond_patch(0.222, 0.197, 0.232, th + 0.05, 0.09, PI * 0.41, 0.10, 0.0, 0.0, hc);
                model.add_part(make_mesh_part(format!("dragon_eye_hi_{tag}"), "head", v, f, Vec3::ONE, mat_face.clone(), 0.0, None, false));
                let (v, f) = make_tube(
                    &[Vec3::new(side * 0.10, 0.21, 0.0), Vec3::new(side * 0.18, 0.35, -0.06), Vec3::new(side * 0.24, 0.44, -0.14)],
                    &[0.030, 0.022, 0.008],
                    8,
                    3,
                    1.0,
                    true,
                );
                model.add_part(make_mesh_part(format!("dragon_horn_{tag}"), "head", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
                let (v, f) = make_tube(
                    &[Vec3::new(side * 0.09, 0.03, 0.24), Vec3::new(side * 0.22, -0.02, 0.26), Vec3::new(side * 0.30, 0.06, 0.16)],
                    &[0.016, 0.012, 0.006],
                    6,
                    3,
                    1.0,
                    true,
                );
                model.add_part(make_mesh_part(format!("dragon_whisker_{tag}"), "head", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            }
            let (v, f) = make_sphere(0.085, 0.085, 0.085, 10, 14, [0.0, -0.06, 0.38]);
            model.add_part(make_mesh_part("dragon_pearl", "body", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
        }

        other => {
            let style = crate::builders::actors::creature_extended::CreatureStylePalette {
                pri: c_pri,
                sec: c_sec,
                acc: c_acc,
                eye: c_eye,
                blush: c_blush,
                glow: c_glow,
                mat_body: mat_body.clone(),
                mat_jade: mat_jade.clone(),
                mat_face: mat_face.clone(),
                mat_gold: mat_gold.clone(),
                mat_glow: mat_glow.clone(),
            };
            if !crate::builders::actors::creature_extended::build_extended_creature(
                other,
                &cfg,
                &mut model,
                &style,
            ) {
                // Flagship Guofeng Xuanwu Jade Mech Guardian (玄武墨玉机关灵兽)
                model.add_bone("body", Some("root"), [0.0, 0.56, 0.0], [0.0; 3]);
                model.add_bone("head", Some("body"), [0.0, 0.32, 0.02], [0.0; 3]);
                model.add_bone("wing_l", Some("body"), [0.28, 0.14, -0.02], [0.0; 3]);
                model.add_bone("wing_r", Some("body"), [-0.28, 0.14, -0.02], [0.0; 3]);
                model.add_bone("tail", Some("body"), [0.0, -0.20, 0.0], [0.0; 3]);

                let mat_obs = MaterialSpec { name: "obsidian_armor".into(), shader: ShaderType::Metal, metallic: 0.42, roughness: 0.32, ..Default::default() };
                let body_prof = [(0.11, -0.22), (0.20, -0.04), (0.25, 0.16), (0.14, 0.26)];
                let (v, f) = make_lathe(&body_prof, 8, 0.78, true, true, [0.0; 3], (0.0, TAU));
                model.add_part(make_mesh_part("golem_torso", "body", v, f, c_pri, mat_obs.clone(), 0.20, None, false));
                let (v, f) = make_torus(0.17, 0.020, 16, 8, [0.0, 0.20, 0.02], false);
                model.add_part(make_mesh_part("golem_collar", "body", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
                let (v, f) = make_crystal(0.092, 0.22, 6, [0.0, 0.04, 0.175]);
                model.add_part(make_mesh_part("golem_core", "body", v, f, c_glow, mat_glow.clone(), 0.0, None, true));
                let (v, f) = make_torus(0.38, 0.016, 24, 8, [0.0, 0.22, -0.18], true);
                model.add_part(make_mesh_part("golem_halo", "body", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
                let (v, f) = make_torus(0.30, 0.010, 8, 6, [0.0, 0.22, -0.18], true);
                model.add_part(make_mesh_part("golem_halo_glow", "body", v, f, c_glow, mat_glow.clone(), 0.0, None, false));

                let (v, f) = make_sphere(0.145, 0.155, 0.140, 12, 16, [0.0, 0.04, 0.0]);
                model.add_part(make_mesh_part("golem_head", "head", v, f, adjust_rgb(c_pri, 0.88), mat_obs.clone(), 0.0, None, false));
                let (v, f) = make_crystal(0.045, 0.16, 4, [0.0, 0.22, 0.02]);
                model.add_part(make_mesh_part("golem_crest", "head", v, f, c_acc, mat_gold.clone(), 0.0, None, true));
                for side in [-1.0f32, 1.0f32] {
                    let tag = if side > 0.0 { "l" } else { "r" };
                    let (v, f) = make_sphere(0.028, 0.018, 0.018, 6, 8, [side * 0.052, 0.045, 0.132]);
                    model.add_part(make_mesh_part(format!("golem_eye_{tag}"), "head", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
                    let bname = if side > 0.0 { "wing_l" } else { "wing_r" };
                    let (v, f) = make_sphere(0.11, 0.075, 0.105, 10, 14, [side * 0.02, 0.06, 0.0]);
                    model.add_part(make_mesh_part(format!("golem_pauldron_{tag}"), bname, v, f, c_acc, mat_gold.clone(), 0.0, None, false));
                    let (v, f) = make_crystal(0.082, 0.30, 6, [side * 0.06, -0.14, 0.05]);
                    model.add_part(make_mesh_part(format!("golem_arm_{tag}"), bname, v, f, c_sec, mat_obs.clone(), 0.0, None, true));
                    let (v, f) = make_crystal(0.042, 0.14, 6, [side * 0.06, -0.28, 0.08]);
                    model.add_part(make_mesh_part(format!("golem_knuckle_{tag}"), bname, v, f, c_glow, mat_glow.clone(), 0.0, None, true));
                }
                let (v, f) = make_crystal(0.115, 0.28, 6, [0.0, -0.14, 0.0]);
                model.add_part(make_mesh_part("golem_base_crystal", "tail", v, f, c_glow, mat_jade.clone(), 0.0, None, true));
                let (v, f) = make_torus(0.22, 0.014, 20, 6, [0.0, -0.24, 0.0], false);
                model.add_part(make_mesh_part("golem_base_ring", "tail", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            }
        }
    }

    append_extra_parts(&mut model, bp, &palette);
    super::creature_star_polish::apply_star_creature_polish(&mut model, &asset_id, &archetype, &palette);
    super::creature_face::attach_creature_expression_rig(&mut model, &palette);

    let default_anims: Vec<String> = crate::builders::creature_anims::STANDARD_CREATURE_ANIMS
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    let mut anims = bp.get_string_list("animations").filter(|v| !v.is_empty()).unwrap_or_else(|| default_anims.clone());
    for std_anim in &default_anims {
        if !anims.iter().any(|a| a == std_anim) {
            anims.push(std_anim.clone());
        }
    }
    let mut built_anims = build_creature_animations(&archetype, &anims);
    let hide_pose = crate::core::ir::BonePose { pos: [0.0; 3], rot: [0.0; 3], scale: [0.0; 3] };
    for (clip_name, clip) in &mut built_anims {
        if super::face::expression_bone_for_anim(clip_name) != "face_normal" {
            for fp in &mut clip.frame_poses {
                fp.insert("face_normal".into(), hide_pose);
            }
        }
    }
    model.animations = built_anims;
    model
}
