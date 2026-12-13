//! Parametric 3D Game Items & Artifacts builder (武器/丹药葫芦/宝箱/元宝/灵晶/玉佩/东皇钟/卷轴/宝甲/蟠桃).

use std::collections::BTreeMap;
use std::f32::consts::TAU;

use crate::core::data::Value;
use crate::core::ir::{make_mesh_part, AssetModel, MaterialSpec, ShaderType};
use crate::core::math3d::Vec3;
use crate::core::palette::{hex_to_rgb, mix_rgb};
use crate::core::primitives::{
    make_box, make_crystal, make_cylinder, make_lathe, make_ribbon, make_sphere, make_torus,
    make_tube, xform_verts,
};

use crate::builders::animations::build_item_animations;
use crate::builders::append_extra_parts;
use super::item_elixirs_books::try_build_elixir_or_book_item;
use super::item_materials::{try_build_material_item, ItemPaletteRgb};
use super::weapons::build_weapon_parts;

pub fn build_item(bp: &Value) -> Result<AssetModel, String> {
    let asset_id = bp.get_str("id", "item_unknown");
    let name = bp.get_str("name", &asset_id);
    let cfg = bp.get("item").cloned().unwrap_or_else(Value::empty_map);
    let itype = cfg.get_str("type", "gourd").to_lowercase();

    let mut palette: BTreeMap<String, String> = [
        ("primary", "#D97724"),
        ("secondary", "#F5D08A"),
        ("accent", "#F2C14E"),
        ("ribbon", "#D9383A"),
        ("metal", "#DCE6F2"),
        ("weapon_glow", "#5CE1E6"),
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
    let c_rib = hex_to_rgb(&palette["ribbon"]);
    let c_glow = hex_to_rgb(&palette["weapon_glow"]);

    let mat_gold = MaterialSpec::gold("item_gold");
    let mat_gloss = MaterialSpec::jade("item_gloss", 0.08);
    let mat_wood = MaterialSpec { name: "item_wood".into(), shader: ShaderType::Cloth, roughness: 0.68, ..Default::default() };
    let mat_glow = MaterialSpec::glow("item_glow", 0.78, 1.0, false);

    let mut model = AssetModel::new(asset_id, name, "item");
    model.description = bp.get_str("description", "");
    let render_meta = bp.get("render").cloned().unwrap_or_else(Value::empty_map);
    model.rarity = cfg.get_str("rarity", &render_meta.get_str("rarity", "rare"));
    model.palette = palette.clone();
    model.render_meta = render_meta;

    model.add_bone("root", None, [0.0; 3], [0.0; 3]);
    model.add_bone("item_root", Some("root"), [0.0, 0.42, 0.0], [0.0; 3]);

    match itype.as_str() {
        "sword" | "spear" | "fan" | "staff" | "saber" | "chakram" | "bow" | "hammer" | "whisk" => {
            model.add_bone("wpn_showcase", Some("item_root"), [0.0, -0.18, 0.0], [0.0, 12.0, -34.0]);
            let mut wpn_cfg = Value::empty_map();
            wpn_cfg.insert("type", Value::Str(itype.clone()));
            wpn_cfg.insert("scale", Value::Float(cfg.get_f32("scale", 1.15) as f64));
            if let Some(w) = bp.get("weapon") {
                wpn_cfg = wpn_cfg.deep_merge(w);
            }
            wpn_cfg = wpn_cfg.deep_merge(&cfg);
            for p in build_weapon_parts(&wpn_cfg, &palette, "wpn_showcase", "item_wpn") {
                model.add_part(p);
            }
        }

        "gourd" => {
            let gourd_prof = [
                (0.02, -0.34), (0.16, -0.31), (0.27, -0.20), (0.28, -0.06), (0.19, 0.06),
                (0.11, 0.13), (0.17, 0.21), (0.18, 0.30), (0.12, 0.38), (0.06, 0.42),
            ];
            let (v, f) = make_lathe(&gourd_prof, 22, 1.0, true, true, [0.0; 3], (0.0, TAU));
            let v = xform_verts(v, [0.0; 3], [0.0, 0.0, -14.0], [1.0; 3]);
            model.add_part(make_mesh_part("gourd_body", "item_root", v, f, c_pri, mat_gloss.clone(), 0.22, Some(c_sec), false));

            let (v, f) = make_cylinder(0.055, 0.072, 0.09, 12, 1.0, 0.41, true, true);
            let v = xform_verts(v, [0.0; 3], [0.0, 0.0, -14.0], [1.0; 3]);
            model.add_part(make_mesh_part("gourd_cork", "item_root", v, f, hex_to_rgb("#8C583A"), mat_wood.clone(), 0.0, None, false));

            let (v, f) = make_torus(0.118, 0.024, 20, 8, [0.0, 0.13, 0.0], false);
            let v = xform_verts(v, [0.0; 3], [0.0, 0.0, -14.0], [1.0; 3]);
            model.add_part(make_mesh_part("gourd_cord", "item_root", v, f, c_rib, MaterialSpec::cloth("gourd_cord"), 0.0, None, false));

            let (v, f) = make_ribbon(&[Vec3::new(0.12, 0.10, 0.04), Vec3::new(0.24, -0.02, 0.08), Vec3::new(0.28, -0.20, 0.04)], &[0.024, 0.034, 0.014], 0.008, 4);
            model.add_part(make_mesh_part("gourd_tassel", "item_root", v, f, c_rib, MaterialSpec::silk("gourd_tassel"), 0.0, None, false));

            let (v, f) = make_sphere(0.068, 0.068, 0.032, 8, 12, [0.03, -0.10, 0.25]);
            model.add_part(make_mesh_part("gourd_seal", "item_root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
        }

        "chest" => {
            let (v, f) = make_box(0.56, 0.30, 0.40, [0.0, -0.10, 0.0], 0.028);
            model.add_part(make_mesh_part("chest_base", "item_root", v, f, c_pri, mat_wood.clone(), 0.22, None, true));

            let (v, f) = make_cylinder(0.20, 0.20, 0.56, 16, 1.0, -0.28, true, true);
            let v = xform_verts(v, [0.0, 0.06, 0.0], [0.0, 0.0, 90.0], [1.0, 0.85, 1.0]);
            model.add_part(make_mesh_part("chest_lid", "item_root", v, f, mix_rgb(c_pri, Vec3::ONE, 0.1), mat_gloss.clone(), 0.0, None, false));

            for (i, sx) in [-0.21f32, 0.21f32].iter().enumerate() {
                let (v, f) = make_box(0.055, 0.32, 0.425, [*sx, -0.10, 0.0], 0.008);
                model.add_part(make_mesh_part(format!("chest_band_{i}"), "item_root", v, f, c_acc, mat_gold.clone(), 0.0, None, true));
                let (v, f) = make_cylinder(0.212, 0.212, 0.058, 16, 1.0, -0.029, true, true);
                let v = xform_verts(v, [*sx, 0.06, 0.0], [0.0, 0.0, 90.0], [1.0, 0.86, 1.0]);
                model.add_part(make_mesh_part(format!("chest_lid_band_{i}"), "item_root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            }
            let (v, f) = make_box(0.57, 0.032, 0.415, [0.0, 0.055, 0.0], 0.005);
            model.add_part(make_mesh_part("chest_glow_seam", "item_root", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            let (v, f) = make_box(0.11, 0.12, 0.055, [0.0, 0.03, 0.21], 0.014);
            model.add_part(make_mesh_part("chest_lock", "item_root", v, f, c_acc, mat_gold.clone(), 0.0, None, true));
            let (v, f) = make_sphere(0.032, 0.032, 0.025, 8, 10, [0.0, 0.03, 0.242]);
            model.add_part(make_mesh_part("chest_gem", "item_root", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
        }

        "ingot" => {
            let boat_prof = [(0.14, -0.18), (0.28, -0.11), (0.36, 0.03), (0.33, 0.10), (0.22, 0.06)];
            let (mut v, f) = make_lathe(&boat_prof, 24, 0.66, true, true, [0.0; 3], (0.0, TAU));
            for p in &mut v {
                p.y += 0.55 * p.x * p.x;
            }
            model.add_part(make_mesh_part("ingot_boat", "item_root", v, f, c_acc, mat_gold.clone(), 0.18, Some(mix_rgb(c_acc, Vec3::new(1.0, 1.0, 0.9), 0.35)), false));
            let (v, f) = make_sphere(0.175, 0.145, 0.135, 12, 18, [0.0, 0.08, 0.0]);
            model.add_part(make_mesh_part("ingot_dome", "item_root", v, f, mix_rgb(c_acc, Vec3::new(1.0, 0.97, 0.78), 0.3), mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_torus(0.39, 0.012, 24, 6, [0.0, 0.04, 0.0], false);
            model.add_part(make_mesh_part("ingot_aura", "item_root", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
        }

        "crystal" => {
            let specs = [
                (0.15f32, 0.62f32, [0.0f32, 0.04, 0.0], [4.0f32, 0.0, 0.0], c_glow, 0.45f32),
                (0.10, 0.42, [-0.17, -0.06, 0.05], [8.0, 15.0, 26.0], c_pri, 0.25),
                (0.105, 0.44, [0.17, -0.05, -0.03], [-6.0, -20.0, -24.0], mix_rgb(c_pri, c_glow, 0.5), 0.25),
                (0.075, 0.28, [0.04, -0.12, 0.16], [22.0, 0.0, -8.0], c_sec, 0.25),
            ];
            for (idx, (r, h, pos, rot, col, em)) in specs.into_iter().enumerate() {
                let (v, f) = make_crystal(r, h, 6, [0.0; 3]);
                let v = xform_verts(v, pos, rot, [1.0; 3]);
                let m = MaterialSpec { name: format!("crystal_mat_{idx}"), shader: ShaderType::Jade, metallic: 0.35, roughness: 0.18, emissive: em, ..Default::default() };
                model.add_part(make_mesh_part(format!("crystal_{idx}"), "item_root", v, f, col, m, 0.0, Some(mix_rgb(col, Vec3::ONE, 0.4)), true));
            }
            let (v, f) = make_torus(0.32, 0.015, 24, 6, [0.0, 0.02, 0.0], false);
            let v = xform_verts(v, [0.0; 3], [25.0, 0.0, -18.0], [1.0; 3]);
            model.add_part(make_mesh_part("crystal_ring", "item_root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
        }

        "pendant" => {
            let (v, f) = make_torus(0.22, 0.068, 24, 12, [0.0; 3], true);
            model.add_part(make_mesh_part("jade_disc", "item_root", v, f, c_pri, MaterialSpec::jade("jade_disc", 0.20), 0.0, Some(mix_rgb(c_pri, Vec3::ONE, 0.35)), false));
            let (v, f) = make_torus(0.26, 0.018, 24, 8, [0.0; 3], true);
            model.add_part(make_mesh_part("jade_gold_rim", "item_root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_crystal(0.075, 0.15, 6, [0.0; 3]);
            model.add_part(make_mesh_part("jade_center_gem", "item_root", v, f, c_glow, mat_glow.clone(), 0.0, None, true));
            let (v, f) = make_sphere(0.055, 0.055, 0.04, 8, 10, [0.0, 0.30, 0.0]);
            model.add_part(make_mesh_part("pendant_knot", "item_root", v, f, c_rib, MaterialSpec::cloth("knot"), 0.0, None, false));
            let (v, f) = make_tube(&[Vec3::new(0.0, -0.26, 0.0), Vec3::new(0.0, -0.38, 0.02), Vec3::new(0.03, -0.50, 0.0)], &[0.035, 0.058, 0.022], 10, 4, 1.0, true);
            model.add_part(make_mesh_part("pendant_tassel", "item_root", v, f, c_rib, MaterialSpec::cloth("tassel"), 0.22, None, false));
        }

        "donghuang_bell" => {
            // 洪荒法宝 — 东皇钟 (Legendary Antique Bronze-Gold Bell + Chaos Spirit Core)
            let bell_prof = [
                (0.31, -0.26), (0.28, -0.22), (0.24, -0.06), (0.21, 0.12),
                (0.16, 0.24), (0.08, 0.30), (0.01, 0.32),
            ];
            let (v, f) = make_lathe(&bell_prof, 24, 1.0, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part("bell_body", "item_root", v, f, hex_to_rgb("#D9A036"), mat_gold.clone(), 0.22, Some(hex_to_rgb("#FFE394")), false));

            let (v, f) = make_torus(0.30, 0.026, 24, 8, [0.0, -0.24, 0.0], false);
            model.add_part(make_mesh_part("bell_lip_ring", "item_root", v, f, hex_to_rgb("#F7C948"), mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_torus(0.23, 0.018, 24, 8, [0.0, 0.02, 0.0], false);
            model.add_part(make_mesh_part("bell_mid_ring", "item_root", v, f, hex_to_rgb("#FFE17D"), mat_gold.clone(), 0.0, None, false));

            for i in 0..4 {
                let ang = (i as f32 * 90.0 + 45.0).to_radians();
                let (v, f) = make_sphere(0.042, 0.042, 0.042, 10, 14, [0.23 * ang.cos(), 0.02, 0.23 * ang.sin()]);
                model.add_part(make_mesh_part(format!("bell_stud_{i}"), "item_root", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            }
            let (v, f) = make_torus(0.085, 0.024, 20, 8, [0.0, 0.36, 0.0], true);
            model.add_part(make_mesh_part("bell_handle", "item_root", v, f, hex_to_rgb("#F5C242"), mat_gold.clone(), 0.0, None, false));

            let (v, f) = make_torus(0.38, 0.014, 24, 8, [0.0, -0.04, 0.0], false);
            let v = xform_verts(v, [0.0; 3], [18.0, 0.0, -14.0], [1.0; 3]);
            model.add_part(make_mesh_part("bell_aura", "item_root", v, f, c_glow, MaterialSpec::glow("bell_aura", 0.90, 1.0, false), 0.0, None, false));
            let (v, f) = make_crystal(0.072, 0.17, 6, [0.0, -0.32, 0.0]);
            model.add_part(make_mesh_part("bell_clapper", "item_root", v, f, c_glow, MaterialSpec::glow("bell_clapper", 0.95, 1.0, false), 0.0, None, true));
        }

        "scroll" => {
            let (v, f) = make_cylinder(0.115, 0.115, 0.56, 18, 1.0, -0.28, true, true);
            let v = xform_verts(v, [0.0; 3], [0.0, 0.0, -42.0], [1.0; 3]);
            model.add_part(make_mesh_part("scroll_paper", "item_root", v, f, hex_to_rgb("#F4E4C1"), mat_wood.clone(), 0.0, None, false));
            for side in [-1.0f32, 1.0f32] {
                let yb = side * 0.28 - if side < 0.0 { 0.14 } else { 0.0 };
                let (v, f) = make_cylinder(0.048, 0.048, 0.14, 12, 1.0, yb, true, true);
                let v = xform_verts(v, [0.0; 3], [0.0, 0.0, -42.0], [1.0; 3]);
                model.add_part(make_mesh_part(format!("scroll_rod_{}", if side > 0.0 { "t" } else { "b" }), "item_root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            }
            let (v, f) = make_torus(0.125, 0.024, 20, 8, [0.0; 3], false);
            let v = xform_verts(v, [0.0; 3], [0.0, 0.0, -42.0], [1.0; 3]);
            model.add_part(make_mesh_part("scroll_tie", "item_root", v, f, c_rib, MaterialSpec::cloth("tie"), 0.0, None, false));
        }

        "armor" => {
            let armor_prof = [(0.18, -0.26), (0.22, -0.05), (0.25, 0.16), (0.17, 0.26)];
            let (v, f) = make_lathe(&armor_prof, 16, 0.72, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part("armor_cuirass", "item_root", v, f, c_pri, MaterialSpec::metal("armor_metal"), 0.20, None, false));
            for side in [-1.0f32, 1.0f32] {
                let (v, f) = make_sphere(0.13, 0.095, 0.13, 8, 12, [side * 0.25, 0.17, 0.0]);
                model.add_part(make_mesh_part(format!("armor_pauldron_{}", if side > 0.0 { "l" } else { "r" }), "item_root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            }
            let (v, f) = make_crystal(0.075, 0.14, 6, [0.0, 0.05, 0.18]);
            model.add_part(make_mesh_part("armor_core", "item_root", v, f, c_glow, mat_glow.clone(), 0.0, None, true));
        }

        "peach" => {
            let peach_prof = [(0.02, -0.22), (0.19, -0.18), (0.27, -0.04), (0.24, 0.12), (0.12, 0.25), (0.01, 0.32)];
            let (v, f) = make_lathe(&peach_prof, 22, 1.0, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part("peach_body", "item_root", v, f, hex_to_rgb("#F9D8B8"), mat_gloss.clone(), 0.0, Some(hex_to_rgb("#F26D85")), false));
            for side in [-1.0f32, 1.0f32] {
                let (v, f) = make_ribbon(&[Vec3::new(0.0, -0.20, 0.0), Vec3::new(side * 0.18, -0.14, 0.06), Vec3::new(side * 0.30, -0.02, 0.02)], &[0.03, 0.07, 0.01], 0.008, 4);
                model.add_part(make_mesh_part(format!("peach_leaf_{}", if side > 0.0 { "l" } else { "r" }), "item_root", v, f, hex_to_rgb("#3FA34D"), MaterialSpec::silk("leaf"), 0.0, None, false));
            }
        }

        // === 《仙盟斩道》6大装备槽补齐: 头盔 / 项链 / 腰带 / 靴子 ===
        "helmet" => {
            let dome_prof = [(0.26, -0.10), (0.28, 0.04), (0.24, 0.18), (0.14, 0.27), (0.01, 0.30)];
            let (v, f) = make_lathe(&dome_prof, 20, 1.0, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part("helm_dome", "item_root", v, f, c_pri, MaterialSpec::metal("helm_metal"), 0.18, Some(c_sec), false));
            let (v, f) = make_torus(0.265, 0.028, 22, 8, [0.0, -0.08, 0.0], false);
            model.add_part(make_mesh_part("helm_brim", "item_root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_box(0.065, 0.24, 0.04, [0.0, 0.05, 0.26], 0.01);
            model.add_part(make_mesh_part("helm_noseguard", "item_root", v, f, c_acc, mat_gold.clone(), 0.0, None, true));
            let (v, f) = make_crystal(0.055, 0.14, 6, [0.0, 0.18, 0.26]);
            model.add_part(make_mesh_part("helm_gem", "item_root", v, f, c_glow, mat_glow.clone(), 0.0, None, true));
            for side in [-1.0f32, 1.0f32] {
                let (v, f) = make_ribbon(&[Vec3::new(side * 0.10, 0.28, 0.0), Vec3::new(side * 0.26, 0.42, -0.06), Vec3::new(side * 0.36, 0.32, -0.14)], &[0.03, 0.055, 0.015], 0.008, 4);
                model.add_part(make_mesh_part(format!("helm_plume_{}", if side > 0.0 { "l" } else { "r" }), "item_root", v, f, c_rib, MaterialSpec::silk("plume"), 0.0, None, false));
            }
        }

        "necklace" => {
            let (v, f) = make_torus(0.28, 0.022, 28, 8, [0.0, 0.08, 0.0], true);
            model.add_part(make_mesh_part("neck_chain", "item_root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            for i in 0..9 {
                let ang = (-75.0 + i as f32 * 18.75 - 90.0).to_radians();
                let r = if i == 4 { 0.055 } else { 0.032 };
                let (v, f) = make_sphere(r, r, r, 10, 12, [0.28 * ang.cos(), 0.08 + 0.28 * ang.sin(), 0.02]);
                let mat = if i == 4 { mat_glow.clone() } else { MaterialSpec::jade("bead", 0.25) };
                model.add_part(make_mesh_part(format!("neck_bead_{i}"), "item_root", v, f, if i == 4 { c_glow } else { c_pri }, mat, 0.0, None, false));
            }
            let (v, f) = make_crystal(0.085, 0.19, 6, [0.0, -0.24, 0.03]);
            model.add_part(make_mesh_part("neck_pendant", "item_root", v, f, c_glow, mat_glow.clone(), 0.0, None, true));
            let (v, f) = make_torus(0.10, 0.015, 20, 6, [0.0, -0.24, 0.03], true);
            model.add_part(make_mesh_part("neck_pendant_rim", "item_root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
        }

        "belt" => {
            let (v, f) = make_torus(0.28, 0.068, 28, 12, [0.0, 0.04, 0.0], false);
            let v = xform_verts(v, [0.0; 3], [22.0, 0.0, 0.0], [1.0, 0.72, 1.0]);
            model.add_part(make_mesh_part("belt_strap", "item_root", v, f, c_pri, MaterialSpec::cloth("belt_leather"), 0.20, None, false));
            let (v, f) = make_box(0.18, 0.14, 0.05, [0.0, -0.02, 0.29], 0.018);
            model.add_part(make_mesh_part("belt_buckle", "item_root", v, f, c_acc, mat_gold.clone(), 0.0, None, true));
            let (v, f) = make_crystal(0.052, 0.095, 6, [0.0, -0.02, 0.325]);
            model.add_part(make_mesh_part("belt_gem", "item_root", v, f, c_glow, mat_glow.clone(), 0.0, None, true));
            for side in [-1.0f32, 1.0f32] {
                let (v, f) = make_ribbon(&[Vec3::new(side * 0.08, -0.08, 0.27), Vec3::new(side * 0.12, -0.24, 0.24), Vec3::new(side * 0.15, -0.36, 0.20)], &[0.035, 0.042, 0.018], 0.008, 4);
                model.add_part(make_mesh_part(format!("belt_sash_{}", if side > 0.0 { "l" } else { "r" }), "item_root", v, f, c_rib, MaterialSpec::silk("sash"), 0.0, None, false));
            }
        }

        "boots" => {
            for (idx, ox) in [-0.15f32, 0.15f32].iter().enumerate() {
                let (v, f) = make_cylinder(0.095, 0.11, 0.38, 14, 1.0, -0.14, true, true);
                let v = xform_verts(v, [*ox, 0.0, -0.03], [0.0, if *ox > 0.0 { -12.0 } else { 12.0 }, 0.0], [1.0; 3]);
                model.add_part(make_mesh_part(format!("boot_shaft_{idx}"), "item_root", v, f, c_pri, MaterialSpec::cloth("boot_leather"), 0.18, None, false));
                let (v, f) = make_box(0.16, 0.11, 0.29, [*ox, -0.15, 0.06], 0.028);
                model.add_part(make_mesh_part(format!("boot_foot_{idx}"), "item_root", v, f, mix_rgb(c_pri, Vec3::ZERO, 0.2), MaterialSpec::cloth("boot_sole"), 0.0, None, true));
                let (v, f) = make_torus(0.115, 0.018, 18, 6, [*ox, 0.22, -0.03], false);
                model.add_part(make_mesh_part(format!("boot_trim_{idx}"), "item_root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
                let (v, f) = make_ribbon(&[Vec3::new(*ox + if *ox > 0.0 { 0.10 } else { -0.10 }, 0.14, -0.02), Vec3::new(*ox + if *ox > 0.0 { 0.22 } else { -0.22 }, 0.22, -0.12)], &[0.025, 0.045, 0.012], 0.008, 3);
                model.add_part(make_mesh_part(format!("boot_wing_{idx}"), "item_root", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            }
        }

        // === 6大宝石 / 点化石 & S品太虚定灵玉 ===
        "gem" => {
            let gem_prof = [(0.01, -0.28), (0.20, -0.06), (0.24, 0.06), (0.16, 0.22), (0.01, 0.28)];
            let (v, f) = make_lathe(&gem_prof, 8, 1.0, true, true, [0.0; 3], (0.0, TAU));
            let mat_gem = MaterialSpec { name: "gem_cut".into(), shader: ShaderType::Jade, metallic: 0.35, roughness: 0.14, emissive: 0.38, ..Default::default() };
            model.add_part(make_mesh_part("gem_core", "item_root", v, f, c_pri, mat_gem, 0.0, Some(c_glow), true));
            let (v, f) = make_torus(0.30, 0.014, 24, 6, [0.0; 3], false);
            let v = xform_verts(v, [0.0; 3], [28.0, 0.0, -22.0], [1.0; 3]);
            model.add_part(make_mesh_part("gem_orbit_ring", "item_root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            for i in 0..4 {
                let a = (i as f32 * 90.0).to_radians();
                let (v, f) = make_crystal(0.035, 0.09, 4, [0.30 * a.cos(), 0.0, 0.30 * a.sin()]);
                model.add_part(make_mesh_part(format!("gem_spark_{i}"), "item_root", v, f, c_glow, mat_glow.clone(), 0.0, None, true));
            }
        }

        "taixu_jade" => {
            // S品核心道具：太虚定灵玉（续契定灵宝玉 — 双层仙环+温润苍玉璧+鎏金太虚纹）
            let (v, f) = make_torus(0.24, 0.072, 28, 14, [0.0; 3], true);
            model.add_part(make_mesh_part("taixu_bi_disc", "item_root", v, f, c_pri, MaterialSpec::jade("taixu_jade", 0.35), 0.0, Some(c_glow), false));
            let (v, f) = make_torus(0.31, 0.020, 28, 8, [0.0; 3], true);
            model.add_part(make_mesh_part("taixu_gold_frame", "item_root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_torus(0.38, 0.014, 28, 6, [0.0; 3], false);
            let v = xform_verts(v, [0.0; 3], [32.0, 0.0, -24.0], [1.0; 3]);
            model.add_part(make_mesh_part("taixu_celestial_ring", "item_root", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            let (v, f) = make_crystal(0.095, 0.24, 6, [0.0; 3]);
            model.add_part(make_mesh_part("taixu_spirit_core", "item_root", v, f, c_glow, MaterialSpec::glow("taixu_core", 0.96, 1.0, false), 0.0, None, true));
            for i in 0..4 {
                let a = (i as f32 * 90.0).to_radians();
                let (v, f) = make_sphere(0.042, 0.042, 0.042, 8, 10, [0.31 * a.cos(), 0.31 * a.sin(), 0.0]);
                model.add_part(make_mesh_part(format!("taixu_node_{i}"), "item_root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            }
        }

        // === 12 战术法器补齐: 净瓶 / 玄镜 / 夺魄铃 / 甘露樽 / 法印 / 战鼓 ===
        "vase" => {
            let vase_prof = [(0.11, -0.32), (0.16, -0.26), (0.24, -0.06), (0.18, 0.12), (0.075, 0.22), (0.085, 0.34), (0.12, 0.38)];
            let (v, f) = make_lathe(&vase_prof, 24, 1.0, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part("vase_body", "item_root", v, f, c_pri, MaterialSpec::jade("qingxu_vase", 0.25), 0.16, Some(c_sec), false));
            let (v, f) = make_torus(0.11, 0.018, 20, 6, [0.0, 0.36, 0.0], false);
            model.add_part(make_mesh_part("vase_rim", "item_root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_tube(&[Vec3::new(0.0, 0.34, 0.0), Vec3::new(0.08, 0.50, 0.03), Vec3::new(0.18, 0.56, 0.05)], &[0.014, 0.010, 0.006], 8, 3, 1.0, true);
            model.add_part(make_mesh_part("vase_willow", "item_root", v, f, hex_to_rgb("#3FA34D"), MaterialSpec::silk("willow"), 0.0, None, false));
            let (v, f) = make_torus(0.30, 0.012, 24, 6, [0.0, 0.02, 0.0], false);
            model.add_part(make_mesh_part("vase_aura", "item_root", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
        }

        "mirror" => {
            let (v, f) = make_cylinder(0.28, 0.28, 0.045, 8, 1.0, -0.022, true, true);
            let v = xform_verts(v, [0.0, 0.06, 0.0], [90.0, 0.0, 0.0], [1.0; 3]);
            model.add_part(make_mesh_part("mirror_rim", "item_root", v, f, c_acc, mat_gold.clone(), 0.0, None, true));
            let (v, f) = make_cylinder(0.21, 0.21, 0.052, 20, 1.0, -0.026, true, true);
            let v = xform_verts(v, [0.0, 0.06, 0.0], [90.0, 0.0, 0.0], [1.0; 3]);
            model.add_part(make_mesh_part("mirror_face", "item_root", v, f, c_glow, MaterialSpec::glow("taiji_face", 0.82, 1.0, false), 0.0, Some(c_pri), false));
            let (v, f) = make_cylinder(0.035, 0.048, 0.26, 10, 1.0, -0.36, true, true);
            model.add_part(make_mesh_part("mirror_handle", "item_root", v, f, c_pri, mat_wood.clone(), 0.0, None, false));
            let (v, f) = make_torus(0.33, 0.015, 24, 6, [0.0, 0.06, 0.0], true);
            model.add_part(make_mesh_part("mirror_halo", "item_root", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
        }

        "bell_spirit" => {
            let prof = [(0.20, -0.18), (0.16, -0.05), (0.12, 0.12), (0.04, 0.20)];
            let (v, f) = make_lathe(&prof, 20, 1.0, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part("spirit_bell_cup", "item_root", v, f, c_pri, MaterialSpec::metal("spirit_bronze"), 0.18, Some(c_acc), false));
            let (v, f) = make_cylinder(0.028, 0.035, 0.24, 10, 1.0, 0.20, true, true);
            model.add_part(make_mesh_part("spirit_bell_handle", "item_root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_crystal(0.055, 0.14, 6, [0.0, 0.46, 0.0]);
            model.add_part(make_mesh_part("spirit_bell_finial", "item_root", v, f, c_glow, mat_glow.clone(), 0.0, None, true));
            for i in 0..2 {
                let (v, f) = make_torus(0.28 + i as f32 * 0.08, 0.014, 24, 6, [0.0, -0.10, 0.0], false);
                let v = xform_verts(v, [0.0; 3], [if i == 0 { 22.0 } else { -24.0 }, 0.0, 0.0], [1.0; 3]);
                model.add_part(make_mesh_part(format!("spirit_wave_{i}"), "item_root", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            }
        }

        "chalice" => {
            let prof = [(0.16, -0.30), (0.12, -0.24), (0.045, -0.12), (0.045, 0.04), (0.20, 0.16), (0.24, 0.32), (0.19, 0.34)];
            let (v, f) = make_lathe(&prof, 22, 1.0, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part("chalice_body", "item_root", v, f, c_pri, MaterialSpec::jade("chalice_jade", 0.22), 0.15, Some(c_acc), false));
            let (v, f) = make_torus(0.235, 0.018, 22, 6, [0.0, 0.32, 0.0], false);
            model.add_part(make_mesh_part("chalice_rim", "item_root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_sphere(0.11, 0.09, 0.11, 10, 14, [0.0, 0.30, 0.0]);
            model.add_part(make_mesh_part("chalice_nectar", "item_root", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
        }

        "seal" => {
            // 镇岳压山印 / 凝滞寒冰印 / 流云疾风靴印 — 帝玉方印 + 蟠龙印钮
            let (v, f) = make_box(0.42, 0.22, 0.42, [0.0, -0.10, 0.0], 0.022);
            model.add_part(make_mesh_part("seal_block", "item_root", v, f, c_pri, MaterialSpec::jade("imperial_seal", 0.26), 0.18, Some(c_sec), true));
            let (v, f) = make_box(0.45, 0.05, 0.45, [0.0, -0.20, 0.0], 0.008);
            model.add_part(make_mesh_part("seal_foot", "item_root", v, f, c_acc, mat_gold.clone(), 0.0, None, true));
            let (v, f) = make_torus(0.12, 0.042, 20, 10, [0.0, 0.10, 0.0], true);
            model.add_part(make_mesh_part("seal_knob", "item_root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_crystal(0.065, 0.14, 6, [0.0, 0.24, 0.0]);
            model.add_part(make_mesh_part("seal_top_gem", "item_root", v, f, c_glow, mat_glow.clone(), 0.0, None, true));
            let (v, f) = make_torus(0.36, 0.015, 24, 6, [0.0, -0.18, 0.0], false);
            model.add_part(make_mesh_part("seal_aura", "item_root", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
        }

        "drum" => {
            let (v, f) = make_cylinder(0.26, 0.26, 0.22, 22, 1.0, -0.11, true, true);
            let v = xform_verts(v, [0.0, 0.06, 0.0], [90.0, 0.0, 0.0], [1.0; 3]);
            model.add_part(make_mesh_part("drum_shell", "item_root", v, f, c_pri, mat_wood.clone(), 0.20, None, false));
            let (v, f) = make_cylinder(0.22, 0.22, 0.235, 22, 1.0, -0.117, true, true);
            let v = xform_verts(v, [0.0, 0.06, 0.0], [90.0, 0.0, 0.0], [1.0; 3]);
            model.add_part(make_mesh_part("drum_skin", "item_root", v, f, hex_to_rgb("#F4E1B8"), MaterialSpec::cloth("drum_skin"), 0.0, None, false));
            let (v, f) = make_torus(0.265, 0.022, 24, 8, [0.0, 0.06, 0.0], true);
            model.add_part(make_mesh_part("drum_ring", "item_root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            for side in [-1.0f32, 1.0f32] {
                let (v, f) = make_box(0.055, 0.34, 0.07, [side * 0.22, -0.18, 0.0], 0.01);
                model.add_part(make_mesh_part(format!("drum_leg_{}", if side > 0.0 { "l" } else { "r" }), "item_root", v, f, hex_to_rgb("#5A3424"), mat_wood.clone(), 0.0, None, true));
            }
            let (v, f) = make_torus(0.35, 0.015, 24, 6, [0.0, 0.06, 0.0], true);
            model.add_part(make_mesh_part("drum_aura", "item_root", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
        }

        // === v2.1 增量法器与丹药器型: 仙莲 / 双曜灯 / 道幡 / 玄甲盾 / 玉丹瓶 ===
        "lotus" => {
            let base_prof = [(0.14, -0.24), (0.20, -0.18), (0.16, -0.08), (0.12, -0.02)];
            let (v, f) = make_lathe(&base_prof, 20, 1.0, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part("lotus_calyx", "item_root", v, f, c_pri, MaterialSpec::jade("lotus_calyx", 0.18), 0.16, Some(c_sec), false));
            for ring in 0..2 {
                let count = if ring == 0 { 6 } else { 5 };
                let radius = if ring == 0 { 0.24 } else { 0.15 };
                let y_off = if ring == 0 { -0.02 } else { 0.07 };
                let tilt = if ring == 0 { 42.0 } else { 22.0 };
                let col = if ring == 0 { c_pri } else { c_sec };
                for i in 0..count {
                    let ang_deg = i as f32 * (360.0 / count as f32) + if ring == 1 { 36.0 } else { 0.0 };
                    let ang = ang_deg.to_radians();
                    let (v, f) = make_sphere(0.085, 0.16, 0.032, 8, 12, [0.0; 3]);
                    let v = xform_verts(v, [radius * ang.cos(), y_off, radius * ang.sin()], [tilt, -ang_deg + 90.0, 0.0], [1.0; 3]);
                    model.add_part(make_mesh_part(format!("lotus_petal_{ring}_{i}"), "item_root", v, f, col, MaterialSpec::jade("lotus_petal", 0.24), 0.0, Some(c_glow), false));
                }
            }
            let (v, f) = make_sphere(0.095, 0.095, 0.095, 10, 14, [0.0, 0.13, 0.0]);
            model.add_part(make_mesh_part("lotus_core", "item_root", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            let (v, f) = make_torus(0.32, 0.014, 24, 6, [0.0, 0.04, 0.0], false);
            model.add_part(make_mesh_part("lotus_aura", "item_root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
        }

        "lamp" => {
            let lamp_prof = [(0.18, -0.32), (0.14, -0.26), (0.06, -0.14), (0.07, -0.02), (0.24, 0.06), (0.27, 0.14), (0.22, 0.16)];
            let (v, f) = make_lathe(&lamp_prof, 20, 1.0, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part("lamp_body", "item_root", v, f, c_pri, MaterialSpec::metal("lamp_bronze"), 0.20, Some(c_acc), false));
            let (v, f) = make_torus(0.26, 0.020, 22, 8, [0.0, 0.14, 0.0], false);
            model.add_part(make_mesh_part("lamp_rim", "item_root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            for (idx, ox) in [-0.075f32, 0.075f32].iter().enumerate() {
                let (v, f) = make_crystal(0.065, 0.24, 6, [*ox, 0.25, 0.0]);
                model.add_part(make_mesh_part(format!("lamp_flame_{idx}"), "item_root", v, f, c_glow, MaterialSpec::glow("lamp_flame", 0.94, 1.0, false), 0.0, Some(c_sec), true));
            }
            let (v, f) = make_torus(0.33, 0.015, 24, 6, [0.0, 0.22, 0.0], true);
            model.add_part(make_mesh_part("lamp_halo", "item_root", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
        }

        "banner" => {
            let (v, f) = make_cylinder(0.026, 0.022, 0.84, 12, 1.0, -0.40, true, true);
            model.add_part(make_mesh_part("banner_pole", "item_root", v, f, c_acc, mat_gold.clone(), 0.16, None, false));
            let (v, f) = make_crystal(0.055, 0.14, 6, [0.0, 0.48, 0.0]);
            model.add_part(make_mesh_part("banner_finial", "item_root", v, f, c_glow, mat_glow.clone(), 0.0, None, true));
            let (v, f) = make_box(0.42, 0.036, 0.036, [0.0, 0.34, 0.0], 0.008);
            model.add_part(make_mesh_part("banner_crossbar", "item_root", v, f, c_acc, mat_gold.clone(), 0.0, None, true));
            let (v, f) = make_ribbon(
                &[Vec3::new(0.0, 0.32, 0.02), Vec3::new(0.02, 0.04, 0.06), Vec3::new(-0.02, -0.28, 0.03)],
                &[0.18, 0.17, 0.10],
                0.014,
                5,
            );
            model.add_part(make_mesh_part("banner_cloth", "item_root", v, f, c_pri, MaterialSpec::silk("banner_silk"), 0.14, Some(c_sec), false));
            let (v, f) = make_sphere(0.075, 0.075, 0.028, 8, 12, [0.01, 0.10, 0.075]);
            model.add_part(make_mesh_part("banner_emblem", "item_root", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            let (v, f) = make_torus(0.32, 0.014, 24, 6, [0.0, 0.10, 0.0], true);
            model.add_part(make_mesh_part("banner_aura", "item_root", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
        }

        "shield" => {
            let (v, f) = make_cylinder(0.30, 0.30, 0.06, 6, 1.0, -0.03, true, true);
            let v = xform_verts(v, [0.0, 0.02, 0.0], [90.0, 0.0, 30.0], [0.92, 1.12, 1.0]);
            model.add_part(make_mesh_part("shield_plate", "item_root", v, f, c_pri, MaterialSpec::metal("shield_metal"), 0.22, Some(c_sec), true));
            let (v, f) = make_torus(0.285, 0.026, 24, 8, [0.0, 0.02, 0.02], true);
            let v = xform_verts(v, [0.0; 3], [0.0; 3], [0.92, 1.12, 1.0]);
            model.add_part(make_mesh_part("shield_rim", "item_root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_sphere(0.11, 0.11, 0.06, 10, 14, [0.0, 0.02, 0.05]);
            model.add_part(make_mesh_part("shield_boss", "item_root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_crystal(0.062, 0.13, 6, [0.0, 0.02, 0.10]);
            model.add_part(make_mesh_part("shield_core", "item_root", v, f, c_glow, mat_glow.clone(), 0.0, None, true));
            let (v, f) = make_torus(0.36, 0.014, 24, 6, [0.0, 0.02, 0.0], true);
            model.add_part(make_mesh_part("shield_ward_ring", "item_root", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
        }

        "pill_bottle" => {
            let bottle_prof = [
                (0.11, -0.30), (0.20, -0.24), (0.23, -0.06), (0.20, 0.12),
                (0.085, 0.21), (0.080, 0.30), (0.105, 0.34),
            ];
            let (v, f) = make_lathe(&bottle_prof, 22, 1.0, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part("bottle_body", "item_root", v, f, c_pri, MaterialSpec::jade("porcelain_jade", 0.22), 0.18, Some(c_sec), false));
            let (v, f) = make_cylinder(0.062, 0.072, 0.09, 14, 1.0, 0.34, true, true);
            model.add_part(make_mesh_part("bottle_stopper", "item_root", v, f, c_rib, MaterialSpec::cloth("silk_stopper"), 0.0, None, false));
            let (v, f) = make_torus(0.095, 0.020, 20, 8, [0.0, 0.24, 0.0], false);
            model.add_part(make_mesh_part("bottle_collar", "item_root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_box(0.12, 0.16, 0.026, [0.0, -0.04, 0.22], 0.008);
            model.add_part(make_mesh_part("bottle_label", "item_root", v, f, c_sec, mat_wood.clone(), 0.0, None, true));
            let (v, f) = make_sphere(0.055, 0.055, 0.055, 10, 12, [0.0, -0.04, 0.245]);
            model.add_part(make_mesh_part("bottle_pill_emblem", "item_root", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            let (v, f) = make_torus(0.28, 0.012, 22, 6, [0.0, -0.04, 0.0], false);
            model.add_part(make_mesh_part("bottle_aura", "item_root", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
        }

        _ => {
            let pal_rgb = ItemPaletteRgb { pri: c_pri, sec: c_sec, acc: c_acc, rib: c_rib, glow: c_glow };
            if !try_build_material_item(&itype, &mut model, &pal_rgb)
                && !try_build_elixir_or_book_item(&itype, &mut model, &pal_rgb)
            {
                return Err(format!("Unsupported item type: '{itype}'"));
            }
        }
    }

    append_extra_parts(&mut model, bp, &palette);
    let anims = bp.get_string_list("animations").filter(|v| !v.is_empty()).unwrap_or_else(|| vec!["idle".to_string()]);
    model.animations = build_item_animations(&anims);
    Ok(model)
}
