//! Orthogonal 2-level item taxonomy: 10 primary [`ItemCategory`] × 43 [`ItemSubCategory`].

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::StorageMode;
use crate::validate::DataValidationError;

/// 10 top-level orthogonal item categories driving bag tabs, warehouse, market & XianForge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemCategory {
    Equipment,
    Artifact,
    Gem,
    Enlightenment,
    Medicine,
    Material,
    Treasure,
    PetBook,
    Container,
    Currency,
}

impl ItemCategory {
    pub const fn all() -> [Self; 10] {
        [
            Self::Equipment,
            Self::Artifact,
            Self::Gem,
            Self::Enlightenment,
            Self::Medicine,
            Self::Material,
            Self::Treasure,
            Self::PetBook,
            Self::Container,
            Self::Currency,
        ]
    }

    pub const fn code(self) -> &'static str {
        match self {
            Self::Equipment => "equipment",
            Self::Artifact => "artifact",
            Self::Gem => "gem",
            Self::Enlightenment => "enlightenment",
            Self::Medicine => "medicine",
            Self::Material => "material",
            Self::Treasure => "treasure",
            Self::PetBook => "pet_book",
            Self::Container => "container",
            Self::Currency => "currency",
        }
    }
}

/// 43 fine-grained orthogonal sub-categories strictly parented to one [`ItemCategory`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemSubCategory {
    // Equipment (6)
    Weapon,
    Helmet,
    Armor,
    Necklace,
    Belt,
    Boots,
    // Artifact (5)
    MajorTactic,
    Offensive,
    ControlCleanse,
    SpeedMod,
    StatMod,
    // Gem (6)
    GemPatk,
    GemMatk,
    GemPdef,
    GemMdef,
    GemSpd,
    GemHp,
    // Enlightenment (4)
    SchoolYanyang,
    SchoolJifeng,
    SchoolQinglian,
    SchoolYouming,
    // Medicine (4)
    HealHp,
    RestoreMp,
    CleanseSeal,
    CleanseDebuff,
    // Material (3)
    RegionalForge,
    ApexEssence,
    SalvageDust,
    AlchemyHerb,
    // Treasure (6)
    PotentialAnchor,
    BurnRenewal,
    PetElixir,
    PetCaptureTool,
    LifeTalisman,
    ArtifactEssence,
    // PetBook (5)
    BookPhys,
    BookMagic,
    BookDefense,
    BookUtility,
    BookSpecial,
    // Container (4)
    LootChest,
    ChoiceBox,
    GemPouch,
    PetEgg,
    // Currency (3)
    Silver,
    GuildContrib,
    HonorToken,
}

