//! ACID executors for Equipment Forging & Alchemy Brewing.

use game_data::GameData;
use shared_proto::{GameErrorCode, WireLifeActionKind};
use xianlife::bonus_curve::rank_badge_label;
use xianlife::craft::alchemy::execute_alchemy;
use game_core::{
    compute_guaranteed_min_grade, compute_sacrifice_value, empty_forge_sacrifice_pool,
    has_active_sacrifice,
};
use xianlife::craft::equip_forge::execute_equip_forge_with_floor;
use xianlife::ports::{CraftContext, LifeSkillKind};

use crate::db::{grade_str, now_unix_ms, params, Database, DbError, TursoTx};
use crate::equip_forge::{consume_forge_sacrifice_pool_in_tx, load_forge_sacrifice_pool_in_tx};
use crate::inventory::{tx_consume_items, tx_grant_items, tx_mint_unique_instance, ItemCost, ItemGrant};
use crate::life_adapter::craft_tx::{debit_silver_in_tx, read_silver_in_tx, LifeActionExecResult};
use crate::life_adapter::profile::build_life_profile_view_in_tx;
use crate::life_adapter::{
    cached_life_spec, compute_live_bonus_in_tx, load_full_life_profile_in_tx, map_life_err,
    read_bag_material_map_in_tx, save_life_profile_in_tx,
};

