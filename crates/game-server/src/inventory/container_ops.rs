//! Authoritative container / chest / pouch / choice-box opening engine (`tx_open_container`).
//!
//! Guarantees single-transaction ACID atomicity across single & batch (`<= 50`) opens:
//! consumes container stack -> rolls validated `RandomPool` or verifies allowlisted `PlayerChoice`
//! -> atomically grants rewards via `InventoryService::tx_grant_items` -> records `item_ledger_logs`
//! and `audit_logs` -> returns structured `RewardGrantView` breakdown + Chinese summary for clients.

use std::collections::BTreeMap;

use game_data::{ContainerMode, GameData, ItemDomainRef, MAX_BATCH_OPEN_QTY};
use shared_proto::GameErrorCode;

use crate::db::{now_unix_ms, params, DbError, TursoTx};
use crate::loot::{tx_dispatch_loot_table, tx_grant_structured_rewards, LootContext, RewardGrantView};

use super::stack_ops::tx_consume_items;
use super::{ItemCost, ItemGrant};

/// Detailed opening receipt returned to WS gateway / CLI / client UI feedback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenContainerOutcome {
    pub container_item_def_id: String,
    pub container_name: String,
    pub qty_opened: u32,
    pub rewards: Vec<RewardGrantView>,
    pub summary: String,
    pub s_grade_alert: Option<String>,
}

