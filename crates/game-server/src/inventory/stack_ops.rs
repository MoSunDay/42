//! Atomic stackable & currency container operations (`tx_grant_items`, `tx_consume_items`,
//! `tx_move_stack_container`) backed by `character_inventory_stacks` + `item_ledger_logs`.

use game_core::{default_bound_on_grant, plan_bound_first_consume};
use game_data::{GameData, ItemDef, ItemDomainRef, StorageMode};
use shared_proto::GameErrorCode;

use crate::db::{now_unix_ms, params, DbError, OptionalExtension, TursoConn, TursoTx};

use super::instance_ops::tx_mint_unique_instance;
use super::ledger::{record_item_ledger_in_tx, LedgerRecord};
use super::legacy_sync::sync_legacy_shadow_in_tx;
use super::{
    ConsumedEntry, ContainerKind, GrantedEntry, InventoryStackRow, ItemCost, ItemGrant, MoveOutcome,
};

fn resolve_def<'a>(data: &'a GameData, id_or_alias: &str) -> Result<&'a ItemDef, DbError> {
    data.items.resolve(id_or_alias).ok_or_else(|| {
        DbError::rejected(
            GameErrorCode::BadRequest,
            format!("未知物品主字典编号 '{id_or_alias}'"),
        )
    })
}

