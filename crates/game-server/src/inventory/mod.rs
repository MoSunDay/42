//! Authoritative `InventoryService` atomic container engine & full-lifecycle item ledger.
//!
//! Unifies all item mutations (`grant` / `consume` / `move_container` / `use` / `salvage`)
//! over Turso ACID transactions (`BEGIN CONCURRENT` in MVCC / `BEGIN IMMEDIATE` in WAL)
//! with canonical `ItemDefId`, persisted domain-tagged `ItemUid`, bound-first consumption,
//! and complete `item_ledger_logs` audit traceability.

pub mod container_ops;
pub mod instance_ops;
pub mod ledger;
pub(crate) mod legacy_sync;
pub mod stack_ops;
pub mod use_ops;

use game_data::{GameData, Grade};
use shared_proto::GameErrorCode;

use crate::db::{Database, DbError, TursoTx};

pub use container_ops::{tx_open_container, OpenContainerOutcome};
pub use instance_ops::{tx_mint_unique_instance, tx_move_instance_container, tx_salvage_items};
pub use ledger::{query_ledger_in_conn, record_item_ledger_in_tx, ItemLedgerRow, LedgerRecord};
pub use stack_ops::{read_stacks_in_conn, tx_consume_items, tx_grant_items, tx_move_stack_container};
pub use use_ops::tx_use_item;

/// Logical player item storage container (`乾坤百宝袋` vs `仙府仓库`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContainerKind {
    Bag,
    Warehouse,
}

impl ContainerKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Bag => "bag",
            Self::Warehouse => "warehouse",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, DbError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "bag" => Ok(Self::Bag),
            "warehouse" => Ok(Self::Warehouse),
            other => Err(DbError::rejected(
                GameErrorCode::BadRequest,
                format!("未知物品容器类型 '{other}'"),
            )),
        }
    }
}

/// Declarative item grant request routed automatically by `ItemDef::storage_mode`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemGrant {
    pub item_def_id: String,
    pub qty: u32,
    pub grade_override: Option<Grade>,
    pub bound_override: Option<bool>,
    pub initial_charges: Option<u16>,
}

impl ItemGrant {
    pub fn new(item_def_id: impl Into<String>, qty: u32) -> Self {
        Self {
            item_def_id: item_def_id.into(),
            qty,
            grade_override: None,
            bound_override: None,
            initial_charges: None,
        }
    }

    pub fn bound(item_def_id: impl Into<String>, qty: u32) -> Self {
        Self {
            item_def_id: item_def_id.into(),
            qty,
            grade_override: None,
            bound_override: Some(true),
            initial_charges: None,
        }
    }

    pub fn with_grade(mut self, grade: Grade) -> Self {
        self.grade_override = Some(grade);
        self
    }

    pub fn with_initial_charges(mut self, charges: u16) -> Self {
        self.initial_charges = Some(charges);
        self
    }
}

/// Declarative item consumption request (bound stacks always consumed prior to unbound).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemCost {
    pub item_def_id: String,
    pub qty: u32,
    pub container: ContainerKind,
}

impl ItemCost {
    pub fn bag(item_def_id: impl Into<String>, qty: u32) -> Self {
        Self {
            item_def_id: item_def_id.into(),
            qty,
            container: ContainerKind::Bag,
        }
    }
}

/// Target for moving items between `bag` and `warehouse`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MoveTarget {
    Stack {
        item_def_id: String,
        bound: Option<bool>,
        qty: u32,
    },
    Instance {
        item_uid: u64,
    },
}

/// Target context when invoking [`tx_use_item`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UseTarget {
    SelfCharacter,
    Equipment { item_uid: u64 },
    Pet { pet_id: u64 },
    ContainerChoice { choice_item_def_id: Option<String> },
}

