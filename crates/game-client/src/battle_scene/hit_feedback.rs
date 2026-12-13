//! Pure Volume-Preserving Squash & Stretch Springs (`UnitSquashMap`) and
//! Vector-Weighted Tiered Hit Reaction Resolver (`Dodge / Guard / Light / Medium / HeavyCrit`).

use std::collections::HashMap;

use game_data::SkillKind;
use shared_proto::{BattleSide, UnitRef};

use crate::battle_camera::{CameraMotionPreset, UnitHitFlash};

use super::ActiveCastVisualContext;

/// Pure element classifier for damage floating text styling (`combat_floats.js` `MAGIC_THEMES`).
pub fn resolve_damage_element_theme(
    cast_ctx: Option<&ActiveCastVisualContext>,
    is_crit: bool,
    is_magic_combo: bool,
) -> &'static str {
    if is_crit {
        return "gold";
    }
    if is_magic_combo {
        return "thunder";
    }
    let Some(ctx) = cast_ctx else {
        return "phys";
    };
    if ctx.skill_kind == SkillKind::PhysicalAttack {
        return "phys";
    }
    let id = ctx.id.as_str();
    let vfx = ctx.vfx_asset_id.as_str();
    if id.contains("fire") || id.contains("flame") || id.contains("chiyang")
        || id.contains("flare") || id.contains("ember") || id.contains("lihuo")
        || vfx.contains("fire") || vfx.contains("flame")
    {
        "fire"
    } else if id.contains("frost") || id.contains("ice") || id.contains("shuang") || vfx.contains("ice") {
        "frost"
    } else if id.contains("seal") || id.contains("soul") || id.contains("shigu") || id.contains("mishen") || vfx.contains("seal") {
        "seal"
    } else if id.contains("lotus_wrath") || id.contains("water") || id.contains("rain") || vfx.contains("lotus") {
        "water"
    } else if id.contains("thunder") || id.contains("lightning") || id.contains("mana_drain")
        || id.contains("shield_breaker") || vfx.contains("lightning") || vfx.contains("thunder")
    {
        "thunder"
    } else if ctx.skill_kind == SkillKind::MagicAttack || ctx.is_artifact {
        "magic"
    } else {
        "phys"
    }
}

const SQUASH_SUBSTEP_SEC: f32 = 0.004;

/// Five visually distinct combat hit-reaction tiers separated by knockback distance/arc,
/// squash-stretch deformation, two-stage hit-flash intensity, and layered animation clips.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitFeedbackTier {
    /// Zero-damage evasive sidestep (`dodge`, lateral offset, stretch `[0.88, 1.14, 0.98]`, no hit-flash).
    Dodge,
    /// Guarded brace (`guard_hit`, steady `0.18u` slide, firm squash, crisp cyan/white spark flash).
    Guard,
    /// Light graze (`hit_light`, `dmg_ratio < 8%`, `0.16u` recoil, light squash, 1-frame white flash).
    Light,
    /// Standard solid strike (`hit`, `8% <= dmg_ratio < 22%`, `0.32u` recoil, `[1.24, 0.78, 1.12]` squash).
    Medium,
    /// Heavy skill or Crit (`hit_heavy`, `is_crit || dmg_ratio >= 22%`, `0.55u` + `0.22u` hop, heavy squash & 2-frame gold/white flash).
    HeavyCrit,
}

/// Complete physical & visual hit-reaction plan resolved from attacker/victim kinematics & damage ratio.
#[derive(Debug, Clone, Copy)]
pub struct HitReactionPlan {
    pub tier: HitFeedbackTier,
    pub clip_name: &'static str,
    pub recoil_offset: [f32; 3],
    pub duration_sec: f32,
    pub initial_scale_xyz: [f32; 3],
    pub squash_rebound_vel_y: f32,
    pub additive_intensity: f32,
    pub flash: Option<UnitHitFlash>,
}

