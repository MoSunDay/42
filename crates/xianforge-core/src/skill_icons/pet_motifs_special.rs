//! Hand-crafted Imperial Guofeng SDF vector emblems for the 10 Rare/Innate Special Pet Skills
//! (`sp_*`: 5 Archetype-Innate + 5 Rare Cross-Build). Each uses rich multi-layered gold/jade art.

use std::f32::consts::{PI, TAU};

use crate::core::math3d::Vec3;

use super::frame::motif_colors;
use super::pet_palette::PetBadgePalette;
use super::sdf::{
    over, paint_sdf, paint_sdf_stroke, rgb, rot2, sd_capsule, sd_circle, sd_crescent_arc,
    sd_diamond, sd_hexagon, sd_petal, sd_polyline, sd_ring, sd_shield, sd_star, sd_sword,
    sd_teardrop, smoothstep,
};

/// Render one of the 10 imperial special pet skill motifs (`sp_*`).
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_pet_special_motif(
    skill_id: &str,
    x: f32,
    y: f32,
    _r: f32,
    _ang: f32,
    aa: f32,
    _pal: &PetBadgePalette,
    mut col: Vec3,
) -> Option<Vec3> {
    let mc = motif_colors();

    match skill_id {
        "sp_gale_purify" => {
            // 御风净灵：双青风环托起净世翠莲 + 疾风青鸾翎羽
            let w1 = sd_crescent_arc(x, y, 0.56, -0.45, 1.95, 0.062);
            let w2 = sd_crescent_arc(x, y, 0.44, PI - 0.45, 1.75, 0.048);
            col = paint_sdf(col, w1, aa, mc.ice, mc.jade, 0.22, 0.72);
            col = paint_sdf(col, w2, aa, mc.jade, mc.ice, 0.18, 0.65);
            for &a in &[-0.65_f32, 0.0, 0.65] {
                let (rx, ry) = rot2(x, y - 0.26, a);
                let p = sd_petal(rx, ry, if a == 0.0 { 0.68 } else { 0.56 }, 0.19);
                col = paint_sdf_stroke(col, p, aa, mc.cream, mc.jade, 0.022, mc.jade, 0.18, 0.74);
            }
            let bead = sd_star(x, y + 0.08, 4.0, 0.24, 0.055);
            col = paint_sdf(col, bead, aa, mc.gold, mc.cream, 0.16, 0.85);
            Some(col)
        }
        "sp_bastion_oath" => {
            // 玄甲誓守：御金玄武重盾 + 八角守护圣环 + 护心赤金誓印
            let halo = sd_ring(x, y, 0.62, 0.024);
            col = paint_sdf(col, halo, aa, mc.gold, mc.jade, 0.20, 0.66);
            let sh = sd_shield(x, y + 0.03, 0.48, 0.54);
            col = paint_sdf_stroke(col, sh, aa, rgb(32, 76, 78), mc.gold, 0.038, mc.gold, 0.24, 0.76);
            let hex = sd_hexagon(x, y + 0.02, 0.26);
            col = paint_sdf_stroke(col, hex, aa, mc.jade, mc.cream, 0.022, mc.jade, 0.18, 0.74);
            let oath = sd_star(x, y + 0.02, 4.0, 0.22, 0.05);
            col = paint_sdf(col, oath, aa, mc.cream, mc.gold, 0.16, 0.88);
            Some(col)
        }
        "sp_ninefold_flare" => {
            // 九尾灵焰：五重扇展赤金狐尾圣火 + 九尾灵珠火芯
            for i in 0..5 {
                let a = (i as f32 - 2.0) * 0.42;
                let (rx, ry) = rot2(x, y - 0.34, a);
                let len = 0.78 - (i as f32 - 2.0).abs() * 0.08;
                let tail = sd_petal(rx, ry, len, 0.18);
                let fill = if i == 2 { mc.gold } else if i % 2 == 1 { mc.flame } else { mc.crimson };
                col = paint_sdf_stroke(col, tail, aa, fill, mc.gold, 0.020, mc.flame, 0.20, 0.74);
            }
            let orb = sd_circle(x, y + 0.14, 0.18);
            col = paint_sdf_stroke(col, orb, aa, mc.cream, mc.gold, 0.024, mc.flame, 0.24, 0.90);
            Some(col)
        }
        "sp_dragon_rend" => {
            // 裂空龙噬：盘绕苍金神龙弧 + 撕裂虚空三道龙爪锋痕
            let coil = sd_crescent_arc(x, y, 0.54, 1.3, 2.35, 0.072);
            col = paint_sdf_stroke(col, coil, aa, mc.gold, mc.ice, 0.022, mc.gold, 0.22, 0.78);
            for (i, off) in [-0.18_f32, 0.0, 0.18].iter().enumerate() {
                let claw = sd_crescent_arc(x + *off * 0.65, y - *off * 0.55, 0.58, -0.78, 0.92, if i == 1 { 0.068 } else { 0.048 });
                col = paint_sdf_stroke(col, claw, aa, mc.cream, mc.crimson, 0.020, mc.flame, 0.18, 0.82);
            }
            let pearl = sd_star(x - 0.22, y + 0.22, 4.0, 0.24, 0.05);
            col = paint_sdf(col, pearl, aa, mc.ice, mc.gold, 0.16, 0.85);
            Some(col)
        }
        "sp_jade_aegis" => {
            // 墨玉共振：双层旋转青墨六角玉阵 + 中心共振晶核
            let h_out = sd_hexagon(x, y, 0.56).abs() - 0.036;
            let (rx, ry) = rot2(x, y, PI / 6.0);
            let h_mid = sd_hexagon(rx, ry, 0.44).abs() - 0.026;
            col = paint_sdf_stroke(col, h_out, aa, mc.jade, mc.gold, 0.018, mc.jade, 0.22, 0.72);
            col = paint_sdf(col, h_mid, aa, mc.gold, mc.jade, 0.18, 0.68);
            let core = sd_diamond(x, y, 0.24, 0.30);
            col = paint_sdf_stroke(col, core, aa, rgb(76, 234, 198), mc.cream, 0.024, mc.jade, 0.24, 0.86);
            let pulse = sd_ring(x, y, 0.32, 0.014);
            col = paint_sdf(col, pulse, aa, mc.cream, mc.gold, 0.12, 0.65);
            Some(col)
        }
        "sp_blade_tempest" => {
            // 剑雨扫苍穹：星穹风暴光环 + 三柄齐落飞天仙剑
            let vortex = sd_crescent_arc(x, y + 0.12, 0.58, 0.35, 2.25, 0.056);
            col = paint_sdf(col, vortex, aa, mc.ice, mc.violet, 0.20, 0.68);
            for &(ox, oy, rot, sc) in &[(-0.28_f32, -0.06_f32, 0.28_f32, 0.68_f32), (0.28, -0.06, -0.28, 0.68), (0.0, 0.04, 0.0, 0.92)] {
                let (rx, ry) = rot2(x - ox, y - oy, rot);
                let (blade, hilt) = sd_sword(rx, ry, sc);
                col = paint_sdf(col, hilt, aa, mc.gold, mc.gold, 0.10, 0.55);
                col = paint_sdf_stroke(col, blade, aa, mc.cream, mc.ice, 0.020, mc.gold, 0.18, 0.78);
            }
            Some(col)
        }
        "sp_karma_duality" => {
            // 阴阳判生：赤金烈阳与幽冥寒月合璧太极断命盘
            let ring = sd_ring(x, y, 0.52, 0.036);
            col = paint_sdf(col, ring, aa, mc.gold, mc.gold, 0.20, 0.72);
            let yang = sd_circle(x, y, 0.48).max(-x);
            let yin = sd_circle(x, y, 0.48).max(x);
            col = over(col, rgb(246, 198, 92), smoothstep(aa, -aa, yang) * 0.88);
            col = over(col, rgb(42, 32, 78), smoothstep(aa, -aa, yin) * 0.92);
            let top_c = sd_circle(x, y + 0.24, 0.24);
            let bot_c = sd_circle(x, y - 0.24, 0.24);
            col = over(col, rgb(246, 198, 92), smoothstep(aa, -aa, top_c) * 0.92);
            col = over(col, rgb(42, 32, 78), smoothstep(aa, -aa, bot_c) * 0.92);
            let eye_y = sd_circle(x, y + 0.24, 0.085);
            let eye_i = sd_circle(x, y - 0.24, 0.085);
            col = paint_sdf(col, eye_y, aa, mc.violet, mc.violet, 0.12, 0.68);
            col = paint_sdf(col, eye_i, aa, mc.cream, mc.gold, 0.12, 0.78);
            // Diagonal karmic judgment slash
            let slash = sd_capsule(x, y, -0.50, 0.50, 0.50, -0.50, 0.022);
            col = paint_sdf(col, slash, aa, mc.cream, mc.crimson, 0.14, 0.75);
            Some(col)
        }
        "sp_soul_siphon_strike" => {
            // 噬意破法：紫金破法长矛刺穿碎裂法盾 + 噬灵虹吸星环
            let sh = sd_ring(x, y, 0.46, 0.034).max(-(x + y).abs() + 0.08);
            col = paint_sdf(col, sh, aa, mc.violet, mc.violet, 0.18, 0.68);
            let (rx, ry) = rot2(x, y, -0.78);
            let spear = sd_diamond(rx, ry + 0.24, 0.16, 0.42);
            let shaft = sd_capsule(rx, ry, 0.0, -0.18, 0.0, 0.62, 0.034);
            col = paint_sdf_stroke(col, spear.min(shaft), aa, mc.cream, mc.gold, 0.024, mc.ice, 0.22, 0.84);
            let burst = sd_star(x - 0.14, y + 0.14, 6.0, 0.34, 0.07);
            col = paint_sdf(col, burst, aa, mc.ice, mc.violet, 0.18, 0.80);
            Some(col)
        }
        "sp_elixir_echo" => {
            // 青囊济灵：碧玉百草丹炉葫芦 + 双层回响翠金灵波
            let echo = sd_ring(x, y, 0.56, 0.024);
            col = paint_sdf(col, echo, aa, mc.jade, mc.gold, 0.20, 0.68);
            let bot = sd_circle(x, y - 0.15, 0.27);
            let top = sd_circle(x, y + 0.19, 0.17);
            let neck = sd_capsule(x, y, 0.0, 0.26, 0.0, 0.44, 0.07);
            col = paint_sdf_stroke(col, bot.min(top).min(neck), aa, mc.jade, mc.gold, 0.030, mc.jade, 0.22, 0.76);
            let sash = sd_capsule(x, y, -0.16, 0.03, 0.16, 0.03, 0.035);
            col = paint_sdf(col, sash, aa, mc.crimson, mc.gold, 0.12, 0.62);
            let leaf_l = sd_petal(x + 0.28, y - 0.10, 0.34, 0.11);
            let leaf_r = sd_petal(x - 0.28, y - 0.10, 0.34, 0.11);
            col = paint_sdf(col, leaf_l.min(leaf_r), aa, mc.cream, mc.jade, 0.14, 0.65);
            Some(col)
        }
        "sp_nirvana_ember" => {
            // 烬火同归：涅槃火凤双翼 + 焚世赤金烈日爆心
            for side in [-1.0_f32, 1.0] {
                let (rx, ry) = rot2(x - side * 0.20, y - 0.04, side * 0.42);
                let wing = sd_petal(rx, ry, 0.72, 0.24);
                col = paint_sdf_stroke(col, wing, aa, mc.flame, mc.gold, 0.024, mc.crimson, 0.22, 0.76);
            }
            let nova = sd_star(x, y + 0.04, 8.0, 0.52, 0.16);
            col = paint_sdf_stroke(col, nova, aa, mc.gold, mc.crimson, 0.024, mc.flame, 0.26, 0.90);
            let drop = sd_teardrop(x, y + 0.02, 0.16, -0.26);
            col = paint_sdf(col, drop, aa, mc.cream, mc.gold, 0.16, 0.88);
            let _ = (TAU, sd_polyline);
            Some(col)
        }
        _ => None,
    }
}
