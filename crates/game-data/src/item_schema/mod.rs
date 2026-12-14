//! Strongly-typed unified Item Master Schema for 《仙盟斩道》 (XianItem).
//!
//! Core architectural invariants:
//! - Single canonical static primary key: [`ItemDefId`] (`^[a-z][a-z0-9_]{2,63}$`).
//! - Primary key is strictly orthogonal to classification: category & sub-category
//!   always come from explicit [`ItemCategory`] / [`ItemSubCategory`] fields, never ID prefixes.
//! - Declarative capability & trade/storage policies eliminate hardcoded per-item branches.

pub mod taxonomy;

pub use taxonomy::*;

use std::borrow::Borrow;
use std::fmt;

use serde::{Deserialize, Deserializer, Serialize};
use thiserror::Error;

use crate::schema::{EnlightenmentSchool, EquipSlot, GemKind, Grade, MedicineCategory};

/// Error returned when parsing a malformed [`ItemDefId`].
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("invalid ItemDefId '{raw}': must match ^[a-z][a-z0-9_]{{2,63}}$")]
pub struct ItemDefIdError {
    pub raw: String,
}

/// Pure validator enforcing the canonical `ItemDefId` pattern `^[a-z][a-z0-9_]{2,63}$`.
pub fn is_valid_item_def_id(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    if bytes.len() < 3 || bytes.len() > 64 {
        return false;
    }
    if !bytes[0].is_ascii_lowercase() {
        return false;
    }
    bytes
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_')
}

/// Immutable, globally unique static item template identifier (`ItemDefId`).
///
/// Orthogonal to `ItemCategory` / `ItemSubCategory` so items can be re-categorized or
/// re-sorted without breaking persisted saves or foreign keys.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct ItemDefId(String);

impl ItemDefId {
    /// Parse and validate a canonical `ItemDefId`.
    pub fn parse(raw: impl Into<String>) -> Result<Self, ItemDefIdError> {
        let s = raw.into();
        if is_valid_item_def_id(&s) {
            Ok(Self(s))
        } else {
            Err(ItemDefIdError { raw: s })
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for ItemDefId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Self::parse(s).map_err(serde::de::Error::custom)
    }
}

impl fmt::Display for ItemDefId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for ItemDefId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl Borrow<str> for ItemDefId {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl PartialEq<str> for ItemDefId {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}

impl PartialEq<&str> for ItemDefId {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}

/// Physical persistence & inventory representation of an item definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StorageMode {
    UniqueInstance,
    Stackable,
    CurrencyLedger,
}

/// Authoritative declarative trade eligibility policy (enforcing Bing+ redline).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "policy", rename_all = "snake_case")]
pub enum TradePolicy {
    AlwaysBound,
    AlwaysTradable,
    ByGradeBingPlus,
    ByGemLevelMin { min_level: u8 },
}

/// Binding lifecycle upon acquisition or equipping.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BindPolicy {
    BindOnPickup,
    Unbound,
    BindOnEquip,
}

/// Salvage / recycling rule for bound items.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum SalvageRule {
    None,
    Salvageable { dust_yield: u32 },
    ByGradeEquipment,
    ByGradeEnlightenment,
}

/// Valid runtime invocation context for using an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UsableContext {
    None,
    WorldOnly,
    BattleOnly,
    Both,
    TargetEquipment,
    TargetPet,
    OpenContainer,
}

/// Strongly-typed foreign key linking a master [`ItemDef`] to its specialized subsystem rule table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ItemDomainRef {
    Equipment { appearance_id: String, slot: EquipSlot },
    Artifact { artifact_id: String },
    Gem { gem_kind: GemKind, level: u8 },
    EnlightenmentStone { school: EnlightenmentSchool, grade: Grade },
    Medicine { medicine_id: String, category: MedicineCategory },
    CraftingMaterial { material_id: String },
    SalvageDust,
    SpiritAnchorJade,
    BurnRenewalElixir,
    PetUpgradePill,
    PetWashPill,
    PetCaptureTool { bonus_bps: u16, bing_plus_bonus_bps: u16 },
    PetLureIncense { duration_secs: u64, bonus_bps: u16 },
    VigorTalisman { restore_vigor: u32 },
    LifeCraftMaterial { material_id: String },
    ArtifactEssence { charge_gain: u16, major_only: bool },
    PetSkillBook { skill_id: String },
    Container { container_id: String },
    Currency { ledger_key: String },
}

/// Canonical Master Item Definition (`Single Source of Truth`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemDef {
    pub id: ItemDefId,
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub lore: String,
    pub category: ItemCategory,
    pub sub_category: ItemSubCategory,
    pub sort_order: u32,
    pub storage_mode: StorageMode,
    pub max_stack: u32,
    #[serde(default)]
    pub fixed_grade: Option<Grade>,
    pub trade_policy: TradePolicy,
    pub bind_policy: BindPolicy,
    pub salvage_rule: SalvageRule,
    #[serde(default)]
    pub discardable: bool,
    #[serde(default)]
    pub war_epoch_sensitive: bool,
    pub usable_context: UsableContext,
    pub icon_asset_id: String,
    #[serde(default)]
    pub source_maps: Vec<String>,
    #[serde(default)]
    pub source_activities: Vec<String>,
    pub domain_ref: ItemDomainRef,
}

/// Lossless migration alias mapping historical item identifiers to canonical [`ItemDefId`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemLegacyAlias {
    pub legacy_id: String,
    pub target_id: ItemDefId,
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemDefsFile {
    pub items: Vec<ItemDef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemLegacyAliasesFile {
    pub aliases: Vec<ItemLegacyAlias>,
}
