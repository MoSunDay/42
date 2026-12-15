//! Strongly-typed schema for all humanized NPCs (`crates/game-data/data/npcs/*.toml`).
//!
//! Every NPC across all maps owns a fixed sect (`class_id`), fixed 3D humanoid paper-doll
//! appearance (`fixed_appearance`), fixed summon spirit beast (`fixed_pet`), personality,
//! dialogue pool, functional role, and random-event weights.

use serde::{Deserialize, Serialize};

use crate::schema::ClassId;

/// Personality archetype governing dialogue tone, PK eagerness, and invite nuance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NpcPersonality {
    Righteous,
    Playful,
    Scholarly,
    Martial,
    Warm,
    Aloof,
}

impl NpcPersonality {
    pub const fn zh_label(self) -> &'static str {
        match self {
            Self::Righteous => "刚正守道",
            Self::Playful => "灵动机敏",
            Self::Scholarly => "儒雅通玄",
            Self::Martial => "好武尚战",
            Self::Warm => "温润如玉",
            Self::Aloof => "清冷孤高",
        }
    }

    /// Subtle affinity acceptance bonus/offset in percentage points when invited to party.
    pub const fn invite_bias_pct(self) -> i16 {
        match self {
            Self::Warm => 8,
            Self::Righteous => 5,
            Self::Playful => 4,
            Self::Martial => 2,
            Self::Scholarly => 0,
            Self::Aloof => -5,
        }
    }
}

/// Optional legacy/functional service exposed alongside humanized social interaction.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NpcFunctionalRole {
    #[default]
    Companion,
    SectGuide,
    ForgeMaster,
    MarketMerchant,
    GuildEnvoy,
    PetRealmKeeper,
    Apothecary,
    Auctioneer,
    DailyGuide { activity_id: String },
}

/// Fixed 3D paper-doll humanoid appearance (gender, face/hair, and 6-slot equipment IDs).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NpcFixedAppearanceSpec {
    /// `"male"` or `"female"`.
    pub gender: String,
    pub hair_style: String,
    pub hair_color: String,
    pub skin_tone: String,
    pub face_shape: String,
    pub eye_style: String,
    pub eye_color: String,
    pub brow_style: String,
    pub mouth_style: String,
    #[serde(default)]
    pub lip_hue_idx: u8,
    /// Fixed 6-slot equipment appearance IDs from `equipment_appearances.toml`:
    /// `[weapon, armor, helmet, belt, boots, necklace]`.
    pub weapon_appearance_id: String,
    pub armor_appearance_id: String,
    pub helmet_appearance_id: String,
    pub belt_appearance_id: String,
    pub boots_appearance_id: String,
    pub necklace_appearance_id: String,
    /// Legacy static visual asset fallback (`npc_elder_taishang` / `npc_blacksmith` / `npc_merchant`).
    pub fallback_asset_id: String,
}

impl NpcFixedAppearanceSpec {
    pub fn six_slot_ids(&self) -> [(&'static str, &str); 6] {
        [
            ("weapon", self.weapon_appearance_id.as_str()),
            ("armor", self.armor_appearance_id.as_str()),
            ("helmet", self.helmet_appearance_id.as_str()),
            ("belt", self.belt_appearance_id.as_str()),
            ("boots", self.boots_appearance_id.as_str()),
            ("necklace", self.necklace_appearance_id.as_str()),
        ]
    }
}

/// Fixed signature summon spirit beast bound permanently to one NPC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NpcFixedPetSpec {
    /// Canonical pet archetype ID from `pets*.toml` (one of 32).
    pub archetype_id: String,
    /// Fixed personalized name for this NPC's summon beast.
    pub pet_name: String,
    /// Deterministic fixed seed for stable skill/aptitude build at any aligned tier.
    pub signature_seed: u64,
}

/// Relative weights for daily dialogue random events (sum must be > 0).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct NpcEventWeights {
    pub pk_duel: u16,
    pub dao_riddle: u16,
    pub gift_exchange: u16,
    pub secret_rumor: u16,
    pub quiet_chat: u16,
}

impl Default for NpcEventWeights {
    fn default() -> Self {
        Self {
            pk_duel: 30,
            dao_riddle: 22,
            gift_exchange: 18,
            secret_rumor: 15,
            quiet_chat: 15,
        }
    }
}

impl NpcEventWeights {
    pub const fn total(self) -> u32 {
        self.pk_duel as u32
            + self.dao_riddle as u32
            + self.gift_exchange as u32
            + self.secret_rumor as u32
            + self.quiet_chat as u32
    }
}

/// Complete declarative profile of one humanized NPC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NpcProfileSpec {
    pub id: String,
    pub name: String,
    pub title: String,
    pub map_id: String,
    pub pos_x: u16,
    pub pos_y: u16,
    #[serde(default)]
    pub is_expansion_npc: bool,
    #[serde(default)]
    pub legacy_labels: Vec<String>,
    pub class_id: ClassId,
    pub personality: NpcPersonality,
    #[serde(default)]
    pub functional_role: NpcFunctionalRole,
    pub bio: String,
    pub greeting: String,
    pub chat_lines: Vec<String>,
    pub pk_taunt: String,
    pub pk_victory_line: String,
    pub pk_defeat_line: String,
    pub invite_accept_line: String,
    pub invite_decline_line: String,
    pub fixed_appearance: NpcFixedAppearanceSpec,
    pub fixed_pet: NpcFixedPetSpec,
    #[serde(default)]
    pub event_weights: NpcEventWeights,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct NpcCatalogFile {
    #[serde(default)]
    pub npcs: Vec<NpcProfileSpec>,
}

/// Unified catalog of all humanized NPCs across world and safe expansion maps.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NpcCatalog {
    pub npcs: Vec<NpcProfileSpec>,
}

impl NpcCatalog {
    pub fn by_id(&self, id: &str) -> Option<&NpcProfileSpec> {
        self.npcs.iter().find(|n| n.id == id)
    }

    pub fn on_map(&self, map_id: &str) -> Vec<&NpcProfileSpec> {
        self.npcs.iter().filter(|n| n.map_id == map_id).collect()
    }

    /// Resolve an existing world prop/marker label on `map_id` to its canonical humanized NPC.
    pub fn match_map_label(&self, map_id: &str, label: &str) -> Option<&NpcProfileSpec> {
        let trimmed = label.trim();
        self.npcs
            .iter()
            .filter(|n| n.map_id == map_id)
            .find(|n| {
                n.name == trimmed
                    || trimmed.contains(&n.name)
                    || n.legacy_labels
                        .iter()
                        .any(|l| l == trimmed || trimmed.contains(l.as_str()))
            })
    }

    pub fn expansion_count(&self) -> usize {
        self.npcs.iter().filter(|n| n.is_expansion_npc).count()
    }
}
