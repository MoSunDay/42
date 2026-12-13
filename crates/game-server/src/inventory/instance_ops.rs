//! Atomic unique-instance minting, container moves (`bag` <-> `warehouse`), and batch bound
//! salvage (`tx_salvage_items`) for `items_equipment` and `character_artifacts`.

use game_core::{
    compute_salvage_dust_yield, default_bound_on_grant, generate_equipment, ArtifactInstance,
    DeterministicRng,
};
use game_data::{GameData, Grade, ItemDef, ItemDomainRef};
use shared_proto::GameErrorCode;

use crate::auth::equip_slot_to_str;
use crate::db::{
    grade_str, now_unix_ms, params, parse_grade, DbError, EntityDomainTag, ItemUid,
    OptionalExtension, TursoTx,
};

use super::ledger::{record_item_ledger_in_tx, LedgerRecord};
use super::legacy_sync::sync_legacy_shadow_in_tx;
use super::stack_ops::tx_grant_items;
use super::{ContainerKind, GrantedEntry, ItemGrant, MoveOutcome, SalvageOutcome, SalvageTarget};

/// Mint a new unique equipment or artifact instance with a domain-tagged persisted [`ItemUid`].
#[allow(clippy::too_many_arguments)]
pub fn tx_mint_unique_instance(
    tx: &TursoTx<'_>,
    data: &GameData,
    char_id: u64,
    def: &ItemDef,
    grade_override: Option<Grade>,
    bound_override: Option<bool>,
    initial_charges: Option<u16>,
    source_tag: &str,
) -> Result<GrantedEntry, DbError> {
    let grade = grade_override.or(def.fixed_grade).unwrap_or(Grade::Ding);
    let bound = bound_override.unwrap_or_else(|| default_bound_on_grant(def, Some(grade)));
    let tradable = if bound { 0i64 } else { 1i64 };
    let now = now_unix_ms();

    match &def.domain_ref {
        ItemDomainRef::Equipment { appearance_id, slot } => {
            let uid = tx.next_item_uid(EntityDomainTag::Equipment)?.raw();
            let mut rng = DeterministicRng::new(uid ^ (now as u64));
            let eq = generate_equipment(data, uid, *slot, grade, &mut rng)
                .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;
            let affixes_json = serde_json::to_string(&eq.affixes)?;
            tx.execute(
                "INSERT INTO items_equipment (
                    item_id, owner_char_id, slot, name, grade, appearance_id, item_def_id, identified,
                    primary_value, secondary_value, affixes_json, gem_kind, gem_level,
                    potential_active, activated_war_epoch, extension_charges,
                    enlightenment_json, tradable, location, version, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, ?8, ?9, ?10, NULL, 0, 0, NULL, 0, NULL, ?11, 'bag', 1, ?12)",
                params![
                    uid as i64,
                    char_id as i64,
                    equip_slot_to_str(*slot),
                    def.name.as_str(),
                    grade_str(grade),
                    appearance_id.as_str(),
                    def.id.as_str(),
                    eq.primary_value as i64,
                    eq.secondary_value as i64,
                    affixes_json,
                    tradable,
                    now
                ],
            )?;
            record_item_ledger_in_tx(
                tx,
                LedgerRecord {
                    char_id,
                    item_def_id: def.id.as_str(),
                    item_uid: Some(uid),
                    container: "bag",
                    delta: 1,
                    balance_after: 1,
                    bound,
                    reason: source_tag,
                    counterparty_char_id: None,
                    detail_json: "{}",
                },
            )?;
            Ok(GrantedEntry {
                item_def_id: def.id.as_str().to_string(),
                item_uid: Some(uid),
                qty: 1,
                bound,
                balance_after: 1,
            })
        }
        ItemDomainRef::Artifact { artifact_id } => {
            let uid = tx.next_item_uid(EntityDomainTag::Artifact)?.raw();
            let charges = initial_charges.unwrap_or(4).max(1);
            let inst = ArtifactInstance::new(data, uid, artifact_id, grade, charges)
                .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;
            tx.execute(
                "INSERT INTO character_artifacts (
                    item_id, owner_char_id, artifact_id, item_def_id, grade, charges, max_charges,
                    equipped_slot, locked_for_listing, consumed, tradable, container, version, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL, 0, 0, ?8, 'bag', 1, ?9)",
                params![
                    uid as i64,
                    char_id as i64,
                    inst.artifact_id,
                    def.id.as_str(),
                    grade_str(grade),
                    inst.charges as i64,
                    inst.max_charges as i64,
                    tradable,
                    now
                ],
            )?;
            record_item_ledger_in_tx(
                tx,
                LedgerRecord {
                    char_id,
                    item_def_id: def.id.as_str(),
                    item_uid: Some(uid),
                    container: "bag",
                    delta: 1,
                    balance_after: 1,
                    bound,
                    reason: source_tag,
                    counterparty_char_id: None,
                    detail_json: "{}",
                },
            )?;
            Ok(GrantedEntry {
                item_def_id: def.id.as_str().to_string(),
                item_uid: Some(uid),
                qty: 1,
                bound,
                balance_after: 1,
            })
        }
        other => Err(DbError::rejected(
            GameErrorCode::BadRequest,
            format!("物品 '{}' ({other:?}) 不支持 UniqueInstance 铸造", def.id),
        )),
    }
}

