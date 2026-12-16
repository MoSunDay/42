//! Hand-crafted Guofeng SDF vector emblems for the 11 Speed/Support & Tactical Control
//! Pet Skill Families (6 Speed/Support + 5 Tactical Control = 22 distinct Low/High icons).

use std::f32::consts::PI;

use crate::core::math3d::Vec3;

use super::frame::motif_colors;
use super::pet_palette::PetBadgePalette;
use super::sdf::{
    over, paint_sdf, paint_sdf_stroke, rgb, rot2, sd_box, sd_capsule, sd_circle, sd_crescent_arc,
    sd_diamond, sd_petal, sd_polyline, sd_ring, sd_star, sd_teardrop, smoothstep,
};

/// Render one of the 11 speed/support or tactical control pet skill families.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_pet_support_motif(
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
        // ==================== E. 配速功能类 (6 族) ====================
        "p_swift" => {
            // 疾风步：青鸾展翅双风羽 + 流云尾弧
            let gust = sd_crescent_arc(x + 0.08, y + 0.14, 0.56, 0.55, 1.45, 0.045);
            col = paint_sdf(col, gust, aa, mc.jade, mc.ice, 0.16, 0.52 * boost);
            for (i, &(ang_off, len, off_y)) in [(-0.72_f32, 0.78_f32, -0.06_f32), (-0.42, 0.68, 0.10), (-0.12, 0.56, 0.24)].iter().enumerate() {
                let (rx, ry) = rot2(x + 0.24, y - off_y, ang_off);
                let p = sd_petal(rx, ry, len, 0.17);
                let fill = if i == 0 { mc.cream } else { mc.ice };
                col = paint_sdf_stroke(col, p, aa, fill, pal.aura, 0.020, mc.ice, 0.18, 0.65 * boost);
            }
            if is_high {
                let star = sd_star(x - 0.34, y + 0.34, 4.0, 0.22, 0.045);
                col = paint_sdf(col, star, aa, mc.cream, mc.gold, 0.14, 0.78);
            }
            Some(col)
        }
        "p_agile_evade" => {
            // 轻身：踏云三叠残影菱身 + 飘逸风带
            for &(ox, oy, alpha_k) in &[(-0.26_f32, 0.14_f32, 0.38_f32), (-0.08, 0.04, 0.65), (0.14, -0.08, 1.0)] {
                let sil = sd_diamond(x - ox, y - oy, 0.19, 0.34);
                let fill = mc.ice * alpha_k + pal.bg_top * (1.0 - alpha_k);
                col = paint_sdf_stroke(col, sil, aa, fill, mc.cream * alpha_k, 0.018, mc.ice, 0.14, 0.52 * alpha_k * boost);
            }
            let ribbon = sd_crescent_arc(x, y + 0.24, 0.48, PI * 0.52, 1.15, 0.042);
            col = paint_sdf(col, ribbon, aa, mc.jade, mc.ice, 0.14, 0.58);
            Some(col)
        }
        "p_stealth" => {
            // 遁形：水墨半隐残月 + 三道轻雾帷幕
            let moon = sd_circle(x + 0.04, y + 0.04, 0.38).max(-sd_circle(x - 0.14, y + 0.14, 0.34));
            col = paint_sdf_stroke(col, moon, aa, rgb(188, 224, 255), mc.violet, 0.022, mc.ice, 0.22, 0.66 * boost);
            for (dy, w) in [(0.08_f32, 0.48_f32), (0.24, 0.56), (0.40, 0.40)] {
                let mist = sd_capsule(x, y, -w, dy, w, dy - 0.05, 0.045);
                col = paint_sdf(col, mist, aa, rgb(66, 108, 156), mc.ice, 0.18, 0.38);
            }
            if is_high {
                let glint = sd_star(x + 0.34, y + 0.32, 4.0, 0.20, 0.04);
                col = paint_sdf(col, glint, aa, mc.cream, mc.ice, 0.14, 0.72);
            }
            Some(col)
        }
        "p_perception" => {
            // 洞虚：破雾天眼金瞳 + 十字神识星芒
            let eye_top = sd_circle(x, y - 0.42, 0.66);
            let eye_bot = sd_circle(x, y + 0.42, 0.66);
            let eye = eye_top.max(eye_bot);
            col = paint_sdf_stroke(col, eye, aa, rgb(28, 72, 108), mc.gold, 0.032, mc.gold, 0.22, 0.70 * boost);
            let iris = sd_circle(x, y, 0.21);
            col = paint_sdf_stroke(col, iris, aa, mc.gold, mc.cream, 0.020, mc.gold, 0.18, 0.78);
            let pupil = sd_diamond(x, y, 0.06, 0.15);
            col = over(col, rgb(18, 22, 42), smoothstep(aa, -aa, pupil) * 0.94);
            let ray = sd_star(x, y, 4.0, if is_high { 0.62 } else { 0.50 }, 0.035);
            col = paint_sdf(col, ray, aa, mc.cream, mc.ice, 0.12, 0.52);
            Some(col)
        }
        "p_swift_feed" => {
            // 灵递：飞驰青玉仙葫芦 + 凌空玉露甘霖
            let (rx, ry) = rot2(x + 0.06, y - 0.04, -0.35);
            let bot = sd_circle(rx, ry - 0.16, 0.24);
            let top = sd_circle(rx, ry + 0.16, 0.15);
            let neck = sd_capsule(rx, ry, 0.0, 0.22, 0.0, 0.38, 0.065);
            let gourd = bot.min(top).min(neck);
            col = paint_sdf_stroke(col, gourd, aa, mc.jade, mc.gold, 0.026, mc.jade, 0.20, 0.65 * boost);
            let ribbon = sd_capsule(rx, ry, -0.14, 0.02, 0.14, 0.02, 0.032);
            col = paint_sdf(col, ribbon, aa, mc.crimson, mc.gold, 0.10, 0.55);
            let drop = sd_teardrop(x - 0.34, y + 0.12, 0.11, -0.14);
            col = paint_sdf(col, drop, aa, mc.cream, mc.ice, 0.16, 0.78);
            Some(col)
        }
        "p_clear_mind" => {
            // 澄明：净水冰心玉镜 + 八瓣莲台清辉
            let mirror = sd_circle(x, y, 0.44);
            col = paint_sdf_stroke(col, mirror, aa, rgb(138, 224, 242), mc.gold, 0.034, mc.ice, 0.22, 0.68 * boost);
            let inner = sd_ring(x, y, 0.30, 0.018);
            col = paint_sdf(col, inner, aa, mc.cream, mc.ice, 0.12, 0.58);
            let drop = sd_teardrop(x, y + 0.02, 0.14, -0.22);
            col = paint_sdf(col, drop, aa, mc.cream, mc.jade, 0.16, 0.76);
            if is_high {
                let s = sd_star(x, y, 4.0, 0.56, 0.04);
                col = paint_sdf(col, s, aa, mc.cream, mc.gold, 0.14, 0.56);
            }
            Some(col)
        }

        // ==================== F. 控场克制类 (5 族) ====================
        "p_judgment" => {
            // 断生：赤金断命交错双镰 + 斩裂莲瓣印
            let sc1 = sd_crescent_arc(x - 0.06, y + 0.02, 0.46, -0.8, 1.45, 0.072);
            let sc2 = sd_crescent_arc(x + 0.06, y + 0.02, 0.46, PI + 0.8, 1.45, 0.072);
            let st1 = sd_capsule(x, y, -0.34, 0.48, 0.16, -0.34, 0.030);
            let st2 = sd_capsule(x, y, 0.34, 0.48, -0.16, -0.34, 0.030);
            col = paint_sdf(col, st1.min(st2), aa, mc.gold, mc.crimson, 0.12, 0.45);
            col = paint_sdf_stroke(col, sc1.min(sc2), aa, mc.cream, mc.crimson, 0.026, mc.crimson, 0.20, 0.72 * boost);
            let seal = sd_diamond(x, y + 0.04, 0.13, 0.18);
            col = paint_sdf(col, seal, aa, mc.crimson, mc.gold, 0.14, 0.75);
            Some(col)
        }
        "p_exorcism" => {
            // 镇邪：朱砂竖幅敕令镇魂符 + 雷纹印
            let slip = sd_box(x, y, 0.26, 0.56, 0.045);
            col = paint_sdf_stroke(col, slip, aa, rgb(246, 206, 118), mc.crimson, 0.032, mc.gold, 0.22, 0.65 * boost);
            let rune = sd_polyline(
                x,
                y,
                &[(0.0, -0.40), (-0.12, -0.18), (0.12, -0.08), (-0.10, 0.12), (0.10, 0.24), (0.0, 0.40)],
                0.028,
            );
            let bar = sd_capsule(x, y, -0.14, -0.26, 0.14, -0.26, 0.024);
            col = paint_sdf(col, rune.min(bar), aa, rgb(210, 32, 46), mc.crimson, 0.12, 0.58);
            if is_high {
                let aura = sd_ring(x, y, 0.62, 0.018);
                col = paint_sdf(col, aura, aa, mc.gold, mc.crimson, 0.16, 0.62);
            }
            Some(col)
        }
        "p_mana_drain" => {
            // 蚀灵：幽紫吞噬漩涡 + 被抽离的碎灵星点
            for i in 0..3 {
                let a = (i as f32) * (PI * 2.0 / 3.0);
                let arm = sd_crescent_arc(x, y, 0.44, a, 1.35, if is_high { 0.068 } else { 0.052 });
                col = paint_sdf(col, arm, aa, mc.violet, mc.ice, 0.18, 0.64 * boost);
            }
            let void_c = sd_circle(x, y, 0.22);
            col = paint_sdf_stroke(col, void_c, aa, rgb(18, 12, 36), mc.ice, 0.026, mc.violet, 0.22, 0.76);
            let dot = sd_star(x, y, 4.0, 0.15, 0.04);
            col = paint_sdf(col, dot, aa, mc.ice, mc.violet, 0.12, 0.72);
            Some(col)
        }
        "p_venom" => {
            // 瘴毒：三滴碧翠毒露 + 蚀骨毒泡环
            let d_main = sd_teardrop(x, y + 0.02, 0.25, -0.44);
            let d_l = sd_teardrop(x + 0.34, y - 0.12, 0.13, -0.22);
            let d_r = sd_teardrop(x - 0.34, y - 0.08, 0.14, -0.24);
            col = paint_sdf_stroke(col, d_l.min(d_r), aa, rgb(92, 232, 132), rgb(26, 98, 54), 0.020, mc.jade, 0.16, 0.56 * boost);
            col = paint_sdf_stroke(col, d_main, aa, rgb(118, 250, 148), mc.violet, 0.028, rgb(78, 238, 124), 0.24, 0.76);
            let bub = sd_ring(x - 0.06, y + 0.10, 0.08, 0.022);
            col = paint_sdf(col, bub, aa, mc.cream, mc.jade, 0.10, 0.62);
            Some(col)
        }
        "p_daze" => {
            // 震荡：裂空重鼓同心震波 + 眩晕星环
            let r1 = sd_ring(x, y, 0.56, 0.028);
            let r2 = sd_ring(x, y, 0.38, 0.032);
            col = paint_sdf(col, r1, aa, mc.violet, mc.gold, 0.16, 0.54 * boost);
            col = paint_sdf(col, r2, aa, mc.gold, mc.flame, 0.16, 0.66 * boost);
            let bolt = sd_polyline(x, y, &[(-0.34, -0.10), (-0.08, -0.26), (0.08, 0.22), (0.34, 0.08)], 0.038);
            col = paint_sdf_stroke(col, bolt, aa, mc.cream, mc.gold, 0.022, mc.gold, 0.20, 0.80);
            let st1 = sd_star(x - 0.36, y + 0.36, 4.0, 0.16, 0.035);
            let st2 = sd_star(x + 0.36, y - 0.36, 4.0, 0.16, 0.035);
            col = paint_sdf(col, st1.min(st2), aa, mc.gold, mc.violet, 0.12, 0.65);
            Some(col)
        }
        _ => None,
    }
}