/// Atomically consume `qty` (`1..=50`) of `item_def_id` from `bag`, expand its declarative
/// `containers.toml` rule (`RandomPool` or `PlayerChoice`), grant all rewards inside the exact
/// same Turso transaction, and write complete audit trail!
pub fn tx_open_container(
    tx: &TursoTx<'_>,
    data: &GameData,
    char_id: u64,
    item_def_id: &str,
    qty: u32,
    choice_item_def_id: Option<&str>,
    seed: u64,
) -> Result<OpenContainerOutcome, DbError> {
    if qty == 0 {
        return Err(DbError::rejected(
            GameErrorCode::BadRequest,
            "开启数量必须大于 0",
        ));
    }
    let def = data.items.resolve(item_def_id).ok_or_else(|| {
        DbError::rejected(
            GameErrorCode::BadRequest,
            format!("未知宝箱/容器物品 '{item_def_id}'"),
        )
    })?;
    let ItemDomainRef::Container { container_id } = &def.domain_ref else {
        return Err(DbError::rejected(
            GameErrorCode::BadRequest,
            format!("物品「{}」不是可开启的宝箱或礼袋", def.name),
        ));
    };
    let rule = data.containers.get(container_id).ok_or_else(|| {
        DbError::rejected(
            GameErrorCode::BadRequest,
            format!("容器 '{}' 未配置开启规则", container_id),
        )
    })?;
    let max_batch = rule.max_batch_open.min(MAX_BATCH_OPEN_QTY);
    if qty > max_batch {
        return Err(DbError::rejected(
            GameErrorCode::BadRequest,
            format!("单次批量开启「{}」不可超过 {} 个（请求 {}）", def.name, max_batch, qty),
        ));
    }

    // 1. Validate choice preconditions BEFORE touching inventory (rollback-safe either way)
    let validated_choice = match &rule.mode {
        ContainerMode::RandomPool { .. } | ContainerMode::FixedBundle { .. } => {
            if choice_item_def_id.is_some() {
                return Err(DbError::rejected(
                    GameErrorCode::BadRequest,
                    format!("「{}」为固定/随机礼袋宝箱，无需指定自选物品", def.name),
                ));
            }
            None
        }
        ContainerMode::PlayerChoice { options } => {
            let raw_choice = choice_item_def_id.ok_or_else(|| {
                DbError::rejected(
                    GameErrorCode::BadRequest,
                    format!("开启自选匣「{}」必须指定一个候选物品", def.name),
                )
            })?;
            let canonical_choice = data
                .items
                .resolve(raw_choice)
                .map(|d| d.id.as_str())
                .unwrap_or(raw_choice);
            let matched = options
                .iter()
                .find(|o| o.item_def_id == canonical_choice)
                .ok_or_else(|| {
                    DbError::rejected(
                        GameErrorCode::BadRequest,
                        format!("非法自选目标 '{raw_choice}'，不在「{}」候选清单内", def.name),
                    )
                })?;
            Some(matched)
        }
    };

    // 2. Atomically consume `qty` container items from `bag` (bound-first; rolls back if insufficient!)
    let consume_reason = format!("open_container:{container_id}");
    tx_consume_items(
        tx,
        data,
        char_id,
        &[ItemCost::bag(def.id.as_str(), qty)],
        &consume_reason,
    )?;

    // 3. Expand & grant all rewards inside the exact same transaction
    let mut all_rewards: Vec<RewardGrantView> = Vec::new();
    let mut s_grade_alert: Option<String> = None;
    let source_key = format!("container:{container_id}");

    match &rule.mode {
        ContainerMode::RandomPool { loot_table_id } => {
            for idx in 0..qty {
                let roll_seed = seed
                    ^ char_id.wrapping_mul(0x9E37_79B9)
                    ^ (u64::from(idx).wrapping_mul(0x517C_C1B7));
                let out = tx_dispatch_loot_table(
                    tx,
                    data,
                    char_id,
                    loot_table_id,
                    LootContext::new(&source_key, roll_seed),
                )?;
                if s_grade_alert.is_none() {
                    s_grade_alert = out.s_grade_alert;
                }
                all_rewards.extend(out.grants);
            }
        }
        ContainerMode::PlayerChoice { .. } => {
            let opt = validated_choice.expect("validated player choice option");
            let total_qty = opt.qty.checked_mul(qty).ok_or_else(|| {
                DbError::rejected(GameErrorCode::BadRequest, "开启奖励数量溢出")
            })?;
            let mut grant = ItemGrant::new(&opt.item_def_id, total_qty);
            grant.grade_override = opt.grade;
            grant.initial_charges = opt.initial_charges;
            grant.bound_override = opt.bound_override;
            let out = tx_grant_structured_rewards(tx, data, char_id, &source_key, &[grant])?;
            s_grade_alert = out.s_grade_alert;
            all_rewards.extend(out.grants);
        }
        ContainerMode::FixedBundle { grants } => {
            let mut bundle_grants = Vec::with_capacity(grants.len());
            for opt in grants {
                let total_qty = opt.qty.checked_mul(qty).ok_or_else(|| {
                    DbError::rejected(GameErrorCode::BadRequest, "开启奖励数量溢出")
                })?;
                let mut grant = ItemGrant::new(&opt.item_def_id, total_qty);
                grant.grade_override = opt.grade;
                grant.initial_charges = opt.initial_charges;
                grant.bound_override = opt.bound_override;
                bundle_grants.push(grant);
            }
            let out = tx_grant_structured_rewards(tx, data, char_id, &source_key, &bundle_grants)?;
            s_grade_alert = out.s_grade_alert;
            all_rewards.extend(out.grants);
        }
    }

    // 4. Write summary audit entry into `audit_logs`
    let summary = format_container_summary(&def.name, qty, &all_rewards);
    let reward_summary_json = serde_json::to_string(
        &all_rewards
            .iter()
            .map(|r| (&r.item_def_id, r.qty, r.item_uid))
            .collect::<Vec<_>>(),
    )?;
    tx.execute(
        "INSERT INTO audit_logs (action_type, actor_char_id, entity_id, detail_json, created_at)
         VALUES ('container_opened', ?1, NULL, ?2, ?3)",
        params![
            char_id as i64,
            format!(
                r#"{{"container_id":"{}","qty":{},"rewards":{}}}"#,
                container_id, qty, reward_summary_json
            ),
            now_unix_ms()
        ],
    )?;

    Ok(OpenContainerOutcome {
        container_item_def_id: def.id.as_str().to_string(),
        container_name: def.name.clone(),
        qty_opened: qty,
        rewards: all_rewards,
        summary,
        s_grade_alert,
    })
}

/// Aggregate repeated stackable rewards for clean client feedback display (e.g. batch ×50).
fn format_container_summary(container_name: &str, qty: u32, rewards: &[RewardGrantView]) -> String {
    let mut totals: BTreeMap<String, u32> = BTreeMap::new();
    for r in rewards {
        *totals.entry(r.name.clone()).or_insert(0) += r.qty;
    }
    let parts: Vec<String> = totals
        .into_iter()
        .map(|(name, total)| format!("{name} ×{total}"))
        .collect();
    if parts.is_empty() {
        format!("开启「{container_name}」×{qty}")
    } else {
        format!("开启「{container_name}」×{qty}，获得：{}", parts.join("、"))
    }
}
