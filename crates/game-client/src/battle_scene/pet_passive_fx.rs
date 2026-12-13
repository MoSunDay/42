//! Lightweight `350ms` Micro-VFX & Overhead Micro-Badge Resolver for all 22+ Visible Battle
//! Pet Passives (`汲血 / 棘返 / 回锋 / 潜袭 / 衔尾 / 叠刃 / 迭法 / 破煞 / 灵曜 / 凌锋 / 燃怨 /
//! 金莲续命 / 留魂 / 幽冥魂 / 吐纳 / 灵甲 / 守正 / 遁形 / 洞虚 / 断生 / 镇邪 / 蚀灵 / 瘴毒 / 震荡`).

use shared_proto::UnitRef;

use crate::vfx_choreo::{ParticleEmitParams, ParticleEmitterShape, VfxPhaseKind, VfxStageInstance};

use super::{BattleClientState, FloatingTextKind};

/// All 24 visible combat pet passive trigger keys with dedicated `350ms` micro-feedback.
pub const ALL_24_PET_PASSIVE_TRIGGERS: [&str; 24] = [
    "p_lifesteal",
    "p_thorns",
    "p_riposte",
    "p_ambush",
    "p_pursuit",
    "p_phys_combo",
    "p_magic_combo",
    "p_phys_crit",
    "p_magic_crit",
    "p_momentum",
    "p_vengeance",
    "p_revive_lotus",
    "p_last_stand",
    "p_undying_wraith",
    "p_regen",
    "p_opening_barrier",
    "p_fortitude",
    "p_stealth",
    "p_perception",
    "p_judgment",
    "p_exorcism",
    "p_mana_drain",
    "p_venom",
    "p_daze",
];

/// Visual archetype of a `350ms` passive trigger micro-effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PassiveFxPattern {
    RingFlash,
    HelixMotes,
    SpikedBurst,
    EyeSigil,
}

/// Pure descriptor of a pet passive trigger's `350ms` micro-VFX & overhead badge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PetPassiveFeedbackSpec {
    pub badge_text: &'static str,
    pub theme: &'static str,
    pub primary_color: [f32; 3],
    pub secondary_color: [f32; 3],
    pub pattern: PassiveFxPattern,
    pub duration_sec: f32,
}

const fn pspec(
    badge_text: &'static str,
    theme: &'static str,
    primary_color: [f32; 3],
    secondary_color: [f32; 3],
    pattern: PassiveFxPattern,
) -> PetPassiveFeedbackSpec {
    PetPassiveFeedbackSpec {
        badge_text,
        theme,
        primary_color,
        secondary_color,
        pattern,
        duration_sec: 0.35,
    }
}

/// Pure lookup returning lightweight `350ms` visual & badge feedback for any visible pet passive.
pub fn resolve_pet_passive_feedback(passive_key: &str) -> Option<PetPassiveFeedbackSpec> {
    use PassiveFxPattern::*;
    let base = passive_key
        .strip_suffix("_high")
        .or_else(|| passive_key.strip_suffix("_low"))
        .unwrap_or(passive_key);
    let spec = match base {
        "p_lifesteal" => pspec("✦ 汲血", "crimson", [0.96, 0.22, 0.34], [1.0, 0.68, 0.72], HelixMotes),
        "p_thorns" => pspec("✦ 棘返", "gold", [1.0, 0.76, 0.24], [0.98, 0.36, 0.22], SpikedBurst),
        "p_riposte" => pspec("✦ 回锋", "gold", [0.36, 0.88, 1.0], [1.0, 0.90, 0.44], SpikedBurst),
        "p_ambush" => pspec("✦ 潜袭", "seal", [0.44, 0.34, 0.96], [0.42, 0.92, 1.0], RingFlash),
        "p_pursuit" => pspec("✦ 衔尾追击", "gold", [1.0, 0.66, 0.22], [1.0, 0.94, 0.62], SpikedBurst),
        "p_phys_combo" => pspec("✦ 叠刃", "phys", [1.0, 0.84, 0.34], [1.0, 0.98, 0.82], SpikedBurst),
        "p_magic_combo" => pspec("✦ 迭法", "thunder", [0.58, 0.44, 1.0], [0.52, 0.94, 1.0], RingFlash),
        "p_phys_crit" => pspec("✦ 破煞", "gold", [1.0, 0.80, 0.24], [1.0, 0.42, 0.16], SpikedBurst),
        "p_magic_crit" => pspec("✦ 灵曜", "thunder", [0.68, 0.46, 1.0], [1.0, 0.90, 0.46], RingFlash),
        "p_momentum" => pspec("✦ 凌锋", "gold", [1.0, 0.82, 0.30], [0.46, 0.94, 1.0], RingFlash),
        "p_vengeance" => pspec("✦ 燃怨", "crimson", [1.0, 0.30, 0.18], [1.0, 0.78, 0.28], HelixMotes),
        "p_revive_lotus" => pspec("✦ 金莲续命", "gold", [1.0, 0.88, 0.30], [0.48, 0.98, 0.76], HelixMotes),
        "p_last_stand" => pspec("✦ 留魂", "gold", [0.98, 0.86, 0.38], [0.56, 0.96, 1.0], RingFlash),
        "p_undying_wraith" => pspec("✦ 幽冥魂", "seal", [0.58, 0.30, 1.0], [0.38, 0.90, 1.0], HelixMotes),
        "p_regen" => pspec("✦ 吐纳", "heal", [0.24, 0.94, 0.66], [0.84, 1.0, 0.90], HelixMotes),
        "p_opening_barrier" => pspec("✦ 灵甲", "frost", [0.28, 0.88, 0.84], [0.90, 1.0, 0.98], RingFlash),
        "p_fortitude" => pspec("✦ 守正", "frost", [0.38, 0.84, 1.0], [1.0, 0.96, 0.80], RingFlash),
        "p_stealth" => pspec("✦ 遁形", "frost", [0.30, 0.66, 1.0], [0.52, 0.88, 1.0], RingFlash),
        "p_perception" => pspec("✦ 洞虚破隐", "gold", [1.0, 0.86, 0.28], [0.48, 0.96, 1.0], EyeSigil),
        "p_judgment" => pspec("✦ 断生", "crimson", [0.96, 0.24, 0.36], [1.0, 0.82, 0.28], SpikedBurst),
        "p_exorcism" => pspec("✦ 镇邪驱魔", "gold", [1.0, 0.86, 0.30], [1.0, 0.98, 0.84], EyeSigil),
        "p_mana_drain" => pspec("✦ 蚀灵", "seal", [0.56, 0.34, 1.0], [0.36, 0.84, 1.0], HelixMotes),
        "p_venom" => pspec("✦ 瘴毒", "heal", [0.32, 0.88, 0.26], [0.64, 0.26, 0.90], HelixMotes),
        "p_daze" => pspec("✦ 震荡", "gold", [1.0, 0.86, 0.24], [1.0, 0.98, 0.80], SpikedBurst),
        "p_clear_mind" => pspec("✦ 澄明", "water", [0.36, 0.96, 0.90], [0.96, 1.0, 1.0], RingFlash),
        "sp_elixir_echo" => pspec("✦ 青囊济灵", "heal", [0.24, 0.96, 0.66], [1.0, 0.90, 0.42], HelixMotes),
        "sp_nirvana_ember" => pspec("✦ 烬火同归", "fire", [1.0, 0.38, 0.14], [1.0, 0.88, 0.32], SpikedBurst),
        _ => return None,
    };
    Some(spec)
}