impl ItemSubCategory {
    pub const ALL: &'static [Self] = &[
        Self::Weapon, Self::Helmet, Self::Armor, Self::Necklace, Self::Belt, Self::Boots,
        Self::MajorTactic, Self::Offensive, Self::ControlCleanse, Self::SpeedMod, Self::StatMod,
        Self::GemPatk, Self::GemMatk, Self::GemPdef, Self::GemMdef, Self::GemSpd, Self::GemHp,
        Self::SchoolYanyang, Self::SchoolJifeng, Self::SchoolQinglian, Self::SchoolYouming,
        Self::HealHp, Self::RestoreMp, Self::CleanseSeal, Self::CleanseDebuff,
        Self::RegionalForge, Self::ApexEssence, Self::SalvageDust, Self::AlchemyHerb,
        Self::PotentialAnchor, Self::BurnRenewal, Self::PetElixir, Self::PetCaptureTool, Self::LifeTalisman, Self::ArtifactEssence,
        Self::BookPhys, Self::BookMagic, Self::BookDefense, Self::BookUtility, Self::BookSpecial,
        Self::LootChest, Self::ChoiceBox, Self::GemPouch, Self::PetEgg,
        Self::Silver, Self::GuildContrib, Self::HonorToken,
    ];

    pub const fn parent_category(self) -> ItemCategory {
        match self {
            Self::Weapon | Self::Helmet | Self::Armor | Self::Necklace | Self::Belt | Self::Boots => {
                ItemCategory::Equipment
            }
            Self::MajorTactic
            | Self::Offensive
            | Self::ControlCleanse
            | Self::SpeedMod
            | Self::StatMod => ItemCategory::Artifact,
            Self::GemPatk
            | Self::GemMatk
            | Self::GemPdef
            | Self::GemMdef
            | Self::GemSpd
            | Self::GemHp => ItemCategory::Gem,
            Self::SchoolYanyang
            | Self::SchoolJifeng
            | Self::SchoolQinglian
            | Self::SchoolYouming => ItemCategory::Enlightenment,
            Self::HealHp | Self::RestoreMp | Self::CleanseSeal | Self::CleanseDebuff => {
                ItemCategory::Medicine
            }
            Self::RegionalForge | Self::ApexEssence | Self::SalvageDust | Self::AlchemyHerb => ItemCategory::Material,
            Self::PotentialAnchor | Self::BurnRenewal | Self::PetElixir | Self::PetCaptureTool | Self::LifeTalisman | Self::ArtifactEssence => ItemCategory::Treasure,
            Self::BookPhys
            | Self::BookMagic
            | Self::BookDefense
            | Self::BookUtility
            | Self::BookSpecial => ItemCategory::PetBook,
            Self::LootChest | Self::ChoiceBox | Self::GemPouch | Self::PetEgg => {
                ItemCategory::Container
            }
            Self::Silver | Self::GuildContrib | Self::HonorToken => ItemCategory::Currency,
        }
    }

    pub const fn code(self) -> &'static str {
        match self {
            Self::Weapon => "weapon",
            Self::Helmet => "helmet",
            Self::Armor => "armor",
            Self::Necklace => "necklace",
            Self::Belt => "belt",
            Self::Boots => "boots",
            Self::MajorTactic => "major_tactic",
            Self::Offensive => "offensive",
            Self::ControlCleanse => "control_cleanse",
            Self::SpeedMod => "speed_mod",
            Self::StatMod => "stat_mod",
            Self::GemPatk => "gem_patk",
            Self::GemMatk => "gem_matk",
            Self::GemPdef => "gem_pdef",
            Self::GemMdef => "gem_mdef",
            Self::GemSpd => "gem_spd",
            Self::GemHp => "gem_hp",
            Self::SchoolYanyang => "school_yanyang",
            Self::SchoolJifeng => "school_jifeng",
            Self::SchoolQinglian => "school_qinglian",
            Self::SchoolYouming => "school_youming",
            Self::HealHp => "heal_hp",
            Self::RestoreMp => "restore_mp",
            Self::CleanseSeal => "cleanse_seal",
            Self::CleanseDebuff => "cleanse_debuff",
            Self::RegionalForge => "regional_forge",
            Self::ApexEssence => "apex_essence",
            Self::SalvageDust => "salvage_dust",
            Self::AlchemyHerb => "alchemy_herb",
            Self::PotentialAnchor => "potential_anchor",
            Self::BurnRenewal => "burn_renewal",
            Self::PetElixir => "pet_elixir",
            Self::PetCaptureTool => "pet_capture_tool",
            Self::LifeTalisman => "life_talisman",
            Self::ArtifactEssence => "artifact_essence",
            Self::BookPhys => "book_phys",
            Self::BookMagic => "book_magic",
            Self::BookDefense => "book_defense",
            Self::BookUtility => "book_utility",
            Self::BookSpecial => "book_special",
            Self::LootChest => "loot_chest",
            Self::ChoiceBox => "choice_box",
            Self::GemPouch => "gem_pouch",
            Self::PetEgg => "pet_egg",
            Self::Silver => "silver",
            Self::GuildContrib => "guild_contrib",
            Self::HonorToken => "honor_token",
        }
    }
}

/// Pure predicate checking whether `(category, sub_category)` is a legal orthogonal pair.
pub const fn is_valid_category_pair(category: ItemCategory, sub_category: ItemSubCategory) -> bool {
    sub_category.parent_category() as u8 == category as u8
}

/// Pure helper returning all legal sub-categories belonging to `category`.
pub fn sub_categories_for(category: ItemCategory) -> Vec<ItemSubCategory> {
    ItemSubCategory::ALL
        .iter()
        .copied()
        .filter(|sub| is_valid_category_pair(category, *sub))
        .collect()
}

