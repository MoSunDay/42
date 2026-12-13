//! Ceremonial monuments, guild statues, banners, auction stages & celestial shrines (16 types).

use std::f32::consts::TAU;

use crate::core::ir::{make_mesh_part, AssetModel, MaterialSpec};
use crate::core::math3d::Vec3;
use crate::core::palette::{adjust_rgb, hex_to_rgb, mix_rgb};
use crate::core::primitives::{
    make_box, make_crystal, make_cylinder, make_lathe, make_sphere, make_torus, make_tube,
    xform_verts,
};

use super::SceneCtx;

pub(super) fn build_monuments(stype: &str, model: &mut AssetModel, ctx: &SceneCtx<'_>) -> bool {
    let SceneCtx { c_pri, c_sec, c_acc, c_stone, c_glow, mat_stone, mat_wood, mat_gold, mat_glow, .. } = ctx;
    let (c_pri, c_sec, c_acc, c_stone, c_glow) = (*c_pri, *c_sec, *c_acc, *c_stone, *c_glow);

    match stype {
        "guild_statue" => {
            // 帮战主城占领帮主金身雕像 (Grand Heroic Golden Cultivator Monument on Marble Pedestal + Halo)
            let (v, f) = make_cylinder(0.78, 0.72, 0.18, 8, 1.0, 0.0, true, true);
            model.add_part(make_mesh_part("statue_step1", "root", v, f, c_stone, mat_stone.clone(), 0.0, None, true));
            let (v, f) = make_cylinder(0.56, 0.50, 0.36, 8, 1.0, 0.18, true, true);
            model.add_part(make_mesh_part("statue_pedestal", "root", v, f, adjust_rgb(c_stone, 0.90), mat_stone.clone(), 0.18, None, true));
            let (v, f) = make_torus(0.54, 0.026, 24, 8, [0.0, 0.54, 0.0], false);
            model.add_part(make_mesh_part("statue_pedestal_rim", "root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            let body_prof = [(0.34, 0.54), (0.29, 0.88), (0.19, 1.12), (0.25, 1.44), (0.12, 1.54)];
            let (v, f) = make_lathe(&body_prof, 16, 0.82, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part("statue_body", "root", v, f, c_acc, mat_gold.clone(), 0.22, Some(hex_to_rgb("#FFF0A6")), false));
            let (v, f) = make_torus(0.21, 0.038, 20, 8, [0.0, 1.12, 0.0], false);
            model.add_part(make_mesh_part("statue_belt", "root", v, f, hex_to_rgb("#B8791E"), mat_gold.clone(), 0.0, None, false));
            for side in [-1.0f32, 1.0f32] {
                let (v, f) = make_sphere(0.14, 0.10, 0.13, 8, 12, [side * 0.28, 1.44, 0.0]);
                model.add_part(make_mesh_part(format!("statue_pauldron_{}", if side > 0.0 { "l" } else { "r" }), "root", v, f, hex_to_rgb("#FFE28A"), mat_gold.clone(), 0.0, None, false));
                let (v, f) = make_cylinder(0.068, 0.056, 0.42, 10, 1.0, -0.38, true, true);
                let v = xform_verts(v, [side * 0.30, 1.40, 0.04], [if side > 0.0 { -22.0 } else { -12.0 }, 0.0, side * 18.0], [1.0; 3]);
                model.add_part(make_mesh_part(format!("statue_arm_{}", if side > 0.0 { "l" } else { "r" }), "root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            }
            let (v, f) = make_box(0.46, 0.82, 0.05, [0.0, 1.02, -0.22], 0.014);
            let v = xform_verts(v, [0.0; 3], [8.0, 0.0, 0.0], [1.0; 3]);
            model.add_part(make_mesh_part("statue_cape", "root", v, f, hex_to_rgb("#A6681B"), mat_gold.clone(), 0.20, None, true));
            let (v, f) = make_sphere(0.14, 0.155, 0.14, 12, 16, [0.0, 1.70, 0.0]);
            model.add_part(make_mesh_part("statue_head", "root", v, f, hex_to_rgb("#F7CC5E"), mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_crystal(0.065, 0.18, 6, [0.0, 1.90, 0.0]);
            model.add_part(make_mesh_part("statue_crown", "root", v, f, c_glow, mat_glow.clone(), 0.0, None, true));
            let (v, f) = make_crystal(0.065, 0.96, 4, [0.34, 1.46, 0.14]);
            model.add_part(make_mesh_part("statue_sword_blade", "root", v, f, c_glow, mat_glow.clone(), 0.0, None, true));
            let (v, f) = make_box(0.24, 0.045, 0.05, [0.34, 1.12, 0.14], 0.008);
            model.add_part(make_mesh_part("statue_sword_guard", "root", v, f, hex_to_rgb("#FFE594"), mat_gold.clone(), 0.0, None, true));
            let (v, f) = make_torus(0.50, 0.026, 28, 8, [0.0, 1.56, -0.20], true);
            model.add_part(make_mesh_part("statue_guild_halo", "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            true
        }

        "guild_banner" => {
            // 帮派领主战旗 / PVP 占领界碑
            model.add_bone("banner_cloth", Some("root"), [0.0, 1.82, 0.0], [0.0; 3]);
            let (v, f) = make_cylinder(0.48, 0.40, 0.22, 6, 1.0, 0.0, true, true);
            model.add_part(make_mesh_part("banner_base", "root", v, f, c_stone, mat_stone.clone(), 0.0, None, true));
            let (v, f) = make_cylinder(0.045, 0.036, 1.92, 10, 1.0, 0.20, true, true);
            model.add_part(make_mesh_part("banner_pole", "root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_box(0.76, 0.045, 0.045, [0.0, 1.92, 0.0], 0.008);
            model.add_part(make_mesh_part("banner_crossbar", "root", v, f, c_acc, mat_gold.clone(), 0.0, None, true));
            let (v, f) = make_crystal(0.075, 0.24, 6, [0.0, 2.22, 0.0]);
            model.add_part(make_mesh_part("banner_speartip", "root", v, f, c_glow, mat_glow.clone(), 0.0, None, true));
            let (v, f) = make_box(0.56, 0.96, 0.028, [0.0, -0.46, 0.03], 0.006);
            model.add_part(make_mesh_part("banner_silk", "banner_cloth", v, f, c_pri, MaterialSpec::silk("guild_silk"), 0.18, Some(c_sec), true));
            let (v, f) = make_torus(0.16, 0.022, 20, 6, [0.0, -0.36, 0.05], true);
            model.add_part(make_mesh_part("banner_emblem", "banner_cloth", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            true
        }

        "auction_dome" => {
            // 万宝拍卖穹顶 (Grand Octagonal Golden-Canopy Auction Pavilion)
            let (v, f) = make_cylinder(1.42, 1.34, 0.26, 8, 1.0, 0.0, true, true);
            model.add_part(make_mesh_part("aud_plinth", "root", v, f, c_stone, mat_stone.clone(), 0.16, None, true));
            for i in 0..8 {
                let a = (i as f32 * 45.0).to_radians();
                let (v, f) = make_cylinder(0.075, 0.070, 1.38, 8, 1.0, 0.26, true, true);
                let v = xform_verts(v, [1.08 * a.cos(), 0.0, 1.08 * a.sin()], [0.0; 3], [1.0; 3]);
                model.add_part(make_mesh_part(format!("aud_col_{i}"), "root", v, f, c_pri, mat_wood.clone(), 0.0, None, true));
            }
            let dome = [(1.52, 1.62), (1.36, 1.82), (0.94, 2.20), (0.36, 2.48), (0.06, 2.66)];
            let (v, f) = make_lathe(&dome, 8, 1.0, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part("aud_dome", "root", v, f, c_acc, mat_gold.clone(), 0.16, None, true));
            let (v, f) = make_sphere(0.18, 0.22, 0.18, 10, 12, [0.0, 2.80, 0.0]);
            model.add_part(make_mesh_part("aud_finial", "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            true
        }

        "auction_podium" => {
            // 金玉竞价高台 (Two-Step White-Jade Auction Stage with Golden Lectern)
            let (v, f) = make_cylinder(1.04, 0.96, 0.24, 8, 1.0, 0.0, true, true);
            model.add_part(make_mesh_part("aup_step1", "root", v, f, c_stone, mat_stone.clone(), 0.14, None, true));
            let (v, f) = make_cylinder(0.78, 0.72, 0.22, 8, 1.0, 0.24, true, true);
            model.add_part(make_mesh_part("aup_step2", "root", v, f, mix_rgb(c_stone, Vec3::ONE, 0.22), mat_stone.clone(), 0.12, None, true));
            let (v, f) = make_box(0.68, 0.54, 0.36, [0.0, 0.72, 0.0], 0.02);
            model.add_part(make_mesh_part("aup_desk", "root", v, f, c_pri, mat_wood.clone(), 0.12, None, true));
            let (v, f) = make_torus(0.22, 0.032, 16, 6, [0.0, 1.12, 0.0], false);
            model.add_part(make_mesh_part("aup_ring", "prop_top", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            true
        }

        "treasure_case" => {
            // 鉴宝琉璃柜 (Rosewood Display Pedestal with Floating Spirit Anchor Jade)
            let (v, f) = make_box(0.68, 0.72, 0.68, [0.0, 0.36, 0.0], 0.02);
            model.add_part(make_mesh_part("trc_pedestal", "root", v, f, c_pri, mat_wood.clone(), 0.14, None, true));
            let (v, f) = make_box(0.54, 0.56, 0.54, [0.0, 1.02, 0.0], 0.015);
            model.add_part(make_mesh_part("trc_glass", "root", v, f, mix_rgb(c_glow, Vec3::ONE, 0.45), MaterialSpec::glow("jade_glass", 0.25, 0.36, true), 0.0, None, false));
            let (v, f) = make_crystal(0.16, 0.36, 6, [0.0, 1.04, 0.0]);
            model.add_part(make_mesh_part("trc_relic", "prop_top", v, f, c_glow, MaterialSpec::jade("anchor_jade", 0.45), 0.0, Some(c_glow), true));
            true
        }

        "beast_altar" => {
            // 帮派神兽坛 (Octagonal Guild Guardian Spirit Altar with Floating Sigil)
            let (v, f) = make_cylinder(1.06, 0.92, 0.34, 8, 1.0, 0.0, true, true);
            model.add_part(make_mesh_part("bal_base", "root", v, f, c_stone, mat_stone.clone(), 0.22, None, true));
            for i in 0..4 {
                let a = (i as f32 * 90.0 + 45.0).to_radians();
                let (v, f) = make_cylinder(0.11, 0.09, 0.86, 8, 1.0, 0.32, true, true);
                let v = xform_verts(v, [0.68 * a.cos(), 0.0, 0.68 * a.sin()], [0.0; 3], [1.0; 3]);
                model.add_part(make_mesh_part(format!("bal_pillar_{i}"), "root", v, f, c_acc, mat_gold.clone(), 0.0, None, true));
            }
            let (v, f) = make_torus(0.56, 0.04, 22, 8, [0.0, 1.16, 0.0], true);
            model.add_part(make_mesh_part("bal_sigil", "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            let (v, f) = make_sphere(0.24, 0.28, 0.24, 10, 12, [0.0, 1.16, 0.0]);
            model.add_part(make_mesh_part("bal_totem", "prop_top", v, f, c_acc, mat_gold.clone(), 0.0, None, true));
            true
        }

        "arena_banner" => {
            // 论道四象擂台旗 (Crossed Twin Martial Tournament Flags on Carved Plinth)
            let (v, f) = make_cylinder(0.42, 0.34, 0.24, 6, 1.0, 0.0, true, true);
            model.add_part(make_mesh_part("abn_base", "root", v, f, c_stone, mat_stone.clone(), 0.16, None, true));
            for (idx, side) in [-1.0f32, 1.0].into_iter().enumerate() {
                let (v, f) = make_cylinder(0.042, 0.036, 1.88, 8, 1.0, 0.20, true, true);
                let v = xform_verts(v, [side * 0.14, 0.0, 0.0], [0.0, 0.0, side * 14.0], [1.0; 3]);
                model.add_part(make_mesh_part(format!("abn_pole_{idx}"), "root", v, f, c_acc, mat_gold.clone(), 0.0, None, true));
                let (v, f) = make_box(0.54, 0.68, 0.04, [side * 0.44, 1.56, 0.0], 0.008);
                model.add_part(make_mesh_part(format!("abn_flag_{idx}"), "prop_top", v, f, if idx == 0 { c_pri } else { c_sec }, MaterialSpec::silk("arena_flag"), 0.12, None, true));
            }
            true
        }

        "yinyang_stele" => {
            // 太极阴阳阵碑 (Monumental Black-and-White Taiji Disc Stele)
            let (v, f) = make_box(1.06, 0.28, 0.54, [0.0, 0.14, 0.0], 0.02);
            model.add_part(make_mesh_part("yys_base", "root", v, f, c_stone, mat_stone.clone(), 0.20, None, true));
            let (v, f) = make_cylinder(0.68, 0.68, 0.18, 18, 1.0, 0.0, true, true);
            let v = xform_verts(v, [0.0, 1.16, 0.0], [90.0, 0.0, 0.0], [1.0; 3]);
            model.add_part(make_mesh_part("yys_disc", "prop_top", v, f, c_sec, mat_stone.clone(), 0.0, None, true));
            let (v, f) = make_sphere(0.30, 0.30, 0.22, 10, 12, [-0.20, 1.32, 0.0]);
            model.add_part(make_mesh_part("yys_yang", "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            let (v, f) = make_sphere(0.30, 0.30, 0.22, 10, 12, [0.20, 1.00, 0.0]);
            model.add_part(make_mesh_part("yys_yin", "prop_top", v, f, c_pri, MaterialSpec::metal("yin_obsidian"), 0.0, None, true));
            let (v, f) = make_torus(0.76, 0.036, 24, 6, [0.0, 1.16, 0.0], true);
            model.add_part(make_mesh_part("yys_rim", "prop_top", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            true
        }

        "wuxing_obelisk" => {
            // 五行镇厄石碑 (Monumental Five-Elements Sealing Obelisk with 5 Orbiting Orbs)
            let (v, f) = make_cylinder(0.84, 0.72, 0.30, 5, 1.0, 0.0, true, true);
            model.add_part(make_mesh_part("wxo_base", "root", v, f, c_stone, mat_stone.clone(), 0.22, None, true));
            let (v, f) = make_crystal(0.42, 2.24, 5, [0.0, 1.38, 0.0]);
            model.add_part(make_mesh_part("wxo_obelisk", "root", v, f, adjust_rgb(c_stone, 0.78), mat_stone.clone(), 0.24, None, true));
            let orb_cols = [
                hex_to_rgb("#FACC15"), // Metal
                hex_to_rgb("#34D399"), // Wood
                hex_to_rgb("#38BDF8"), // Water
                hex_to_rgb("#F97316"), // Fire
                hex_to_rgb("#D97706"), // Earth
            ];
            for (i, oc) in orb_cols.into_iter().enumerate() {
                let a = (i as f32 * 72.0).to_radians();
                let (v, f) = make_sphere(0.13, 0.13, 0.13, 8, 10, [0.68 * a.cos(), 1.48, 0.68 * a.sin()]);
                model.add_part(make_mesh_part(format!("wxo_orb_{i}"), "prop_top", v, f, oc, mat_glow.clone(), 0.0, None, false));
            }
            true
        }

        "starlight_bridge" => {
            // 星海浮空断桥 (Levitating Starlight Jade Causeway Span with Underside Thruster Ring)
            let (v, f) = make_box(1.96, 0.22, 1.12, [0.0, 0.12, 0.0], 0.02);
            model.add_part(make_mesh_part("slb_deck", "root", v, f, c_stone, MaterialSpec::jade("star_jade", 0.26), 0.12, None, true));
            for (idx, sz) in [-0.52f32, 0.52].into_iter().enumerate() {
                let (v, f) = make_box(1.88, 0.18, 0.09, [0.0, 0.30, sz], 0.01);
                model.add_part(make_mesh_part(format!("slb_rail_{idx}"), "root", v, f, c_acc, mat_gold.clone(), 0.0, None, true));
            }
            let (v, f) = make_torus(0.56, 0.032, 20, 6, [0.0, -0.04, 0.0], false);
            model.add_part(make_mesh_part("slb_glow", "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            true
        }

        "dragon_pillar" => {
            // 问道金龙盘柱 (Celestial Coiled-Gold Dragon Marble Column)
            let (v, f) = make_cylinder(0.62, 0.54, 0.26, 8, 1.0, 0.0, true, true);
            model.add_part(make_mesh_part("drp_base", "root", v, f, c_stone, mat_stone.clone(), 0.16, None, true));
            let (v, f) = make_cylinder(0.24, 0.22, 2.08, 12, 1.0, 0.26, true, true);
            model.add_part(make_mesh_part("drp_col", "root", v, f, mix_rgb(c_stone, Vec3::ONE, 0.24), mat_stone.clone(), 0.14, None, true));
            let mut coil_pts = Vec::new();
            let mut coil_r = Vec::new();
            for i in 0..14 {
                let t = i as f32 / 13.0;
                let a = t * TAU * 2.2;
                coil_pts.push(Vec3::new(0.32 * a.cos(), 0.36 + t * 1.88, 0.32 * a.sin()));
                coil_r.push(0.068 - t * 0.015);
            }
            let (v, f) = make_tube(&coil_pts, &coil_r, 8, 2, 1.0, true);
            model.add_part(make_mesh_part("drp_dragon", "root", v, f, c_acc, mat_gold.clone(), 0.0, None, true));
            let (v, f) = make_sphere(0.18, 0.18, 0.18, 10, 12, [0.0, 2.52, 0.0]);
            model.add_part(make_mesh_part("drp_pearl", "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            true
        }

        "celestial_gate" => {
            // 九重天光门 (Triple-Arch White-Jade Celestial Heaven Gate with Golden Curtain)
            for (idx, sx) in [-1.18f32, -0.44, 0.44, 1.18].into_iter().enumerate() {
                let h = if idx == 1 || idx == 2 { 2.06 } else { 1.62 };
                let (v, f) = make_cylinder(0.13, 0.11, h, 10, 1.0, 0.0, true, true);
                let v = xform_verts(v, [sx, 0.0, 0.0], [0.0; 3], [1.0; 3]);
                model.add_part(make_mesh_part(format!("clg_col_{idx}"), "root", v, f, mix_rgb(c_stone, Vec3::ONE, 0.25), mat_stone.clone(), 0.14, None, true));
            }
            let (v, f) = make_box(2.74, 0.24, 0.42, [0.0, 1.72, 0.0], 0.02);
            model.add_part(make_mesh_part("clg_beam", "root", v, f, c_acc, mat_gold.clone(), 0.0, None, true));
            let (v, f) = make_box(1.56, 0.34, 0.56, [0.0, 2.18, 0.0], 0.03);
            model.add_part(make_mesh_part("clg_crown", "root", v, f, c_acc, mat_gold.clone(), 0.0, None, true));
            let (v, f) = make_box(0.76, 1.56, 0.08, [0.0, 0.82, 0.0], 0.01);
            model.add_part(make_mesh_part("clg_veil", "prop_top", v, f, c_glow, MaterialSpec::glow("heaven_veil", 0.65, 0.58, true), 0.0, None, false));
            true
        }

        "leyline_flag" => {
            // 灵脉水晶旗台 (Guild War Capturable Leyline Crystal Node & Radiant Standard)
            let (v, f) = make_cylinder(0.68, 0.56, 0.24, 6, 1.0, 0.0, true, true);
            model.add_part(make_mesh_part("llf_base", "root", v, f, c_stone, mat_stone.clone(), 0.20, None, true));
            for i in 0..3 {
                let a = (i as f32 * 120.0).to_radians();
                let (v, f) = make_crystal(0.14, 0.66, 6, [0.34 * a.cos(), 0.42, 0.34 * a.sin()]);
                model.add_part(make_mesh_part(format!("llf_crys_{i}"), "root", v, f, c_glow, MaterialSpec::jade("leyline_crys", 0.38), 0.0, Some(c_glow), true));
            }
            let (v, f) = make_cylinder(0.055, 0.045, 2.18, 8, 1.0, 0.20, true, true);
            model.add_part(make_mesh_part("llf_pole", "root", v, f, c_acc, mat_gold.clone(), 0.0, None, true));
            let (v, f) = make_box(0.68, 0.88, 0.04, [0.38, 1.84, 0.0], 0.01);
            model.add_part(make_mesh_part("llf_cloth", "prop_top", v, f, c_pri, MaterialSpec::silk("leyline_banner"), 0.12, None, true));
            true
        }

        "guardian_statue" => {
            // 四象青龙白虎石雕 (Monumental Four-Symbols Guardian Beast Pedestal Statue)
            let (v, f) = make_box(1.12, 0.42, 1.12, [0.0, 0.21, 0.0], 0.03);
            model.add_part(make_mesh_part("gst_plinth", "root", v, f, c_stone, mat_stone.clone(), 0.22, None, true));
            let (v, f) = make_sphere(0.42, 0.54, 0.52, 10, 12, [0.0, 0.92, 0.0]);
            model.add_part(make_mesh_part("gst_torso", "root", v, f, mix_rgb(c_stone, c_pri, 0.32), mat_stone.clone(), 0.20, None, true));
            let (v, f) = make_sphere(0.30, 0.28, 0.34, 10, 12, [0.0, 1.56, 0.16]);
            model.add_part(make_mesh_part("gst_head", "root", v, f, mix_rgb(c_stone, c_pri, 0.38), mat_stone.clone(), 0.18, None, true));
            let (v, f) = make_torus(0.58, 0.036, 20, 6, [0.0, 1.48, -0.26], true);
            model.add_part(make_mesh_part("gst_halo", "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            true
        }

        "phoenix_statue" => {
            // 四象朱雀玄武神雕 (Spread-Winged Celestial Phoenix Statue with Radiant Crown)
            let (v, f) = make_cylinder(0.68, 0.58, 0.42, 8, 1.0, 0.0, true, true);
            model.add_part(make_mesh_part("phx_plinth", "root", v, f, c_stone, mat_stone.clone(), 0.20, None, true));
            let (v, f) = make_sphere(0.32, 0.48, 0.34, 10, 12, [0.0, 0.96, 0.0]);
            model.add_part(make_mesh_part("phx_body", "root", v, f, c_pri, mat_gold.clone(), 0.14, None, true));
            for (idx, side) in [-1.0f32, 1.0].into_iter().enumerate() {
                let (v, f) = make_box(0.88, 0.42, 0.10, [side * 0.68, 1.24, -0.06], 0.02);
                let v = xform_verts(v, [0.0; 3], [0.0, -side * 16.0, side * 24.0], [1.0; 3]);
                model.add_part(make_mesh_part(format!("phx_wing_{idx}"), "root", v, f, c_acc, mat_gold.clone(), 0.12, None, true));
            }
            let (v, f) = make_crystal(0.18, 0.46, 6, [0.0, 1.66, 0.08]);
            model.add_part(make_mesh_part("phx_crest", "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, true));
            true
        }

        "hexagram_wheel" => {
            // 先天六十四卦悬空玉轮 (Colossal Floating Dual-Ring I-Ching 64-Hexagram Wheel)
            let (v, f) = make_cylinder(0.86, 0.74, 0.28, 8, 1.0, 0.0, true, true);
            model.add_part(make_mesh_part("hxw_base", "root", v, f, c_stone, mat_stone.clone(), 0.20, None, true));
            let (v, f) = make_torus(0.96, 0.064, 24, 8, [0.0, 1.48, 0.0], true);
            model.add_part(make_mesh_part("hxw_outer", "prop_top", v, f, c_acc, mat_gold.clone(), 0.0, None, true));
            let (v, f) = make_torus(0.64, 0.048, 20, 8, [0.0, 1.48, 0.0], true);
            model.add_part(make_mesh_part("hxw_inner", "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            for i in 0..8 {
                let a = (i as f32 * 45.0).to_radians();
                let (v, f) = make_box(0.14, 0.22, 0.08, [0.80 * a.cos(), 1.48 + 0.80 * a.sin(), 0.0], 0.01);
                model.add_part(make_mesh_part(format!("hxw_trigram_{i}"), "prop_top", v, f, c_pri, MaterialSpec::jade("hex_jade", 0.35), 0.0, None, true));
            }
            let (v, f) = make_sphere(0.24, 0.24, 0.24, 12, 14, [0.0, 1.48, 0.0]);
            model.add_part(make_mesh_part("hxw_taiji", "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            true
        }

        _ => false,
    }
}
