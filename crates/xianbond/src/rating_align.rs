//! Pure player-aligned TianGan rating calculator & fixed NPC paper-doll appearance builder.
//!
//! Guarantees every humanized NPC's concrete combat rating (`戊-` .. `甲+`) aligns directly with
//! the player's live equipment & spirit-beast loadout on the exact same TianGan scale.

use game_data::{ChallengeStar, EquipSlot, GameData, Grade, NpcFixedAppearanceSpec};
use serde::{Deserialize, Serialize};
use shared_proto::{CharSnapshot, EquippedAppearanceEntry, HeroAppearance, HeroGender};
use xiantier::{recommend_star_for_score, resolve_tier_spec, score_character_loadout};

/// Player-aligned concrete rating summary displayed on NPC cards, party roster, and PK duels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlignedNpcRating {
    pub star: ChallengeStar,
    pub grade: Grade,
    /// Concrete TianGan label aligned with player (e.g. `"戊-"` / `"戊"` / `"丁"` / `"丙"` / `"乙"` / `"甲"` / `"甲+"`).
    pub rating_label: String,
    pub pet_rating_label: String,
    pub gem_level: u8,
    pub burn_active: bool,
    pub composite_score: u32,
}

/// Align an NPC's concrete rating tier directly to a player's live `CharSnapshot`.
pub fn align_npc_rating_to_player(data: &GameData, char_snap: &CharSnapshot) -> AlignedNpcRating {
    let loadout = score_character_loadout(&char_snap.equipment, &char_snap.pets);
    let star = recommend_star_for_score(loadout);
    let grade = star.base_grade();
    let tier_spec = resolve_tier_spec(data, star).ok();
    let gem_level = tier_spec.map(|s| s.gem_level).unwrap_or(0);
    let burn_active = tier_spec.is_some_and(|s| s.equip_burn_active);

    let rating_label = concrete_tiangan_label(star).to_string();
    let pet_rating_label = match loadout.best_pet_grade {
        Some(pg) if pg > grade => format!("{}{}", pg.zh_name(), if loadout.has_burn_pet { "+" } else { "" }),
        _ => rating_label.clone(),
    };

    AlignedNpcRating {
        star,
        grade,
        rating_label,
        pet_rating_label,
        gem_level,
        burn_active,
        composite_score: loadout.composite_score,
    }
}

/// Canonical TianGan badge for a `ChallengeStar` (zero numeric levels!).
pub const fn concrete_tiangan_label(star: ChallengeStar) -> &'static str {
    match star {
        ChallengeStar::Star1WuMinus => "戊-",
        ChallengeStar::Star2Wu => "戊",
        ChallengeStar::Star3Ding => "丁",
        ChallengeStar::Star4Bing => "丙",
        ChallengeStar::Star5Yi => "乙",
        ChallengeStar::Star6Jia => "甲",
        ChallengeStar::Star7JiaPlus => "甲+",
    }
}

/// Pure converter turning declarative `NpcFixedAppearanceSpec` into runtime `HeroAppearance`.
pub fn npc_hero_appearance(spec: &NpcFixedAppearanceSpec) -> HeroAppearance {
    HeroAppearance {
        gender: HeroGender::from_str_flex(&spec.gender),
        hair_style: spec.hair_style.clone(),
        hair_color: spec.hair_color.clone(),
        skin_tone: spec.skin_tone.clone(),
        face_shape: spec.face_shape.clone(),
        eye_style: spec.eye_style.clone(),
        eye_color: spec.eye_color.clone(),
        brow_style: spec.brow_style.clone(),
        mouth_style: spec.mouth_style.clone(),
        face_width_pct: 100,
        chin_length_pct: 100,
        eye_scale_pct: 100,
        eye_spacing_pct: 100,
        brow_tilt_pct: 100,
        lip_hue_idx: spec.lip_hue_idx.min(4),
    }
}

/// Pure converter turning `NpcFixedAppearanceSpec` into fixed 6-slot `EquippedAppearanceEntry`
/// rendered with the player-aligned `grade` and `burn_active` aura.
pub fn npc_fixed_equipped_appearances(
    spec: &NpcFixedAppearanceSpec,
    grade: Grade,
    burn_active: bool,
) -> Vec<EquippedAppearanceEntry> {
    vec![
        EquippedAppearanceEntry {
            slot: EquipSlot::Weapon,
            appearance_id: spec.weapon_appearance_id.clone(),
            grade,
            burn_active,
        },
        EquippedAppearanceEntry {
            slot: EquipSlot::Armor,
            appearance_id: spec.armor_appearance_id.clone(),
            grade,
            burn_active,
        },
        EquippedAppearanceEntry {
            slot: EquipSlot::Helmet,
            appearance_id: spec.helmet_appearance_id.clone(),
            grade,
            burn_active,
        },
        EquippedAppearanceEntry {
            slot: EquipSlot::Belt,
            appearance_id: spec.belt_appearance_id.clone(),
            grade,
            burn_active,
        },
        EquippedAppearanceEntry {
            slot: EquipSlot::Boots,
            appearance_id: spec.boots_appearance_id.clone(),
            grade,
            burn_active,
        },
        EquippedAppearanceEntry {
            slot: EquipSlot::Necklace,
            appearance_id: spec.necklace_appearance_id.clone(),
            grade,
            burn_active,
        },
    ]
}