/// Pure function resolving vector-weighted knockback, airborne hop, clip selection, squash-stretch,
/// and two-stage silhouette flash across all 5 hit scenarios.
#[allow(clippy::too_many_arguments)]
pub fn resolve_hit_reaction(
    attacker_pos: [f32; 3],
    target_pos: [f32; 3],
    target_side: BattleSide,
    amount: u32,
    shield_absorbed: u32,
    target_max_hp: u32,
    is_crit: bool,
    is_defending: bool,
    is_magic_combo: bool,
) -> HitReactionPlan {
    // True attacker -> target XZ knockback vector (clean fallback if self-DoT or coincident)
    let dx = target_pos[0] - attacker_pos[0];
    let dz = target_pos[2] - attacker_pos[2];
    let dist = (dx * dx + dz * dz).sqrt();
    let (dir_x, dir_z) = if dist > 0.05 {
        (dx / dist, dz / dist)
    } else {
        match target_side {
            BattleSide::TeamA => (0.789, 0.614),
            BattleSide::TeamB => (-0.789, -0.614),
        }
    };

    // 1. Dodge (0 damage & 0 shield absorbed): nimble lateral sidestep + vertical stretch, zero flash
    if amount == 0 && shield_absorbed == 0 {
        // Perpendicular lateral sidestep to incoming strike axis
        let side_x = -dir_z;
        let side_z = dir_x;
        return HitReactionPlan {
            tier: HitFeedbackTier::Dodge,
            clip_name: "dodge",
            recoil_offset: [side_x * 0.24, 0.06, side_z * 0.24],
            duration_sec: 0.44,
            initial_scale_xyz: [0.88, 1.14, 0.98],
            squash_rebound_vel_y: -0.9,
            additive_intensity: 0.0,
            flash: None,
        };
    }

    // 2. Guarded hit: firm weapon brace slide `0.18u` along attack axis + sparks
    if is_defending {
        return HitReactionPlan {
            tier: HitFeedbackTier::Guard,
            clip_name: "guard_hit",
            recoil_offset: [dir_x * 0.18, 0.0, dir_z * 0.18],
            duration_sec: 0.36,
            initial_scale_xyz: [1.15, 0.86, 1.06],
            squash_rebound_vel_y: 1.4,
            additive_intensity: if is_crit { 1.20 } else { 0.85 },
            flash: Some(UnitHitFlash::guard_hit()),
        };
    }

    let dmg_ratio = (amount as f32) / (target_max_hp.max(1) as f32);

    // 3. Heavy / Critical strike: `0.55u` forceful vector knockback + `0.22u` micro-airborne hop!
    if is_crit || dmg_ratio >= 0.22 {
        let flash = if is_crit {
            UnitHitFlash::crit_hit()
        } else if is_magic_combo {
            UnitHitFlash::elemental([0.62, 0.46, 1.0], 0.18)
        } else {
            UnitHitFlash::normal_hit()
        };
        return HitReactionPlan {
            tier: HitFeedbackTier::HeavyCrit,
            clip_name: "hit_heavy",
            recoil_offset: [dir_x * 0.55, 0.22, dir_z * 0.55],
            duration_sec: 0.56,
            initial_scale_xyz: if is_crit {
                [1.30, 0.72, 1.16]
            } else {
                [1.26, 0.76, 1.14]
            },
            squash_rebound_vel_y: if is_crit { 3.2 } else { 2.5 },
            additive_intensity: if is_crit { 1.35 } else { 1.10 },
            flash: Some(flash),
        };
    }

    // 4. Medium hit (`8% <= dmg_ratio < 22%` or magic combo / shield hit): `0.32u` recoil + standard squash
    if dmg_ratio >= 0.08 || is_magic_combo || shield_absorbed > 0 {
        let flash = if is_magic_combo {
            UnitHitFlash::elemental([0.62, 0.46, 1.0], 0.16)
        } else {
            UnitHitFlash::normal_hit()
        };
        return HitReactionPlan {
            tier: HitFeedbackTier::Medium,
            clip_name: "hit",
            recoil_offset: [dir_x * 0.32, 0.04, dir_z * 0.32],
            duration_sec: 0.44,
            initial_scale_xyz: [1.24, 0.78, 1.12],
            squash_rebound_vel_y: 2.1,
            additive_intensity: 0.85,
            flash: Some(flash),
        };
    }

    // 5. Light graze (`dmg_ratio < 8%`): snappy `0.16u` recoil + quick `hit_light` recovery + 1-frame flash
    HitReactionPlan {
        tier: HitFeedbackTier::Light,
        clip_name: "hit_light",
        recoil_offset: [dir_x * 0.16, 0.0, dir_z * 0.16],
        duration_sec: 0.32,
        initial_scale_xyz: [1.12, 0.89, 1.06],
        squash_rebound_vel_y: 1.2,
        additive_intensity: 0.50,
        flash: Some(UnitHitFlash::light_hit()),
    }
}

