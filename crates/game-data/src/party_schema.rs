//! Strongly-typed schema for the 5-member Party, Leader Trail Follow & Free Formation System.

use serde::{Deserialize, Serialize};

/// Five mutually balanced party effects selectable independently per hero slot (default: `Balanced`).
///
/// Strictly applies to characters only (`applies_to_pets = false`); summon pets never receive
/// positive or negative numeric stat/damage modifiers from party effects.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum PartyEffectKind {
    /// 均衡（默认）：无增益无减益（0% / 0%）
    #[default]
    Balanced,
    /// 输出：伤害结果 +15%，受到伤害结果 +15%
    Offense,
    /// 减伤：受到伤害结果 -15%，输出伤害结果 -15%（不影响治疗）
    DamageReduction,
    /// 速度：战斗速度 +12%，气血上限 -12%
    Speed,
    /// 血牛：气血上限 +12%，战斗速度 -12%
    Vitality,
}

impl PartyEffectKind {
    pub const ALL: [Self; 5] = [
        Self::Balanced,
        Self::Offense,
        Self::DamageReduction,
        Self::Speed,
        Self::Vitality,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Balanced => "balanced",
            Self::Offense => "offense",
            Self::DamageReduction => "damage_reduction",
            Self::Speed => "speed",
            Self::Vitality => "vitality",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Balanced => "均衡",
            Self::Offense => "输出",
            Self::DamageReduction => "减伤",
            Self::Speed => "速度",
            Self::Vitality => "血牛",
        }
    }

    pub const fn short_tag(self) -> &'static str {
        match self {
            Self::Balanced => "均",
            Self::Offense => "攻",
            Self::DamageReduction => "防",
            Self::Speed => "速",
            Self::Vitality => "血",
        }
    }
}

/// Discrete 2.5D battlefield coordinate on a side's `5 cols × 3 rows` free formation grid.
///
/// - `col`: `0..5` along the 45° diagonal lane (left wing -> center -> right wing)
/// - `row`: `0` (front) | `1` (mid) | `2` (rear)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct FormationPos {
    pub col: u8,
    pub row: u8,
}

impl Default for FormationPos {
    fn default() -> Self {
        Self { col: 2, row: 1 }
    }
}

impl FormationPos {
    pub const fn new(col: u8, row: u8) -> Self {
        Self { col, row }
    }

    /// Canonical default mid-row coordinate for hero slot `0..5` (or paired pet slot `5..10`).
    pub const fn default_for_slot(slot: u8) -> Self {
        Self {
            col: slot % 5,
            row: 1,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PartyEffectSpec {
    pub id: PartyEffectKind,
    pub name: String,
    pub short_tag: String,
    pub color_hex: String,
    /// Percentage delta applied to character outgoing damage (`+15` = ×1.15, `-15` = ×0.85).
    pub dmg_dealt_pct: i16,
    /// Percentage delta applied to character incoming damage (`+15` = ×1.15, `-15` = ×0.85).
    pub dmg_taken_pct: i16,
    /// Percentage delta applied to character combat speed (`+12` = ×1.12, `-12` = ×0.88).
    pub spd_pct: i16,
    /// Percentage delta applied to character max HP (`+12` = ×1.12, `-12` = ×0.88).
    pub hp_pct: i16,
    pub description: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct FormationPresetSpec {
    pub id: String,
    pub name: String,
    pub description: String,
    pub positions: Vec<FormationPos>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PartyFormationConfig {
    pub max_party_size: u8,
    pub grid_cols: u8,
    pub grid_rows: u8,
    pub trail_capacity: u16,
    pub follow_step_gap: u8,
    pub disconnect_grace_secs: u32,
    pub speed_jitter_pct: u8,
    pub row_spacing: f32,
    pub pet_forward_offset: f32,
    pub default_effect: PartyEffectKind,
    pub default_preset_id: String,
    pub allow_duplicate_effects: bool,
    pub applies_to_pets: bool,
    pub effects: Vec<PartyEffectSpec>,
    pub presets: Vec<FormationPresetSpec>,
}
