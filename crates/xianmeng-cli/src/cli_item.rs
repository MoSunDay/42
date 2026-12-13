//! Unified `xianmeng-cli item ...` subcommand definitions (`ItemDefId`-driven).

use clap::Subcommand;
use game_data::ItemCategory;
use shared_proto::ItemContainer;

#[derive(Debug, Subcommand)]
pub enum ItemAction {
    /// List unified inventory entries across bag/warehouse filtered by canonical category & tradability
    List {
        /// Container filter: `bag` | `warehouse` | `all` (default: `bag`)
        #[arg(long, default_value = "bag")]
        container: String,
        /// Optional canonical 10-category filter (e.g. `equipment`, `gem`, `material`, `container`)
        #[arg(long)]
        category: Option<String>,
        /// Show only unbound Bing+ tradable items
        #[arg(long)]
        tradable: bool,
    },
    /// Inspect canonical static metadata, taxonomy, trade policy & sources for any `ItemDefId`
    Info {
        /// Canonical `ItemDefId` or legacy alias (e.g. `gem_chiyang_lv07`, `box_gem_pouch_lv1_3`)
        item_def_id: String,
    },
    /// Use a consumable item (`medicine` / `elixir`) by canonical `ItemDefId`
    Use {
        item_def_id: String,
        #[arg(long, default_value_t = 1)]
        qty: u32,
        /// Optional target Equipment/Pet UID
        #[arg(long)]
        target: Option<u64>,
    },
    /// Move a stack (`item_def_id`) or unique instance (`item_uid`) from Bag into Warehouse
    Stash {
        /// Canonical `ItemDefId` or numeric `ItemUid`
        target: String,
        #[arg(long, default_value_t = 1)]
        qty: u32,
        /// Specify `true`/`false` to disambiguate bound vs unbound stack
        #[arg(long)]
        bound: Option<bool>,
    },
    /// Withdraw a stack (`item_def_id`) or unique instance (`item_uid`) from Warehouse into Bag
    Withdraw {
        /// Canonical `ItemDefId` or numeric `ItemUid`
        target: String,
        #[arg(long, default_value_t = 1)]
        qty: u32,
        /// Specify `true`/`false` to disambiguate bound vs unbound stack
        #[arg(long)]
        bound: Option<bool>,
    },
    /// Sort bag or warehouse container by canonical taxonomy & Tiangan grade
    Sort {
        /// Container to sort: `bag` | `warehouse` (default: `bag`)
        #[arg(long, default_value = "bag")]
        container: String,
    },
    /// Open a random or player-choice container box (`box_*`) atomically
    Open {
        box_def_id: String,
        #[arg(long, default_value_t = 1)]
        qty: u32,
        /// Required for `PlayerChoice` boxes (e.g. `mat_jianzhong_star_steel`)
        #[arg(long)]
        choice: Option<String>,
    },
    /// Batch-salvage all bound Wu/Ding equipment & salvageable bound stacks into `mat_salvage_dust`
    SalvageBound,
}

pub fn parse_item_category(raw: &str) -> Result<ItemCategory, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "equipment" | "equip" => Ok(ItemCategory::Equipment),
        "artifact" | "art" => Ok(ItemCategory::Artifact),
        "gem" => Ok(ItemCategory::Gem),
        "enlightenment" | "stone" => Ok(ItemCategory::Enlightenment),
        "medicine" | "med" => Ok(ItemCategory::Medicine),
        "material" | "mat" => Ok(ItemCategory::Material),
        "treasure" => Ok(ItemCategory::Treasure),
        "pet_book" | "book" => Ok(ItemCategory::PetBook),
        "container" | "box" => Ok(ItemCategory::Container),
        "currency" => Ok(ItemCategory::Currency),
        other => Err(format!(
            "unknown item category '{other}' (expected equipment|artifact|gem|enlightenment|medicine|material|treasure|pet_book|container|currency)"
        )),
    }
}

pub fn parse_container_kind(raw: &str) -> Result<ItemContainer, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "bag" => Ok(ItemContainer::Bag),
        "warehouse" | "wh" => Ok(ItemContainer::Warehouse),
        other => Err(format!("invalid container '{other}' (expected bag|warehouse)")),
    }
}
