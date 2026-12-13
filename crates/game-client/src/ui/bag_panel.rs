//! Cross-platform Unified Bag (`乾坤百宝袋`), Warehouse (`仙府仓库`) & Market State Model.
//!
//! Pure-functional filtering, sorting, and `ClientMsg` command builders shared by Native `egui`
//! (`ui_bag.rs`) and headless tests (`wasm32`-compatible).

use game_data::{
    GameData, Grade, ItemCategory, ItemDomainRef, ItemSubCategory, SalvageRule, TradePolicy,
    UsableContext,
};
use shared_proto::{
    CharSnapshot, ClientMsg, InventoryAction, InventoryMoveTarget, InventorySalvageTarget,
    ItemContainer,
};

/// Active view mode inside the Native unified item workbench.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NativeBagTab {
    #[default]
    Bag,
    Warehouse,
    MarketAllCategories,
}

/// Pure normalized row displayed in Native Bag / Warehouse lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BagDisplayRow {
    pub item_def_id: String,
    pub item_uid: Option<u64>,
    pub name: String,
    pub category: ItemCategory,
    pub sub_category: ItemSubCategory,
    pub grade: Grade,
    pub count: u32,
    pub bound: bool,
    pub tradable: bool,
    pub container: ItemContainer,
    pub usable_context: UsableContext,
    pub identified: bool,
}

/// Interactive state model for Native `egui` Bag, Warehouse & Full-Category Market filtering.
#[derive(Debug, Clone)]
pub struct BagPanelState {
    pub active_tab: NativeBagTab,
    pub category: Option<ItemCategory>,
    pub sub_category: Option<ItemSubCategory>,
    pub keyword: String,
    pub tradable_only: bool,
    pub market_category: Option<ItemCategory>,
    pub market_sub_category: Option<ItemSubCategory>,
    pub market_grade: Option<Grade>,
    pub market_keyword: String,
    pub sell_unit_price_draft: u64,
}

impl Default for BagPanelState {
    fn default() -> Self {
        Self {
            active_tab: NativeBagTab::Bag,
            category: None,
            sub_category: None,
            keyword: String::new(),
            tradable_only: false,
            market_category: None,
            market_sub_category: None,
            market_grade: None,
            market_keyword: String::new(),
            sell_unit_price_draft: 2_000,
        }
    }
}

/// Build sorted, filtered item rows for `container` (`Bag` or `Warehouse`) from `CharSnapshot`.
pub fn collect_container_rows(
    snap: &CharSnapshot,
    data: &GameData,
    state: &BagPanelState,
    container: ItemContainer,
) -> Vec<BagDisplayRow> {
    let mut rows = Vec::new();
    let kw = state.keyword.trim().to_ascii_lowercase();

    for eq in &snap.equipment {
        if eq.equipped {
            continue;
        }
        let loc = if snap.inventory.equip_uids.is_empty() || snap.inventory.equip_uids.contains(&eq.item_id) {
            ItemContainer::Bag
        } else {
            ItemContainer::Warehouse
        };
        if loc != container {
            continue;
        }
        let def = data.items.for_equipment_appearance(&eq.appearance_id);
        let sub = def.map(|d| d.sub_category).unwrap_or(ItemSubCategory::Weapon);
        let tradable = eq.tradable && eq.identified && !eq.burn_active && eq.grade.is_tradable();
        rows.push(BagDisplayRow {
            item_def_id: def.map(|d| d.id.as_str().to_string()).unwrap_or_default(),
            item_uid: Some(eq.item_id),
            name: eq.name.clone(),
            category: ItemCategory::Equipment,
            sub_category: sub,
            grade: eq.grade,
            count: 1,
            bound: !tradable,
            tradable,
            container,
            usable_context: UsableContext::None,
            identified: eq.identified,
        });
    }

    for art in &snap.artifacts {
        if art.equipped_slot.is_some() {
            continue;
        }
        let loc = if snap.inventory.artifact_uids.is_empty() || snap.inventory.artifact_uids.contains(&art.item_id) {
            ItemContainer::Bag
        } else {
            ItemContainer::Warehouse
        };
        if loc != container {
            continue;
        }
        let def = data.items.for_artifact(&art.artifact_id);
        rows.push(BagDisplayRow {
            item_def_id: def.map(|d| d.id.as_str().to_string()).unwrap_or_else(|| art.artifact_id.clone()),
            item_uid: Some(art.item_id),
            name: def.map(|d| d.name.clone()).unwrap_or_else(|| art.artifact_id.clone()),
            category: ItemCategory::Artifact,
            sub_category: def.map(|d| d.sub_category).unwrap_or(ItemSubCategory::Offensive),
            grade: art.grade,
            count: 1,
            bound: !art.tradable,
            tradable: art.tradable && art.grade.is_tradable(),
            container,
            usable_context: UsableContext::None,
            identified: true,
        });
    }

    for st in &snap.inventory.stacks {
        if st.container != container || st.count == 0 {
            continue;
        }
        let Some(def) = data.items.resolve(&st.item_def_id) else { continue };
        let grade = def.fixed_grade.unwrap_or(Grade::Ding);
        let def_tradable = match def.trade_policy {
            TradePolicy::AlwaysBound => false,
            TradePolicy::AlwaysTradable => true,
            TradePolicy::ByGradeBingPlus => grade.is_tradable(),
            TradePolicy::ByGemLevelMin { min_level } => match def.domain_ref {
                ItemDomainRef::Gem { level, .. } => level >= min_level,
                _ => false,
            },
        };
        rows.push(BagDisplayRow {
            item_def_id: def.id.as_str().to_string(),
            item_uid: None,
            name: def.name.clone(),
            category: def.category,
            sub_category: def.sub_category,
            grade,
            count: st.count,
            bound: st.bound,
            tradable: !st.bound && def_tradable,
            container,
            usable_context: def.usable_context,
            identified: true,
        });
    }

    rows.retain(|r| {
        if state.category.is_some_and(|c| c != r.category) {
            return false;
        }
        if state.sub_category.is_some_and(|s| s != r.sub_category) {
            return false;
        }
        if state.tradable_only && !r.tradable {
            return false;
        }
        if !kw.is_empty()
            && !r.name.to_ascii_lowercase().contains(&kw)
            && !r.item_def_id.to_ascii_lowercase().contains(&kw)
        {
            return false;
        }
        true
    });
    rows.sort_by(|a, b| a.category.cmp(&b.category).then(b.grade.cmp(&a.grade)).then(a.name.cmp(&b.name)));
    rows
}

