//! Parametric 3D 2.5D Scene Architecture, Trees, Props & Isometric Ground Tiles builder.

mod architecture;
mod landmarks;
mod monuments;
mod nature;
mod town_props;

use std::collections::BTreeMap;
use std::f32::consts::TAU;

use crate::core::data::Value;
use crate::core::ir::{AnimationClip, AssetModel, BonePose, MaterialSpec, ShaderType};
use crate::core::math3d::Vec3;
use crate::core::palette::hex_to_rgb;

use super::append_extra_parts;

pub(super) struct SceneCtx<'a> {
    pub palette: &'a BTreeMap<String, String>,
    pub c_pri: Vec3,
    pub c_sec: Vec3,
    pub c_acc: Vec3,
    pub c_stone: Vec3,
    pub c_fol: Vec3,
    pub c_glow: Vec3,
    pub mat_stone: MaterialSpec,
    pub mat_wood: MaterialSpec,
    pub mat_roof: MaterialSpec,
    pub mat_gold: MaterialSpec,
    pub mat_glow: MaterialSpec,
}

fn build_scene_animations(stype: &str, requested: &[String]) -> BTreeMap<String, AnimationClip> {
    let mut clips = BTreeMap::new();
    for name in requested {
        if name == "idle" {
            let n = 6;
            let mut poses = Vec::with_capacity(n);
            for i in 0..n {
                let a = TAU * (i as f32 / n as f32);
                let (s, c) = a.sin_cos();
                let mut m = BTreeMap::new();
                match stype {
                    "portal" => {
                        m.insert("ring_outer".into(), BonePose::rot(0.0, i as f32 * 60.0, 0.0));
                        m.insert("ring_inner".into(), BonePose::rot(0.0, -(i as f32) * 60.0, 0.0));
                        m.insert("core_crystal".into(), BonePose { pos: [0.0, 0.08 * s, 0.0], rot: [0.0, i as f32 * 60.0, 0.0], scale: [1.0; 3] });
                    }
                    "lantern_post" => {
                        m.insert("lantern".into(), BonePose::rot(5.0 * s, 0.0, 7.0 * c));
                    }
                    "peach_tree" | "pine_tree" | "bamboo_grove" | "willow_tree" | "flower_bush" => {
                        m.insert("canopy".into(), BonePose::rot(1.8 * s, 1.2 * c, 2.2 * s));
                    }
                    "guild_banner" => {
                        m.insert("banner_cloth".into(), BonePose::rot(3.0 * s, 9.0 * c, 4.0 * s));
                    }
                    "brazier_fire" | "volcanic_vent" | "incense_burner" | "sword_forge" | "vermilion_brazier" => {
                        m.insert(
                            "prop_top".into(),
                            BonePose {
                                pos: [0.0, 0.04 * s, 0.0],
                                rot: [3.0 * s, i as f32 * 60.0, 3.0 * c],
                                scale: [1.0 + 0.06 * s, 1.0 + 0.12 * c, 1.0 + 0.06 * s],
                            },
                        );
                    }
                    "bell_tower"
                    | "bone_gate"
                    | "ice_arch"
                    | "waterfall_cliff"
                    | "crystal_cluster"
                    | "armillary_sphere"
                    | "seal_pagoda"
                    | "giant_sword_monolith"
                    | "lightning_tower"
                    | "thunder_conduit"
                    | "treasure_case"
                    | "beast_altar"
                    | "frostfire_pillar"
                    | "yinyang_stele"
                    | "wuxing_obelisk"
                    | "dragon_pillar"
                    | "celestial_gate"
                    | "leyline_flag"
                    | "guardian_statue"
                    | "phoenix_statue"
                    | "hexagram_wheel"
                    | "guild_statue"
                    | "thunder_pillar"
                    | "ice_altar"
                    | "lava_altar"
                    | "alchemy_furnace" => {
                        m.insert(
                            "prop_top".into(),
                            BonePose {
                                pos: [0.0, 0.03 * s, 0.0],
                                rot: [0.0, i as f32 * 60.0, 0.0],
                                scale: [1.0; 3],
                            },
                        );
                    }
                    _ => {
                        m.insert("prop_top".into(), BonePose::pos(0.0, 0.01 * s, 0.0));
                    }
                }
                poses.push(m);
            }
            clips.insert("idle".into(), AnimationClip::new("idle", 6, true, poses));
        }
    }
    clips
}

pub fn build_scene(bp: &Value) -> Result<AssetModel, String> {
    let asset_id = bp.get_str("id", "scene_unknown");
    let name = bp.get_str("name", &asset_id);
    let cfg = bp.get("scene").cloned().unwrap_or_else(Value::empty_map);
    let stype = cfg.get_str("type", "pavilion").to_lowercase();

    let mut palette: BTreeMap<String, String> = [
        ("primary", "#B83A3A"),
        ("secondary", "#2E5B75"),
        ("accent", "#E8B94E"),
        ("stone", "#CBD5E1"),
        ("foliage", "#F59EBD"),
        ("glow", "#FF8C42"),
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

    let ctx = SceneCtx {
        palette: &palette,
        c_pri: hex_to_rgb(&palette["primary"]),
        c_sec: hex_to_rgb(&palette["secondary"]),
        c_acc: hex_to_rgb(&palette["accent"]),
        c_stone: hex_to_rgb(&palette["stone"]),
        c_fol: hex_to_rgb(&palette["foliage"]),
        c_glow: hex_to_rgb(&palette["glow"]),
        mat_stone: MaterialSpec { name: "stone".into(), shader: ShaderType::Cloth, roughness: 0.76, ..Default::default() },
        mat_wood: MaterialSpec { name: "wood".into(), shader: ShaderType::Cloth, roughness: 0.64, ..Default::default() },
        mat_roof: MaterialSpec { name: "roof_tile".into(), shader: ShaderType::Jade, metallic: 0.28, roughness: 0.30, ..Default::default() },
        mat_gold: MaterialSpec::gold("gold"),
        mat_glow: MaterialSpec::glow("glow", 0.86, 1.0, false),
    };

    let mut model = AssetModel::new(asset_id, name, "scene");
    model.description = bp.get_str("description", "");
    model.scene_type = stype.clone();
    model.palette = palette.clone();
    model.render_meta = bp.get("render").cloned().unwrap_or_else(Value::empty_map);
    model.add_bone("root", None, [0.0; 3], [0.0; 3]);
    model.add_bone("prop_top", Some("root"), [0.0; 3], [0.0; 3]);

    let handled = architecture::build_architecture(&stype, &mut model, &ctx)
        || nature::build_nature(&stype, &mut model, &ctx)
        || town_props::build_town_props(&stype, &mut model, &ctx)
        || landmarks::build_landmarks(&stype, &mut model, &ctx)
        || monuments::build_monuments(&stype, &mut model, &ctx);
    if !handled {
        return Err(format!("Unsupported scene type: '{stype}'"));
    }

    append_extra_parts(&mut model, bp, &palette);
    let anims = bp.get_string_list("animations").filter(|v| !v.is_empty()).unwrap_or_else(|| vec!["idle".to_string()]);
    model.animations = build_scene_animations(&stype, &anims);
    Ok(model)
}