/// Second-order underdamped volume-preserving 3D squash-and-stretch spring for one battle unit.
#[derive(Debug, Clone, Copy)]
pub struct UnitSquashSpring {
    pub scale_xyz: [f32; 3],
    pub vel_xyz: [f32; 3],
    stiffness: f32,
    damping: f32,
    /// Optional elastic summon entrance timeline `(elapsed_sec, duration_sec, amp)` sweeping `0.15 -> 1.08 -> 1.0`.
    summon_entrance: Option<(f32, f32, f32)>,
}

impl Default for UnitSquashSpring {
    fn default() -> Self {
        // Underdamped elastic rebound (overshoots slightly then settles cleanly in ~0.35s)
        Self {
            scale_xyz: [1.0, 1.0, 1.0],
            vel_xyz: [0.0, 0.0, 0.0],
            stiffness: 290.0,
            damping: 18.5,
            summon_entrance: None,
        }
    }
}

impl UnitSquashSpring {
    pub fn apply_summon_pop_in(&mut self, amp_scale: f32) {
        let start = 1.0 - 0.85 * amp_scale; // 0.15 in Standard, 0.66 in Reduced
        self.scale_xyz = [start, start, start];
        self.vel_xyz = [0.0, 0.0, 0.0];
        self.summon_entrance = Some((0.0, 0.44, amp_scale));
    }

    pub fn apply_impulse(&mut self, target_xyz: [f32; 3], rebound_vel_y: f32, amp_scale: f32) {
        self.summon_entrance = None;
        for i in 0..3 {
            let delta = (target_xyz[i] - 1.0) * amp_scale;
            self.scale_xyz[i] = (1.0 + delta).clamp(0.68, 1.36);
        }
        let lat_vel = -rebound_vel_y * 0.45 * amp_scale;
        self.vel_xyz = [lat_vel, rebound_vel_y * amp_scale, lat_vel * 0.85];
    }

