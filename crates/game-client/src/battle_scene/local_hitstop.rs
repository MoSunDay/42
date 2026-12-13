//! Per-unit Local Hitstop (`UnitHitstopMap`), victim 45Hz high-frequency impact vibration
//! (`±0.035u` along strike axis, zero drift on release), and 6-tier data-driven impact matrix.

use std::collections::HashMap;
use std::f32::consts::TAU;

use shared_proto::UnitRef;

use crate::battle_camera::CameraMotionPreset;

/// High-frequency victim shudder frequency during local hitstop (45Hz).
pub const HIT_VIBRATION_FREQ_HZ: f32 = 45.0;

/// Canonical peak victim shudder displacement along strike axis (0.035 world units).
pub const HIT_VIBRATION_BASE_AMP: f32 = 0.035;

/// Six commercial combat impact weight tiers driving local hitstop, shudder, shake & KO slow-mo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImpactTier {
    /// Basic melee attack / light graze (`24ms`).
    BasicAttack,
    /// Heavy single-target signature skill (`44ms`: 破空孤星 / 斩魂绝刃 / 赤阳业莲 / 破盾雷).
    HeavySingle,
    /// Escalating multi-hit combo strike (`28ms` -> `46ms` -> `82ms` finisher).
    ComboStrike { strike_index: u8 },
    /// Shield shatter break (`58ms`).
    ShieldBreak,
    /// Critical hit (`72ms` heavy local freeze + full-screen micro-shake).
    Crit,
    /// Lethal KO blow (`95ms` dramatic freeze + `180ms` slow-motion tail).
    KillFinisher,
}

/// Resolved data-driven physical impact parameters for one hit event.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImpactMatrixSpec {
    pub tier: ImpactTier,
    pub hitstop_sec: f32,
    pub victim_vibe_amp: f32,
    pub shake_amp: f32,
    pub shake_dur_sec: f32,
    pub shake_freq_hz: f32,
    /// Optional `(min_time_scale, duration_sec)` smooth slow-motion tail (KO finisher).
    pub time_dilation: Option<(f32, f32)>,
}

/// Pure classifier identifying heavy single-target skills that earn Tier 2 (`44ms`) weight.
pub fn is_heavy_single_skill(skill_id: Option<&str>) -> bool {
    let Some(id) = skill_id else {
        return false;
    };
    matches!(
        id,
        "tianjian_pierce_star"
            | "tianjian_cangfeng_strike"
            | "tianjian_antiheal_blade"
            | "xuanlei_chiyang_lotus"
            | "xuanlei_shield_breaker"
            | "art_pojun_sword"
            | "art_zixiao_bell"
            | "art_kunlun_mirror"
    ) || id.contains("dragon_rend")
        || id.contains("soul_cleave")
        || id.contains("meteor")
        || id.contains("pierce")
        || id.contains("heavy")
}

/// Pure 6-tier data-driven impact weight resolver.
///
/// Precedence ensures escalating multi-hit finishers (`82ms`) & KO finishers (`95ms`)
/// always deliver unmistakable "light -> heavy -> burst" rhythmic contrast.
pub fn classify_impact_tier(
    skill_id: Option<&str>,
    strike_index: u8,
    is_multi_hit: bool,
    is_crit: bool,
    shield_broken: bool,
    is_ko: bool,
) -> ImpactMatrixSpec {
    if is_ko {
        return ImpactMatrixSpec {
            tier: ImpactTier::KillFinisher,
            hitstop_sec: 0.095,
            victim_vibe_amp: 0.040,
            shake_amp: 0.145,
            shake_dur_sec: 0.28,
            shake_freq_hz: 26.0,
            time_dilation: Some((0.25, 0.180)),
        };
    }
    if is_multi_hit && strike_index >= 2 {
        return ImpactMatrixSpec {
            tier: ImpactTier::ComboStrike { strike_index },
            hitstop_sec: 0.082,
            victim_vibe_amp: 0.038,
            shake_amp: 0.122,
            shake_dur_sec: 0.24,
            shake_freq_hz: 28.0,
            time_dilation: None,
        };
    }
    if is_crit {
        return ImpactMatrixSpec {
            tier: ImpactTier::Crit,
            hitstop_sec: 0.072,
            victim_vibe_amp: HIT_VIBRATION_BASE_AMP,
            shake_amp: 0.118,
            shake_dur_sec: 0.24,
            shake_freq_hz: 28.0,
            time_dilation: None,
        };
    }
    if shield_broken {
        return ImpactMatrixSpec {
            tier: ImpactTier::ShieldBreak,
            hitstop_sec: 0.058,
            victim_vibe_amp: HIT_VIBRATION_BASE_AMP,
            shake_amp: 0.100,
            shake_dur_sec: 0.22,
            shake_freq_hz: 26.0,
            time_dilation: None,
        };
    }
    if is_multi_hit {
        let (hs, amp, shake) = match strike_index {
            0 => (0.028, 0.024, 0.048),
            _ => (0.046, 0.032, 0.076),
        };
        return ImpactMatrixSpec {
            tier: ImpactTier::ComboStrike { strike_index },
            hitstop_sec: hs,
            victim_vibe_amp: amp,
            shake_amp: shake,
            shake_dur_sec: 0.16,
            shake_freq_hz: 24.0,
            time_dilation: None,
        };
    }
    if is_heavy_single_skill(skill_id) {
        return ImpactMatrixSpec {
            tier: ImpactTier::HeavySingle,
            hitstop_sec: 0.044,
            victim_vibe_amp: 0.030,
            shake_amp: 0.070,
            shake_dur_sec: 0.17,
            shake_freq_hz: 24.0,
            time_dilation: None,
        };
    }
    ImpactMatrixSpec {
        tier: ImpactTier::BasicAttack,
        hitstop_sec: 0.024,
        victim_vibe_amp: 0.022,
        shake_amp: 0.042,
        shake_dur_sec: 0.13,
        shake_freq_hz: 22.0,
        time_dilation: None,
    }
}

