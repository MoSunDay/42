//! Async RPC execution for unified `xianmeng-cli item ...`, `status`, and `market list-stack`.

use game_data::{GameData, Grade, ItemCategory, ItemDomainRef, SalvageRule, TradePolicy};
use serde_json::{json, Value};
use shared_proto::{
    CharSnapshot, ClientMsg, GameErrorCode, InventoryAction, InventoryMoveTarget,
    InventorySalvageTarget, ItemContainer, ServerMsg,
};

use crate::cli::CliArgs;
use crate::cli_item::{parse_container_kind, parse_item_category, ItemAction};
use crate::output::{build_compact_state_summary, CliOutput};

use super::{connect_and_authenticate, recv_matching};

fn is_stack_tradable(data: &GameData, item_def_id: &str, bound: bool) -> bool {
    if bound {
        return false;
    }
    let Some(def) = data.items.resolve(item_def_id) else { return false };
    match def.trade_policy {
        TradePolicy::AlwaysBound => false,
        TradePolicy::AlwaysTradable => true,
        TradePolicy::ByGradeBingPlus => def.fixed_grade.map(|g| g.is_tradable()).unwrap_or(true),
        TradePolicy::ByGemLevelMin { min_level } => match def.domain_ref {
            ItemDomainRef::Gem { level, .. } => level >= min_level,
            _ => false,
        },
    }
}

fn parse_move_target(raw: &str, qty: u32, bound: Option<bool>) -> InventoryMoveTarget {
    if let Ok(uid) = raw.trim().parse::<u64>() {
        InventoryMoveTarget::Instance { item_uid: uid }
    } else {
        InventoryMoveTarget::Stack { item_def_id: raw.trim().to_string(), bound, qty: qty.max(1) }
    }
}

pub(super) async fn handle_status(args: &CliArgs, data: &GameData) -> CliOutput {
    let cmd = "status";
    let mut conn = match connect_and_authenticate(args, cmd).await {
        Ok(c) => c,
        Err(o) => return o,
    };
    let Some(snap) = conn.char_snap.take() else {
        return CliOutput::business_err(cmd, Some(GameErrorCode::CharacterNotFound), "no character created yet");
    };
    conn.ws.close().await;
    let compact = build_compact_state_summary(&snap, data);
    let stacks: Vec<Value> = snap.inventory.stacks.iter().map(|s| {
        let def = data.items.resolve(&s.item_def_id);
        json!({
            "item_def_id": s.item_def_id,
            "name": def.map(|d| d.name.as_str()).unwrap_or(&s.item_def_id),
            "category": def.map(|d| d.category.code()).unwrap_or("unknown"),
            "sub_category": def.map(|d| d.sub_category.code()).unwrap_or(""),
            "count": s.count, "bound": s.bound,
            "tradable": is_stack_tradable(data, &s.item_def_id, s.bound),
            "container": s.container.as_str(),
        })
    }).collect();
    CliOutput::ok(cmd, json!({
        "summary": compact,
        "inventory": {
            "bag_capacity": snap.inventory.bag_capacity,
            "warehouse_capacity": snap.inventory.warehouse_capacity,
            "equip_uids": snap.inventory.equip_uids,
            "artifact_uids": snap.inventory.artifact_uids,
            "stacks": stacks,
        }
    }))
}

pub(super) async fn handle_market_list_stack(
    args: &CliArgs,
    item_def_id: &str,
    qty: u32,
    unit_price_silver: u64,
) -> CliOutput {
    let cmd = "market.list-stack";
    let mut conn = match connect_and_authenticate(args, cmd).await {
        Ok(c) => c,
        Err(o) => return o,
    };
    if let Err(e) = conn.ws.send_msg(&ClientMsg::MarketListStack {
        item_def_id: item_def_id.to_string(), count: qty, unit_price_silver,
    }).await {
        return CliOutput::network_err(cmd, e);
    }
    let msg = match recv_matching(&mut conn.ws, cmd, |m| matches!(m, ServerMsg::MarketTradeOk { .. })).await {
        Ok(v) => v,
        Err(o) => return o,
    };
    conn.ws.close().await;
    match msg {
        ServerMsg::MarketTradeOk { listing_id, silver_balance } => CliOutput::ok(cmd, json!({
            "listing_id": listing_id, "item_def_id": item_def_id, "count": qty,
            "unit_price_silver": unit_price_silver,
            "total_price_silver": unit_price_silver.saturating_mul(u64::from(qty)),
            "silver_balance": silver_balance,
        })),
        _ => unreachable!(),
    }
}

