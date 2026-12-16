//! Canonical registry & pure-functional renderer for all 86 Summoned Beast (召唤兽) skill badges:
//! - 38 General Skill Families × 2 Tiers (Low + High = 76 skills)
//! - 10 Rare/Innate Special Skills (`sp_*`)
//!
//! Zero external textures, 100% deterministic across Native & WASM.

use crate::core::math3d::Vec3;
use crate::image::RgbaImage;

use super::pet_frame::{apply_pet_badge_frame, apply_pet_lacquer_finish};
use super::pet_motifs_defense::draw_pet_defense_motif;
use super::pet_motifs_offense::draw_pet_offense_motif;
use super::pet_motifs_special::draw_pet_special_motif;
use super::pet_motifs_support::draw_pet_support_motif;
use super::pet_palette::{
    paint_pet_badge_backdrop, pet_badge_palette, PetSkillIconCategory, PetSkillIconTier,
    PetSkillIconTrigger, PetSkillVisualMeta,
};
use super::sdf::{clamp01, paint_sdf_stroke, sd_star};

/// All 86 canonical Summoned Beast skill icon IDs (38×2 general + 10 special).
pub const ALL_PET_SKILL_ICON_IDS: &[&str] = &[
    // A. 物理输出 (8 族 × 2)
    "p_phys_crit_low", "p_phys_crit_high",
    "p_phys_combo_low", "p_phys_combo_high",
    "p_ambush_low", "p_ambush_high",
    "p_lifesteal_low", "p_lifesteal_high",
    "p_might_low", "p_might_high",
    "p_pursuit_low", "p_pursuit_high",
    "p_momentum_low", "p_momentum_high",
    "p_vengeance_low", "p_vengeance_high",
    // B. 法术输出 (8 族 × 2)
    "p_magic_amp_low", "p_magic_amp_high",
    "p_magic_combo_low", "p_magic_combo_high",
    "p_magic_crit_low", "p_magic_crit_high",
    "p_magic_flux_low", "p_magic_flux_high",
    "p_aoe_thunder_low", "p_aoe_thunder_high",
    "p_aoe_flame_low", "p_aoe_flame_high",
    "p_single_frost_low", "p_single_frost_high",
    "p_single_rock_low", "p_single_rock_high",
    // C. 生存续命 (5 族 × 2)
    "p_revive_lotus_low", "p_revive_lotus_high",
    "p_last_stand_low", "p_last_stand_high",
    "p_undying_wraith_low", "p_undying_wraith_high",
    "p_vitality_low", "p_vitality_high",
    "p_regen_low", "p_regen_high",
    // D. 防御反击 (6 族 × 2)
    "p_iron_guard_low", "p_iron_guard_high",
    "p_fortitude_low", "p_fortitude_high",
    "p_magic_ward_low", "p_magic_ward_high",
    "p_opening_barrier_low", "p_opening_barrier_high",
    "p_thorns_low", "p_thorns_high",
    "p_riposte_low", "p_riposte_high",
    // E. 配速辅助 (6 族 × 2)
    "p_swift_low", "p_swift_high",
    "p_agile_evade_low", "p_agile_evade_high",
    "p_stealth_low", "p_stealth_high",
    "p_perception_low", "p_perception_high",
    "p_swift_feed_low", "p_swift_feed_high",
    "p_clear_mind_low", "p_clear_mind_high",
    // F. 控场克制 (5 族 × 2)
    "p_judgment_low", "p_judgment_high",
    "p_exorcism_low", "p_exorcism_high",
    "p_mana_drain_low", "p_mana_drain_high",
    "p_venom_low", "p_venom_high",
    "p_daze_low", "p_daze_high",
    // G. 稀世特殊技 (10 个)
    "sp_gale_purify",
    "sp_bastion_oath",
    "sp_ninefold_flare",
    "sp_dragon_rend",
    "sp_jade_aegis",
    "sp_blade_tempest",
    "sp_karma_duality",
    "sp_soul_siphon_strike",
    "sp_elixir_echo",
    "sp_nirvana_ember",
];

