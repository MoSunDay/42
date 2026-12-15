//! High-precision Guofeng aesthetic polish for the 10 flagship star pets & Bosses
//! plus procedural `material_graph` surface texture binding & Gongbi spirit-eye jewel highlights
//! across all 32 creature blueprints (pure functional, WebGL2 32-bone & WASM safe).

use std::collections::BTreeMap;
use std::f32::consts::TAU;

use crate::core::ir::{make_mesh_part, AssetModel, MaterialSpec, ShaderType};
use crate::core::math3d::Vec3;
use crate::core::palette::{adjust_rgb, hex_to_rgb, mix_rgb};
use crate::core::primitives::{make_crystal, make_ribbon, make_sphere, make_torus, xform_verts};

/// Resolve procedural `guofeng_core_materials.yaml` slot (`1..=16`) for any creature part.
pub fn resolve_creature_texture_slot(
    asset_id: &str,
    archetype: &str,
    part_name: &str,
    shader: ShaderType,
) -> (u16, [f32; 2]) {
    let lname = part_name.to_ascii_lowercase();
    if shader == ShaderType::Vfx
        || lname.contains("eye")
        || lname.contains("blush")
        || lname.contains("mouth")
        || lname.contains("smile")
    {
        return (0, [1.0, 1.0]);
    }
    match shader {
        ShaderType::Metal => {
            if lname.contains("gold") || lname.contains("collar") || lname.contains("halo") || lname.contains("crown") || lname.contains("beak") || lname.contains("bell") {
                (5, [2.2, 2.2]) // 拉丝鎏金
            } else if asset_id.contains("bronze") || asset_id.contains("leiwen") || archetype == "golem" {
                (6, [2.2, 2.2]) // 青铜古器
            } else {
                (16, [2.2, 2.2]) // 暗金锻铁
            }
        }
        ShaderType::Jade => {
            if asset_id.contains("crane") || asset_id.contains("ice") || asset_id.contains("xuanbing") || asset_id.contains("frost") {
                (12, [2.0, 2.0]) // 玄冰晶岩
            } else if asset_id.contains("qilin") || asset_id.contains("dragon") || asset_id.contains("xiaoshenlong") || asset_id.contains("golem") {
                (15, [2.2, 2.2]) // 灵纹发光玉
            } else {
                (7, [2.0, 2.0]) // 羊脂白玉
            }
        }
        ShaderType::Cloth | ShaderType::Skin => {
            if archetype == "wisp_lotus" || lname.contains("petal") || lname.contains("lotus") {
                (14, [2.0, 2.0]) // 工笔花瓣叶脉
            } else if asset_id.contains("phoenix") || asset_id.contains("chirong") || asset_id.contains("rongyan") {
                if lname.contains("wing") || lname.contains("tail") { (8, [2.4, 2.4]) } else { (11, [2.0, 2.0]) }
            } else if asset_id.contains("crane") || asset_id.contains("hanshuang") {
                if lname.contains("wing") { (12, [2.4, 2.4]) } else { (8, [2.6, 2.6]) }
            } else if archetype == "turtle" && (lname.contains("shell") || lname.contains("carapace")) {
                (6, [2.2, 2.2]) // 青铜古纹玄武龟甲
            } else if archetype == "dragon_baby" || archetype == "serpent" {
                (15, [2.6, 2.6]) // 龙鳞灵玉纹理
            } else {
                (8, [2.6, 2.6]) // 丝滑云锦/绒羽法线质感
            }
        }
        _ => (0, [1.0, 1.0]),
    }
}

