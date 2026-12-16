//! Hand-crafted Guofeng SDF vector emblems for the 16 Offense Pet Skill Families
//! (8 Physical Offense + 8 Magic Offense = 32 distinct Low/High skill icons).

use std::f32::consts::{PI, TAU};

use crate::core::math3d::Vec3;

use super::frame::motif_colors;
use super::pet_palette::PetBadgePalette;
use super::sdf::{
    over, paint_sdf, paint_sdf_stroke, rgb, rot2, sd_box, sd_capsule, sd_circle, sd_crescent_arc,
    sd_diamond, sd_hexagon, sd_petal, sd_polyline, sd_ring, sd_star, sd_sword, sd_teardrop,
    smoothstep,
};

/// Render one of the 16 offense skill families; `is_high` elevates with twin-aura/gold filigree.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_pet_offense_motif(
    family: &str,
    is_high: bool,
    x: f32,
    y: f32,
    _r: f32,
    _ang: f32,
    aa: f32,
    pal: &PetBadgePalette,
    mut col: Vec3,
) -> Option<Vec3> {
    let mc = motif_colors();
    let boost = if is_high { 1.24 } else { 1.0 };

    match family {
        // ==================== A. 物理输出类 (8 族) ====================
        "p_phys_crit" => {
            // 破煞：斜斩破星锋刃 + 朱砂裂星爆芒
            let burst = sd_star(x - 0.16, y + 0.16, 4.0, if is_high { 0.56 } else { 0.44 }, 0.09);
            col = paint_sdf(col, burst, aa, mc.gold, mc.crimson, 0.22, 0.65 * boost);
            let (rx, ry) = rot2(x, y, -0.78);
            let (blade, hilt) = sd_sword(rx, ry, 0.96);
            col = paint_sdf_stroke(col, hilt, aa, mc.gold, rgb(120, 68, 22), 0.022, mc.gold, 0.12, 0.4);
            col = paint_sdf_stroke(col, blade, aa, mc.cream, mc.crimson, 0.026, mc.flame, 0.20, 0.65);
            let slash = sd_crescent_arc(x + 0.06, y - 0.06, 0.56, 2.35, 1.05, if is_high { 0.08 } else { 0.055 });
            col = paint_sdf(col, slash, aa, mc.cream, mc.crimson, 0.16, 0.72 * boost);
            Some(col)
        }
        "p_phys_combo" => {
            // 叠刃：双弧交错弯月连斩（高阶加第三重金芒残影）
            let arc1 = sd_crescent_arc(x - 0.08, y - 0.10, 0.54, -0.55, 1.38, 0.075);
            let arc2 = sd_crescent_arc(x + 0.10, y + 0.12, 0.50, 2.55, 1.35, 0.072);
            col = paint_sdf_stroke(col, arc1, aa, mc.cream, mc.flame, 0.024, mc.crimson, 0.18, 0.68);
            col = paint_sdf_stroke(col, arc2, aa, mc.gold, mc.crimson, 0.024, mc.flame, 0.18, 0.64);
            if is_high {
                let arc3 = sd_crescent_arc(x, y, 0.64, 0.95, 0.95, 0.044);
                col = paint_sdf(col, arc3, aa, mc.cream, mc.gold, 0.16, 0.78);
            }
            let spark = sd_star(x, y, 4.0, 0.22, 0.045);
            col = paint_sdf(col, spark, aa, mc.cream, mc.gold, 0.14, 0.7);
            Some(col)
        }
        "p_ambush" => {
            // 潜袭：幽月烟波中穿出的双弧暗影短匕
            let moon = sd_crescent_arc(x - 0.10, y - 0.06, 0.46, 2.55, 1.55, 0.095);
            col = paint_sdf(col, moon, aa, rgb(120, 148, 198), rgb(74, 108, 178), 0.22, 0.46);
            let (rx, ry) = rot2(x + 0.04, y + 0.02, 0.62);
            let dagger = sd_diamond(rx, ry + 0.12, 0.13, 0.46);
            let guard = sd_capsule(rx, ry, -0.18, 0.26, 0.18, 0.26, 0.032);
            let grip = sd_capsule(rx, ry, 0.0, 0.28, 0.0, 0.48, 0.036);
            col = paint_sdf_stroke(col, dagger, aa, mc.cream, rgb(198, 74, 96), 0.024, mc.crimson, 0.18, 0.62 * boost);
            col = paint_sdf(col, guard.min(grip), aa, mc.gold, mc.gold, 0.10, 0.4);
            if is_high {
                let glint = sd_star(x + 0.28, y - 0.30, 4.0, 0.24, 0.04);
                col = paint_sdf(col, glint, aa, mc.cream, mc.gold, 0.14, 0.8);
            }
            Some(col)
        }
        "p_lifesteal" => {
            // 汲血：朱砂灵血珠 + 翡翠回流生机双弧
            let swirl_l = sd_crescent_arc(x, y + 0.04, 0.56, 2.8, 1.35, if is_high { 0.068 } else { 0.048 });
            let swirl_r = sd_crescent_arc(x, y + 0.04, 0.56, -0.35, 1.35, if is_high { 0.068 } else { 0.048 });
            col = paint_sdf(col, swirl_l.min(swirl_r), aa, mc.jade, mc.jade, 0.18, 0.56 * boost);
            let drop = sd_teardrop(x, y + 0.06, 0.29, -0.46);
            col = paint_sdf_stroke(col, drop, aa, rgb(228, 42, 66), rgb(255, 198, 148), 0.028, mc.crimson, 0.22, 0.75);
            let hi = sd_circle(x - 0.08, y + 0.08, 0.075);
            col = over(col, mc.cream, smoothstep(aa, -aa, hi) * 0.72);
            Some(col)
        }
        "p_might" => {
            // 霸力：裂岳战拳 + 同心赤金震荡冲击波
            let wave1 = sd_ring(x, y + 0.04, 0.56, 0.026);
            col = paint_sdf(col, wave1, aa, mc.flame, mc.crimson, 0.18, 0.58 * boost);
            if is_high {
                let wave2 = sd_ring(x, y + 0.04, 0.68, 0.018);
                col = paint_sdf(col, wave2, aa, mc.gold, mc.flame, 0.14, 0.52);
            }
            let fist = sd_box(x, y + 0.08, 0.30, 0.24, 0.11);
            let thumb = sd_capsule(x, y, -0.30, 0.08, -0.10, 0.24, 0.095);
            let wrist = sd_box(x, y - 0.28, 0.20, 0.14, 0.05);
            let kn1 = sd_circle(x - 0.18, y - 0.14, 0.095);
            let kn2 = sd_circle(x - 0.05, y - 0.18, 0.098);
            let kn3 = sd_circle(x + 0.08, y - 0.16, 0.095);
            let kn4 = sd_circle(x + 0.20, y - 0.12, 0.088);
            let body = fist.min(thumb).min(wrist).min(kn1).min(kn2).min(kn3).min(kn4);
            col = paint_sdf_stroke(col, body, aa, mc.gold, rgb(148, 52, 24), 0.030, mc.flame, 0.20, 0.65);
            Some(col)
        }
        "p_pursuit" => {
            // 衔尾：疾追青龙尾弧 + 穿心追击箭芒
            let tail = sd_crescent_arc(x + 0.04, y + 0.04, 0.52, 1.9, 2.05, if is_high { 0.072 } else { 0.052 });
            col = paint_sdf(col, tail, aa, mc.gold, mc.flame, 0.18, 0.62 * boost);
            let shaft = sd_capsule(x, y, -0.46, 0.38, 0.36, -0.34, 0.036);
            let head_a = sd_capsule(x, y, 0.40, -0.38, 0.12, -0.34, 0.036);
            let head_b = sd_capsule(x, y, 0.40, -0.38, 0.34, -0.10, 0.036);
            let arrow = shaft.min(head_a).min(head_b);
            col = paint_sdf_stroke(col, arrow, aa, mc.cream, mc.crimson, 0.024, mc.flame, 0.18, 0.72);
            let tip = sd_star(x - 0.40, y + 0.38, 4.0, 0.20, 0.04);
            col = paint_sdf(col, tip, aa, mc.cream, mc.gold, 0.12, 0.75);
            Some(col)
        }
        "p_momentum" => {
            // 凌锋：破云三翼风压 + 直指苍穹烈枪锋
            for (dy, half_w) in [(-0.08_f32, 0.52_f32), (0.16, 0.40), (0.38, 0.28)] {
                let chev = sd_polyline(x, y, &[(-half_w, dy + 0.16), (0.0, dy - 0.08), (half_w, dy + 0.16)], 0.028);
                col = paint_sdf(col, chev, aa, pal.primary, mc.flame, 0.14, 0.48 * boost);
            }
            let spear = sd_diamond(x, y + 0.26, 0.15, 0.38);
            let pole = sd_capsule(x, y, 0.0, -0.22, 0.0, 0.62, 0.032);
            col = paint_sdf_stroke(col, spear.min(pole), aa, mc.cream, mc.gold, 0.024, mc.gold, 0.18, 0.72);
            Some(col)
        }
        "p_vengeance" => {
            // 燃怨：炽烈赤炎托起裂痕重剑
            for i in 0..3 {
                let dx = (i as f32 - 1.0) * 0.24;
                let h = if i == 1 { -0.58 } else { -0.36 };
                let fl = sd_teardrop(x - dx, y - 0.06, if i == 1 { 0.24 } else { 0.18 }, h);
                col = paint_sdf(col, fl, aa, mc.flame, mc.crimson, 0.22, 0.58 * boost);
            }
            let (blade, hilt) = sd_sword(x, y + 0.06, 0.88);
            col = paint_sdf_stroke(col, blade, aa, rgb(255, 224, 212), mc.crimson, 0.026, mc.flame, 0.18, 0.68);
            col = paint_sdf(col, hilt, aa, mc.gold, mc.gold, 0.10, 0.45);
            let crack = sd_polyline(x, y, &[(-0.06, -0.28), (0.06, -0.10), (-0.05, 0.04)], 0.018);
            col = over(col, rgb(42, 10, 14), smoothstep(aa, -aa, crack) * 0.85);
            Some(col)
        }

        // ==================== B. 法术输出类 (8 族) ====================
        "p_magic_amp" => {
            // 蕴灵：太虚聚灵宝珠 + 双重环绕灵轨
            let orb_ring1 = sd_ring(x, y, 0.56, 0.022);
            let (rx, ry) = rot2(x, y, 0.55);
            let ell = sd_ring(rx * 1.45, ry * 0.85, 0.54, 0.022);
            col = paint_sdf(col, orb_ring1, aa, mc.violet, mc.violet, 0.16, 0.55 * boost);
            col = paint_sdf(col, ell, aa, mc.ice, mc.ice, 0.14, 0.50 * boost);
            let orb = sd_circle(x, y, 0.30);
            col = paint_sdf_stroke(col, orb, aa, rgb(188, 152, 255), mc.gold, 0.028, mc.violet, 0.24, 0.82);
            let core = sd_star(x, y, 4.0, 0.22, 0.05);
            col = paint_sdf(col, core, aa, mc.cream, mc.ice, 0.14, 0.78);
            Some(col)
        }
        "p_magic_combo" => {
            // 迭法：交叠双连法阵 + 紫金星脉连线
            let r1 = sd_ring(x + 0.16, y + 0.12, 0.36, 0.026);
            let r2 = sd_ring(x - 0.16, y - 0.12, 0.36, 0.026);
            let h1 = sd_hexagon(x + 0.16, y + 0.12, 0.24).abs() - 0.014;
            let h2 = sd_hexagon(x - 0.16, y - 0.12, 0.24).abs() - 0.014;
            col = paint_sdf(col, r1.min(h1), aa, mc.ice, mc.ice, 0.16, 0.62 * boost);
            col = paint_sdf(col, r2.min(h2), aa, mc.gold, mc.violet, 0.16, 0.68 * boost);
            let link = sd_star(x, y, 6.0, if is_high { 0.26 } else { 0.18 }, 0.06);
            col = paint_sdf(col, link, aa, mc.cream, mc.gold, 0.16, 0.80);
            Some(col)
        }
        "p_magic_crit" => {
            // 灵曜：八芒灼日灵星 + 放射金紫光晕
            let halo = sd_ring(x, y, 0.50, 0.020);
            col = paint_sdf(col, halo, aa, mc.gold, mc.violet, 0.18, 0.52 * boost);
            let star_outer = sd_star(x, y, 8.0, if is_high { 0.64 } else { 0.56 }, 0.16);
            col = paint_sdf_stroke(col, star_outer, aa, mc.gold, mc.violet, 0.024, mc.gold, 0.24, 0.85);
            let star_in = sd_star(x, y, 4.0, 0.34, 0.07);
            col = paint_sdf(col, star_in, aa, mc.cream, mc.ice, 0.14, 0.85);
            Some(col)
        }
        "p_magic_flux" => {
            // 潮涌：沧澜双叠奔浪 + 浪尖明珠
            let w1 = sd_crescent_arc(x, y + 0.12, 0.52, -PI * 0.45, 1.45, 0.088);
            let w2 = sd_crescent_arc(x + 0.06, y - 0.14, 0.44, PI * 0.55, 1.35, 0.078);
            col = paint_sdf_stroke(col, w1, aa, mc.ice, rgb(42, 134, 224), 0.026, mc.ice, 0.20, 0.68 * boost);
            col = paint_sdf_stroke(col, w2, aa, rgb(146, 224, 255), mc.violet, 0.024, mc.ice, 0.18, 0.64);
            let pearl = sd_circle(x, y, if is_high { 0.14 } else { 0.11 });
            col = paint_sdf_stroke(col, pearl, aa, mc.cream, mc.gold, 0.022, mc.gold, 0.18, 0.78);
            Some(col)
        }
        "p_aoe_thunder" => {
            // 落电术：九霄雷云 + 三道叉状紫金天雷
            let cloud = sd_circle(x - 0.20, y + 0.40, 0.18)
                .min(sd_circle(x, y + 0.46, 0.22))
                .min(sd_circle(x + 0.22, y + 0.40, 0.18));
            col = paint_sdf(col, cloud, aa, rgb(92, 76, 148), mc.violet, 0.18, 0.42);
            let b_mid = sd_polyline(x, y, &[(0.02, -0.44), (-0.12, -0.06), (0.08, -0.02), (-0.08, 0.54)], 0.044);
            let b_l = sd_polyline(x, y, &[(-0.28, -0.26), (-0.42, 0.06), (-0.28, 0.12), (-0.40, 0.44)], 0.028);
            let b_r = sd_polyline(x, y, &[(0.28, -0.26), (0.42, 0.06), (0.28, 0.12), (0.40, 0.44)], 0.028);
            col = paint_sdf(col, b_l.min(b_r), aa, mc.ice, mc.violet, 0.14, 0.60 * boost);
            col = paint_sdf_stroke(col, b_mid, aa, mc.cream, mc.gold, 0.022, mc.gold, 0.22, 0.85);
            Some(col)
        }
        "p_aoe_flame" => {
            // 焚焰术：盛放三瓣赤金业火莲
            let base_ring = sd_crescent_arc(x, y - 0.22, 0.44, PI * 0.5, 1.1, 0.042);
            col = paint_sdf(col, base_ring, aa, mc.gold, mc.flame, 0.14, 0.52);
            for (ang_off, scale, c_fill) in [(-0.48_f32, 0.84_f32, mc.crimson), (0.48, 0.84, mc.crimson), (0.0, 1.0, mc.flame)] {
                let (rx, ry) = rot2(x, y - 0.36, ang_off);
                let p = sd_petal(rx, ry, 0.88 * scale, 0.24 * scale);
                col = paint_sdf_stroke(col, p, aa, c_fill, mc.gold, 0.022, mc.flame, 0.20, 0.72 * boost);
            }
            let heart = sd_teardrop(x, y - 0.04, 0.14, -0.24);
            col = paint_sdf(col, heart, aa, mc.cream, mc.gold, 0.14, 0.82);
            Some(col)
        }
        "p_single_frost" => {
            // 凝霜诀：六瓣工笔玄冰霜晶 + 寒棱内菱
            let mut crystal = 1e6f32;
            for i in 0..3 {
                let (rx, ry) = rot2(x, y, (i as f32) * (PI / 3.0));
                let arm = sd_capsule(rx, ry, 0.0, -0.58, 0.0, 0.58, 0.032);
                let br1 = sd_capsule(rx.abs(), ry.abs(), 0.0, 0.32, 0.18, 0.46, 0.022);
                crystal = crystal.min(arm).min(br1);
            }
            col = paint_sdf_stroke(col, crystal, aa, mc.cream, mc.ice, 0.022, rgb(74, 204, 255), 0.22, 0.78 * boost);
            let hex = sd_hexagon(x, y, if is_high { 0.24 } else { 0.19 });
            col = paint_sdf_stroke(col, hex, aa, mc.ice, mc.cream, 0.020, mc.ice, 0.16, 0.70);
            Some(col)
        }
        "p_single_rock" => {
            // 陨石诀：拖尾炽炎天陨玄岩 + 碎裂岩晶
            let trail1 = sd_capsule(x, y, -0.52, -0.52, 0.04, 0.04, 0.14);
            let trail2 = sd_capsule(x, y, -0.56, -0.28, -0.06, 0.18, 0.07);
            col = paint_sdf(col, trail1.min(trail2), aa, mc.flame, mc.crimson, 0.22, 0.65 * boost);
            let (rx, ry) = rot2(x - 0.10, y - 0.10, 0.35);
            let rock = sd_hexagon(rx, ry, 0.34);
            col = paint_sdf_stroke(col, rock, aa, rgb(138, 102, 78), mc.gold, 0.030, mc.flame, 0.18, 0.58);
            let crack = sd_polyline(rx, ry, &[(-0.18, -0.10), (0.02, 0.02), (0.16, -0.08)], 0.020);
            col = paint_sdf(col, crack, aa, mc.gold, mc.flame, 0.10, 0.75 * boost);
            if is_high {
                let shard = sd_diamond(x + 0.34, y - 0.36, 0.08, 0.10);
                col = paint_sdf(col, shard, aa, mc.gold, mc.flame, 0.10, 0.6);
            }
            let _ = TAU;
            Some(col)
        }
        _ => None,
    }
}