/// Pure builder: collect all bound Wu/Ding salvageable items into `BatchSalvage`.
pub fn build_batch_salvage_wu_ding(snap: &CharSnapshot, data: &GameData) -> Option<ClientMsg> {
    let mut targets = Vec::new();
    for eq in &snap.equipment {
        if !eq.equipped && !eq.grade.is_tradable() {
            targets.push(InventorySalvageTarget::Equipment { item_uid: eq.item_id });
        }
    }
    for st in &snap.inventory.stacks {
        if st.container != ItemContainer::Bag || !st.bound || st.count == 0 {
            continue;
        }
        if let Some(def) = data.items.resolve(&st.item_def_id) {
            let ok = match def.salvage_rule {
                SalvageRule::Salvageable { .. } => true,
                SalvageRule::ByGradeEnlightenment => !def.fixed_grade.unwrap_or(Grade::Ding).is_tradable(),
                _ => false,
            };
            if ok {
                targets.push(InventorySalvageTarget::Stack {
                    item_def_id: st.item_def_id.clone(),
                    bound: true,
                    qty: st.count,
                });
            }
        }
    }
    (!targets.is_empty()).then_some(ClientMsg::Inventory(InventoryAction::BatchSalvage { targets }))
}

/// Pure builder: produce `MoveContainer` command for a row between `Bag` and `Warehouse`.
pub fn build_move_row_msg(row: &BagDisplayRow, to: ItemContainer) -> ClientMsg {
    let target = match row.item_uid {
        Some(uid) => InventoryMoveTarget::Instance { item_uid: uid },
        None => InventoryMoveTarget::Stack {
            item_def_id: row.item_def_id.clone(),
            bound: Some(row.bound),
            qty: row.count,
        },
    };
    ClientMsg::Inventory(InventoryAction::MoveContainer {
        target,
        from: row.container,
        to,
    })
}

/// Pure builder: produce `MarketQueryFiltered` command from current Native Market filter state.
pub fn build_market_filter_query(state: &BagPanelState) -> ClientMsg {
    ClientMsg::MarketQueryFiltered {
        category: state.market_category,
        sub_category: state.market_sub_category,
        item_def_id: None,
        grade_filter: state.market_grade,
        min_price: None,
        max_price: None,
        keyword: (!state.market_keyword.trim().is_empty()).then(|| state.market_keyword.trim().to_string()),
    }
}