    pub fn tick(&mut self, dt_sec: f32) -> bool {
        if let Some((ref mut elapsed, dur, amp)) = self.summon_entrance {
            *elapsed += dt_sec.max(0.0);
            let u = (*elapsed / dur.max(0.05)).clamp(0.0, 1.0);
            let start = 1.0 - 0.85 * amp;
            let peak = 1.0 + 0.08 * amp;
            let dip = 1.0 - 0.03 * amp;
            let (sx, sy) = if u < 0.58 {
                let t = u / 0.58;
                let e = 1.0 - (1.0 - t).powi(3);
                let s = start + (peak - start) * e;
                let stretch = (t * std::f32::consts::PI).sin() * 0.05 * amp;
                (s * (1.0 - stretch * 0.6), s * (1.0 + stretch))
            } else if u < 0.82 {
                let t = (u - 0.58) / 0.24;
                let s = peak + (dip - peak) * t;
                let squash = (t * std::f32::consts::PI).sin() * 0.04 * amp;
                (s * (1.0 + squash), s * (1.0 - squash))
            } else {
                let t = (u - 0.82) / 0.18;
                let s = dip + (1.0 - dip) * t;
                (s, s)
            };
            self.scale_xyz = [sx, sy, sx];
            if u >= 1.0 {
                self.scale_xyz = [1.0, 1.0, 1.0];
                self.summon_entrance = None;
                return false;
            }
            return true;
        }
        let mut rem = dt_sec.clamp(0.0, 0.12);
        while rem > 1e-6 {
            let h = rem.min(SQUASH_SUBSTEP_SEC);
            rem -= h;
            for i in 0..3 {
                let err = self.scale_xyz[i] - 1.0;
                let acc = -self.stiffness * err - self.damping * self.vel_xyz[i];
                self.vel_xyz[i] = (self.vel_xyz[i] + acc * h).clamp(-8.0, 8.0);
                self.scale_xyz[i] = (self.scale_xyz[i] + self.vel_xyz[i] * h).clamp(0.68, 1.36);
            }
        }
        let settled = (0..3).all(|i| (self.scale_xyz[i] - 1.0).abs() < 1e-3 && self.vel_xyz[i].abs() < 1e-2);
        if settled {
            self.scale_xyz = [1.0, 1.0, 1.0];
            self.vel_xyz = [0.0, 0.0, 0.0];
        }
        !settled
    }

    /// Volume product `sx * sy * sz` (preserved near `1.0` across dash stretch & impact squash).
    pub fn volume_product(&self) -> f32 {
        self.scale_xyz[0] * self.scale_xyz[1] * self.scale_xyz[2]
    }
}

/// Per-unit squash-and-stretch spring registry integrated with `BattleClientState`.
#[derive(Debug, Clone, Default)]
pub struct UnitSquashMap {
    entries: HashMap<UnitRef, UnitSquashSpring>,
}

impl UnitSquashMap {
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn scale_for(&self, uref: UnitRef) -> [f32; 3] {
        self.entries
            .get(&uref)
            .map_or([1.0, 1.0, 1.0], |s| s.scale_xyz)
    }

    /// Trigger dash launch vertical stretch (`[0.86, 1.18, 0.98]`, volume ≈ 0.994).
    pub fn trigger_dash_stretch(&mut self, preset: CameraMotionPreset, uref: UnitRef) {
        self.trigger_custom(preset, uref, [0.86, 1.18, 0.98], -1.2);
    }

    /// Trigger elastic `0.15 -> 1.08 -> 1.0` summon entrance pop-in scale spring.
    pub fn trigger_summon_pop_in(&mut self, preset: CameraMotionPreset, uref: UnitRef) {
        let amp = match preset {
            CameraMotionPreset::Standard => 1.0,
            CameraMotionPreset::Reduced => 0.40,
            CameraMotionPreset::Static => return,
        };
        self.entries
            .entry(uref)
            .or_default()
            .apply_summon_pop_in(amp);
    }

    /// Trigger custom volume-preserving squash/stretch impulse (respects `Reduced` / `Static`).
    pub fn trigger_custom(
        &mut self,
        preset: CameraMotionPreset,
        uref: UnitRef,
        target_xyz: [f32; 3],
        rebound_vel_y: f32,
    ) {
        let amp = match preset {
            CameraMotionPreset::Standard => 1.0,
            CameraMotionPreset::Reduced => 0.40,
            CameraMotionPreset::Static => return,
        };
        self.entries
            .entry(uref)
            .or_default()
            .apply_impulse(target_xyz, rebound_vel_y, amp);
    }

    pub fn tick_unit(&mut self, uref: UnitRef, dt_sec: f32) {
        if let Some(sp) = self.entries.get_mut(&uref) {
            if !sp.tick(dt_sec) {
                self.entries.remove(&uref);
            }
        }
    }
}
