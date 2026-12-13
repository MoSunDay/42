//! Unified XianItem container snapshots (`InventoryView`) and data-driven C2S `InventoryAction`
//! wire protocol (`wasm32-unknown-unknown` & Native compatible).
//!
//! Adding any new stackable/usable/container item to `game-data::ItemCatalog` requires ZERO
//! protocol changes: all operations identify items strictly by canonical `item_def_id` + `item_uid`.

use serde::{Deserialize, Serialize};

pub const DEFAULT_BAG_CAPACITY: u16 = 120;
pub const DEFAULT_WAREHOUSE_CAPACITY: u16 = 200;

const fn default_bag_capacity() -> u16 {
    DEFAULT_BAG_CAPACITY
}

const fn default_warehouse_capacity() -> u16 {
    DEFAULT_WAREHOUSE_CAPACITY
}

/// Authoritative container location for stackable & unique-instance items.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemContainer {
    #[default]
    Bag,
    Warehouse,
    Equipped,
    MarketListing,
}

impl ItemContainer {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Bag => "bag",
            Self::Warehouse => "warehouse",
            Self::Equipped => "equipped",
            Self::MarketListing => "market_listing",
        }
    }

    pub fn from_location_str(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "warehouse" => Self::Warehouse,
            "equipped" => Self::Equipped,
            "market_listing" => Self::MarketListing,
            _ => Self::Bag,
        }
    }
}

/// Canonical stackable item entry in a player container (`bag` or `warehouse`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemStackEntry {
    pub item_def_id: String,
    pub count: u32,
    pub bound: bool,
    #[serde(default)]
    pub container: ItemContainer,
}

/// Unified authoritative inventory snapshot carried inside `CharSnapshot` and `InventoryFeedback`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InventoryView {
    #[serde(default = "default_bag_capacity")]
    pub bag_capacity: u16,
    #[serde(default = "default_warehouse_capacity")]
    pub warehouse_capacity: u16,
    #[serde(default)]
    pub stacks: Vec<ItemStackEntry>,
    #[serde(default)]
    pub equip_uids: Vec<u64>,
    #[serde(default)]
    pub artifact_uids: Vec<u64>,
}

impl Default for InventoryView {
    fn default() -> Self {
        Self {
            bag_capacity: DEFAULT_BAG_CAPACITY,
            warehouse_capacity: DEFAULT_WAREHOUSE_CAPACITY,
            stacks: Vec::new(),
            equip_uids: Vec::new(),
            artifact_uids: Vec::new(),
        }
    }
}

impl InventoryView {
    /// Count total quantity of `item_def_id` across `container_filter` (or all containers if `None`).
    pub fn stack_count(&self, item_def_id: &str, container_filter: Option<ItemContainer>) -> u32 {
        self.stacks
            .iter()
            .filter(|s| {
                s.item_def_id == item_def_id
                    && container_filter.map(|c| s.container == c).unwrap_or(true)
            })
            .map(|s| s.count)
            .sum()
    }
}

/// Target descriptor for moving items between `bag` and `warehouse`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum InventoryMoveTarget {
    Stack {
        item_def_id: String,
        #[serde(default)]
        bound: Option<bool>,
        qty: u32,
    },
    Instance {
        item_uid: u64,
    },
}

/// Target descriptor for batch-salvaging bound Wu/Ding items into `mat_salvage_dust`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum InventorySalvageTarget {
    Equipment { item_uid: u64 },
    Stack { item_def_id: String, bound: bool, qty: u32 },
}

/// Unified C2S inventory command protocol (zero per-item protocol sprawl).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum InventoryAction {
    MoveContainer {
        target: InventoryMoveTarget,
        from: ItemContainer,
        to: ItemContainer,
    },
    UseItem {
        item_def_id: String,
        qty: u32,
        #[serde(default)]
        target_uid: Option<u64>,
    },
    BatchSalvage {
        targets: Vec<InventorySalvageTarget>,
    },
    SortContainer {
        container: ItemContainer,
    },
    OpenContainerItem {
        item_def_id: String,
        qty: u32,
        #[serde(default)]
        choice_item_def_id: Option<String>,
    },
    QueryInventory,
}