/// Upgrade creature eyes with Gongbi winged upper lash accents & twin lower jewel-crescent glints
/// (bound to the eye's existing bone so `attach_creature_expression_rig` automatically rigs them to `face_normal`).
fn enrich_gongbi_spirit_eyes(model: &mut AssetModel, c_glow: Vec3, c_eye: Vec3) {
    let mut extras = Vec::new();
    let mat_lash = MaterialSpec::face_unlit("pet_gongbi_lash");
    let mat_iris = MaterialSpec::glow("pet_gongbi_iris_glint", 0.55, 0.92, false);

    for part in &model.parts {
        let lname = part.name.to_ascii_lowercase();
        if !lname.contains("eye") || lname.contains("hi") || lname.contains("glint") || lname.contains("lash") {
            continue;
        }
        if part.vertices.is_empty() {
            continue;
        }
        let mut center = Vec3::ZERO;
        let mut max_y = f32::NEG_INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_z = f32::NEG_INFINITY;
        for v in &part.vertices {
            center = center + *v;
            max_y = max_y.max(v.y);
            min_y = min_y.min(v.y);
            max_z = max_z.max(v.z);
        }
        center = center * (1.0 / part.vertices.len() as f32);
        let h = (max_y - min_y).clamp(0.016, 0.085);
        let side = if center.x >= 0.0 { 1.0f32 } else { -1.0f32 };
        let tag = if side > 0.0 { "l" } else { "r" };

        // Lower luminous jewel iris crescent (灵眸下缘星芒反光)
        let (v, f) = make_sphere(
            h * 0.28,
            h * 0.14,
            h * 0.14,
            6,
            8,
            [center.x, min_y + h * 0.24, max_z + 0.004],
        );
        let iris_col = mix_rgb(c_glow, Vec3::ONE, 0.35);
        extras.push(make_mesh_part(
            format!("eye_gongbi_glint_{tag}_{}", extras.len()),
            part.bone.clone(),
            v,
            f,
            iris_col,
            mat_iris.clone(),
            0.0,
            None,
            false,
        ));

        // Delicate winged Gongbi upper eyelash accent (工笔上扬睫线)
        let (v, f) = make_ribbon(
            &[
                Vec3::new(center.x - side * h * 0.42, max_y + h * 0.04, max_z + 0.004),
                Vec3::new(center.x + side * h * 0.10, max_y + h * 0.14, max_z + 0.006),
                Vec3::new(center.x + side * h * 0.58, max_y + h * 0.18, max_z - 0.002),
            ],
            &[h * 0.07, h * 0.11, h * 0.04],
            0.003,
            4,
        );
        extras.push(make_mesh_part(
            format!("eye_gongbi_lash_{tag}_{}", extras.len()),
            part.bone.clone(),
            v,
            f,
            adjust_rgb(c_eye, 0.45),
            mat_lash.clone(),
            0.0,
            None,
            false,
        ));
    }

    for p in extras {
        model.add_part(p);
    }
}

