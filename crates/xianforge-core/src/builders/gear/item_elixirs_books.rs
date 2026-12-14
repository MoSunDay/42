//! Procedural 3D Guofeng high-tier elixirs, differentiated medicine vessels, pet skill books,
//! and embroidered gem pouches for XianForge.
//!
//! Supported `item.type` values:
//! - `burn_renewal_elixir` — 九转赤金火纹丹瓶
//! - `pet_upgrade_pill`    — 七彩流霞化灵金丹
//! - `pet_wash_pill`       — 青莲净灵玉露丸
//! - `elixir_vial`         — 高阶回血/回蓝玉瓶
//! - `pill_casket`         — 漆金六角丹盒（解封/去异常）
//! - `jade_censer`         — 三足醒神凝气丹盏
//! - `skill_book`          — 灵兽典籍线装秘卷（5 系配色）
//! - `gem_pouch`           — 织金百宝锦囊

use std::f32::consts::TAU;

use crate::core::ir::{make_mesh_part, AssetModel, MaterialSpec, ShaderType};
use crate::core::math3d::Vec3;
use crate::core::palette::mix_rgb;
use crate::core::primitives::{
    make_box, make_crystal, make_cylinder, make_lathe, make_ribbon, make_sphere, make_torus,
    xform_verts,
};

use super::item_materials::ItemPaletteRgb;