fn read_bucket_count_in_tx(
    tx: &TursoTx<'_>,
    char_id: u64,
    container: ContainerKind,
    item_def_id: &str,
    bound: bool,
) -> Result<i64, DbError> {
    Ok(tx
        .query_row(
            "SELECT count FROM character_inventory_stacks
             WHERE owner_char_id = ?1 AND container = ?2 AND item_def_id = ?3 AND bound = ?4",
            params![char_id as i64, container.as_str(), item_def_id, if bound { 1i64 } else { 0i64 }],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(0))
}

#[allow(clippy::too_many_arguments)]
fn credit_stack_bucket_in_tx(
    tx: &TursoTx<'_>,
    data: &GameData,
    char_id: u64,
    container: ContainerKind,
    def: &ItemDef,
    bound: bool,
    qty: u32,
    reason: &str,
) -> Result<i64, DbError> {
    let now = now_unix_ms();
    let b_int = if bound { 1i64 } else { 0i64 };
    tx.execute(
        "INSERT INTO character_inventory_stacks (owner_char_id, container, item_def_id, bound, count, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(owner_char_id, container, item_def_id, bound)
         DO UPDATE SET count = count + excluded.count, updated_at = excluded.updated_at",
        params![char_id as i64, container.as_str(), def.id.as_str(), b_int, qty as i64, now],
    )?;
    let balance_after = read_bucket_count_in_tx(tx, char_id, container, def.id.as_str(), bound)?;
    if container == ContainerKind::Bag {
        sync_legacy_shadow_in_tx(tx, data, char_id, def)?;
    }
    record_item_ledger_in_tx(
        tx,
        LedgerRecord {
            char_id,
            item_def_id: def.id.as_str(),
            item_uid: None,
            container: container.as_str(),
            delta: qty as i64,
            balance_after,
            bound,
            reason,
            counterparty_char_id: None,
            detail_json: "{}",
        },
    )?;
    Ok(balance_after)
}

#[allow(clippy::too_many_arguments)]
fn debit_stack_bucket_in_tx(
    tx: &TursoTx<'_>,
    data: &GameData,
    char_id: u64,
    container: ContainerKind,
    def: &ItemDef,
    bound: bool,
    qty: u32,
    reason: &str,
) -> Result<i64, DbError> {
    if qty == 0 {
        return read_bucket_count_in_tx(tx, char_id, container, def.id.as_str(), bound);
    }
    let now = now_unix_ms();
    let b_int = if bound { 1i64 } else { 0i64 };
    let updated = tx.execute(
        "UPDATE character_inventory_stacks
         SET count = count - ?1, updated_at = ?2
         WHERE owner_char_id = ?3 AND container = ?4 AND item_def_id = ?5 AND bound = ?6 AND count >= ?1",
        params![qty as i64, now, char_id as i64, container.as_str(), def.id.as_str(), b_int],
    )?;
    if updated != 1 {
        return Err(DbError::rejected(
            GameErrorCode::InsufficientCurrency,
            format!("物品 '{}' 数量不足（需要 {qty}）", def.name),
        ));
    }
    let balance_after = read_bucket_count_in_tx(tx, char_id, container, def.id.as_str(), bound)?;
    if balance_after == 0 {
        tx.execute(
            "DELETE FROM character_inventory_stacks
             WHERE owner_char_id = ?1 AND container = ?2 AND item_def_id = ?3 AND bound = ?4 AND count = 0",
            params![char_id as i64, container.as_str(), def.id.as_str(), b_int],
        )?;
    }
    if container == ContainerKind::Bag {
        sync_legacy_shadow_in_tx(tx, data, char_id, def)?;
    }
    record_item_ledger_in_tx(
        tx,
        LedgerRecord {
            char_id,
            item_def_id: def.id.as_str(),
            item_uid: None,
            container: container.as_str(),
            delta: -(qty as i64),
            balance_after,
            bound,
            reason,
            counterparty_char_id: None,
            detail_json: "{}",
        },
    )?;
    Ok(balance_after)
}

/// Authoritative unified item grant primitive routing automatically by `ItemDef::storage_mode`.
pub fn tx_grant_items(
    tx: &TursoTx<'_>,
    data: &GameData,
    char_id: u64,
    grants: &[ItemGrant],
    source_tag: &str,
) -> Result<Vec<GrantedEntry>, DbError> {
    let mut out = Vec::new();
    for g in grants {
        if g.qty == 0 {
            return Err(DbError::rejected(GameErrorCode::BadRequest, "发放数量必须大于 0"));
        }
        let def = resolve_def(data, &g.item_def_id)?;
        match def.storage_mode {
            StorageMode::CurrencyLedger => match &def.domain_ref {
                ItemDomainRef::Currency { ledger_key } if ledger_key == "silver" => {
                    let upd = tx.execute(
                        "UPDATE characters SET silver = silver + ?1, version = version + 1 WHERE char_id = ?2",
                        params![g.qty as i64, char_id as i64],
                    )?;
                    if upd != 1 {
                        return Err(DbError::rejected(GameErrorCode::CharacterNotFound, "角色不存在"));
                    }
                    let bal: i64 = tx.query_row("SELECT silver FROM characters WHERE char_id = ?1", [char_id as i64], |r| r.get(0))?;
                    record_item_ledger_in_tx(
                        tx,
                        LedgerRecord {
                            char_id,
                            item_def_id: def.id.as_str(),
                            item_uid: None,
                            container: "bag",
                            delta: g.qty as i64,
                            balance_after: bal,
                            bound: false,
                            reason: source_tag,
                            counterparty_char_id: None,
                            detail_json: "{}",
                        },
                    )?;
                    out.push(GrantedEntry {
                        item_def_id: def.id.as_str().to_string(),
                        item_uid: None,
                        qty: g.qty,
                        bound: false,
                        balance_after: bal,
                    });
                }
                _ => {
                    let bal = credit_stack_bucket_in_tx(tx, data, char_id, ContainerKind::Bag, def, true, g.qty, source_tag)?;
                    out.push(GrantedEntry {
                        item_def_id: def.id.as_str().to_string(),
                        item_uid: None,
                        qty: g.qty,
                        bound: true,
                        balance_after: bal,
                    });
                }
            },
            StorageMode::Stackable => {
                let bound = g
                    .bound_override
                    .unwrap_or_else(|| default_bound_on_grant(def, g.grade_override));
                let bal = credit_stack_bucket_in_tx(tx, data, char_id, ContainerKind::Bag, def, bound, g.qty, source_tag)?;
                out.push(GrantedEntry {
                    item_def_id: def.id.as_str().to_string(),
                    item_uid: None,
                    qty: g.qty,
                    bound,
                    balance_after: bal,
                });
            }
            StorageMode::UniqueInstance => {
                for _ in 0..g.qty {
                    let entry = tx_mint_unique_instance(
                        tx,
                        data,
                        char_id,
                        def,
                        g.grade_override,
                        g.bound_override,
                        g.initial_charges,
                        source_tag,
                    )?;
                    out.push(entry);
                }
            }
        }
    }
    Ok(out)
}

/// Authoritative unified item consumption primitive: verifies stock atomically and consumes
/// bound stacks first before unbound stacks (`game_core::plan_bound_first_consume`).
pub fn tx_consume_items(
    tx: &TursoTx<'_>,
    data: &GameData,
    char_id: u64,
    costs: &[ItemCost],
    reason: &str,
) -> Result<Vec<ConsumedEntry>, DbError> {
    let mut out = Vec::new();
    for c in costs {
        if c.qty == 0 {
            return Err(DbError::rejected(GameErrorCode::BadRequest, "消耗数量必须大于 0"));
        }
        let def = resolve_def(data, &c.item_def_id)?;
        if def.storage_mode == StorageMode::CurrencyLedger
            && matches!(&def.domain_ref, ItemDomainRef::Currency { ledger_key } if ledger_key == "silver") {
                let upd = tx.execute(
                    "UPDATE characters SET silver = silver - ?1, version = version + 1
                     WHERE char_id = ?2 AND silver >= ?1",
                    params![c.qty as i64, char_id as i64],
                )?;
                if upd != 1 {
                    return Err(DbError::rejected(GameErrorCode::InsufficientCurrency, "银两不足"));
                }
                let bal: i64 = tx.query_row("SELECT silver FROM characters WHERE char_id = ?1", [char_id as i64], |r| r.get(0))?;
                record_item_ledger_in_tx(
                    tx,
                    LedgerRecord {
                        char_id,
                        item_def_id: def.id.as_str(),
                        item_uid: None,
                        container: "bag",
                        delta: -(c.qty as i64),
                        balance_after: bal,
                        bound: false,
                        reason,
                        counterparty_char_id: None,
                        detail_json: "{}",
                    },
                )?;
                out.push(ConsumedEntry {
                    item_def_id: def.id.as_str().to_string(),
                    bound_consumed: 0,
                    unbound_consumed: c.qty,
                    remaining_total: bal,
                });
                continue;
            }
        let b_avail = read_bucket_count_in_tx(tx, char_id, c.container, def.id.as_str(), true)? as u32;
        let u_avail = read_bucket_count_in_tx(tx, char_id, c.container, def.id.as_str(), false)? as u32;
        let plan = plan_bound_first_consume(b_avail, u_avail, c.qty).map_err(|e| {
            DbError::rejected(
                GameErrorCode::InsufficientCurrency,
                format!("物品 '{}' 库存不足: {e}", def.name),
            )
        })?;
        let rem_b = debit_stack_bucket_in_tx(tx, data, char_id, c.container, def, true, plan.from_bound, reason)?;
        let rem_u = debit_stack_bucket_in_tx(tx, data, char_id, c.container, def, false, plan.from_unbound, reason)?;
        out.push(ConsumedEntry {
            item_def_id: def.id.as_str().to_string(),
            bound_consumed: plan.from_bound,
            unbound_consumed: plan.from_unbound,
            remaining_total: rem_b + rem_u,
        });
    }
    Ok(out)
}

/// Atomically transfer a stackable item (full or partial qty) between `bag` and `warehouse`.
#[allow(clippy::too_many_arguments)]
pub fn tx_move_stack_container(
    tx: &TursoTx<'_>,
    data: &GameData,
    char_id: u64,
    item_def_id: &str,
    bound_filter: Option<bool>,
    qty: u32,
    from: ContainerKind,
    to: ContainerKind,
) -> Result<MoveOutcome, DbError> {
    if from == to || qty == 0 {
        return Err(DbError::rejected(GameErrorCode::BadRequest, "无效的容器转移请求"));
    }
    let def = resolve_def(data, item_def_id)?;
    if def.storage_mode != StorageMode::Stackable {
        return Err(DbError::rejected(GameErrorCode::BadRequest, "仅可堆叠物品支持按数量存取"));
    }
    let allow_wh = data.items.category_spec(def.category).map(|s| s.allow_warehouse).unwrap_or(false);
    if !allow_wh {
        return Err(DbError::rejected(GameErrorCode::BadRequest, format!("'{}' 不允许存入仙府仓库", def.name)));
    }
    let out_reason = format!("move_{}_to_{}_out", from.as_str(), to.as_str());
    let in_reason = format!("move_{}_to_{}_in", from.as_str(), to.as_str());
    match bound_filter {
        Some(bound) => {
            debit_stack_bucket_in_tx(tx, data, char_id, from, def, bound, qty, &out_reason)?;
            credit_stack_bucket_in_tx(tx, data, char_id, to, def, bound, qty, &in_reason)?;
        }
        None => {
            let b_avail = read_bucket_count_in_tx(tx, char_id, from, def.id.as_str(), true)? as u32;
            let u_avail = read_bucket_count_in_tx(tx, char_id, from, def.id.as_str(), false)? as u32;
            let plan = plan_bound_first_consume(b_avail, u_avail, qty)
                .map_err(|_| DbError::rejected(GameErrorCode::InsufficientCurrency, "容器内物品数量不足"))?;
            if plan.from_bound > 0 {
                debit_stack_bucket_in_tx(tx, data, char_id, from, def, true, plan.from_bound, &out_reason)?;
                credit_stack_bucket_in_tx(tx, data, char_id, to, def, true, plan.from_bound, &in_reason)?;
            }
            if plan.from_unbound > 0 {
                debit_stack_bucket_in_tx(tx, data, char_id, from, def, false, plan.from_unbound, &out_reason)?;
                credit_stack_bucket_in_tx(tx, data, char_id, to, def, false, plan.from_unbound, &in_reason)?;
            }
        }
    }
    Ok(MoveOutcome {
        from,
        to,
        item_def_id: def.id.as_str().to_string(),
        item_uid: None,
        moved_qty: qty,
    })
}

/// Read all positive stack rows for `char_id` in `container_filter` (or both containers if `None`).
pub fn read_stacks_in_conn(
    conn: &TursoConn,
    char_id: u64,
    container_filter: Option<ContainerKind>,
) -> Result<Vec<InventoryStackRow>, DbError> {
    let mut stmt = conn.prepare(
        "SELECT container, item_def_id, bound, count, updated_at
         FROM character_inventory_stacks
         WHERE owner_char_id = ?1 AND count > 0 AND (?2 IS NULL OR container = ?2)
         ORDER BY container ASC, item_def_id ASC, bound DESC",
    )?;
    let mut rows = stmt.query(params![char_id as i64, container_filter.map(|c| c.as_str())])?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        let cont_str: String = r.get(0)?;
        let container = ContainerKind::parse(&cont_str).unwrap_or(ContainerKind::Bag);
        out.push(InventoryStackRow {
            container,
            item_def_id: r.get(1)?,
            bound: r.get::<_, i64>(2)? != 0,
            count: r.get(3)?,
            updated_at: r.get(4)?,
        });
    }
    Ok(out)
}
