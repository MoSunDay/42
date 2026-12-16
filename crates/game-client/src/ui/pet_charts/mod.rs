//! Pure-functional Guofeng Summoned Beast (召唤兽) Interactive Data Visualization Charts:
//! - 6-axis Bagua Jade Combat Radar (`radar.rs`): HP / PATK / MATK / PDEF / MDEF / SPD + dual-pet overlay
//! - 3-Factor Tiangan Rating Breakdown Bar, Aptitude Range Meter & Hero-Pet Speed Tuning Gauge (`gauges.rs`)
//! - Fusion 65/35 Lineage & Aptitude Distribution Chart, Skill Pool Matrix & Medicine Resistance Curve (`fusion_and_med.rs`)

pub mod fusion_and_med;
pub mod gauges;
pub mod radar;

pub use fusion_and_med::{
    paint_fusion_odds_chart, paint_fusion_skill_pool_grid, paint_medicine_resistance_chart,
    FusionOddsSpec, FusionSkillChip,
};
pub use gauges::{
    paint_aptitude_range_meter, paint_rating_breakdown_gauge, paint_speed_tuning_gauge,
    RatingGaugeSpec,
};
pub use radar::{paint_pet_six_axis_radar, PetRadarSeries, SIX_STAT_LABELS};

use game_data::{PetArchetypeSpec, PetRole, BaseStatConstants};
use shared_proto::CombatStats;

/// Canonical ceilings for normalizing 6 combat stats `[HP, PATK, MATK, PDEF, MDEF, SPD]` onto `[0, 1]`.
pub const PET_STAT_CEILINGS: [f32; 6] = [5200.0, 1300.0, 1300.0, 1050.0, 1050.0, 860.0];

/// Extract raw 6-axis array `[HP, PATK, MATK, PDEF, MDEF, SPD]` from `CombatStats`.
#[inline]
pub fn pet_six_stats_raw(s: &CombatStats) -> [u32; 6] {
    [s.hp, s.patk, s.matk, s.pdef, s.mdef, s.spd]
}

/// Normalize 6 combat stats into `[0.12, 1.0]` for harmonious Bagua radar proportions.
#[inline]
pub fn normalize_pet_six_stats(raw: [u32; 6]) -> [f32; 6] {
    let mut out = [0.12; 6];
    for i in 0..6 {
        out[i] = (raw[i] as f32 / PET_STAT_CEILINGS[i]).clamp(0.12, 1.0);
    }
    out
}

/// Idealized Bing/Yi role benchmark polygon for visual context overlay in single-pet radar mode.
pub fn role_benchmark_normalized(role: PetRole) -> [f32; 6] {
    match role {
        PetRole::PhysicalBurst => [0.58, 0.86, 0.28, 0.56, 0.50, 0.72],
        PetRole::MagicFinisher => [0.54, 0.28, 0.88, 0.50, 0.66, 0.62],
        PetRole::SpeedSupport => [0.68, 0.42, 0.42, 0.62, 0.64, 0.90],
        PetRole::TurtleTank => [0.92, 0.36, 0.36, 0.88, 0.84, 0.22],
        PetRole::ShieldGuard => [0.80, 0.52, 0.52, 0.82, 0.78, 0.58],
    }
}

/// Synthesize mid-grade reference stats `[HP, PATK, MATK, PDEF, MDEF, SPD]` for a Codex archetype.
pub fn archetype_reference_stats(arch: &PetArchetypeSpec, sc: &BaseStatConstants) -> [u32; 6] {
    let apt = 100.0_f32;
    let m = &arch.role_multipliers;
    [
        (apt * sc.hp_per_aptitude * m.hp).round() as u32,
        (apt * sc.patk_per_aptitude * m.patk).round() as u32,
        (apt * sc.matk_per_aptitude * m.matk).round() as u32,
        (apt * sc.pdef_per_aptitude * m.pdef).round() as u32,
        (apt * sc.mdef_per_aptitude * m.mdef).round() as u32,
        (apt * sc.spd_per_aptitude * m.spd).round() as u32,
    ]
}

/// Pure helper returning a natural speed-tuning tactical verdict label and accent color.
pub fn speed_tuning_verdict(spd_diff: i32) -> (&'static str, egui::Color32) {
    if spd_diff >= 80 {
        ("极速先手", egui::Color32::from_rgb(104, 214, 255))
    } else if spd_diff >= 15 {
        ("黄金配速", egui::Color32::from_rgb(78, 224, 178))
    } else if spd_diff > -15 {
        ("乱敏警戒", egui::Color32::from_rgb(246, 172, 74))
    } else if spd_diff <= -80 {
        ("龟速守尸", egui::Color32::from_rgb(196, 152, 246))
    } else {
        ("稳健中速", egui::Color32::from_rgb(198, 206, 218))
    }
}

/// Context-safe tabular numeric `FontId` (uses bound Guofeng `numeric` font or monospace fallback).
#[inline]
pub fn font_numeric_in(ctx: &egui::Context, size: f32) -> egui::FontId {
    if crate::ui::typography::has_guofeng_fonts(ctx) {
        crate::ui::typography::font_numeric(size)
    } else {
        egui::FontId::monospace(size)
    }
}