/// Dispatch elixir, medicine vessel, skill book & gem pouch 3D shapes. Returns `true` if handled.
pub fn try_build_elixir_or_book_item(
    itype: &str,
    model: &mut AssetModel,
    p: &ItemPaletteRgb,
) -> bool {
    let mat_gold = MaterialSpec::gold("elx_gold");
    let mat_jade = MaterialSpec::jade("elx_jade", 0.16);
    let mat_glow = MaterialSpec::glow("elx_glow", 0.86, 1.0, false);
    let mat_paper = MaterialSpec {
        name: "book_paper".into(),
        shader: ShaderType::Cloth,
        roughness: 0.72,
        ..Default::default()
    };

    match itype {
        "burn_renewal_elixir" => {
            // Crimson-gold lotus-necked fire renewal elixir bottle encircled by 3 flame tongues
            let prof = [
                (0.11, -0.28), (0.21, -0.20), (0.23, -0.02), (0.18, 0.14),
                (0.08, 0.22), (0.075, 0.31), (0.11, 0.35),
            ];
            let (v, f) = make_lathe(&prof, 24, 1.0, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part("burn_bottle", "item_root", v, f, p.pri, mat_jade, 0.20, Some(p.acc), false));
            let (v, f) = make_sphere(0.068, 0.068, 0.068, 10, 14, [0.0, 0.39, 0.0]);
            model.add_part(make_mesh_part("burn_stopper", "item_root", v, f, p.acc, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_torus(0.10, 0.022, 22, 8, [0.0, 0.23, 0.0], false);
            model.add_part(make_mesh_part("burn_collar", "item_root", v, f, p.acc, mat_gold.clone(), 0.0, None, false));
            for i in 0..3 {
                let ang = i as f32 * (TAU / 3.0) + 0.35;
                let (v, f) = make_crystal(0.052, 0.22, 6, [0.0; 3]);
                let v = xform_verts(
                    v,
                    [0.24 * ang.cos(), -0.04, 0.24 * ang.sin()],
                    [12.0 * ang.sin(), -ang.to_degrees(), -12.0 * ang.cos()],
                    [1.0; 3],
                );
                model.add_part(make_mesh_part(format!("burn_flame_{i}"), "item_root", v, f, p.glow, mat_glow.clone(), 0.0, Some(p.sec), true));
            }
            let (v, f) = make_torus(0.30, 0.014, 24, 6, [0.0, 0.02, 0.0], false);
            model.add_part(make_mesh_part("burn_fire_halo", "item_root", v, f, p.glow, mat_glow, 0.0, None, false));
            true
        }

        "pet_upgrade_pill" => {
            // Radiant celestial golden pill floating above carved lotus pedestal + dual iridescence rings
            let ped_prof = [
                (0.20, -0.28), (0.24, -0.22), (0.14, -0.14), (0.22, -0.08), (0.18, -0.05),
            ];
            let (v, f) = make_lathe(&ped_prof, 22, 1.0, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part("pill_pedestal", "item_root", v, f, p.pri, mat_jade, 0.18, Some(p.acc), false));
            let (v, f) = make_sphere(0.155, 0.155, 0.155, 16, 22, [0.0, 0.12, 0.0]);
            model.add_part(make_mesh_part("pill_core", "item_root", v, f, p.acc, mat_gold.clone(), 0.0, Some(p.glow), false));
            for (i, rot, col) in [(0, [32.0, 0.0, 24.0], p.glow), (1, [-28.0, 20.0, -30.0], p.sec)] {
                let (v, f) = make_torus(0.26, 0.016, 24, 8, [0.0; 3], false);
                let v = xform_verts(v, [0.0, 0.12, 0.0], rot, [1.0; 3]);
                model.add_part(make_mesh_part(format!("pill_halo_{i}"), "item_root", v, f, col, mat_glow.clone(), 0.0, None, false));
            }
            for i in 0..4 {
                let ang = i as f32 * (TAU / 4.0) + 0.5;
                let (v, f) = make_sphere(0.032, 0.042, 0.032, 8, 10, [0.27 * ang.cos(), 0.12 + 0.06 * ang.sin(), 0.22 * ang.sin()]);
                model.add_part(make_mesh_part(format!("pill_drop_{i}"), "item_root", v, f, p.glow, mat_glow.clone(), 0.0, None, false));
            }
            true
        }

        "pet_wash_pill" => {
            // Translucent jade dewdrop pill cradled inside 5 lotus petals + purifying halo
            for i in 0..5 {
                let ang_deg = i as f32 * 72.0;
                let ang = ang_deg.to_radians();
                let (v, f) = make_sphere(0.088, 0.16, 0.032, 8, 12, [0.0; 3]);
                let v = xform_verts(
                    v,
                    [0.19 * ang.cos(), -0.06, 0.19 * ang.sin()],
                    [36.0, -ang_deg + 90.0, 0.0],
                    [1.0; 3],
                );
                model.add_part(make_mesh_part(format!("wash_petal_{i}"), "item_root", v, f, p.pri, mat_jade.clone(), 0.0, Some(p.sec), false));
            }
            let (v, f) = make_sphere(0.135, 0.145, 0.135, 14, 18, [0.0, 0.08, 0.0]);
            model.add_part(make_mesh_part("wash_dew_pill", "item_root", v, f, p.glow, mat_glow.clone(), 0.0, Some(p.sec), false));
            let (v, f) = make_torus(0.28, 0.015, 24, 6, [0.0, 0.04, 0.0], false);
            model.add_part(make_mesh_part("wash_ring", "item_root", v, f, p.acc, mat_gold, 0.0, None, false));
            true
        }

        "elixir_vial" => {
            // Tall slender noble jade medicine vial with golden cap & silk tassel
            let prof = [
                (0.08, -0.32), (0.16, -0.26), (0.18, -0.06), (0.14, 0.14),
                (0.065, 0.24), (0.062, 0.34), (0.095, 0.37),
            ];
            let (v, f) = make_lathe(&prof, 22, 1.0, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part("vial_body", "item_root", v, f, p.pri, mat_jade, 0.18, Some(p.sec), false));
            let (v, f) = make_cylinder(0.055, 0.042, 0.09, 12, 1.0, 0.37, true, true);
            model.add_part(make_mesh_part("vial_cap", "item_root", v, f, p.acc, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_torus(0.185, 0.018, 22, 8, [0.0, -0.04, 0.0], false);
            model.add_part(make_mesh_part("vial_band", "item_root", v, f, p.acc, mat_gold, 0.0, None, false));
            let (v, f) = make_ribbon(
                &[Vec3::new(0.08, 0.24, 0.04), Vec3::new(0.19, 0.08, 0.06), Vec3::new(0.22, -0.14, 0.02)],
                &[0.026, 0.036, 0.018],
                0.008,
                4,
            );
            model.add_part(make_mesh_part("vial_tassel", "item_root", v, f, p.rib, MaterialSpec::silk("vial_tassel"), 0.0, None, false));
            let (v, f) = make_torus(0.26, 0.012, 22, 6, [0.0, 0.04, 0.0], false);
            model.add_part(make_mesh_part("vial_aura", "item_root", v, f, p.glow, mat_glow, 0.0, None, false));
            true
        }

        "pill_casket" => {
            // Hexagonal lacquered medicine casket slightly ajar revealing 3 glowing herbal pills
            let (v, f) = make_cylinder(0.26, 0.24, 0.18, 6, 1.0, -0.22, true, true);
            model.add_part(make_mesh_part("casket_base", "item_root", v, f, p.pri, mat_jade, 0.20, Some(p.sec), true));
            let (v, f) = make_cylinder(0.265, 0.25, 0.08, 6, 1.0, -0.04, true, true);
            let v = xform_verts(v, [0.0, 0.14, -0.10], [-28.0, 0.0, 0.0], [1.0; 3]);
            model.add_part(make_mesh_part("casket_lid", "item_root", v, f, mix_rgb(p.pri, p.acc, 0.2), mat_gold.clone(), 0.0, None, true));
            for (i, ox, oz) in [(0, -0.08, 0.04), (1, 0.08, 0.04), (2, 0.0, -0.06)] {
                let (v, f) = make_sphere(0.065, 0.065, 0.065, 10, 12, [ox, -0.01, oz]);
                model.add_part(make_mesh_part(format!("casket_pill_{i}"), "item_root", v, f, p.glow, mat_glow.clone(), 0.0, Some(p.sec), false));
            }
            let (v, f) = make_box(0.09, 0.09, 0.04, [0.0, -0.08, 0.24], 0.01);
            model.add_part(make_mesh_part("casket_clasp", "item_root", v, f, p.acc, mat_gold, 0.0, None, true));
            true
        }

        "jade_censer" => {
            // Miniature tripod incense-pill censer with curling luminous spirit wisp
            let prof = [
                (0.14, -0.18), (0.24, -0.10), (0.25, 0.02), (0.19, 0.10), (0.22, 0.14), (0.18, 0.15),
            ];
            let (v, f) = make_lathe(&prof, 22, 1.0, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part("censer_bowl", "item_root", v, f, p.pri, MaterialSpec::metal("censer_bronze"), 0.20, Some(p.acc), false));
            for i in 0..3 {
                let ang = i as f32 * (TAU / 3.0);
                let (v, f) = make_cylinder(0.036, 0.024, 0.14, 8, 1.0, -0.30, true, true);
                let v = xform_verts(v, [0.15 * ang.cos(), 0.0, 0.15 * ang.sin()], [0.0; 3], [1.0; 3]);
                model.add_part(make_mesh_part(format!("censer_leg_{i}"), "item_root", v, f, p.acc, mat_gold.clone(), 0.0, None, false));
            }
            let (v, f) = make_ribbon(
                &[Vec3::new(0.0, 0.12, 0.0), Vec3::new(0.08, 0.24, 0.03), Vec3::new(-0.06, 0.36, -0.02), Vec3::new(0.02, 0.44, 0.0)],
                &[0.055, 0.072, 0.052, 0.020],
                0.012,
                5,
            );
            model.add_part(make_mesh_part("censer_wisp", "item_root", v, f, p.glow, mat_glow, 0.0, Some(p.sec), false));
            true
        }

        "skill_book" => {
            // Classic Guofeng thread-bound pet scripture volume with golden spine & glowing elemental seal
            let rot = [16.0, -24.0, -10.0];
            let (v, f) = make_box(0.42, 0.56, 0.095, [0.0, 0.0, 0.0], 0.014);
            let v = xform_verts(v, [0.0; 3], rot, [1.0; 3]);
            model.add_part(make_mesh_part("book_cover", "item_root", v, f, p.pri, MaterialSpec::silk("book_silk"), 0.18, Some(p.sec), true));
            let (v, f) = make_box(0.39, 0.52, 0.072, [0.02, 0.0, 0.0], 0.008);
            let v = xform_verts(v, [0.0; 3], rot, [1.0; 3]);
            model.add_part(make_mesh_part("book_pages", "item_root", v, f, p.sec, mat_paper, 0.0, None, true));
            let (v, f) = make_box(0.075, 0.565, 0.105, [-0.18, 0.0, 0.0], 0.010);
            let v = xform_verts(v, [0.0; 3], rot, [1.0; 3]);
            model.add_part(make_mesh_part("book_spine", "item_root", v, f, p.acc, mat_gold.clone(), 0.0, None, true));
            let (v, f) = make_box(0.11, 0.28, 0.016, [0.06, 0.05, 0.054], 0.004);
            let v = xform_verts(v, [0.0; 3], rot, [1.0; 3]);
            model.add_part(make_mesh_part("book_title_slip", "item_root", v, f, p.sec, mat_gold, 0.0, None, true));
            let (v, f) = make_crystal(0.068, 0.14, 6, [0.0, 0.0, 0.0]);
            let v = xform_verts(v, [0.02, -0.08, 0.085], rot, [1.0; 3]);
            model.add_part(make_mesh_part("book_seal", "item_root", v, f, p.glow, mat_glow.clone(), 0.0, None, true));
            let (v, f) = make_torus(0.34, 0.013, 24, 6, [0.0, 0.0, 0.0], false);
            model.add_part(make_mesh_part("book_aura", "item_root", v, f, p.glow, mat_glow, 0.0, None, false));
            true
        }

        "gem_pouch" => {
            // Plump embroidered silk treasure pouch with golden drawstring & twin tassels
            let prof = [
                (0.08, -0.28), (0.24, -0.22), (0.29, -0.06), (0.24, 0.10),
                (0.12, 0.18), (0.17, 0.26), (0.14, 0.29),
            ];
            let (v, f) = make_lathe(&prof, 22, 1.0, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part("pouch_body", "item_root", v, f, p.pri, MaterialSpec::silk("pouch_silk"), 0.20, Some(p.sec), false));
            let (v, f) = make_torus(0.132, 0.024, 22, 8, [0.0, 0.175, 0.0], false);
            model.add_part(make_mesh_part("pouch_cord", "item_root", v, f, p.acc, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_sphere(0.082, 0.082, 0.036, 10, 14, [0.0, -0.06, 0.275]);
            model.add_part(make_mesh_part("pouch_emblem", "item_root", v, f, p.glow, mat_glow, 0.0, Some(p.acc), false));
            for (i, sx) in [(0, -1.0f32), (1, 1.0f32)] {
                let (v, f) = make_ribbon(
                    &[Vec3::new(0.11 * sx, 0.17, 0.06), Vec3::new(0.22 * sx, 0.04, 0.10), Vec3::new(0.25 * sx, -0.14, 0.06)],
                    &[0.022, 0.032, 0.016],
                    0.008,
                    4,
                );
                model.add_part(make_mesh_part(format!("pouch_tassel_{i}"), "item_root", v, f, p.rib, MaterialSpec::silk("pouch_tassel"), 0.0, None, false));
            }
            true
        }

        "capture_rope" => {
            // Coiled golden-silk capture lasso with central jade clasp & trailing ribbons
            for (i, (r, dy, tilt)) in [(0, (0.24, -0.05, [24.0, 12.0, -14.0])), (1, (0.21, 0.05, [-20.0, -18.0, 16.0]))] {
                let (v, f) = make_torus(r, 0.044, 24, 10, [0.0, dy, 0.0], false);
                let v = xform_verts(v, [0.0; 3], tilt, [1.0; 3]);
                model.add_part(make_mesh_part(format!("rope_coil_{i}"), "item_root", v, f, if i == 0 { p.pri } else { p.acc }, mat_gold.clone(), 0.0, Some(p.sec), false));
            }
            let (v, f) = make_sphere(0.088, 0.088, 0.068, 10, 14, [0.0, 0.0, 0.14]);
            model.add_part(make_mesh_part("rope_clasp", "item_root", v, f, p.glow, mat_jade.clone(), 0.0, Some(p.sec), false));
            let (v, f) = make_ribbon(
                &[Vec3::new(0.06, 0.02, 0.12), Vec3::new(0.24, 0.16, 0.06), Vec3::new(0.32, 0.28, -0.04)],
                &[0.028, 0.036, 0.018], 0.012, 4,
            );
            model.add_part(make_mesh_part("rope_tail_hi", "item_root", v, f, p.rib, MaterialSpec::silk("rope_silk"), 0.0, None, false));
            let (v, f) = make_ribbon(
                &[Vec3::new(-0.06, -0.02, 0.12), Vec3::new(-0.22, -0.18, 0.08), Vec3::new(-0.30, -0.28, 0.02)],
                &[0.026, 0.034, 0.016], 0.012, 4,
            );
            model.add_part(make_mesh_part("rope_tail_lo", "item_root", v, f, p.glow, mat_glow, 0.0, None, false));
            true
        }

        "capture_jade_net" => {
            // Cyan-jade octagonal capture hoop + woven energy lattice + 4 corner talismans + orb core
            let (v, f) = make_torus(0.28, 0.036, 16, 8, [0.0; 3], false);
            let v = xform_verts(v, [0.0; 3], [22.0, -16.0, 0.0], [1.0; 3]);
            model.add_part(make_mesh_part("net_jade_hoop", "item_root", v, f, p.pri, mat_jade.clone(), 0.0, Some(p.sec), false));
            for i in 0..4 {
                let a = (i as f32) * TAU / 4.0 + 0.4;
                let (v, f) = make_box(0.50, 0.022, 0.022, [0.0; 3], 0.004);
                let v = xform_verts(v, [0.0; 3], [22.0, a.to_degrees(), 0.0], [1.0; 3]);
                model.add_part(make_mesh_part(format!("net_strand_{i}"), "item_root", v, f, p.glow, mat_glow.clone(), 0.0, None, false));
                let (v, f) = make_crystal(0.056, 0.13, 6, [a.cos() * 0.28, a.sin() * 0.24, 0.04]);
                model.add_part(make_mesh_part(format!("net_corner_{i}"), "item_root", v, f, p.acc, mat_gold.clone(), 0.0, Some(p.sec), false));
            }
            let (v, f) = make_sphere(0.11, 0.11, 0.11, 10, 14, [0.0, 0.0, 0.04]);
            model.add_part(make_mesh_part("net_spirit_core", "item_root", v, f, p.sec, mat_glow, 0.0, Some(p.glow), false));
            true
        }

        "lure_incense" => {
            // Tripod emerald-bronze spirit incense censer with glowing coals & rising fragrance wisps
            let prof = [(0.14, -0.24), (0.24, -0.18), (0.27, -0.04), (0.22, 0.08), (0.26, 0.13), (0.19, 0.15)];
            let (v, f) = make_lathe(&prof, 22, 1.0, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part("incense_body", "item_root", v, f, p.pri, mat_jade.clone(), 0.0, Some(p.sec), false));
            for i in 0..3 {
                let a = (i as f32) * TAU / 3.0;
                let (v, f) = make_cylinder(0.036, 0.046, 0.14, 10, 1.0, -0.34, true, true);
                let v = xform_verts(v, [a.cos() * 0.14, 0.0, a.sin() * 0.14], [0.0; 3], [1.0; 3]);
                model.add_part(make_mesh_part(format!("incense_leg_{i}"), "item_root", v, f, p.acc, mat_gold.clone(), 0.0, None, false));
            }
            for sx in [-1.0f32, 1.0] {
                let (v, f) = make_torus(0.072, 0.022, 14, 6, [sx * 0.25, 0.02, 0.0], false);
                model.add_part(make_mesh_part(if sx < 0.0 { "incense_ear_l" } else { "incense_ear_r" }, "item_root", v, f, p.acc, mat_gold.clone(), 0.0, None, false));
            }
            let (v, f) = make_sphere(0.14, 0.06, 0.14, 10, 14, [0.0, 0.12, 0.0]);
            model.add_part(make_mesh_part("incense_coal", "item_root", v, f, p.glow, mat_glow.clone(), 0.0, None, false));
            let (v, f) = make_ribbon(
                &[Vec3::new(0.0, 0.14, 0.0), Vec3::new(0.09, 0.25, 0.04), Vec3::new(-0.07, 0.36, -0.02)],
                &[0.028, 0.042, 0.018], 0.012, 5,
            );
            model.add_part(make_mesh_part("incense_smoke", "item_root", v, f, p.sec, mat_glow, 0.0, Some(p.glow), false));
            true
        }

        _ => false,
    }
}