/// Active per-unit local hitstop & high-frequency victim vibration state.
#[derive(Debug, Clone, Copy)]
pub struct UnitHitstopEntry {
    pub remaining_sec: f32,
    pub duration_sec: f32,
    pub elapsed_sec: f32,
    pub vibe_axis_xz: [f32; 2],
    pub vibe_amp: f32,
}

impl UnitHitstopEntry {
    /// Current 45Hz high-frequency micro-vibration displacement along the strike axis.
    /// Snaps cleanly to `[0, 0, 0]` once expired so unit coordinates have zero residual drift.
    pub fn vibration_offset(&self) -> [f32; 3] {
        if self.vibe_amp <= 1e-5 || self.remaining_sec <= 0.0 {
            return [0.0, 0.0, 0.0];
        }
        let wave = (self.elapsed_sec * HIT_VIBRATION_FREQ_HZ * TAU).sin();
        let u = (self.elapsed_sec / self.duration_sec.max(0.005)).clamp(0.0, 1.0);
        let env = 1.0 - u * 0.30;
        let disp = wave * self.vibe_amp * env;
        [self.vibe_axis_xz[0] * disp, 0.0, self.vibe_axis_xz[1] * disp]
    }
}

/// Per-unit local hitstop registry isolating contact freeze to attacker + victim only.
#[derive(Debug, Clone, Default)]
pub struct UnitHitstopMap {
    entries: HashMap<UnitRef, UnitHitstopEntry>,
}

impl UnitHitstopMap {
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn active_count(&self) -> usize {
        self.entries.len()
    }

    pub fn is_frozen(&self, uref: UnitRef) -> bool {
        self.entries
            .get(&uref)
            .is_some_and(|e| e.remaining_sec > 0.0)
    }

    pub fn remaining_for(&self, uref: UnitRef) -> f32 {
        self.entries
            .get(&uref)
            .map_or(0.0, |e| e.remaining_sec.max(0.0))
    }

    pub fn max_remaining_sec(&self) -> f32 {
        self.entries
            .values()
            .map(|e| e.remaining_sec)
            .fold(0.0f32, f32::max)
    }

    pub fn vibration_offset(&self, uref: UnitRef) -> [f32; 3] {
        self.entries
            .get(&uref)
            .map_or([0.0; 3], UnitHitstopEntry::vibration_offset)
    }

    /// Effective animation delta for `uref`: strictly `0.0` while frozen in local hitstop,
    /// full `base_dt` for all uninvolved battlefield units!
    pub fn unit_dt(&self, uref: UnitRef, base_dt: f32) -> f32 {
        let dt = base_dt.max(0.0);
        match self.entries.get(&uref) {
            Some(e) if e.remaining_sec > 0.0 => 0.0,
            _ => dt,
        }
    }

    /// Apply local hitstop to `attacker` (pose freeze at blade peak, no shudder) and `victim`
    /// (pose freeze + 45Hz high-frequency shudder along `strike_axis_xz`).
    /// Honors `CameraMotionPreset`: `Reduced` scales duration to 40% & disables vibration;
    /// `Static` zeroes hitstop completely.
    pub fn trigger_pair(
        &mut self,
        preset: CameraMotionPreset,
        attacker: Option<UnitRef>,
        victim: UnitRef,
        strike_axis_xz: [f32; 2],
        duration_sec: f32,
        victim_vibe_amp: f32,
    ) {
        let (eff_dur, eff_vibe) = match preset {
            CameraMotionPreset::Standard => (
                duration_sec.clamp(0.016, 0.110),
                victim_vibe_amp.clamp(0.0, 0.050),
            ),
            CameraMotionPreset::Reduced => ((duration_sec * 0.40).clamp(0.0, 0.045), 0.0),
            CameraMotionPreset::Static => return,
        };
        if eff_dur <= 1e-4 {
            return;
        }
        let len = (strike_axis_xz[0] * strike_axis_xz[0] + strike_axis_xz[1] * strike_axis_xz[1])
            .sqrt();
        let axis = if len > 1e-4 {
            [strike_axis_xz[0] / len, strike_axis_xz[1] / len]
        } else {
            [std::f32::consts::FRAC_1_SQRT_2; 2]
        };

        self.insert_or_extend(victim, eff_dur, axis, eff_vibe);
        if let Some(att) = attacker {
            if att != victim {
                self.insert_or_extend(att, eff_dur, axis, 0.0);
            }
        }
    }

    fn insert_or_extend(&mut self, uref: UnitRef, dur: f32, axis: [f32; 2], vibe_amp: f32) {
        let replace = self
            .entries
            .get(&uref)
            .is_none_or(|cur| dur >= cur.remaining_sec * 0.85 || vibe_amp > cur.vibe_amp);
        if replace {
            self.entries.insert(
                uref,
                UnitHitstopEntry {
                    remaining_sec: dur,
                    duration_sec: dur,
                    elapsed_sec: 0.0,
                    vibe_axis_xz: axis,
                    vibe_amp,
                },
            );
        }
    }

    /// Advance all active local hitstop timers by real unscaled `dt_sec`, pruning expired units.
    pub fn tick(&mut self, dt_sec: f32) {
        let dt = dt_sec.max(0.0);
        for entry in self.entries.values_mut() {
            entry.elapsed_sec += dt;
            entry.remaining_sec -= dt;
        }
        self.entries.retain(|_, e| e.remaining_sec > 0.0);
    }
}