/// Returns `true` if `id` is a recognized Summoned Beast skill or family ID (`p_*` / `sp_*`).
#[inline]
pub fn is_pet_skill_icon_id(id: &str) -> bool {
    pet_skill_visual_meta(id).is_some()
}

/// Resolve canonical visual metadata for any of the 86 pet skill IDs (also accepts bare family IDs).
pub fn pet_skill_visual_meta(skill_id: &str) -> Option<PetSkillVisualMeta> {
    if let Some(sp) = special_skill_meta(skill_id) {
        return Some(sp);
    }
    let (family, tier) = if let Some(base) = skill_id.strip_suffix("_high") {
        (base, PetSkillIconTier::High)
    } else if let Some(base) = skill_id.strip_suffix("_low") {
        (base, PetSkillIconTier::Low)
    } else {
        (skill_id, PetSkillIconTier::Low)
    };
    let (canonical_family, category, trigger) = match family {
        "p_phys_crit" => ("p_phys_crit", PetSkillIconCategory::PhysOffense, PetSkillIconTrigger::Passive),
        "p_phys_combo" => ("p_phys_combo", PetSkillIconCategory::PhysOffense, PetSkillIconTrigger::Passive),
        "p_ambush" => ("p_ambush", PetSkillIconCategory::PhysOffense, PetSkillIconTrigger::Passive),
        "p_lifesteal" => ("p_lifesteal", PetSkillIconCategory::PhysOffense, PetSkillIconTrigger::Passive),
        "p_might" => ("p_might", PetSkillIconCategory::PhysOffense, PetSkillIconTrigger::Passive),
        "p_pursuit" => ("p_pursuit", PetSkillIconCategory::PhysOffense, PetSkillIconTrigger::Passive),
        "p_momentum" => ("p_momentum", PetSkillIconCategory::PhysOffense, PetSkillIconTrigger::Passive),
        "p_vengeance" => ("p_vengeance", PetSkillIconCategory::PhysOffense, PetSkillIconTrigger::Passive),
        "p_magic_amp" => ("p_magic_amp", PetSkillIconCategory::MagicOffense, PetSkillIconTrigger::Passive),
        "p_magic_combo" => ("p_magic_combo", PetSkillIconCategory::MagicOffense, PetSkillIconTrigger::Passive),
        "p_magic_crit" => ("p_magic_crit", PetSkillIconCategory::MagicOffense, PetSkillIconTrigger::Passive),
        "p_magic_flux" => ("p_magic_flux", PetSkillIconCategory::MagicOffense, PetSkillIconTrigger::Passive),
        "p_aoe_thunder" => ("p_aoe_thunder", PetSkillIconCategory::MagicOffense, PetSkillIconTrigger::Active),
        "p_aoe_flame" => ("p_aoe_flame", PetSkillIconCategory::MagicOffense, PetSkillIconTrigger::Active),
        "p_single_frost" => ("p_single_frost", PetSkillIconCategory::MagicOffense, PetSkillIconTrigger::Active),
        "p_single_rock" => ("p_single_rock", PetSkillIconCategory::MagicOffense, PetSkillIconTrigger::Active),
        "p_revive_lotus" => ("p_revive_lotus", PetSkillIconCategory::Survival, PetSkillIconTrigger::Passive),
        "p_last_stand" => ("p_last_stand", PetSkillIconCategory::Survival, PetSkillIconTrigger::Passive),
        "p_undying_wraith" => ("p_undying_wraith", PetSkillIconCategory::Survival, PetSkillIconTrigger::Passive),
        "p_vitality" => ("p_vitality", PetSkillIconCategory::Survival, PetSkillIconTrigger::Passive),
        "p_regen" => ("p_regen", PetSkillIconCategory::Survival, PetSkillIconTrigger::Passive),
        "p_iron_guard" => ("p_iron_guard", PetSkillIconCategory::DefenseCounter, PetSkillIconTrigger::Passive),
        "p_fortitude" => ("p_fortitude", PetSkillIconCategory::DefenseCounter, PetSkillIconTrigger::Passive),
        "p_magic_ward" => ("p_magic_ward", PetSkillIconCategory::DefenseCounter, PetSkillIconTrigger::Passive),
        "p_opening_barrier" => ("p_opening_barrier", PetSkillIconCategory::DefenseCounter, PetSkillIconTrigger::Passive),
        "p_thorns" => ("p_thorns", PetSkillIconCategory::DefenseCounter, PetSkillIconTrigger::Passive),
        "p_riposte" => ("p_riposte", PetSkillIconCategory::DefenseCounter, PetSkillIconTrigger::Passive),
        "p_swift" => ("p_swift", PetSkillIconCategory::SpeedSupport, PetSkillIconTrigger::Passive),
        "p_agile_evade" => ("p_agile_evade", PetSkillIconCategory::SpeedSupport, PetSkillIconTrigger::Passive),
        "p_stealth" => ("p_stealth", PetSkillIconCategory::SpeedSupport, PetSkillIconTrigger::Passive),
        "p_perception" => ("p_perception", PetSkillIconCategory::SpeedSupport, PetSkillIconTrigger::Passive),
        "p_swift_feed" => ("p_swift_feed", PetSkillIconCategory::SpeedSupport, PetSkillIconTrigger::OnMedicine),
        "p_clear_mind" => ("p_clear_mind", PetSkillIconCategory::SpeedSupport, PetSkillIconTrigger::Passive),
        "p_judgment" => ("p_judgment", PetSkillIconCategory::TacticalControl, PetSkillIconTrigger::Passive),
        "p_exorcism" => ("p_exorcism", PetSkillIconCategory::TacticalControl, PetSkillIconTrigger::Passive),
        "p_mana_drain" => ("p_mana_drain", PetSkillIconCategory::TacticalControl, PetSkillIconTrigger::Passive),
        "p_venom" => ("p_venom", PetSkillIconCategory::TacticalControl, PetSkillIconTrigger::Passive),
        "p_daze" => ("p_daze", PetSkillIconCategory::TacticalControl, PetSkillIconTrigger::Passive),
        _ => return None,
    };
    let canonical_id = ALL_PET_SKILL_ICON_IDS
        .iter()
        .copied()
        .find(|id| *id == skill_id)
        .unwrap_or(canonical_family);
    Some(PetSkillVisualMeta {
        id: canonical_id,
        family_id: canonical_family,
        tier,
        category,
        trigger,
    })
}

