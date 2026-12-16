//! Pure-Rust Procedural Guofeng Skill & Battle Status Icon Library (Zero External PNGs).
//!
//! Renders razor-sharp, anti-aliased SDF/vector modern Guofeng emblems directly in memory
//! (100% WASM & Native compatible):
//! - All 26 unique class active skills across the 4 schools (零复用)
//! - All 4 class passive medallions
//! - 22 distinct battle Buff/Debuff micro-icons (color-coded & silhouette-clear down to 14px)

mod frame;
mod jishi;
mod lingxu;
mod pet_frame;
mod pet_motifs_defense;
mod pet_motifs_offense;
mod pet_motifs_special;
mod pet_motifs_support;
mod pet_palette;
mod pet_skills;
mod sdf;
mod statuses;
mod statuses_extra;
mod tianjian;
mod xuanlei;

pub use pet_palette::{PetSkillIconCategory, PetSkillIconTier, PetSkillIconTrigger, PetSkillVisualMeta};
pub use pet_skills::{is_pet_skill_icon_id, pet_skill_visual_meta, render_pet_skill_icon_rgba, ALL_PET_SKILL_ICON_IDS};
pub use statuses::{canonical_status_key, render_status_icon_rgba};

use crate::core::math3d::Vec3;
use crate::image::RgbaImage;

use frame::{
    apply_passive_medallion_frame, apply_skill_plaque_frame, motif_colors, school_palette,
    SchoolPalette,
};
use sdf::{add_glow, clamp01, paint_sdf_stroke, sd_ring, sd_star, smoothstep};

/// All 30 canonical skill & class passive icon IDs (26 active skills + 4 passives).
pub const ALL_SKILL_AND_PASSIVE_ICON_IDS: &[&str] = &[
    // 1. 灵虚宫 (6 active + 1 passive)
    "lingxu_fengshen_seal",
    "lingxu_suomai_seal",
    "lingxu_mishen_chaos",
    "lingxu_shigu_mark",
    "lingxu_chengxin_cleanse",
    "lingxu_taiyi_thunder",
    "passive_lingxu_foresight",
    // 2. 天剑阁 (6 active + 1 passive)
    "tianjian_triple_slash",
    "tianjian_frost_blades",
    "tianjian_pierce_star",
    "tianjian_cangfeng_strike",
    "tianjian_antiheal_blade",
    "tianjian_counter_guard",
    "passive_tianjian_edge",
    // 3. 玄雷殿 (6 active + 1 passive)
    "xuanlei_sky_thunder",
    "xuanlei_chiyang_lotus",
    "xuanlei_mana_drain_bolt",
    "xuanlei_shield_breaker",
    "xuanlei_karma_flame",
    "xuanlei_spirit_focus",
    "passive_xuanlei_resonance",
    // 4. 济世谷 (8 active + 1 passive)
    "jishi_spring_rain",
    "jishi_revive_dew",
    "jishi_shield_heal",
    "jishi_lotus_cleanse",
    "jishi_panshi_buff",
    "jishi_qiming_buff",
    "jishi_phys_ward",
    "jishi_lotus_wrath",
    "passive_jishi_mercy",
];

/// All 32 canonical battle status icon keys (Debuffs + Buffs + Special Stances + Pet Mechanics).
pub const ALL_STATUS_ICON_IDS: &[&str] = &[
    "seal_magic",
    "seal_both",
    "seal_artifact",
    "seal_medicine",
    "chaos",
    "burn",
    "anti_heal",
    "def_down_major",
    "mdef_down",
    "spd_down",
    "rest",
    "shield",
    "phys_immune",
    "magic_dmg_reduce",
    "phys_dmg_reduce",
    "seal_immune",
    "counter_stance",
    "spd_up",
    "patk_pdef_up",
    "matk_mdef_up",
    "delayed_strike",
    "med_resist",
    "dazed",
    "poison",
    "bleed",
    "stealth",
    "perception",
    "bastion_oath_guard",
    "jade_aegis_reflect",
    "wraith_countdown",
    "taunt",
    "lifesteal_chase_buff",
];

