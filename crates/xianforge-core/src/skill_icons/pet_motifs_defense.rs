//! Hand-crafted Guofeng SDF vector emblems for the 11 Survival & Defense Pet Skill Families
//! (5 Survival + 6 Defense/Counter = 22 distinct Low/High skill icons).

use std::f32::consts::{PI, TAU};

use crate::core::math3d::Vec3;

use super::frame::motif_colors;
use super::pet_palette::PetBadgePalette;
use super::sdf::{
    over, paint_sdf, paint_sdf_stroke, rgb, rot2, sd_box, sd_capsule, sd_circle, sd_crescent_arc,
    sd_diamond, sd_hexagon, sd_petal, sd_polyline, sd_ring, sd_shield, sd_star, sd_teardrop,
    smoothstep,
};

/// Render one of the 11 survival or defense/counter pet skill families.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_pet_defense_motif(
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
        // ==================== C. 生存续命类 (5 族) ====================
        "p_revive_lotus" => {
            // 金莲续命：盛放端正青金五瓣圣莲 + 莲座翡翠灵叶 + 莲心生机明珠
            let leaf = sd_crescent_arc(x, y - 0.14, 0.48, PI * 0.5, 1.18, 0.056);
            col = paint_sdf_stroke(col, leaf, aa, mc.jade, rgb(18, 96, 78), 0.020, mc.jade, 0.16, 0.50 * boost);
            let angles: &[f32] = if is_high {
                &[-0.96, -0.48, 0.48, 0.96, 0.0]
            } else {
                &[-0.68, 0.68, 0.0]
            };
            for &a in angles {
                let (rx, ry) = rot2(x, y - 0.24, a);
                let is_center = a.abs() < 0.1;
                let len = if is_center { 0.72 } else { 0.60 };
                let p = sd_petal(rx, ry, len, if is_center { 0.20 } else { 0.17 });
                let fill = if is_center { mc.gold } else { rgb(236, 178, 86) };
                col = paint_sdf_stroke(col, p, aa, fill, rgb(138, 72, 24), 0.024, mc.gold, 0.14, 0.46 * boost);
            }
            let orb = sd_circle(x, y + 0.10, 0.11);
            col = paint_sdf_stroke(col, orb, aa, mc.jade, mc.cream, 0.020, mc.jade, 0.16, 0.72);
            Some(col)
        }
        "p_last_stand" => {
            // 留魂：护心双环玉佩 + 锁魂金丝 + 灵火守芯
            let outer = sd_ring(x, y, 0.44, 0.075);
            col = paint_sdf_stroke(col, outer, aa, mc.jade, mc.gold, 0.026, mc.jade, 0.20, 0.62 * boost);
            let tassel = sd_capsule(x, y, 0.0, 0.46, 0.0, 0.68, 0.036);
            col = paint_sdf(col, tassel, aa, mc.crimson, mc.gold, 0.12, 0.48);
            let soul = sd_teardrop(x, y + 0.02, 0.18, -0.26);
            col = paint_sdf_stroke(col, soul, aa, mc.cream, mc.gold, 0.022, mc.gold, 0.22, 0.84);
            if is_high {
                let lock = sd_star(x, y + 0.48, 4.0, 0.18, 0.04);
                col = paint_sdf(col, lock, aa, mc.cream, mc.gold, 0.12, 0.75);
            }
            Some(col)
        }
        "p_undying_wraith" => {
            // 幽冥魂：青冥鬼火勾玉 + 轮回幽月印
            let moon = sd_crescent_arc(x, y, 0.52, -0.5, 1.95, 0.068);
            col = paint_sdf(col, moon, aa, rgb(124, 232, 214), rgb(84, 152, 238), 0.22, 0.58 * boost);
            let wisp = sd_teardrop(x, y + 0.04, 0.26, -0.44);
            col = paint_sdf_stroke(col, wisp, aa, rgb(92, 242, 214), mc.violet, 0.028, rgb(96, 224, 255), 0.24, 0.80);
            let eye_l = sd_circle(x + 0.09, y + 0.02, 0.042);
            let eye_r = sd_circle(x - 0.09, y + 0.02, 0.042);
            col = over(col, rgb(14, 18, 36), smoothstep(aa, -aa, eye_l.min(eye_r)) * 0.9);
            Some(col)
        }
        "p_vitality" => {
            // 磐体：三峰叠翠镇岳山影 + 气血厚重根基线
            let p_l = sd_diamond(x + 0.28, y - 0.16, 0.30, 0.38).max(y - 0.34);
            let p_r = sd_diamond(x - 0.28, y - 0.16, 0.30, 0.38).max(y - 0.34);
            let p_c = sd_diamond(x, y - 0.02, 0.38, 0.54).max(y - 0.34);
            col = paint_sdf_stroke(col, p_l.min(p_r), aa, rgb(56, 146, 126), mc.jade, 0.022, mc.jade, 0.14, 0.45);
            col = paint_sdf_stroke(col, p_c, aa, rgb(86, 206, 168), mc.gold, 0.028, mc.jade, 0.22, 0.68 * boost);
            let base = sd_capsule(x, y, -0.58, 0.38, 0.58, 0.38, 0.044);
            col = paint_sdf(col, base, aa, mc.gold, mc.gold, 0.14, 0.55);
            if is_high {
                let sun = sd_circle(x, y + 0.46, 0.11);
                col = paint_sdf(col, sun, aa, mc.cream, mc.gold, 0.18, 0.78);
            }
            Some(col)
        }
        "p_regen" => {
            // 吐纳：青白流转阴阳气旋双弧 + 灵露珠
            let a1 = sd_crescent_arc(x, y, 0.48, -0.4, 2.05, if is_high { 0.088 } else { 0.068 });
            let a2 = sd_crescent_arc(x, y, 0.48, PI - 0.4, 2.05, if is_high { 0.088 } else { 0.068 });
            col = paint_sdf_stroke(col, a1, aa, mc.jade, mc.cream, 0.020, mc.jade, 0.18, 0.65 * boost);
            col = paint_sdf_stroke(col, a2, aa, mc.gold, mc.cream, 0.020, mc.gold, 0.18, 0.62 * boost);
            let dot1 = sd_circle(x - 0.16, y - 0.14, 0.085);
            let dot2 = sd_circle(x + 0.16, y + 0.14, 0.085);
            col = paint_sdf(col, dot1, aa, mc.cream, mc.jade, 0.12, 0.7);
            col = paint_sdf(col, dot2, aa, mc.gold, mc.gold, 0.12, 0.7);
            Some(col)
        }

        // ==================== D. 防御反击类 (6 族) ====================
        "p_iron_guard" => {
            // 厚土：玄武六角青铜龟甲重盾 + 龟背刻纹
            let hex = sd_hexagon(x, y, 0.54);
            col = paint_sdf_stroke(col, hex, aa, rgb(124, 92, 48), mc.gold, 0.036, mc.gold, 0.20, 0.60 * boost);
            let inner = sd_hexagon(x, y, 0.30).abs() - 0.018;
            let mut ribs = inner;
            for i in 0..6 {
                let a = (i as f32) * (TAU / 6.0) + PI / 6.0;
                let seg = sd_capsule(x, y, a.cos() * 0.30, a.sin() * 0.30, a.cos() * 0.52, a.sin() * 0.52, 0.016);
                ribs = ribs.min(seg);
            }
            col = paint_sdf(col, ribs, aa, mc.gold, mc.gold, 0.10, 0.52 * boost);
            let boss = sd_diamond(x, y, 0.12, 0.14);
            col = paint_sdf(col, boss, aa, mc.cream, mc.gold, 0.12, 0.68);
            Some(col)
        }
        "p_fortitude" => {
            // 守正：古朴青铜金钟 + 定风声波环
            let bell_top = sd_circle(x, y + 0.16, 0.28).max(y + 0.16);
            let bell_mid = sd_box(x, y - 0.02, 0.30, 0.22, 0.06);
            let bell_rim = sd_box(x, y - 0.26, 0.42, 0.075, 0.04);
            let knob = sd_circle(x, y + 0.44, 0.08);
            let bell = bell_top.min(bell_mid).min(bell_rim).min(knob);
            col = paint_sdf_stroke(col, bell, aa, mc.gold, rgb(118, 76, 26), 0.030, mc.gold, 0.22, 0.68 * boost);
            let clapper = sd_circle(x, y - 0.38, 0.085);
            col = paint_sdf(col, clapper, aa, mc.cream, mc.gold, 0.12, 0.65);
            if is_high {
                let wave = sd_ring(x, y, 0.62, 0.018);
                col = paint_sdf(col, wave, aa, pal.secondary, mc.gold, 0.14, 0.58);
            }
            Some(col)
        }
        "p_magic_ward" => {
            // 避灵：棱镜折光结界盾 + 偏折星流
            let sh = sd_shield(x, y + 0.02, 0.46, 0.52);
            col = paint_sdf_stroke(col, sh, aa, rgb(42, 92, 128), mc.ice, 0.032, mc.ice, 0.20, 0.64 * boost);
            let prism = sd_diamond(x, y + 0.02, 0.22, 0.28);
            col = paint_sdf_stroke(col, prism, aa, rgb(164, 240, 255), mc.gold, 0.020, mc.ice, 0.16, 0.72);
            let deflect = sd_polyline(x, y, &[(-0.56, -0.34), (-0.16, -0.02), (-0.54, 0.30)], 0.026);
            let deflect_r = sd_polyline(x, y, &[(0.56, -0.34), (0.16, -0.02), (0.54, 0.30)], 0.026);
            col = paint_sdf(col, deflect.min(deflect_r), aa, mc.gold, mc.ice, 0.12, 0.58);
            Some(col)
        }
        "p_opening_barrier" => {
            // 灵甲：鎏金六角护体灵幕 + 三道竖向护心灵柱
            let dome = sd_ring(x, y, 0.52, 0.036);
            col = paint_sdf_stroke(col, dome, aa, mc.gold, rgb(146, 98, 36), 0.018, mc.gold, 0.16, 0.52 * boost);
            let hex_in = sd_hexagon(x, y, 0.38);
            col = over(col, rgb(32, 82, 92), smoothstep(aa, -aa, hex_in) * 0.72);
            let hex_rim = sd_hexagon(x, y, 0.38).abs() - 0.016;
            col = paint_sdf(col, hex_rim, aa, mc.jade, mc.jade, 0.10, 0.45);
            for &(dx, hh) in &[(-0.16_f32, 0.16_f32), (0.0, 0.24), (0.16, 0.16)] {
                let col_bar = sd_capsule(x, y, dx, -hh, dx, hh, 0.026);
                col = paint_sdf_stroke(col, col_bar, aa, mc.cream, mc.jade, 0.014, mc.jade, 0.10, 0.48 * boost);
            }
            Some(col)
        }
        "p_thorns" => {
            // 棘返：带八向尖刺的青铜反震护环
            let mut spikes = 1e6f32;
            let count = if is_high { 8 } else { 6 };
            for i in 0..count {
                let a = (i as f32) * (TAU / count as f32);
                let (rx, ry) = rot2(x, y, -a);
                let sp = sd_diamond(rx - 0.50, ry, 0.22, 0.085);
                spikes = spikes.min(sp);
            }
            col = paint_sdf_stroke(col, spikes, aa, mc.crimson, mc.gold, 0.020, mc.flame, 0.16, 0.62 * boost);
            let ring = sd_ring(x, y, 0.34, 0.068);
            col = paint_sdf_stroke(col, ring, aa, rgb(148, 108, 56), mc.gold, 0.024, mc.gold, 0.18, 0.62);
            Some(col)
        }
        "p_riposte" => {
            // 回锋：左盾格挡 + 右扬锋锐反撩剑弧
            let sh = sd_shield(x + 0.18, y + 0.06, 0.32, 0.42);
            col = paint_sdf_stroke(col, sh, aa, rgb(88, 72, 48), mc.gold, 0.026, mc.gold, 0.16, 0.52);
            let slash = sd_crescent_arc(x - 0.08, y - 0.04, 0.50, -0.35, 1.35, if is_high { 0.082 } else { 0.060 });
            col = paint_sdf_stroke(col, slash, aa, mc.cream, mc.flame, 0.024, mc.gold, 0.20, 0.76 * boost);
            let spark = sd_star(x - 0.32, y + 0.30, 4.0, 0.22, 0.045);
            col = paint_sdf(col, spark, aa, mc.cream, mc.gold, 0.14, 0.78);
            Some(col)
        }
        _ => None,
    }
}