fn special_skill_meta(id: &str) -> Option<PetSkillVisualMeta> {
    let (cid, cat, trig) = match id {
        "sp_gale_purify" => ("sp_gale_purify", PetSkillIconCategory::SpecialInnate, PetSkillIconTrigger::Active),
        "sp_bastion_oath" => ("sp_bastion_oath", PetSkillIconCategory::SpecialInnate, PetSkillIconTrigger::Active),
        "sp_ninefold_flare" => ("sp_ninefold_flare", PetSkillIconCategory::SpecialInnate, PetSkillIconTrigger::Active),
        "sp_dragon_rend" => ("sp_dragon_rend", PetSkillIconCategory::SpecialInnate, PetSkillIconTrigger::Active),
        "sp_jade_aegis" => ("sp_jade_aegis", PetSkillIconCategory::SpecialInnate, PetSkillIconTrigger::Active),
        "sp_blade_tempest" => ("sp_blade_tempest", PetSkillIconCategory::SpecialRare, PetSkillIconTrigger::Active),
        "sp_karma_duality" => ("sp_karma_duality", PetSkillIconCategory::SpecialRare, PetSkillIconTrigger::Active),
        "sp_soul_siphon_strike" => ("sp_soul_siphon_strike", PetSkillIconCategory::SpecialRare, PetSkillIconTrigger::Active),
        "sp_elixir_echo" => ("sp_elixir_echo", PetSkillIconCategory::SpecialRare, PetSkillIconTrigger::OnMedicine),
        "sp_nirvana_ember" => ("sp_nirvana_ember", PetSkillIconCategory::SpecialRare, PetSkillIconTrigger::OnDeath),
        _ => return None,
    };
    Some(PetSkillVisualMeta {
        id: cid,
        family_id: cid,
        tier: PetSkillIconTier::Special,
        category: cat,
        trigger: trig,
    })
}