/// Render any of the 26 class active skills or 4 class passives as a crisp `size x size` Guofeng icon.
pub fn render_skill_icon_rgba(skill_or_passive_id: &str, size: u32) -> RgbaImage {
    if is_pet_skill_icon_id(skill_or_passive_id) {
        return render_pet_skill_icon_rgba(skill_or_passive_id, size);
    }
    let size = size.clamp(24, 256);
    let pal = school_palette(skill_or_passive_id);
    let is_passive = skill_or_passive_id.starts_with("passive_");
    let mut img = RgbaImage::new(size, size);
    let aa = (2.2 / size as f32).max(0.008);

    for py in 0..size {
        let ny = ((py as f32 + 0.5) / size as f32) * 2.0 - 1.0;
        let ty = (ny + 1.0) * 0.5;
        for px in 0..size {
            let nx = ((px as f32 + 0.5) / size as f32) * 2.0 - 1.0;
            let r = (nx * nx + ny * ny).sqrt();
            let ang = ny.atan2(nx);

            // 1. Guofeng lacquer atmospheric backdrop + ink-cloud watermark + top-left sheen
            let mut col = pal.bg_top.lerp(pal.bg_bot, ty.powf(0.85));
            let center_glow = (-(r * r) * 1.95).exp() * 0.44;
            col = add_glow(col, pal.aura, center_glow);

            // Flowing Guofeng silk-cloud waves subtly embedded in background
            let wisp = ((nx * 4.2 + (ny * 3.1).sin() * 0.9).sin()
                * (ny * 3.8 - (nx * 2.6).cos() * 0.8).cos())
            .abs();
            col = add_glow(col, pal.aura * 0.55 + pal.secondary * 0.25, wisp * 0.085 * (1.0 - r * 0.45).max(0.0));

            // Faint sacred back-ring (subtle radial sigil)
            let back_ring = sd_ring(nx, ny, if is_passive { 0.72 } else { 0.68 }, 0.014);
            let ring_cov = smoothstep(aa, -aa, back_ring) * 0.22;
            col = add_glow(col, pal.secondary, ring_cov);

            // 2. Per-skill unique vector motif
            col = draw_skill_motif(skill_or_passive_id, nx, ny, r, ang, aa, &pal, col);

            // 3. Soft corner vignette & subtle upper glass lacquer glint
            let vig = (1.0 - 0.30 * (nx * nx + ny * ny)).clamp(0.58, 1.0);
            col = col * vig;
            let glint = smoothstep(0.55, -0.75, nx * 0.55 + ny * 0.85) * 0.075;
            col = add_glow(col, Vec3::ONE, glint);

            // 4. Sculpted Gilded Guofeng Frame (circular medallion for passives, beveled plaque for active skills)
            let (frame_col, alpha) = if is_passive {
                apply_passive_medallion_frame(nx, ny, r, ang, aa, &pal, col)
            } else {
                apply_skill_plaque_frame(nx, ny, aa, &pal, col)
            };

            // Gentle filmic highlight rolloff so incandescent cores stay vibrant without harsh clipping
            let mapped = Vec3::new(
                frame_col.x / (1.0 + frame_col.x * 0.16),
                frame_col.y / (1.0 + frame_col.y * 0.16),
                frame_col.z / (1.0 + frame_col.z * 0.16),
            )
            .clamp01();

            img.set_pixel(
                px as i32,
                py as i32,
                [
                    (mapped.x * 255.0 + 0.5) as u8,
                    (mapped.y * 255.0 + 0.5) as u8,
                    (mapped.z * 255.0 + 0.5) as u8,
                    (clamp01(alpha) * 255.0 + 0.5) as u8,
                ],
            );
        }
    }

    img
}

#[allow(clippy::too_many_arguments)]
fn draw_skill_motif(
    id: &str,
    x: f32,
    y: f32,
    r: f32,
    ang: f32,
    aa: f32,
    pal: &SchoolPalette,
    col: Vec3,
) -> Vec3 {
    let c = motif_colors();
    if let Some(out) = lingxu::draw_lingxu_motif(id, x, y, r, ang, aa, pal, &c, col) {
        return out;
    }
    if let Some(out) = tianjian::draw_tianjian_motif(id, x, y, aa, &c, col) {
        return out;
    }
    if let Some(out) = xuanlei::draw_xuanlei_motif(id, x, y, aa, &c, col) {
        return out;
    }
    if let Some(out) = jishi::draw_jishi_motif(id, x, y, aa, &c, col) {
        return out;
    }
    // Graceful fallback for any custom/future skill ID
    let st = sd_star(x, y, 6.0, 0.56, 0.18);
    paint_sdf_stroke(col, st, aa, pal.primary, pal.secondary, 0.03, pal.aura, 0.22, 0.72)
}
