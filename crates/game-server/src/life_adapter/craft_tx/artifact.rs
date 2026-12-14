//! ACID executors for Artifact Casting & Spirit Essence Refinement.

use game_data::GameData;
use shared_proto::{GameErrorCode, WireLifeActionKind};
use xianlife::craft::artifact_craft::{execute_artifact_craft, execute_refine_essence};
use xianlife::ports::CraftContext;

use crate::db::{grade_str, now_unix_ms, params, Database, DbError, TursoTx};
use crate::inventory::{tx_consume_items, tx_grant_items, tx_mint_unique_instance, ItemCost, ItemGrant};
use crate::life_adapter::craft_tx::{debit_silver_in_tx, read_silver_in_tx, LifeActionExecResult};
use crate::life_adapter::profile::build_life_profile_view_in_tx;
use crate::life_adapter::{
    cached_life_spec, compute_live_bonus_in_tx, load_full_life_profile_in_tx, map_life_err,
    read_bag_material_map_in_tx, save_life_profile_in_tx,
};

/// Execute Artifact Casting inside an already-open ACID transaction.
#[allow(clippy::too_many_arguments)]
pub fn execute_craft_artifact_in_tx(
    tx: &TursoTx<'_>,
    data: &GameData,
    crafter_char_id: u64,
    payer_char_id: u64,
    recipient_char_id: u64,
    recipe_id: &str,
    artifact_id: &str,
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
    let outcome = execute_artifact_craft(spec, data, &ctx, recipe_id, artifact_id, silver, &mats)
        .map_err(map_life_err)?;

    debit_silver_in_tx(tx, payer_char_id, outcome.silver_spent)?;
    let costs: Vec<ItemCost> = outcome
        .consumed_materials
        .iter()
        .map(|m| ItemCost::bag(m.item_id.clone(), m.count))
        .collect();
    tx_consume_items(tx, data, payer_char_id, &costs, "life_craft_artifact")?;

    let art_def = data.items.for_artifact(&outcome.artifact_id).ok_or_else(|| {
        DbError::rejected(GameErrorCode::InternalError, "未找到法器对应物品定义")
    })?;
    let minted = tx_mint_unique_instance(
        tx,
        data,
        recipient_char_id,
        art_def,
        Some(outcome.grade),
        Some(!outcome.is_tradable),
        Some(outcome.initial_charges),
        "life_craft_artifact",
    )?;
    let art_uid = minted.item_uid.ok_or_else(|| {
        DbError::rejected(GameErrorCode::InternalError, "铸炼法器缺少 ItemUid")
    })?;

    save_life_profile_in_tx(tx, &outcome.next_profile, version, now_ms)?;
    tx.execute(
        "INSERT INTO audit_logs (action_type, actor_char_id, target_char_id, entity_id, detail_json, created_at)
         VALUES ('life_craft_artifact', ?1, ?2, ?3, ?4, ?5)",
        params![
            crafter_char_id as i64,
            recipient_char_id as i64,
            art_uid as i64,
            format!(
                r#"{{"recipe":"{}","artifact":"{}","grade":"{}","charges":{},"vigor":{},"score":{},"commission":{}}}"#,
                outcome.recipe_id,
                outcome.artifact_id,
                grade_str(outcome.grade),
                outcome.initial_charges,
                outcome.vigor_spent,
                outcome.score_gained,
                is_commission
            ),
            now_ms
        ],
    )?;

    let next_view = build_life_profile_view_in_tx(tx, data, crafter_char_id, now_ms)?;
    Ok(LifeActionExecResult {
        action: WireLifeActionKind::CraftArtifact,
        vigor_spent: outcome.vigor_spent,
        score_gained: outcome.score_gained,
        bonus_bps_applied: outcome.bonus_bps_applied,
        result_grade: Some(outcome.grade),
        created_uid: Some(art_uid),
        output_item_def_id: Some(art_def.id.as_str().to_string()),
        output_quantity: 1,
        double_yield_triggered: false,
        summary: format!(
            "法器铸成：{}（{}品，初始灵韵 {}/{}），获得天工积分 +{}",
            outcome.artifact_name,
            outcome.grade.zh_name(),
            outcome.initial_charges,
            outcome.max_charges,
            outcome.score_gained
        ),
        profile: next_view,
    })
}

