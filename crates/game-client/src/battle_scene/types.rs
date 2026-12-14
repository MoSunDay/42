//! Pure value types, formation coordinates, badges & animation curves for `BattleClientState`.

use game_data::{ClassId, FormationPos, Grade, MedicineCategory, PartyEffectKind, PetRole, SkillKind};
use shared_proto::{BattleSide, StatusEffectView, UnitRef};

pub const DEFAULT_FORMATION_ROW_SPACING: f32 = 2.20;
pub const DEFAULT_PET_FORWARD_OFFSET: f32 = 1.05;

/// Compute 45° diagonal 2.5D/3D battlefield world coordinates and facing yaw for any
/// custom `5×3` hero `FormationPos` or its front-attached summon pet ("宠跟人走").
pub fn formation_world_pos(
    side: BattleSide,
    pos: FormationPos,
    is_pet: bool,
) -> ([f32; 3], f32) {
    game_core::resolve_formation_world_coords(
        side,
        pos,
        is_pet,
        DEFAULT_FORMATION_ROW_SPACING,
        DEFAULT_PET_FORWARD_OFFSET,
    )
}

/// Visual badge and procedural ground-aura color palette for non-balanced party effects.
/// Returns `None` for `Balanced` (no ring clutter on default neutral stance).
pub fn party_effect_visual(
    effect: PartyEffectKind,
) -> Option<(&'static str, &'static str, [f32; 3], [f32; 3])> {
    match effect {
        PartyEffectKind::Balanced => None,
        PartyEffectKind::Offense => {
            Some(("攻", "#ef4444", [0.96, 0.28, 0.24], [1.0, 0.72, 0.42]))
        }
        PartyEffectKind::DamageReduction => {
            Some(("防", "#38bdf8", [0.22, 0.74, 0.96], [0.76, 0.94, 1.0]))
        }
        PartyEffectKind::Speed => {
            Some(("速", "#a855f7", [0.68, 0.36, 0.98], [0.90, 0.76, 1.0]))
        }
        PartyEffectKind::Vitality => {
            Some(("血", "#22c55e", [0.18, 0.84, 0.44], [0.76, 1.0, 0.84]))
        }
    }
}

/// Compute classic 45° diagonal opposing 5v5 / 10v10 default formation coordinates.
///
/// - `slot 0..5`: Heroes arranged along the middle diagonal row (`row = 1`).
/// - `slot 5..10`: Active summon pets arranged strictly ahead of their owner ("宠跟人走").
/// - `TeamA` (ally side): bottom-right diagonal, facing north-west (`yaw = -135°`).
/// - `TeamB` (enemy side): top-left diagonal, facing south-east (`yaw = 45°`).
pub fn diagonal_formation_pos(uref: UnitRef) -> ([f32; 3], f32) {
    let is_pet = uref.slot >= 5;
    formation_world_pos(uref.side, FormationPos::default_for_slot(uref.slot), is_pet)
}

/// Visual icon badge metadata for active combat statuses (封印 / 护盾 / 灼烧 / 重伤 / 混乱 / 物免).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusIconBadge {
    pub key: String,
    pub short_label: String,
    pub remaining_turns: u8,
    pub is_negative: bool,
}

pub fn format_status_badge(st: &StatusEffectView) -> StatusIconBadge {
    let (short_label, is_negative) = match st.key.as_str() {
        "seal_magic" | "seal_magic_and_shred" => ("封法", true),
        "seal_both" => ("双封", true),
        "seal_artifact" => ("封器", true),
        "seal_medicine" => ("封药", true),
        "chaos" => ("混乱", true),
        "burn" => ("灼烧", true),
        "anti_heal" => ("重伤", true),
        "def_down_major" | "pdef_down" | "mdef_down" => ("破防", true),
        "spd_down" => ("减速", true),
        "rest" => ("休息", true),
        "shield" => ("护盾", false),
        "phys_immune" => ("物免", false),
        "magic_immune" => ("法免", false),
        "magic_dmg_reduce" => ("法减", false),
        "phys_dmg_reduce" => ("物减", false),
        "seal_immune" => ("抗封", false),
        "counter_stance" => ("防反", false),
        "delayed_strike" => ("蓄势", false),
        "spd_up" | "ally_spd_up" | "ally_all_spd_up" | "cleanse_and_spd_up" => ("提速", false),
        "matk_crit_up" => ("聚灵", false),
        "patk_up" | "matk_up" | "patk_pdef_up" | "matk_mdef_up" => ("增益", false),
        "dazed" => ("眩晕", true),
        "poison" => ("中毒", true),
        "bleed" => ("流血", true),
        "stealth" => ("隐身", false),
        "perception" => ("洞虚", false),
        "bastion_oath_guard" => ("誓守", false),
        "jade_aegis_reflect" => ("墨玉", false),
        "wraith_countdown" => ("幽冥", true),
        "taunt" => ("嘲讽", true),
        "lifesteal_chase_buff" => ("饮灵", false),
        other => (other, false),
    };
    StatusIconBadge {
        key: st.key.clone(),
        short_label: short_label.to_string(),
        remaining_turns: st.remaining_turns,
        is_negative,
    }
}

