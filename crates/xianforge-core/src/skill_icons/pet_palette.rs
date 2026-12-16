//! Natural Guofeng mineral-pigment palettes & atmospheric backdrop synthesis
//! for all 86 Summoned Beast (召唤兽) skill badges (pure functional, zero IO).

use crate::core::math3d::Vec3;

use super::sdf::{add_glow, rgb, sd_ring, smoothstep};

/// Tier of a summoned beast skill badge (governs sculpted border & motif richness).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PetSkillIconTier {
    /// 低阶通用技：青玉圆角玉简
    Low,
    /// 高阶通用技：紫金八角浮雕牌
    High,
    /// 稀世特殊技：鎏金御印宝牌
    Special,
}

/// Tactical category of a summoned beast skill (governs natural mineral palette).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PetSkillIconCategory {
    PhysOffense,
    MagicOffense,
    Survival,
    DefenseCounter,
    SpeedSupport,
    TacticalControl,
    SpecialInnate,
    SpecialRare,
}

/// Trigger type rendered as a subtle top-right carved micro-seal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PetSkillIconTrigger {
    Passive,
    Active,
    OnMedicine,
    OnDeath,
}

/// Immutable visual specification for one summoned beast skill badge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PetSkillVisualMeta {
    pub id: &'static str,
    pub family_id: &'static str,
    pub tier: PetSkillIconTier,
    pub category: PetSkillIconCategory,
    pub trigger: PetSkillIconTrigger,
}

/// Natural mineral-pigment Guofeng palette (朱砂/石青/青玉/紫霄/鎏金/玄墨).
#[derive(Clone, Copy)]
pub(super) struct PetBadgePalette {
    pub bg_top: Vec3,
    pub bg_bot: Vec3,
    pub aura: Vec3,
    pub primary: Vec3,
    pub secondary: Vec3,
    pub accent: Vec3,
    pub ink_shadow: Vec3,
}

/// Resolve natural Guofeng mineral palette for category + tier.
pub(super) fn pet_badge_palette(
    category: PetSkillIconCategory,
    tier: PetSkillIconTier,
) -> PetBadgePalette {
    let mut pal = match category {
        PetSkillIconCategory::PhysOffense => PetBadgePalette {
            bg_top: rgb(56, 22, 24),
            bg_bot: rgb(20, 10, 14),
            aura: rgb(216, 78, 56),
            primary: rgb(248, 198, 134),
            secondary: rgb(242, 92, 76),
            accent: rgb(255, 242, 214),
            ink_shadow: rgb(28, 10, 12),
        },
        PetSkillIconCategory::MagicOffense => PetBadgePalette {
            bg_top: rgb(38, 22, 64),
            bg_bot: rgb(14, 10, 28),
            aura: rgb(148, 92, 232),
            primary: rgb(202, 168, 255),
            secondary: rgb(98, 206, 252),
            accent: rgb(252, 224, 148),
            ink_shadow: rgb(18, 10, 34),
        },
        PetSkillIconCategory::Survival => PetBadgePalette {
            bg_top: rgb(18, 52, 46),
            bg_bot: rgb(8, 22, 22),
            aura: rgb(62, 196, 158),
            primary: rgb(164, 246, 212),
            secondary: rgb(246, 212, 122),
            accent: rgb(236, 255, 244),
            ink_shadow: rgb(8, 28, 24),
        },
        PetSkillIconCategory::DefenseCounter => PetBadgePalette {
            bg_top: rgb(46, 36, 22),
            bg_bot: rgb(18, 15, 11),
            aura: rgb(198, 152, 74),
            primary: rgb(236, 204, 138),
            secondary: rgb(120, 178, 162),
            accent: rgb(255, 244, 208),
            ink_shadow: rgb(22, 16, 10),
        },
        PetSkillIconCategory::SpeedSupport => PetBadgePalette {
            bg_top: rgb(18, 44, 62),
            bg_bot: rgb(9, 18, 30),
            aura: rgb(74, 186, 228),
            primary: rgb(172, 236, 252),
            secondary: rgb(118, 232, 204),
            accent: rgb(246, 252, 255),
            ink_shadow: rgb(10, 22, 34),
        },
        PetSkillIconCategory::TacticalControl => PetBadgePalette {
            bg_top: rgb(32, 20, 52),
            bg_bot: rgb(12, 10, 22),
            aura: rgb(126, 86, 198),
            primary: rgb(186, 152, 244),
            secondary: rgb(102, 216, 164),
            accent: rgb(248, 118, 96),
            ink_shadow: rgb(16, 10, 28),
        },
        PetSkillIconCategory::SpecialInnate => PetBadgePalette {
            bg_top: rgb(62, 38, 16),
            bg_bot: rgb(22, 13, 8),
            aura: rgb(244, 182, 68),
            primary: rgb(255, 230, 156),
            secondary: rgb(242, 112, 62),
            accent: rgb(138, 240, 224),
            ink_shadow: rgb(30, 16, 8),
        },
        PetSkillIconCategory::SpecialRare => PetBadgePalette {
            bg_top: rgb(48, 24, 58),
            bg_bot: rgb(16, 10, 24),
            aura: rgb(232, 168, 84),
            primary: rgb(255, 236, 178),
            secondary: rgb(196, 132, 255),
            accent: rgb(118, 236, 248),
            ink_shadow: rgb(22, 12, 30),
        },
    };
    if tier == PetSkillIconTier::High {
        pal.bg_top = pal.bg_top * 0.84 + rgb(48, 22, 72) * 0.28;
        pal.aura = pal.aura * 0.86 + rgb(236, 176, 112) * 0.24;
    }
    pal
}