/// Render any of the 86 Summoned Beast skill badges as an anti-aliased `size × size` RGBA image.
pub fn render_pet_skill_icon_rgba(skill_id: &str, size: u32) -> RgbaImage {
    let size = size.clamp(24, 256);
    let meta = pet_skill_visual_meta(skill_id).unwrap_or(PetSkillVisualMeta {
        id: "p_phys_crit_low",
        family_id: "p_phys_crit",
        tier: PetSkillIconTier::Low,
        category: PetSkillIconCategory::PhysOffense,
        trigger: PetSkillIconTrigger::Passive,
    });
    let pal = pet_badge_palette(meta.category, meta.tier);
    let is_high = meta.tier == PetSkillIconTier::High;
    let mut img = RgbaImage::new(size, size);
    let aa = (2.2 / size as f32).max(0.008);

    for py in 0..size {
        let ny = ((py as f32 + 0.5) / size as f32) * 2.0 - 1.0;
        for px in 0..size {
            let nx = ((px as f32 + 0.5) / size as f32) * 2.0 - 1.0;
            let r = (nx * nx + ny * ny).sqrt();
            let ang = ny.atan2(nx);

            // 1. Mineral-pigment Xuan-paper atmospheric backdrop + subtle sacred ring
            let mut col = paint_pet_badge_backdrop(nx, ny, r, ang, aa, meta.tier, &pal);

            // 2. Hand-crafted per-family SDF Guofeng emblem (slightly inset to respect sculpted frame)
            let mx = nx * 1.12;
            let my = ny * 1.12;
            let mr = r * 1.12;
            let motif_col = if meta.tier == PetSkillIconTier::Special {
                draw_pet_special_motif(meta.family_id, mx, my, mr, ang, aa * 1.12, &pal, col)
            } else {
                draw_pet_offense_motif(meta.family_id, is_high, mx, my, mr, ang, aa * 1.12, &pal, col)
                    .or_else(|| draw_pet_defense_motif(meta.family_id, is_high, mx, my, mr, ang, aa * 1.12, &pal, col))
                    .or_else(|| draw_pet_support_motif(meta.family_id, is_high, mx, my, mr, ang, aa * 1.12, &pal, col))
            };
            col = motif_col.unwrap_or_else(|| {
                let st = sd_star(mx, my, 6.0, 0.52, 0.16);
                paint_sdf_stroke(col, st, aa, pal.primary, pal.secondary, 0.028, pal.aura, 0.20, 0.72)
            });

            // 3. Natural lacquer sheen & soft vignette
            col = apply_pet_lacquer_finish(nx, ny, col);

            // 4. Sculpted 3-tier Guofeng plaque frame + top-right trigger micro-seal
            let (frame_col, alpha) =
                apply_pet_badge_frame(nx, ny, r, ang, aa, meta.tier, meta.trigger, col);

            // Filmic highlight rolloff so warm golds & luminous cores remain rich without clipping
            let mapped = Vec3::new(
                frame_col.x / (1.0 + frame_col.x * 0.28),
                frame_col.y / (1.0 + frame_col.y * 0.28),
                frame_col.z / (1.0 + frame_col.z * 0.28),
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