/// Interactive skill button displayed in the 「门派技能」 command panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillButtonView {
    pub skill_id: String,
    pub name: String,
    pub class_id: ClassId,
    pub kind: SkillKind,
    pub mp_cost: u32,
    pub max_targets: u8,
    pub base_max_targets: u8,
    pub hits: u8,
    pub power_pct: u16,
    pub speed_factor_pct: u16,
    pub ignore_def_pct: u16,
    pub rest_after_use: bool,
    pub status_effect: Option<String>,
    pub status_turns: u8,
    pub is_talent_unlocked: bool,
    pub talent_bonuses: Vec<String>,
    pub vfx_asset_id: String,
    pub description: String,
    pub target_hint: String,
    pub enabled: bool,
    pub disabled_reason: Option<String>,
    /// Machine-readable disable cause (`"dead" | "sealed" | "resting" | "no_mp"`).
    pub disabled_kind: Option<String>,
}


#[derive(Debug, Clone)]
pub struct ArtifactButtonView {
    pub slot_idx: u8,
    pub artifact_id: String,
    pub name: String,
    pub asset_id: String,
    pub grade: Grade,
    pub rage_cost: u16,
    pub charges: u16,
    pub max_charges: u16,
    pub is_pvp_cost: bool,
    pub enabled: bool,
    pub disabled_reason: Option<String>,
    /// Active PVP `-1` charge animation `(delta, remaining_sec)` triggered right after cast.
    pub charge_anim: Option<(i16, f32)>,
}

/// Active floating damage / crit / heal / status / shield-break / PVP charge-delta popup
/// driven by parabolic physics and graded typography metadata.
#[derive(Debug, Clone)]
pub struct FloatingCombatText {
    pub id: u64,
    pub world_pos: [f32; 3],
    pub velocity: [f32; 3],
    pub text: String,
    pub kind: FloatingTextKind,
    pub combo_index: u8,
    pub shield_absorbed: u32,
    pub element_theme: &'static str,
    pub elapsed_sec: f32,
    pub duration_sec: f32,
    /// Optional victim unit ref so damage float physics pause in sync with victim local hitstop.
    pub target_unit: Option<UnitRef>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FloatingTextKind {
    Damage,
    CritDamage,
    MagicCombo,
    ShieldBreak,
    Heal,
    Revive,
    Status,
    PvpChargeDelta,
    MedicineResistance,
}

/// MengHuan/ShenWu-style overhead callout bubble anchored above the acting unit during playback.
#[derive(Debug, Clone, PartialEq)]
pub struct ActiveCalloutBubble {
    pub seq_id: u64,
    pub actor: UnitRef,
    pub label: String,
    pub category: &'static str,
    pub elapsed_sec: f32,
    pub duration_sec: f32,
}

/// Non-blocking Guofeng ink-wash calligraphy Cut-in banner emitted on signature skills & artifacts.
#[derive(Debug, Clone, PartialEq)]
pub struct ActiveSkillCutin {
    pub seq_id: u64,
    pub title: String,
    pub actor_name: String,
    pub subtitle: String,
    pub school: String,
    pub icon_id: String,
    pub is_artifact: bool,
    pub hero_asset_id: String,
    pub grade: Option<String>,
    pub is_major: bool,
    pub elapsed_sec: f32,
    pub duration_sec: f32,
}

/// Real-time overhead warning badge showing same-turn medicine resistance state on a target unit.
pub fn medicine_resistance_badge(turn_medicines_taken: u8) -> Option<&'static str> {
    match turn_medicines_taken {
        0 | 1 => None,
        2 => Some("⚠ 下药抗性 -25%"),
        3 => Some("⚠ 药抗 -25% (下药 -50%)"),
        4 => Some("🔥 药抗 -50% (下药 -75%)"),
        5 => Some("🔥 药抗 -75% (下药免疫)"),
        _ => Some("🚫 药物免疫 (-100%)"),
    }
}