/// Target entry for batch salvaging bound items into `mat_salvage_dust`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SalvageTarget {
    Equipment { item_uid: u64 },
    Stack { item_def_id: String, bound: bool, qty: u32 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrantedEntry {
    pub item_def_id: String,
    pub item_uid: Option<u64>,
    pub qty: u32,
    pub bound: bool,
    pub balance_after: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsumedEntry {
    pub item_def_id: String,
    pub bound_consumed: u32,
    pub unbound_consumed: u32,
    pub remaining_total: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveOutcome {
    pub from: ContainerKind,
    pub to: ContainerKind,
    pub item_def_id: String,
    pub item_uid: Option<u64>,
    pub moved_qty: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UseItemOutcome {
    pub item_def_id: String,
    pub qty_consumed: u32,
    pub effect_summary: String,
    pub granted: Vec<GrantedEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SalvageOutcome {
    pub dust_gained: u64,
    pub total_dust: i64,
    pub salvaged_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InventoryStackRow {
    pub container: ContainerKind,
    pub item_def_id: String,
    pub bound: bool,
    pub count: i64,
    pub updated_at: i64,
}

/// Unified in-transaction container move dispatcher handling both stackable & unique instances.
pub fn tx_move_container(
    tx: &TursoTx<'_>,
    data: &GameData,
    char_id: u64,
    target: &MoveTarget,
    from: ContainerKind,
    to: ContainerKind,
) -> Result<MoveOutcome, DbError> {
    match target {
        MoveTarget::Stack { item_def_id, bound, qty } => {
            tx_move_stack_container(tx, data, char_id, item_def_id, *bound, *qty, from, to)
        }
        MoveTarget::Instance { item_uid } => tx_move_instance_container(tx, char_id, *item_uid, from, to),
    }
}

/// High-level atomic `Database` wrapper granting items inside a retryable Turso MVCC/WAL transaction.
pub fn grant_items(
    db: &Database,
    data: &GameData,
    char_id: u64,
    grants: &[ItemGrant],
    source_tag: &str,
) -> Result<Vec<GrantedEntry>, DbError> {
    db.with_concurrent_tx(|tx| tx_grant_items(tx, data, char_id, grants, source_tag))
}

/// High-level atomic `Database` wrapper consuming items (bound-first, zero overdraft).
pub fn consume_items(
    db: &Database,
    data: &GameData,
    char_id: u64,
    costs: &[ItemCost],
    reason: &str,
) -> Result<Vec<ConsumedEntry>, DbError> {
    db.with_concurrent_tx(|tx| tx_consume_items(tx, data, char_id, costs, reason))
}

/// High-level atomic `Database` wrapper moving stackable or unique items between `bag` & `warehouse`.
pub fn move_container(
    db: &Database,
    data: &GameData,
    char_id: u64,
    target: &MoveTarget,
    from: ContainerKind,
    to: ContainerKind,
) -> Result<MoveOutcome, DbError> {
    db.with_concurrent_tx(|tx| tx_move_container(tx, data, char_id, target, from, to))
}

/// High-level atomic `Database` wrapper consuming & executing an item's domain effect.
pub fn use_item(
    db: &Database,
    data: &GameData,
    char_id: u64,
    item_def_id: &str,
    qty: u32,
    target: UseTarget,
    seed: u64,
) -> Result<UseItemOutcome, DbError> {
    db.with_concurrent_tx(|tx| tx_use_item(tx, data, char_id, item_def_id, qty, target.clone(), seed))
}

/// High-level atomic `Database` wrapper opening `qty` (`1..=50`) chests/pouches/choice-boxes.
pub fn open_container(
    db: &Database,
    data: &GameData,
    char_id: u64,
    item_def_id: &str,
    qty: u32,
    choice_item_def_id: Option<&str>,
    seed: u64,
) -> Result<OpenContainerOutcome, DbError> {
    db.with_concurrent_tx(|tx| {
        tx_open_container(tx, data, char_id, item_def_id, qty, choice_item_def_id, seed)
    })
}

/// High-level atomic `Database` wrapper batch-salvaging bound items into `mat_salvage_dust`.
pub fn salvage_items(
    db: &Database,
    data: &GameData,
    char_id: u64,
    targets: &[SalvageTarget],
) -> Result<SalvageOutcome, DbError> {
    db.with_concurrent_tx(|tx| tx_salvage_items(tx, data, char_id, targets))
}

/// Query all positive item stacks for `char_id` in `container_filter` (or both if `None`).
pub fn query_character_stacks(
    db: &Database,
    char_id: u64,
    container_filter: Option<ContainerKind>,
) -> Result<Vec<InventoryStackRow>, DbError> {
    db.with_conn(|c| read_stacks_in_conn(c, char_id, container_filter))
}

/// Query full-lifecycle item ledger audit entries by `item_def_id` and/or `item_uid`.
pub fn query_item_ledger(
    db: &Database,
    char_id: u64,
    item_def_id: Option<&str>,
    item_uid: Option<u64>,
    limit: usize,
) -> Result<Vec<ItemLedgerRow>, DbError> {
    db.with_conn(|c| query_ledger_in_conn(c, char_id, item_def_id, item_uid, limit))
}

/// Build an authoritative, deterministically sorted `shared_proto::InventoryView` for `char_id`.
pub fn build_inventory_view_for_char(
    db: &Database,
    data: &GameData,
    char_id: u64,
    equipment: &[shared_proto::EquipSnapshot],
    artifacts: &[shared_proto::ArtifactSlotSnapshot],
) -> Result<shared_proto::InventoryView, DbError> {
    let rows = query_character_stacks(db, char_id, None)?;
    let mut stacks: Vec<shared_proto::ItemStackEntry> = rows
        .into_iter()
        .map(|r| shared_proto::ItemStackEntry {
            item_def_id: r.item_def_id,
            count: r.count.max(0) as u32,
            bound: r.bound,
            container: match r.container {
                ContainerKind::Bag => shared_proto::ItemContainer::Bag,
                ContainerKind::Warehouse => shared_proto::ItemContainer::Warehouse,
            },
        })
        .collect();
    stacks.sort_by(|a, b| {
        let ca = match a.container {
            shared_proto::ItemContainer::Bag => 0u8,
            shared_proto::ItemContainer::Warehouse => 1u8,
            _ => 2u8,
        };
        let cb = match b.container {
            shared_proto::ItemContainer::Bag => 0u8,
            shared_proto::ItemContainer::Warehouse => 1u8,
            _ => 2u8,
        };
        let ka = data.items.get(&a.item_def_id).map(|d| {
            game_core::compute_bag_sort_key(&data.items, d, None, a.bound)
        });
        let kb = data.items.get(&b.item_def_id).map(|d| {
            game_core::compute_bag_sort_key(&data.items, d, None, b.bound)
        });
        ca.cmp(&cb)
            .then_with(|| ka.cmp(&kb))
            .then_with(|| a.item_def_id.cmp(&b.item_def_id))
    });
    Ok(shared_proto::InventoryView {
        bag_capacity: shared_proto::DEFAULT_BAG_CAPACITY,
        warehouse_capacity: shared_proto::DEFAULT_WAREHOUSE_CAPACITY,
        stacks,
        equip_uids: equipment.iter().map(|e| e.item_id).collect(),
        artifact_uids: artifacts.iter().map(|a| a.item_id).collect(),
    })
}