pub(super) async fn handle_item(args: &CliArgs, data: &GameData, action: &ItemAction) -> CliOutput {
    match action {
        ItemAction::Info { item_def_id } => {
            let cmd = "item.info";
            let Some(def) = data.items.resolve(item_def_id) else {
                return CliOutput::business_err(
                    cmd,
                    Some(GameErrorCode::ItemNotFound),
                    format!("unknown ItemDefId or alias '{item_def_id}'"),
                );
            };
            let container_spec = match &def.domain_ref {
                ItemDomainRef::Container { container_id } => data.containers.get(container_id),
                _ => None,
            };
            CliOutput::ok(cmd, json!({
                "item_def_id": def.id.as_str(), "name": def.name, "description": def.description, "lore": def.lore,
                "category": def.category.code(), "sub_category": def.sub_category.code(),
                "fixed_grade": def.fixed_grade.map(|g| format!("{g:?}")),
                "storage_mode": def.storage_mode, "max_stack": def.max_stack,
                "trade_policy": def.trade_policy, "bind_policy": def.bind_policy,
                "salvage_rule": def.salvage_rule, "usable_context": def.usable_context,
                "icon_asset_id": def.icon_asset_id, "source_maps": def.source_maps,
                "source_activities": def.source_activities, "container": container_spec,
            }))
        }
        ItemAction::List { container, category, tradable } => {
            let cmd = "item.list";
            let container_filter = if container.eq_ignore_ascii_case("all") {
                None
            } else {
                match parse_container_kind(container) {
                    Ok(c) => Some(c),
                    Err(e) => return CliOutput::business_err(cmd, Some(GameErrorCode::BadRequest), e),
                }
            };
            let cat_filter = match category {
                Some(raw) => match parse_item_category(raw) {
                    Ok(c) => Some(c),
                    Err(e) => return CliOutput::business_err(cmd, Some(GameErrorCode::BadRequest), e),
                },
                None => None,
            };
            let mut conn = match connect_and_authenticate(args, cmd).await {
                Ok(c) => c,
                Err(o) => return o,
            };
            let Some(snap) = conn.char_snap.take() else {
                return CliOutput::business_err(cmd, Some(GameErrorCode::CharacterNotFound), "no character");
            };
            conn.ws.close().await;
            let entries = build_item_list_json(&snap, data, container_filter, cat_filter, *tradable);
            CliOutput::ok(
                cmd,
                json!({
                    "container": container,
                    "bag_capacity": snap.inventory.bag_capacity,
                    "warehouse_capacity": snap.inventory.warehouse_capacity,
                    "count": entries.len(),
                    "items": entries,
                }),
            )
        }
        ItemAction::Use { item_def_id, qty, target } => {
            run_inventory_rpc(
                args,
                "item.use",
                InventoryAction::UseItem { item_def_id: item_def_id.clone(), qty: (*qty).max(1), target_uid: *target },
            )
            .await
        }
        ItemAction::Stash { target, qty, bound } => {
            run_inventory_rpc(
                args,
                "item.stash",
                InventoryAction::MoveContainer {
                    target: parse_move_target(target, *qty, *bound),
                    from: ItemContainer::Bag,
                    to: ItemContainer::Warehouse,
                },
            )
            .await
        }
        ItemAction::Withdraw { target, qty, bound } => {
            run_inventory_rpc(
                args,
                "item.withdraw",
                InventoryAction::MoveContainer {
                    target: parse_move_target(target, *qty, *bound),
                    from: ItemContainer::Warehouse,
                    to: ItemContainer::Bag,
                },
            )
            .await
        }
        ItemAction::Sort { container } => {
            let c = match parse_container_kind(container) {
                Ok(v) => v,
                Err(e) => return CliOutput::business_err("item.sort", Some(GameErrorCode::BadRequest), e),
            };
            run_inventory_rpc(args, "item.sort", InventoryAction::SortContainer { container: c }).await
        }
        ItemAction::Open { box_def_id, qty, choice } => {
            run_inventory_rpc(
                args,
                "item.open",
                InventoryAction::OpenContainerItem {
                    item_def_id: box_def_id.clone(),
                    qty: (*qty).max(1),
                    choice_item_def_id: choice.clone(),
                },
            )
            .await
        }
        ItemAction::SalvageBound => {
            let cmd = "item.salvage-bound";
            let mut conn = match connect_and_authenticate(args, cmd).await {
                Ok(c) => c,
                Err(o) => return o,
            };
            let Some(snap) = conn.char_snap.clone() else {
                return CliOutput::business_err(cmd, Some(GameErrorCode::CharacterNotFound), "no character");
            };
            let targets = collect_bound_salvage_targets(&snap, data);
            if targets.is_empty() {
                conn.ws.close().await;
                return CliOutput::ok(cmd, json!({ "salvaged_targets": 0, "summary": "无可分解的戊/丁绑定物品" }));
            }
            let target_count = targets.len();
            if let Err(e) = conn.ws.send_msg(&ClientMsg::Inventory(InventoryAction::BatchSalvage { targets })).await {
                return CliOutput::network_err(cmd, e);
            }
            let msg = match recv_matching(&mut conn.ws, cmd, |m| matches!(m, ServerMsg::InventoryFeedback { .. })).await {
                Ok(v) => v,
                Err(o) => return o,
            };
            conn.ws.close().await;
            match msg {
                ServerMsg::InventoryFeedback { summary, inventory } => CliOutput::ok(
                    cmd,
                    json!({ "salvaged_targets": target_count, "summary": summary, "inventory": inventory }),
                ),
                _ => unreachable!(),
            }
        }
    }
}