/// Effective resistance reduction % (`0 / 25 / 50 / 75 / 100`) if one MORE medicine is fed this turn.
pub fn next_medicine_reduction_pct(turn_medicines_taken: u8) -> u8 {
    match turn_medicines_taken.saturating_add(1) {
        1 | 2 => 0,
        3 => 25,
        4 => 50,
        5 => 75,
        _ => 100,
    }
}

/// Interactive button in the 4-category 「战斗药品（单场上限 10 次）」 command panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MedicineButtonView {
    pub medicine_id: String,
    pub name: String,
    pub category: MedicineCategory,
    pub grade: Grade,
    pub count: u32,
    pub next_resistance_pct: u8,
    pub enabled: bool,
    pub disabled_reason: Option<String>,
}

/// Interactive entry in the 「召唤兽出战（最多携带 20 只，单场限召 5 只）」 command dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PetSummonButtonView {
    pub loadout_slot: u8,
    pub pet_id: u64,
    pub archetype_id: String,
    pub name: String,
    pub role: PetRole,
    pub grade: Grade,
    pub aptitude: u16,
    pub hp: u32,
    pub patk: u32,
    pub matk: u32,
    pub spd: u32,
    pub skills: Vec<String>,
    pub burn_active: bool,
    pub is_active: bool,
    pub asset_id: String,
    pub enabled: bool,
    pub disabled_reason: Option<String>,
}

/// Active procedural `xianforge` VFX overlay playing on the 2.5D battlefield.
#[derive(Debug, Clone)]
pub struct ActiveBattleVfx {
    pub vfx_asset_id: String,
    pub world_pos: [f32; 3],
    pub elapsed_sec: f32,
    pub duration_sec: f32,
    pub scale: f32,
}

/// Motion curve governing how a transient `UnitAnimOverride` interpolates `world_offset`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnimMotionCurve {
    /// Legacy combined dash -> strike -> return curve.
    FullDashAndReturn,
    /// Phase-locked `Approach`: glides from origin `[0,0,0]` to `peak_offset` with ease-out (`dash`).
    ApproachGlide,
    /// Phase-locked `ImpactBeats`: holds at `peak_offset` with crisp forward strike lunge (`attack`).
    HoldStrikeLunge,
    /// Phase-locked `Recovery`: glides smoothly from `peak_offset` back to `[0,0,0]` (`walk`).
    ReturnGlide,
    /// Sharp knockback impulse decaying back to origin (`hit` / `dodge`).
    Recoil,
    /// Stationary or slight-step pose held in place (`cast` / `guard` / `dead` / `revive` / `use_item`).
    InPlace,
    /// PVE Retreat escape: sharp 180° turnaround followed by accelerating sprint off-formation.
    RetreatDash,
}

/// Transient per-unit dash/cast/hit animation pose driven by the `BattleActionDirector`.
#[derive(Debug, Clone)]
pub struct UnitAnimOverride {
    pub anim_name: String,
    pub world_offset: [f32; 3],
    pub peak_offset: [f32; 3],
    /// Dynamic yaw rotation offset (degrees) used for 180° turn-and-bound recovery (zero moonwalk!).
    pub yaw_offset_deg: f32,
    /// Parabolic vertical vault arc apex height (`> 0` during melee leap dash & agile return).
    pub jump_height: f32,
    pub elapsed_sec: f32,
    pub remaining_sec: f32,
    pub total_sec: f32,
    pub curve: AnimMotionCurve,
    /// Multi-strike combo lunge pulse count (`1` = single strike, `2/3` = rhythmic multi-slash).
    pub combo_hits: u8,
    /// When true, transitions `dash` (approach) -> `attack` (strike) -> `walk` (return glide).
    pub is_melee_dash: bool,
}

impl UnitAnimOverride {
    pub(super) fn new(anim_name: impl Into<String>, peak_offset: [f32; 3], duration_sec: f32, is_recoil: bool) -> Self {
        Self::with_combo(anim_name, peak_offset, duration_sec, is_recoil, 1)
    }