/// Standalone self-craft transaction for Artifact Casting.
pub fn execute_craft_artifact_tx(
    db: &Database,
    data: &GameData,
    char_id: u64,
    recipe_id: &str,
    artifact_id: &str,
    seed: u64,
) -> Result<LifeActionExecResult, DbError> {
    db.with_immediate_tx(|tx| {
        execute_craft_artifact_in_tx(
            tx,
            data,
            char_id,
            char_id,
            char_id,
            recipe_id,
            artifact_id,
            false,
            seed,
        )
    })
}

/// Execute Spirit Essence Refinement inside an already-open ACID transaction.
#[allow(clippy::too_many_arguments)]
pub fn execute_refine_essence_in_tx(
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
    let outcome =
        execute_refine_essence(spec, data, &ctx, recipe_id, silver, &mats).map_err(map_life_err)?;

    debit_silver_in_tx(tx, payer_char_id, outcome.silver_spent)?;
    let costs: Vec<ItemCost> = outcome
        .consumed_materials
        .iter()
        .map(|m| ItemCost::bag(m.item_id.clone(), m.count))
        .collect();
    tx_consume_items(tx, data, payer_char_id, &costs, "life_refine_essence")?;

    let mut grant = ItemGrant::new(outcome.output_item_id.clone(), outcome.output_quantity);
    grant.bound_override = Some(!outcome.is_tradable);
    tx_grant_items(tx, data, recipient_char_id, &[grant], "life_refine_essence")?;

    save_life_profile_in_tx(tx, &outcome.next_profile, version, now_ms)?;
    tx.execute(
        "INSERT INTO audit_logs (action_type, actor_char_id, target_char_id, entity_id, detail_json, created_at)
         VALUES ('life_refine_essence', ?1, ?2, ?1, ?3, ?4)",
        params![
            crafter_char_id as i64,
            recipient_char_id as i64,
            format!(
                r#"{{"recipe":"{}","item":"{}","qty":{},"extra":{},"vigor":{},"score":{},"commission":{}}}"#,
                outcome.recipe_id,
                outcome.output_item_id,
                outcome.output_quantity,
                outcome.extra_essence_triggered,
                outcome.vigor_spent,
                outcome.score_gained,
                is_commission
            ),
            now_ms
        ],
    )?;

    let next_view = build_life_profile_view_in_tx(tx, data, crafter_char_id, now_ms)?;
    Ok(LifeActionExecResult {
        action: WireLifeActionKind::RefineArtifactEssence,
        vigor_spent: outcome.vigor_spent,
        score_gained: outcome.score_gained,
        bonus_bps_applied: outcome.bonus_bps_applied,
        result_grade: Some(outcome.output_grade),
        created_uid: None,
        output_item_def_id: Some(outcome.output_item_id),
        output_quantity: outcome.output_quantity,
        double_yield_triggered: outcome.extra_essence_triggered,
        summary: format!(
            "灵韵凝炼完成：产出 ×{}，获得天工积分 +{}",
            outcome.output_quantity, outcome.score_gained
        ),
        profile: next_view,
    })
}

/// Standalone self-craft transaction for Spirit Essence Refinement.
pub fn execute_refine_essence_tx(
    db: &Database,
    data: &GameData,
    char_id: u64,
    recipe_id: &str,
    seed: u64,
) -> Result<LifeActionExecResult, DbError> {
    db.with_immediate_tx(|tx| {
        execute_refine_essence_in_tx(tx, data, char_id, char_id, char_id, recipe_id, false, seed)
    })
}