impl BattleClientState {
    /// Emit a lightweight `350ms` passive trigger micro-VFX & compact overhead micro-badge.
    pub fn trigger_pet_passive_micro_fx(&mut self, unit: UnitRef, passive_key: &str) -> bool {
        let Some(spec) = resolve_pet_passive_feedback(passive_key) else {
            return false;
        };
        let (pos, _) = self.unit_world_pos(unit);
        let (asset_id, y_off) = match spec.pattern {
            PassiveFxPattern::RingFlash => ("__vfx_fx__:barrier:ring", 0.56),
            PassiveFxPattern::HelixMotes => ("__vfx_fx__:burst:heal", 0.50),
            PassiveFxPattern::SpikedBurst => ("__vfx_fx__:burst:sparks", 0.58),
            PassiveFxPattern::EyeSigil => ("__vfx_fx__:circle:sword", 1.48),
        };
        self.choreographer.spawn_custom_stage(VfxStageInstance {
            phase: VfxPhaseKind::Impact,
            asset_id: asset_id.to_string(),
            start_pos: [pos[0], y_off, pos[2]],
            end_pos: [pos[0], y_off + 0.12, pos[2]],
            arc_height: 0.0,
            yaw_deg: 0.0,
            pitch_deg: 0.0,
            roll_deg: 0.0,
            scale_start: 0.62,
            scale_end: 1.08,
            primary_color: spec.primary_color,
            secondary_color: spec.secondary_color,
            intensity: 1.24,
            vfx_param: 0.35,
            delay_sec: 0.0,
            elapsed_sec: 0.0,
            duration_sec: spec.duration_sec,
            is_synthetic: true,
        });
        let shape = match spec.pattern {
            PassiveFxPattern::HelixMotes => ParticleEmitterShape::HelixRise {
                radius: 0.42,
                angular_vel: 6.0,
                rise_speed: 2.2,
            },
            _ => ParticleEmitterShape::RingBurst {
                radius: 0.22,
                speed_min: 1.4,
                speed_max: 2.8,
            },
        };
        self.particle_pool.emit(ParticleEmitParams {
            origin: [pos[0], 0.46, pos[2]],
            shape,
            count: 10,
            density: 1.0,
            color_start: spec.primary_color,
            color_end: spec.secondary_color,
            size: 0.062,
            lifetime_sec: spec.duration_sec,
            gravity: 0.0,
            bounce_restitution: 0.0,
            velocity_stretch: 0.05,
        });
        self.push_floating_text(
            [pos[0], 2.02, pos[2]],
            spec.badge_text.to_string(),
            FloatingTextKind::Status,
            0,
            0,
            spec.theme,
            0.86,
        );
        true
    }

    pub(super) fn unit_has_pet_skill_prefix(&self, uref: UnitRef, prefix: &str) -> bool {
        self.unit_snapshot(uref)
            .and_then(|u| u.pet_meta.as_ref())
            .is_some_and(|m| m.skills.iter().any(|s| s.starts_with(prefix)))
    }
}