    pub(super) fn with_combo(
        anim_name: impl Into<String>,
        peak_offset: [f32; 3],
        duration_sec: f32,
        is_recoil: bool,
        combo_hits: u8,
    ) -> Self {
        let total = duration_sec.max(0.05);
        let name = anim_name.into();
        let dist_sq = peak_offset[0] * peak_offset[0] + peak_offset[2] * peak_offset[2];
        let is_melee_dash = !is_recoil && name == "attack" && dist_sq > 0.30;
        let curve = if is_recoil {
            AnimMotionCurve::Recoil
        } else if is_melee_dash {
            AnimMotionCurve::FullDashAndReturn
        } else {
            AnimMotionCurve::InPlace
        };
        Self {
            anim_name: name,
            world_offset: [0.0, 0.0, 0.0],
            peak_offset,
            yaw_offset_deg: 0.0,
            jump_height: 0.0,
            elapsed_sec: 0.0,
            remaining_sec: total,
            total_sec: total,
            curve,
            combo_hits: combo_hits.max(1),
            is_melee_dash,
        }
    }

    pub(super) fn phased(
        anim_name: impl Into<String>,
        peak_offset: [f32; 3],
        duration_sec: f32,
        curve: AnimMotionCurve,
    ) -> Self {
        let total = duration_sec.max(0.05);
        let xz_dist = (peak_offset[0] * peak_offset[0] + peak_offset[2] * peak_offset[2]).sqrt();
        let jump_height = match curve {
            AnimMotionCurve::ApproachGlide | AnimMotionCurve::ReturnGlide if xz_dist > 0.55 => {
                (xz_dist * 0.14).clamp(0.20, 0.38)
            }
            _ => 0.0,
        };
        let mut ov = Self {
            anim_name: anim_name.into(),
            world_offset: [0.0, 0.0, 0.0],
            peak_offset,
            yaw_offset_deg: 0.0,
            jump_height,
            elapsed_sec: 0.0,
            remaining_sec: total,
            total_sec: total,
            curve,
            combo_hits: 1,
            is_melee_dash: false,
        };
        ov.update_curve();
        ov
    }

    /// Resolve effective `(anim_name, anim_time_sec)` for active pose state.
    pub fn effective_anim_and_time(&self) -> (&str, f32) {
        if self.curve != AnimMotionCurve::FullDashAndReturn || !self.is_melee_dash {
            return (self.anim_name.as_str(), self.elapsed_sec);
        }
        let u = (self.elapsed_sec / self.total_sec.max(0.05)).clamp(0.0, 1.0);
        if u < 0.24 {
            ("dash", self.elapsed_sec)
        } else if u < 0.74 {
            ("attack", (self.elapsed_sec - self.total_sec * 0.24).max(0.0))
        } else {
            ("walk", (self.elapsed_sec - self.total_sec * 0.74).max(0.0))
        }
    }