/// Declarative metadata for a top-level [`ItemCategory`] (`data/items/categories.toml`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemCategorySpec {
    pub id: ItemCategory,
    pub zh_name: String,
    pub bag_tab_order: u16,
    pub market_visible: bool,
    pub market_group_key: String,
    pub default_storage_mode: StorageMode,
    pub default_max_stack: u32,
    pub allow_warehouse: bool,
    pub description: String,
}

/// Declarative metadata for a fine-grained [`ItemSubCategory`] (`data/items/categories.toml`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemSubCategorySpec {
    pub id: ItemSubCategory,
    pub parent: ItemCategory,
    pub zh_name: String,
    pub sort_order: u16,
    pub market_visible: bool,
}

/// Root container deserialized from `crates/game-data/data/items/categories.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemCategoriesConfig {
    pub categories: Vec<ItemCategorySpec>,
    pub sub_categories: Vec<ItemSubCategorySpec>,
}

/// Pure validator enforcing completeness & strict parent-child orthogonality on `categories.toml`.
pub fn validate_item_categories(cfg: &ItemCategoriesConfig, errors: &mut Vec<DataValidationError>) {
    const TABLE: &str = "items/categories.toml";
    let mut seen_cats = HashSet::new();
    let mut seen_orders = HashSet::new();
    for cat in &cfg.categories {
        if !seen_cats.insert(cat.id) {
            errors.push(DataValidationError::new(
                TABLE,
                format!("Duplicate ItemCategory {:?}", cat.id),
            ));
        }
        if cat.zh_name.trim().is_empty() || cat.market_group_key.trim().is_empty() {
            errors.push(DataValidationError::new(
                TABLE,
                format!("Category {:?} has blank name/group", cat.id),
            ));
        }
        if !seen_orders.insert(cat.bag_tab_order) {
            errors.push(DataValidationError::new(
                TABLE,
                format!("Duplicate bag_tab_order {}", cat.bag_tab_order),
            ));
        }
        if cat.default_storage_mode == StorageMode::UniqueInstance && cat.default_max_stack != 1 {
            errors.push(DataValidationError::new(
                TABLE,
                format!("UniqueInstance category {:?} must have default_max_stack == 1", cat.id),
            ));
        }
        if cat.default_storage_mode == StorageMode::Stackable && cat.default_max_stack < 2 {
            errors.push(DataValidationError::new(
                TABLE,
                format!("Stackable category {:?} must have default_max_stack >= 2", cat.id),
            ));
        }
    }
    for req in ItemCategory::all() {
        if !seen_cats.contains(&req) {
            errors.push(DataValidationError::new(
                TABLE,
                format!("Missing required ItemCategory {:?}", req),
            ));
        }
    }
    let mut seen_subs = HashSet::new();
    let mut seen_sub_orders = HashSet::new();
    for sub in &cfg.sub_categories {
        if !seen_subs.insert(sub.id) {
            errors.push(DataValidationError::new(
                TABLE,
                format!("Duplicate ItemSubCategory {:?}", sub.id),
            ));
        }
        if !is_valid_category_pair(sub.parent, sub.id) {
            errors.push(DataValidationError::new(
                TABLE,
                format!(
                    "SubCategory {:?} declared under {:?}, but canonical parent is {:?}",
                    sub.id,
                    sub.parent,
                    sub.id.parent_category()
                ),
            ));
        }
        if sub.zh_name.trim().is_empty() {
            errors.push(DataValidationError::new(
                TABLE,
                format!("SubCategory {:?} has blank zh_name", sub.id),
            ));
        }
        if !seen_sub_orders.insert(sub.sort_order) {
            errors.push(DataValidationError::new(
                TABLE,
                format!("Duplicate sub_category sort_order {}", sub.sort_order),
            ));
        }
    }
    for &req_sub in ItemSubCategory::ALL {
        if !seen_subs.contains(&req_sub) {
            errors.push(DataValidationError::new(
                TABLE,
                format!("Missing required ItemSubCategory {:?}", req_sub),
            ));
        }
    }
}