/// Apply procedural `material_graph` PBR texture slots, Gongbi spirit-eye enhancements,
/// and flagship sculpted ornaments + spirit-tail VFX to the 10 star pets & elites.
pub fn apply_star_creature_polish(
    model: &mut AssetModel,
    asset_id: &str,
    archetype: &str,
    palette: &BTreeMap<String, String>,
) {
    let c_pri = hex_to_rgb(palette.get("primary").map(|s| s.as_str()).unwrap_or("#64B5F6"));
    let c_sec = hex_to_rgb(palette.get("secondary").map(|s| s.as_str()).unwrap_or("#F5F8FC"));
    let c_acc = hex_to_rgb(palette.get("accent").map(|s| s.as_str()).unwrap_or("#F2C24B"));
    let c_glow = hex_to_rgb(palette.get("glow").map(|s| s.as_str()).unwrap_or("#88EEFF"));
    let c_eye = hex_to_rgb(palette.get("eye").map(|s| s.as_str()).unwrap_or("#2A2242"));

    let mat_gold = MaterialSpec::gold("star_pet_gilt").with_texture_slot(5, [2.2, 2.2]);
    let mat_bronze = MaterialSpec::metal("star_pet_bronze").with_texture_slot(6, [2.2, 2.2]);
    let mat_jade = MaterialSpec::jade("star_pet_jade", 0.24).with_texture_slot(15, [2.2, 2.2]);
    let mat_frost = MaterialSpec::jade("star_pet_frost", 0.22).with_texture_slot(12, [2.2, 2.2]);
    let mat_silk = MaterialSpec::silk("star_pet_silk").with_texture_slot(8, [2.6, 2.6]);
    let mat_petal = MaterialSpec::silk("star_pet_petal").with_texture_slot(14, [2.2, 2.2]);
    let mat_aura = MaterialSpec::glow("star_pet_aura", 0.46, 0.90, true);

    // 1. Bind procedural material_graph texture slots across all creature geometry
    for part in &mut model.parts {
        if part.material.texture_slot == 0 {
            let (slot, uv) = resolve_creature_texture_slot(asset_id, archetype, &part.name, part.material.shader);
            if slot > 0 {
                part.material.texture_slot = slot;
                part.material.uv_scale = uv;
            }
        }
    }

    // 2. Upgrade Gongbi layered spirit eyes across all eyed creatures
    enrich_gongbi_spirit_eyes(model, c_glow, c_eye);

    // 3. Flagship 10-Star Pet Sculpted Silhouettes & Spirit-Tail VFX
    match asset_id {
        // 1) 云灵团 / 仙灵泡泡 (pet_paopao)
        "pet_paopao" => {
            let (v, f) = make_torus(0.39, 0.008, 28, 6, [0.0, 0.02, -0.02], false);
            model.add_part(make_mesh_part("star_paopao_cloud_ring", "body", v, f, c_sec, mat_aura.clone(), 0.0, Some(c_acc), false));
            for &(s, bname, tag) in &[(1.0f32, "wing_l", "l"), (-1.0f32, "wing_r", "r")] {
                let (v, f) = make_ribbon(
                    &[Vec3::new(s * 0.04, 0.02, 0.0), Vec3::new(s * 0.16, 0.11, -0.03), Vec3::new(s * 0.26, 0.04, -0.06)],
                    &[0.018, 0.026, 0.006],
                    0.005,
                    5,
                );
                model.add_part(make_mesh_part(format!("star_paopao_plume_{tag}"), bname, v, f, c_sec, mat_silk.clone(), 0.0, Some(c_pri), false));
            }
            for i in 0..4 {
                let a = (i as f32) * (TAU * 0.25) + 0.4;
                let (v, f) = make_sphere(0.022, 0.022, 0.022, 8, 10, [a.cos() * 0.36, 0.14 + (i % 2) as f32 * 0.06, a.sin() * 0.36]);
                model.add_part(make_mesh_part(format!("star_paopao_dew_{i}"), "body", v, f, c_glow, mat_aura.clone(), 0.0, None, false));
            }
        }
        // 2) 九尾灵狐 (pet_linghu)
        "pet_linghu" => {
            // Forehead cinnabar spirit mark + gilded red bell collar
            let (v, f) = make_crystal(0.016, 0.042, 4, [0.0, 0.095, 0.145]);
            model.add_part(make_mesh_part("star_linghu_forehead_mark", "head", v, f, hex_to_rgb("#E83848"), mat_aura.clone(), 0.0, None, false));
            let (v, f) = make_torus(0.115, 0.014, 18, 6, [0.0, 0.09, 0.19], false);
            model.add_part(make_mesh_part("star_linghu_collar", "body", v, f, hex_to_rgb("#C92A38"), mat_silk.clone(), 0.0, None, false));
            let (v, f) = make_sphere(0.026, 0.026, 0.026, 8, 10, [0.0, 0.045, 0.29]);
            model.add_part(make_mesh_part("star_linghu_gold_bell", "body", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            // 5 luminous spirit-flame tail plume wisps fanning out behind the 9 tails
            for i in 0..5 {
                let spread = (i as f32 - 2.0) * 0.14;
                let lift = 0.26 - (i as f32 - 2.0).abs() * 0.045;
                let (v, f) = make_ribbon(
                    &[
                        Vec3::new(spread * 0.35, 0.04, -0.06),
                        Vec3::new(spread * 1.15, lift * 0.65, -0.26),
                        Vec3::new(spread * 1.65, lift, -0.44),
                    ],
                    &[0.018, 0.032, 0.006],
                    0.006,
                    5,
                );
                model.add_part(make_mesh_part(format!("star_linghu_tail_flame_{i}"), "tail", v, f, c_sec, mat_aura.clone(), 0.0, Some(c_acc), false));
            }
        }
        // 3) 灵渊小神龙 (pet_xiaoshenlong)
        "pet_xiaoshenlong" => {
            // Flowing twin gilded dragon whiskers + jade dorsal fins + orbiting spirit pearl
            for &(s, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                let (v, f) = make_ribbon(
                    &[
                        Vec3::new(s * 0.07, -0.01, 0.14),
                        Vec3::new(s * 0.18, 0.02, 0.19),
                        Vec3::new(s * 0.28, -0.04, 0.12),
                    ],
                    &[0.009, 0.007, 0.003],
                    0.004,
                    5,
                );
                model.add_part(make_mesh_part(format!("star_dragon_whisker_{tag}"), "head", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            }
            for i in 0..4 {
                let z = 0.06 - (i as f32) * 0.085;
                let (v, f) = make_crystal(0.018, 0.072 - (i as f32) * 0.008, 5, [0.0, 0.18, z]);
                let v = xform_verts(v, [0.0; 3], [-24.0, 0.0, 0.0], [1.0; 3]);
                model.add_part(make_mesh_part(format!("star_dragon_fin_{i}"), "body", v, f, c_glow, mat_jade.clone(), 0.0, None, false));
            }
            let (v, f) = make_sphere(0.046, 0.046, 0.046, 12, 14, [0.22, 0.24, 0.12]);
            model.add_part(make_mesh_part("star_dragon_spirit_pearl", "body", v, f, c_glow, mat_aura.clone(), 0.0, None, false));
        }
        // 4) 青莲花仙 (pet_qinglian_fairy)
        "pet_qinglian_fairy" => {
            // 6 layered botanical-vein blooming lotus petals + twin floating fairy silk ribbons
            for i in 0..6 {
                let a = (i as f32) * (TAU / 6.0);
                let (v, f) = make_crystal(0.048, 0.13, 5, [0.0; 3]);
                let v = xform_verts(v, [a.cos() * 0.19, -0.10, a.sin() * 0.19], [46.0 * a.sin(), 0.0, -46.0 * a.cos()], [1.0; 3]);
                model.add_part(make_mesh_part(format!("star_lotus_petal_{i}"), "body", v, f, mix_rgb(c_pri, c_sec, 0.45), mat_petal.clone(), 0.0, None, false));
            }
            for &(s, bname, tag) in &[(1.0f32, "wing_l", "l"), (-1.0f32, "wing_r", "r")] {
                let (v, f) = make_ribbon(
                    &[Vec3::new(0.0, 0.04, 0.0), Vec3::new(s * 0.18, 0.10, -0.06), Vec3::new(s * 0.24, -0.18, -0.10)],
                    &[0.016, 0.028, 0.008],
                    0.005,
                    6,
                );
                model.add_part(make_mesh_part(format!("star_lotus_ribbon_{tag}"), bname, v, f, c_sec, mat_silk.clone(), 0.0, Some(c_pri), false));
            }
        }
        // 5) 玄武灵龟 / 大海龟 (pet_dahaigui)
        "pet_dahaigui" => {
            // Gilt Bagua carapace rim + dorsal jade spirit spine + swirling water-jade scarf
            let (v, f) = make_torus(0.295, 0.015, 24, 8, [0.0, 0.05, 0.0], false);
            model.add_part(make_mesh_part("star_turtle_gilt_rim", "body", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_crystal(0.045, 0.11, 6, [0.0, 0.25, -0.02]);
            model.add_part(make_mesh_part("star_turtle_jade_crest", "body", v, f, c_glow, mat_jade.clone(), 0.0, None, false));
            let (v, f) = make_ribbon(
                &[Vec3::new(-0.26, 0.08, -0.14), Vec3::new(0.0, 0.22, -0.28), Vec3::new(0.26, 0.08, -0.14)],
                &[0.014, 0.024, 0.014],
                0.006,
                6,
            );
            model.add_part(make_mesh_part("star_turtle_spirit_scarf", "body", v, f, c_glow, mat_aura.clone(), 0.0, None, false));
        }
        // 6) 玉角祥麟 / 玉角麒麟 (pet_yujiao_qilin)
        "pet_yujiao_qilin" => {
            // Translucent jade auspicious branched antler + gilded breastplate + cloud-flame tail aura
            let (v, f) = make_crystal(0.024, 0.16, 6, [0.0, 0.19, 0.05]);
            let v = xform_verts(v, [0.0; 3], [18.0, 0.0, 0.0], [1.0; 3]);
            model.add_part(make_mesh_part("star_qilin_jade_horn", "head", v, f, c_glow, mat_jade.clone(), 0.0, None, false));
            let (v, f) = make_torus(0.15, 0.016, 20, 6, [0.0, 0.07, 0.20], false);
            model.add_part(make_mesh_part("star_qilin_gilt_collar", "body", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_ribbon(
                &[Vec3::new(0.0, 0.02, -0.04), Vec3::new(0.06, 0.16, -0.22), Vec3::new(-0.04, 0.28, -0.36)],
                &[0.022, 0.036, 0.008],
                0.007,
                6,
            );
            model.add_part(make_mesh_part("star_qilin_cloud_flame", "tail", v, f, c_acc, mat_aura.clone(), 0.0, Some(c_glow), false));
        }
        // 7) 寒霜仙鹤 / 冰霜仙鹤 (pet_hanshuang_crane)
        "pet_hanshuang_crane" => {
            // Iconic crimson crown jewel (丹顶) + layered frost primary feathers + icy aura tail plume
            let (v, f) = make_sphere(0.032, 0.022, 0.032, 8, 10, [0.0, 0.125, 0.025]);
            model.add_part(make_mesh_part("star_crane_crimson_crown", "head", v, f, hex_to_rgb("#E11D48"), mat_silk.clone(), 0.0, None, false));
            for &(s, bname, tag) in &[(1.0f32, "wing_l", "l"), (-1.0f32, "wing_r", "r")] {
                let (v, f) = make_ribbon(
                    &[Vec3::new(s * 0.06, 0.02, -0.02), Vec3::new(s * 0.28, 0.09, -0.07), Vec3::new(s * 0.44, 0.03, -0.14)],
                    &[0.026, 0.036, 0.010],
                    0.006,
                    6,
                );
                model.add_part(make_mesh_part(format!("star_crane_frost_feather_{tag}"), bname, v, f, c_sec, mat_frost.clone(), 0.0, None, false));
            }
            let (v, f) = make_ribbon(
                &[Vec3::new(0.0, 0.02, -0.04), Vec3::new(0.0, -0.06, -0.26), Vec3::new(0.0, -0.18, -0.44)],
                &[0.028, 0.042, 0.012],
                0.006,
                5,
            );
            model.add_part(make_mesh_part("star_crane_tail_plume", "tail", v, f, c_sec, mat_frost.clone(), 0.0, Some(c_glow), false));
        }
        // 8) 赤羽丹凰 / 赤羽凤凰 (pet_chiyu_phoenix)
        "pet_chiyu_phoenix" => {
            // Twin sweeping blazing phoenix tail-flame ribbons + gilded wing filigree
            for &(s, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                let (v, f) = make_ribbon(
                    &[
                        Vec3::new(s * 0.04, 0.02, -0.05),
                        Vec3::new(s * 0.16, 0.10, -0.26),
                        Vec3::new(s * 0.10, 0.02, -0.48),
                        Vec3::new(s * 0.20, 0.16, -0.66),
                    ],
                    &[0.022, 0.038, 0.028, 0.008],
                    0.006,
                    7,
                );
                model.add_part(make_mesh_part(format!("star_phoenix_tail_ribbon_{tag}"), "tail", v, f, c_pri, mat_aura.clone(), 0.0, Some(c_acc), false));
            }
            let (v, f) = make_torus(0.24, 0.008, 24, 6, [0.0, 0.14, -0.14], true);
            model.add_part(make_mesh_part("star_phoenix_sun_halo", "body", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
        }
        // 9) 墨玉机关兽 / 雷纹青铜傀 (mob_rune_golem / pet_leiwen_bronze)
        "mob_rune_golem" | "pet_leiwen_bronze" => {
            // Orbiting etched Bagua bronze gear ring + twin floating ink-jade rune tablets
            let (v, f) = make_torus(0.44, 0.012, 8, 6, [0.0, 0.22, -0.20], true);
            model.add_part(make_mesh_part("star_golem_bagua_gear", "body", v, f, c_acc, mat_bronze.clone(), 0.0, None, false));
            for &(s, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                let (v, f) = make_crystal(0.030, 0.12, 4, [s * 0.36, 0.28, -0.14]);
                model.add_part(make_mesh_part(format!("star_golem_rune_tablet_{tag}"), "body", v, f, c_glow, mat_jade.clone(), 0.0, None, false));
            }
        }
        _ => {}
    }
}