async fn run_inventory_rpc(args: &CliArgs, cmd: &str, action: InventoryAction) -> CliOutput {
    let mut conn = match connect_and_authenticate(args, cmd).await {
        Ok(c) => c,
        Err(o) => return o,
    };
    if let Err(e) = conn.ws.send_msg(&ClientMsg::Inventory(action)).await {
        return CliOutput::network_err(cmd, e);
    }
    let msg = match recv_matching(&mut conn.ws, cmd, |m| matches!(m, ServerMsg::InventoryFeedback { .. })).await {
        Ok(v) => v,
        Err(o) => return o,
    };
    conn.ws.close().await;
    match msg {
        ServerMsg::InventoryFeedback { summary, inventory } => {
            CliOutput::ok(cmd, json!({ "summary": summary, "inventory": inventory }))
        }
        _ => unreachable!(),
    }
}

pub(crate) fn collect_bound_salvage_targets(snap: &CharSnapshot, data: &GameData) -> Vec<InventorySalvageTarget> {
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
            let can = matches!(def.salvage_rule, SalvageRule::Salvageable { .. })
                || (matches!(def.salvage_rule, SalvageRule::ByGradeEnlightenment)
                    && !def.fixed_grade.unwrap_or(Grade::Ding).is_tradable());
            if can {
                targets.push(InventorySalvageTarget::Stack { item_def_id: st.item_def_id.clone(), bound: true, qty: st.count });
            }
        }
    }
    targets
}

fn build_item_list_json(
    snap: &CharSnapshot,
    data: &GameData,
    container_filter: Option<ItemContainer>,
    cat_filter: Option<ItemCategory>,
    tradable_only: bool,
) -> Vec<Value> {
    let mut out = Vec::new();
    for eq in &snap.equipment {
        if eq.equipped {
            continue;
        }
        let loc = if snap.inventory.equip_uids.is_empty() || snap.inventory.equip_uids.contains(&eq.item_id) {
            ItemContainer::Bag
        } else {
            ItemContainer::Warehouse
        };
        if container_filter.is_some_and(|c| c != loc) || cat_filter.is_some_and(|c| c != ItemCategory::Equipment) {
            continue;
        }
        let tr = eq.tradable && eq.identified && !eq.burn_active && eq.grade.is_tradable();
        if tradable_only && !tr {
            continue;
        }
        let def = data.items.for_equipment_appearance(&eq.appearance_id);
        out.push(json!({
            "kind": "equipment", "item_uid": eq.item_id, "item_def_id": def.map(|d| d.id.as_str()).unwrap_or(""),
            "name": eq.name, "category": "equipment", "grade": format!("{:?}", eq.grade),
            "count": 1, "bound": !tr, "tradable": tr, "container": loc.as_str(),
        }));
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
        if container_filter.is_some_and(|c| c != loc) || cat_filter.is_some_and(|c| c != ItemCategory::Artifact) {
            continue;
        }
        let tr = art.tradable && art.grade.is_tradable();
        if tradable_only && !tr {
            continue;
        }
        let def = data.items.for_artifact(&art.artifact_id);
        out.push(json!({
            "kind": "artifact", "item_uid": art.item_id, "item_def_id": def.map(|d| d.id.as_str()).unwrap_or(&art.artifact_id),
            "name": def.map(|d| d.name.as_str()).unwrap_or(&art.artifact_id), "category": "artifact",
            "grade": format!("{:?}", art.grade), "count": 1, "bound": !tr, "tradable": tr, "container": loc.as_str(),
        }));
    }
    for st in &snap.inventory.stacks {
        if st.count == 0 || container_filter.is_some_and(|c| c != st.container) {
            continue;
        }
        let Some(def) = data.items.resolve(&st.item_def_id) else { continue };
        if cat_filter.is_some_and(|c| c != def.category) {
            continue;
        }
        let tr = is_stack_tradable(data, &st.item_def_id, st.bound);
        if tradable_only && !tr {
            continue;
        }
        out.push(json!({
            "kind": "stack", "item_def_id": def.id.as_str(), "name": def.name,
            "category": def.category.code(), "sub_category": def.sub_category.code(),
            "grade": def.fixed_grade.map(|g| format!("{g:?}")).unwrap_or_else(|| "Ding".into()),
            "count": st.count, "bound": st.bound, "tradable": tr, "container": st.container.as_str(),
        }));
    }
    out
}