/// Execute Equipment Forging inside an already-open ACID transaction.
#[allow(clippy::too_many_arguments)]
pub fn execute_forge_equip_in_tx(
    tx: &TursoTx<'_>,
    data: &GameData,
    crafter_char_id: u64,
    payer_char_id: u64,
    recipient_char_id: u64,
    recipe_id: &str,
    appearance_id: &str,
    is_commission: bool,
    seed: u64,
) -> Result<LifeActionExecResult, DbError> {
    let spec = cached_life_spec(data);
    let now_ms = now_unix_ms();
    let (profile, crafter_name, version) =
        load_full_life_profile_in_tx(tx, spec, crafter_char_id, now_ms)?;
    let bonus = compute_live_bonus_in_tx(tx, spec, &profile)?;
    let silver = read_silver_in_tx(tx, payer_char_id)?;
    let mats = read_bag_material_map_in_tx(tx, payer_char_id)?;

    // Self-forging draws from the character's persistent forge sacrifice pool (`打造祭炼`);
    // commissions never consume the crafter's personal sacrifice pool.
    let preview_pool = if is_commission {
        empty_forge_sacrifice_pool()
    } else {
        load_forge_sacrifice_pool_in_tx(tx, crafter_char_id)?
    };
    let min_grade = compute_guaranteed_min_grade(preview_pool);

    let ctx = CraftContext {
        crafter_profile: profile,
        crafter_name,
        bonus,
        is_commission,
        seed,
    };
    let outcome = execute_equip_forge_with_floor(
        spec,
        data,
        &ctx,
        recipe_id,
        appearance_id,
        silver,
        &mats,
        min_grade,
    )
    .map_err(map_life_err)?;

    let (consumed_pool, _) = if !is_commission && has_active_sacrifice(preview_pool) {
        consume_forge_sacrifice_pool_in_tx(tx, crafter_char_id)?
    } else {
        (empty_forge_sacrifice_pool(), None)
    };

    debit_silver_in_tx(tx, payer_char_id, outcome.silver_spent)?;
    let costs: Vec<ItemCost> = outcome
        .consumed_materials
        .iter()
        .map(|m| ItemCost::bag(m.item_id.clone(), m.count))
        .collect();
    tx_consume_items(tx, data, payer_char_id, &costs, "life_forge_equip")?;

    let equip_def = data
        .items
        .for_equipment_appearance(&outcome.appearance_id)
        .ok_or_else(|| {
            DbError::rejected(GameErrorCode::InternalError, "未找到装备外观对应物品定义")
        })?;
    let minted = tx_mint_unique_instance(
        tx,
        data,
        recipient_char_id,
        equip_def,
        Some(outcome.grade),
        Some(!outcome.is_tradable),
        None,
        "life_forge_equip",
    )?;
    let equip_uid = minted.item_uid.ok_or_else(|| {
        DbError::rejected(GameErrorCode::InternalError, "铸造装备缺少 ItemUid")
    })?;

    if let Some(ins) = &outcome.inscription {
        let badge_label = rank_badge_label(LifeSkillKind::EquipForge, ins.badge);
        tx.execute(
            "UPDATE items_equipment SET crafter_name = ?1, crafter_badge = ?2 WHERE item_id = ?3",
            params![ins.crafter_name.as_str(), badge_label, equip_uid as i64],
        )?;
    }

    save_life_profile_in_tx(tx, &outcome.next_profile, version, now_ms)?;
    tx.execute(
        "INSERT INTO audit_logs (action_type, actor_char_id, target_char_id, entity_id, detail_json, created_at)
         VALUES ('life_forge_equip', ?1, ?2, ?3, ?4, ?5)",
        params![
            crafter_char_id as i64,
            recipient_char_id as i64,
            equip_uid as i64,
            format!(
                r#"{{"recipe":"{}","appearance":"{}","grade":"{}","vigor":{},"score":{},"bonus_bps":{},"commission":{},"guaranteed_min_grade":{},"sacrifice_value":{}}}"#,
                outcome.recipe_id,
                outcome.appearance_id,
                grade_str(outcome.grade),
                outcome.vigor_spent,
                outcome.score_gained,
                outcome.bonus_bps_applied,
                is_commission,
                min_grade
                    .map(|g| format!(r#""{}""#, grade_str(g)))
                    .unwrap_or_else(|| "null".to_string()),
                compute_sacrifice_value(consumed_pool)
            ),
            now_ms
        ],
    )?;

    let next_view = build_life_profile_view_in_tx(tx, data, crafter_char_id, now_ms)?;
    Ok(LifeActionExecResult {
        action: WireLifeActionKind::ForgeEquip,
        vigor_spent: outcome.vigor_spent,
        score_gained: outcome.score_gained,
        bonus_bps_applied: outcome.bonus_bps_applied,
        result_grade: Some(outcome.grade),
        created_uid: Some(equip_uid),
        output_item_def_id: Some(equip_def.id.as_str().to_string()),
        output_quantity: 1,
        double_yield_triggered: false,
        summary: match min_grade {
            Some(floor) => format!(
                "锻造成功：{}（{}品｜祭炼保底≥{}品），消耗精力 {}，获得神匠积分 +{}",
                outcome.appearance_name,
                outcome.grade.zh_name(),
                floor.zh_name(),
                outcome.vigor_spent,
                outcome.score_gained
            ),
            None => format!(
                "锻造成功：{}（{}品），消耗精力 {}，获得神匠积分 +{}",
                outcome.appearance_name,
                outcome.grade.zh_name(),
                outcome.vigor_spent,
                outcome.score_gained
            ),
        },
        profile: next_view,
    })
}

/// Standalone self-craft transaction for Equipment Forging.
pub fn execute_forge_equip_tx(
    db: &Database,
    data: &GameData,
    char_id: u64,
    recipe_id: &str,
    appearance_id: &str,
    seed: u64,
) -> Result<LifeActionExecResult, DbError> {
    let (res, _) = execute_forge_equip_tx_with_sacrifice_flag(
        db,
        data,
        char_id,
        recipe_id,
        appearance_id,
        seed,
    )?;
    Ok(res)
}

/// Standalone self-craft transaction returning `(LifeActionExecResult, sacrifice_consumed)`.
pub fn execute_forge_equip_tx_with_sacrifice_flag(
    db: &Database,
    data: &GameData,
    char_id: u64,
    recipe_id: &str,
    appearance_id: &str,
    seed: u64,
) -> Result<(LifeActionExecResult, bool), DbError> {
    db.with_immediate_tx(|tx| {
        let had_sacrifice = has_active_sacrifice(load_forge_sacrifice_pool_in_tx(tx, char_id)?);
        let res = execute_forge_equip_in_tx(
            tx,
            data,
            char_id,
            char_id,
            char_id,
            recipe_id,
            appearance_id,
            false,
            seed,
        )?;
        Ok((res, had_sacrifice))
    })
}

/// Execute Alchemy Brewing inside an already-open ACID transaction.
#[allow(clippy::too_many_arguments)]
pub fn execute_brew_medicine_in_tx(
    tx: &TursoTx<'_>,
    data: &GameData,
    crafter_char_id: u64,
    payer_char_id: u64,
    recipient_char_id: u64,
    recipe_id: &str,
    is_commission: bool,
    seed: u64,
) -> Result<LifeActionExecResult, DbError> {
    let spec = cached_life_spec(data);
    let now_ms = now_unix_ms();
    let (profile, crafter_name, version) =
        load_full_life_profile_in_tx(tx, spec, crafter_char_id, now_ms)?;
    let bonus = compute_live_bonus_in_tx(tx, spec, &profile)?;
    let silver = read_silver_in_tx(tx, payer_char_id)?;
    let mats = read_bag_material_map_in_tx(tx, payer_char_id)?;

    let ctx = CraftContext {
        crafter_profile: profile,
        crafter_name,
        bonus,
        is_commission,
        seed,
    };
    let outcome = execute_alchemy(spec, data, &ctx, recipe_id, silver, &mats).map_err(map_life_err)?;

    debit_silver_in_tx(tx, payer_char_id, outcome.silver_spent)?;
    let costs: Vec<ItemCost> = outcome
        .consumed_materials
        .iter()
        .map(|m| ItemCost::bag(m.item_id.clone(), m.count))
        .collect();
    tx_consume_items(tx, data, payer_char_id, &costs, "life_brew_medicine")?;

    if !outcome.refunded_materials.is_empty() {
        let refunds: Vec<ItemGrant> = outcome
            .refunded_materials
            .iter()
            .map(|m| ItemGrant::new(m.item_id.clone(), m.count))
            .collect();
        tx_grant_items(tx, data, payer_char_id, &refunds, "life_alchemy_refund")?;
    }

    let out_def_id = if let Some(med_id) = &outcome.output_medicine_id {
        data.items
            .for_medicine(med_id)
            .map(|d| d.id.as_str().to_string())
            .unwrap_or_else(|| outcome.output_item_id.clone())
    } else {
        outcome.output_item_id.clone()
    };
    let mut main_grant = ItemGrant::new(out_def_id.clone(), outcome.output_quantity);
    main_grant.bound_override = Some(!outcome.is_tradable);
    let mut grants = vec![main_grant];
    if let Some(bound_bonus_id) = &outcome.bonus_bound_item_id {
        grants.push(ItemGrant::bound(bound_bonus_id.clone(), 1));
    }
    tx_grant_items(tx, data, recipient_char_id, &grants, "life_brew_medicine")?;

    save_life_profile_in_tx(tx, &outcome.next_profile, version, now_ms)?;
    tx.execute(
        "INSERT INTO audit_logs (action_type, actor_char_id, target_char_id, entity_id, detail_json, created_at)
         VALUES ('life_brew_medicine', ?1, ?2, ?1, ?3, ?4)",
        params![
            crafter_char_id as i64,
            recipient_char_id as i64,
            format!(
                r#"{{"recipe":"{}","item":"{}","qty":{},"double":{},"upgraded":{},"vigor":{},"score":{},"commission":{}}}"#,
                outcome.recipe_id,
                out_def_id,
                outcome.output_quantity,
                outcome.double_yield_triggered,
                outcome.upgraded_grade,
                outcome.vigor_spent,
                outcome.score_gained,
                is_commission
            ),
            now_ms
        ],
    )?;

    let next_view = build_life_profile_view_in_tx(tx, data, crafter_char_id, now_ms)?;
    Ok(LifeActionExecResult {
        action: WireLifeActionKind::BrewMedicine,
        vigor_spent: outcome.vigor_spent,
        score_gained: outcome.score_gained,
        bonus_bps_applied: outcome.bonus_bps_applied,
        result_grade: Some(outcome.output_grade),
        created_uid: None,
        output_item_def_id: Some(out_def_id),
        output_quantity: outcome.output_quantity,
        double_yield_triggered: outcome.double_yield_triggered,
        summary: format!(
            "炼丹成炉：产出 ×{}（{}品），消耗精力 {}，获得丹圣积分 +{}",
            outcome.output_quantity,
            outcome.output_grade.zh_name(),
            outcome.vigor_spent,
            outcome.score_gained
        ),
        profile: next_view,
    })
}

/// Standalone self-craft transaction for Alchemy Brewing.
pub fn execute_brew_medicine_tx(
    db: &Database,
    data: &GameData,
    char_id: u64,
    recipe_id: &str,
    seed: u64,
) -> Result<LifeActionExecResult, DbError> {
    db.with_immediate_tx(|tx| {
        execute_brew_medicine_in_tx(tx, data, char_id, char_id, char_id, recipe_id, false, seed)
    })
}

