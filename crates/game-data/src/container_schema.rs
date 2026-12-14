//! Declarative container / chest / pouch / choice-box schema (`crates/game-data/data/containers.toml`).

use serde::{Deserialize, Serialize};

use crate::Grade;

/// Hard server limit for single-transaction batch container opening (`<= 50`).
pub const MAX_BATCH_OPEN_QTY: u32 = 50;

const fn default_max_batch_open() -> u32 {
    MAX_BATCH_OPEN_QTY
}

const fn default_qty_one() -> u32 {
    1
}

/// Root document for `crates/game-data/data/containers.toml`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ContainersConfig {
    pub containers: Vec<ContainerRuleSpec>,
}

impl ContainersConfig {
    pub fn get(&self, container_id: &str) -> Option<&ContainerRuleSpec> {
        self.containers.iter().find(|c| c.container_id == container_id)
    }
}

/// Declarative opening rule bound 1:1 to a canonical `ItemDef` with `ItemDomainRef::Container`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContainerRuleSpec {
    pub container_id: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_max_batch_open")]
    pub max_batch_open: u32,
    pub mode: ContainerMode,
}

/// Opening rule variant: random loot table roll, explicit player choice, or fixed starter bundle.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ContainerMode {
    RandomPool {
        loot_table_id: String,
    },
    PlayerChoice {
        options: Vec<ContainerChoiceOption>,
    },
    /// Fixed deterministic bundle granting every listed item atomically on open
    /// (e.g. bound newbie registration gift granting a full 6-slot Wu starter outfit + 2 full-charge artifacts).
    FixedBundle {
        grants: Vec<ContainerChoiceOption>,
    },
}

/// One allowlisted candidate inside a `PlayerChoice` box.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContainerChoiceOption {
    pub item_def_id: String,
    #[serde(default = "default_qty_one")]
    pub qty: u32,
    #[serde(default)]
    pub grade: Option<Grade>,
    #[serde(default)]
    pub initial_charges: Option<u16>,
    #[serde(default)]
    pub bound_override: Option<bool>,
}