    pub(super) fn update_curve(&mut self) {
        let u = (self.elapsed_sec / self.total_sec.max(0.05)).clamp(0.0, 1.0);
        self.yaw_offset_deg = 0.0;
        if self.curve == AnimMotionCurve::Recoil {
            let k_xz = ((1.0 - u) * (u * std::f32::consts::PI).sin().max(0.0) * 1.725).min(1.0);
            let k_y = 4.0 * u * (1.0 - u);
            self.world_offset = [
                self.peak_offset[0] * k_xz,
                self.peak_offset[1] * k_y,
                self.peak_offset[2] * k_xz,
            ];
            return;
        }
        if self.curve == AnimMotionCurve::ApproachGlide {
            // Anticipation dip (0..0.14) -> parabolic airborne vault (0.14..1.0) -> crisp landing!
            let (k_xz, y_arc) = if u < 0.14 && self.jump_height > 0.0 {
                let dip = -0.06 * ((u / 0.14) * std::f32::consts::PI).sin();
                (dip, 0.0)
            } else {
                let t = if self.jump_height > 0.0 {
                    ((u - 0.14) / 0.86).clamp(0.0, 1.0)
                } else {
                    u
                };
                let ease = 1.0 - (1.0 - t).powf(2.2);
                let hop = self.jump_height * 4.0 * t * (1.0 - t);
                (ease, hop)
            };
            self.world_offset = [
                self.peak_offset[0] * k_xz,
                self.peak_offset[1] * k_xz.max(0.0) + y_arc,
                self.peak_offset[2] * k_xz,
            ];
            return;
        }
        if self.curve == AnimMotionCurve::ReturnGlide {
            // Agile 180° turn (0..0.12) -> forward bound back to formation (0.12..0.86) -> 180° re-face enemy!
            let (k_xz, y_arc, yaw_off) = if u < 0.12 {
                let t = u / 0.12;
                let s = t * t * (3.0 - 2.0 * t);
                (1.0, 0.0, 180.0 * s)
            } else if u < 0.86 {
                let t = (u - 0.12) / 0.74;
                let s = t * t * (3.0 - 2.0 * t);
                let hop = self.jump_height * 0.72 * 4.0 * t * (1.0 - t);
                (1.0 - s, hop, 180.0)
            } else {
                let t = (u - 0.86) / 0.14;
                let s = t * t * (3.0 - 2.0 * t);
                (0.0, 0.0, 180.0 * (1.0 - s))
            };
            self.yaw_offset_deg = yaw_off;
            self.world_offset = [
                self.peak_offset[0] * k_xz,
                self.peak_offset[1] * k_xz + y_arc,
                self.peak_offset[2] * k_xz,
            ];
            return;
        }
        if self.curve == AnimMotionCurve::RetreatDash {
            let (k_xz, y_arc, yaw_off) = if u < 0.16 {
                let t = u / 0.16;
                let s = t * t * (3.0 - 2.0 * t);
                (0.0, 0.0, 180.0 * s)
            } else {
                let t = (u - 0.16) / 0.84;
                let accel = t.powf(1.45);
                let hop = 0.16 * (t * std::f32::consts::PI * 2.0).sin().abs();
                (accel, hop, 180.0)
            };
            self.yaw_offset_deg = yaw_off;
            self.world_offset = [
                self.peak_offset[0] * k_xz,
                self.peak_offset[1] * k_xz + y_arc,
                self.peak_offset[2] * k_xz,
            ];
            return;
        }
        let k = match self.curve {
            AnimMotionCurve::Recoil
            | AnimMotionCurve::ApproachGlide
            | AnimMotionCurve::ReturnGlide
            | AnimMotionCurve::RetreatDash => 0.0,
            AnimMotionCurve::HoldStrikeLunge => {
                // Hold at target position with crisp forward slash lunge peaking at u=0.35
                1.0 + 0.14 * (u * std::f32::consts::PI).sin().max(0.0)
            }
            AnimMotionCurve::InPlace => {
                if u < 0.25 {
                    let t = u / 0.25;
                    1.0 - (1.0 - t) * (1.0 - t)
                } else if u < 0.78 {
                    1.0
                } else {
                    let t = (u - 0.78) / 0.22;
                    1.0 - t * t
                }
            }
            AnimMotionCurve::FullDashAndReturn => {
                if u < 0.26 {
                    let t = u / 0.26;
                    1.0 - (1.0 - t) * (1.0 - t)
                } else if u < 0.72 {
                    if self.combo_hits > 1 {
                        let phase =
                            ((u - 0.26) / 0.46) * (self.combo_hits as f32) * std::f32::consts::PI;
                        0.92 + 0.14 * phase.sin().abs()
                    } else {
                        1.0
                    }
                } else {
                    let t = (u - 0.72) / 0.28;
                    1.0 - t * t
                }
            }
        };
        self.world_offset = [
            self.peak_offset[0] * k,
            self.peak_offset[1] * k,
            self.peak_offset[2] * k,
        ];
    }
}

/// Active cast visual context linking `SkillCast` / `ArtifactCast` to Director phase cues
/// (`Approach` Travel, `ImpactBeatTriggered` Impact + Wave-2 Magic Combo, and `Recovery` Afterglow).
#[derive(Debug, Clone)]
pub struct ActiveCastVisualContext {
    pub actor: UnitRef,
    pub caster_pos: [f32; 3],
    pub id: String,
    pub vfx_asset_id: String,
    pub is_artifact: bool,
    pub is_major_artifact: bool,
    pub skill_kind: game_data::SkillKind,
    pub main_sfx: String,
    pub tail_sfx: Option<String>,
    pub target_units: Vec<UnitRef>,
    pub travel_wave0_spawned: bool,
    pub afterglow_emitted: bool,
    pub major_art_impact_fired: bool,
}

/// Final post-battle summary screen shown once `BattleEnd` / `BattleFinished` completes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BattleSettlementView {
    pub battle_id: u64,
    pub winner: Option<BattleSide>,
    pub self_won: bool,
    pub total_turns: u16,
    pub total_damage_events: usize,
    pub total_heal_events: usize,
    pub total_artifacts_cast: usize,
    pub total_pvp_charges_consumed: usize,
    pub rewards_summary: Vec<String>,
}

/// Command bar tab selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandTab {
    Skills,
    Artifacts,
    Medicines,
    SummonPets,
    Capture,
    QuickActions,
}