/// Paint layered natural Guofeng Xuan-paper grain + silk-cloud wisps + sacred faint halo backdrop.
pub(super) fn paint_pet_badge_backdrop(
    nx: f32,
    ny: f32,
    r: f32,
    ang: f32,
    aa: f32,
    tier: PetSkillIconTier,
    pal: &PetBadgePalette,
) -> Vec3 {
    let ty = (ny + 1.0) * 0.5;
    let mut col = pal.bg_top.lerp(pal.bg_bot, ty.powf(0.86));

    // Soft organic Xuan-paper mineral micro-grain (breaks digital plastic flatness)
    let grain = ((nx * 29.0 + ny * 17.0).sin() * (ny * 31.0 - nx * 13.0).cos()) * 0.015;
    col = col + Vec3::new(grain, grain * 0.94, grain * 0.82);

    // Warm/cool radial spirit core glow
    let glow_mul = match tier {
        PetSkillIconTier::Low => 0.34,
        PetSkillIconTier::High => 0.44,
        PetSkillIconTier::Special => 0.52,
    };
    let center_glow = (-(r * r) * 2.05).exp() * glow_mul;
    col = add_glow(col, pal.aura, center_glow);

    // Flowing silk-cloud ink wave watermark
    let wisp = ((nx * 3.9 + (ny * 2.8).sin() * 0.85).sin()
        * (ny * 3.5 - (nx * 2.4).cos() * 0.75).cos())
    .abs();
    let wisp_mask = (1.0 - r * 0.48).max(0.0);
    col = add_glow(col, pal.aura * 0.48 + pal.secondary * 0.22, wisp * 0.08 * wisp_mask);

    // Subtle sacred back-ring (double filigree for High / Bagua 8-notch ring for Special)
    let ring_r = match tier {
        PetSkillIconTier::Low => 0.64,
        PetSkillIconTier::High => 0.67,
        PetSkillIconTier::Special => 0.70,
    };
    let ring_d = sd_ring(nx, ny, ring_r, 0.012);
    col = add_glow(col, pal.primary, smoothstep(aa, -aa, ring_d) * 0.20);

    if tier != PetSkillIconTier::Low {
        let inner_d = sd_ring(nx, ny, ring_r - 0.10, 0.008);
        let dash = ((ang * 8.0).cos() * 0.5 + 0.5).powf(0.5);
        col = add_glow(
            col,
            pal.accent,
            smoothstep(aa, -aa, inner_d)
                * if tier == PetSkillIconTier::Special { 0.26 * dash } else { 0.14 },
        );
    }

    col
}