/// Atomically move a unique equipment or artifact instance between `bag` and `warehouse`.
/// Forbids moving equipped, market-listed, destroyed, or consumed instances.
pub fn tx_move_instance_container(
    tx: &TursoTx<'_>,
    char_id: u64,
    item_uid: u64,
    from: ContainerKind,
    to: ContainerKind,
) -> Result<MoveOutcome, DbError> {
    if from == to {
        return Err(DbError::rejected(GameErrorCode::BadRequest, "源容器与目标容器相同"));
    }
    let now = now_unix_ms();
    let domain = ItemUid::domain(item_uid);

    // Try Equipment first when tagged Equipment or legacy untagged
    if domain == Some(EntityDomainTag::Equipment) || domain.is_none() {
        let eq_meta: Option<(String, i64, String)> = tx
            .query_row(
                "SELECT item_def_id, tradable, location FROM items_equipment
                 WHERE item_id = ?1 AND owner_char_id = ?2 AND destroyed_epoch IS NULL",
                params![item_uid as i64, char_id as i64],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        if let Some((item_def_id, tradable, loc)) = eq_meta {
            if loc != from.as_str() {
                return Err(DbError::rejected(
                    GameErrorCode::ItemLockedInTrade,
                    format!("装备当前位于 '{loc}'，禁止从 '{}' 移动（已穿戴或挂单中不可转移）", from.as_str()),
                ));
            }
            let upd = tx.execute(
                "UPDATE items_equipment
                 SET location = ?1, version = version + 1, updated_at = ?2
                 WHERE item_id = ?3 AND owner_char_id = ?4 AND location = ?5 AND destroyed_epoch IS NULL",
                params![to.as_str(), now, item_uid as i64, char_id as i64, from.as_str()],
            )?;
            if upd != 1 {
                return Err(DbError::rejected(GameErrorCode::ItemLockedInTrade, "装备状态并发冲突"));
            }
            record_instance_move_ledger(tx, char_id, &item_def_id, item_uid, tradable == 0, from, to)?;
            return Ok(MoveOutcome { from, to, item_def_id, item_uid: Some(item_uid), moved_qty: 1 });
        }
    }

    // Try Artifact when tagged Artifact or legacy untagged
    if domain == Some(EntityDomainTag::Artifact) || domain.is_none() {
        let art_meta: Option<(String, i64, String, Option<i64>, i64, i64)> = tx
            .query_row(
                "SELECT item_def_id, tradable, container, equipped_slot, locked_for_listing, consumed
                 FROM character_artifacts WHERE item_id = ?1 AND owner_char_id = ?2",
                params![item_uid as i64, char_id as i64],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
            )
            .optional()?;
        if let Some((item_def_id, tradable, cont, eq_slot, locked, consumed)) = art_meta {
            if eq_slot.is_some() || locked != 0 || consumed != 0 || cont != from.as_str() {
                return Err(DbError::rejected(
                    GameErrorCode::ItemLockedInTrade,
                    "已佩戴、挂单锁定或已消耗的法器禁止在背包与仓库间转移",
                ));
            }
            let upd = tx.execute(
                "UPDATE character_artifacts
                 SET container = ?1, version = version + 1, updated_at = ?2
                 WHERE item_id = ?3 AND owner_char_id = ?4 AND container = ?5
                   AND equipped_slot IS NULL AND locked_for_listing = 0 AND consumed = 0",
                params![to.as_str(), now, item_uid as i64, char_id as i64, from.as_str()],
            )?;
            if upd != 1 {
                return Err(DbError::rejected(GameErrorCode::ItemLockedInTrade, "法器状态并发冲突"));
            }
            record_instance_move_ledger(tx, char_id, &item_def_id, item_uid, tradable == 0, from, to)?;
            return Ok(MoveOutcome { from, to, item_def_id, item_uid: Some(item_uid), moved_qty: 1 });
        }
    }

    Err(DbError::rejected(GameErrorCode::ItemNotFound, format!("未找到归属角色的实例物品 #{item_uid}")))
}

fn record_instance_move_ledger(
    tx: &TursoTx<'_>,
    char_id: u64,
    item_def_id: &str,
    item_uid: u64,
    bound: bool,
    from: ContainerKind,
    to: ContainerKind,
) -> Result<(), DbError> {
    let out_reason = format!("move_{}_to_{}_out", from.as_str(), to.as_str());
    let in_reason = format!("move_{}_to_{}_in", from.as_str(), to.as_str());
    record_item_ledger_in_tx(
        tx,
        LedgerRecord {
            char_id,
            item_def_id,
            item_uid: Some(item_uid),
            container: from.as_str(),
            delta: -1,
            balance_after: 0,
            bound,
            reason: &out_reason,
            counterparty_char_id: None,
            detail_json: "{}",
        },
    )?;
    record_item_ledger_in_tx(
        tx,
        LedgerRecord {
            char_id,
            item_def_id,
            item_uid: Some(item_uid),
            container: to.as_str(),
            delta: 1,
            balance_after: 1,
            bound,
            reason: &in_reason,
            counterparty_char_id: None,
            detail_json: "{}",
        },
    )
}

/// Atomically batch-salvage bound Wu/Ding equipment or bound stackable stones into `mat_salvage_dust`.
pub fn tx_salvage_items(
    tx: &TursoTx<'_>,
    data: &GameData,
    char_id: u64,
    targets: &[SalvageTarget],
) -> Result<SalvageOutcome, DbError> {
    if targets.is_empty() {
        return Err(DbError::rejected(GameErrorCode::BadRequest, "分解目标不能为空"));
    }
    let now = now_unix_ms();
    let mut dust_gained: u64 = 0;
    let mut salvaged_count: u32 = 0;

    for target in targets {
        match target {
            SalvageTarget::Equipment { item_uid } => {
                let row: Option<(String, String, i64, String)> = tx
                    .query_row(
                        "SELECT item_def_id, grade, tradable, location FROM items_equipment
                         WHERE item_id = ?1 AND owner_char_id = ?2 AND destroyed_epoch IS NULL",
                        params![*item_uid as i64, char_id as i64],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                    )
                    .optional()?;
                let Some((def_id, grade_s, tradable, loc)) = row else {
                    return Err(DbError::rejected(GameErrorCode::ItemNotFound, "装备不存在或已销毁"));
                };
                if loc != "bag" {
                    return Err(DbError::rejected(GameErrorCode::ItemLockedInTrade, "仅背包中未穿戴装备可分解"));
                }
                let def = data.items.resolve(&def_id).ok_or_else(|| {
                    DbError::rejected(GameErrorCode::InternalError, format!("未知装备定义 '{def_id}'"))
                })?;
                let grade = parse_grade(&grade_s)?;
                if tradable != 0 {
                    return Err(DbError::rejected(GameErrorCode::BadRequest, "可交易装备禁止分解"));
                }
                let yield_dust = compute_salvage_dust_yield(data, def, Some(grade), 1)
                    .map_err(|e| DbError::rejected(GameErrorCode::BadRequest, e.to_string()))?;
                let upd = tx.execute(
                    "UPDATE items_equipment
                     SET location = 'destroyed', version = version + 1, updated_at = ?1
                     WHERE item_id = ?2 AND owner_char_id = ?3 AND location = 'bag' AND destroyed_epoch IS NULL",
                    params![now, *item_uid as i64, char_id as i64],
                )?;
                if upd != 1 {
                    return Err(DbError::rejected(GameErrorCode::ItemLockedInTrade, "分解装备并发冲突"));
                }
                record_item_ledger_in_tx(
                    tx,
                    LedgerRecord {
                        char_id,
                        item_def_id: def.id.as_str(),
                        item_uid: Some(*item_uid),
                        container: "bag",
                        delta: -1,
                        balance_after: 0,
                        bound: tradable == 0,
                        reason: "salvage_destroy",
                        counterparty_char_id: None,
                        detail_json: &format!(r#"{{"dust":{yield_dust}}}"#),
                    },
                )?;
                dust_gained += yield_dust as u64;
                salvaged_count += 1;
            }
            SalvageTarget::Stack { item_def_id, bound, qty } => {
                if *qty == 0 {
                    return Err(DbError::rejected(GameErrorCode::BadRequest, "分解数量必须大于 0"));
                }
                let def = data.items.resolve(item_def_id).ok_or_else(|| {
                    DbError::rejected(GameErrorCode::BadRequest, format!("未知物品 '{item_def_id}'"))
                })?;
                if !*bound {
                    return Err(DbError::rejected(GameErrorCode::BadRequest, "仅绑定堆叠物品可分解"));
                }
                let total_yield = compute_salvage_dust_yield(data, def, def.fixed_grade, *qty)
                    .map_err(|e| DbError::rejected(GameErrorCode::BadRequest, e.to_string()))?;
                let b_int = if *bound { 1i64 } else { 0i64 };
                let upd = tx.execute(
                    "UPDATE character_inventory_stacks
                     SET count = count - ?1, updated_at = ?2
                     WHERE owner_char_id = ?3 AND container = 'bag' AND item_def_id = ?4 AND bound = ?5 AND count >= ?1",
                    params![*qty as i64, now, char_id as i64, def.id.as_str(), b_int],
                )?;
                if upd != 1 {
                    return Err(DbError::rejected(GameErrorCode::InsufficientCurrency, "待分解堆叠物品数量不足"));
                }
                let bal: i64 = tx
                    .query_row(
                        "SELECT count FROM character_inventory_stacks
                         WHERE owner_char_id = ?1 AND container = 'bag' AND item_def_id = ?2 AND bound = ?3",
                        params![char_id as i64, def.id.as_str(), b_int],
                        |r| r.get(0),
                    )
                    .optional()?
                    .unwrap_or(0);
                if bal == 0 {
                    tx.execute(
                        "DELETE FROM character_inventory_stacks
                         WHERE owner_char_id = ?1 AND container = 'bag' AND item_def_id = ?2 AND bound = ?3 AND count = 0",
                        params![char_id as i64, def.id.as_str(), b_int],
                    )?;
                }
                sync_legacy_shadow_in_tx(tx, data, char_id, def)?;
                record_item_ledger_in_tx(
                    tx,
                    LedgerRecord {
                        char_id,
                        item_def_id: def.id.as_str(),
                        item_uid: None,
                        container: "bag",
                        delta: -(*qty as i64),
                        balance_after: bal,
                        bound: *bound,
                        reason: "salvage_destroy",
                        counterparty_char_id: None,
                        detail_json: &format!(r#"{{"dust":{total_yield}}}"#),
                    },
                )?;
                dust_gained += total_yield as u64;
                salvaged_count += *qty;
            }
        }
    }

    let granted = tx_grant_items(
        tx,
        data,
        char_id,
        &[ItemGrant::bound("mat_salvage_dust", dust_gained as u32)],
        "salvage_yield",
    )?;
    let total_dust = granted.first().map(|g| g.balance_after).unwrap_or(0);
    Ok(SalvageOutcome { dust_gained, total_dust, salvaged_count })
}
