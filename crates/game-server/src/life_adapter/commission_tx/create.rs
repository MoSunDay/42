//! Dual-lock 仙坊代工委造 escrow order creation (`create_commission_tx`).

use game_data::GameData;
use shared_proto::{
    GameErrorCode, LifeCommissionPayload, LifeCommissionView, WireCommissionStatus,
};
use xianlife::commission::{validate_create_commission, CreateCommissionCheck};
use xianlife::craft::beast_taming::{RECIPE_TAME_FUSE_PETS, RECIPE_TAME_LEARN_BOOK};
use xianlife::craft::equip_forge::collect_equip_forge_materials;
use xianlife::ports::{life_skill_key, required_profession_for_action, LifeActionKind};
use xianlife::spec::find_recipe;

use crate::db::{now_unix_ms, params, Database, DbError, OptionalExtension, TursoTx};
use crate::inventory::{tx_consume_items, ItemCost};
use crate::life_adapter::commission_tx::{
    action_key, domain_action_to_wire, EscrowBundle, EscrowedStackItem,
};
use crate::life_adapter::craft_tx::{debit_silver_in_tx, read_silver_in_tx};
use crate::life_adapter::taming_tx::{available_pet_book_in_tx, load_taming_pet_in_tx};
use crate::life_adapter::{cached_life_spec, domain_skill_to_wire, map_life_err};

fn payload_action_and_recipe(payload: &LifeCommissionPayload) -> (LifeActionKind, &str) {
    match payload {
        LifeCommissionPayload::ForgeEquip { recipe_id, .. } => {
            (LifeActionKind::ForgeEquip, recipe_id.as_str())
        }
        LifeCommissionPayload::BrewMedicine { recipe_id } => {
            (LifeActionKind::BrewMedicine, recipe_id.as_str())
        }
        LifeCommissionPayload::CraftArtifact { recipe_id, .. } => {
            (LifeActionKind::CraftArtifact, recipe_id.as_str())
        }
        LifeCommissionPayload::RefineArtifactEssence { recipe_id } => {
            (LifeActionKind::RefineArtifactEssence, recipe_id.as_str())
        }
        LifeCommissionPayload::TameLearnBook { .. } => {
            (LifeActionKind::TameLearnBook, RECIPE_TAME_LEARN_BOOK)
        }
        LifeCommissionPayload::TameFusePets { .. } => {
            (LifeActionKind::TameFusePets, RECIPE_TAME_FUSE_PETS)
        }
    }
}

/// Atomically create a 仙坊代工委造 escrow order, locking silver, materials/book, and pets.
pub fn create_commission_tx(
    db: &Database,
    data: &GameData,
    client_char_id: u64,
    target_crafter_char_id: Option<u64>,
    fee_silver: u64,
    payload: LifeCommissionPayload,
) -> Result<LifeCommissionView, DbError> {
    create_commission_tx_at(
        db,
        data,
        client_char_id,
        target_crafter_char_id,
        fee_silver,
        payload,
        now_unix_ms(),
    )
}

/// Time-injectable commission creator for deterministic expiry testing.
pub fn create_commission_tx_at(
    db: &Database,
    data: &GameData,
    client_char_id: u64,
    target_crafter_char_id: Option<u64>,
    fee_silver: u64,
    payload: LifeCommissionPayload,
    now_ms: i64,
) -> Result<LifeCommissionView, DbError> {
    let spec = cached_life_spec(data);
    let (action, recipe_id) = payload_action_and_recipe(&payload);
    let profession = required_profession_for_action(action);
    let recipe = find_recipe(spec, recipe_id)
        .ok_or_else(|| DbError::rejected(GameErrorCode::BadRequest, format!("未知代工配方 '{recipe_id}'")))?;
    if recipe.profession != profession || recipe.action != action {
        return Err(DbError::rejected(GameErrorCode::BadRequest, "代工配方与动作不匹配"));
    }

    db.with_immediate_tx(|tx| {
        let client_name: String = tx
            .query_row(
                "SELECT name FROM characters WHERE char_id = ?1",
                params![client_char_id as i64],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| DbError::rejected(GameErrorCode::CharacterNotFound, "委托角色不存在"))?;
        let available_silver = read_silver_in_tx(tx, client_char_id)?;

        let plan = validate_create_commission(
            spec,
            &CreateCommissionCheck {
                client_char_id,
                target_crafter_char_id,
                profession,
                action,
                fee_silver,
                recipe_silver_cost: recipe.silver_cost,
                vigor_cost: recipe.vigor_cost,
                available_client_silver: available_silver,
                now_ms,
            },
        )
        .map_err(map_life_err)?;

        let mut escrowed_items: Vec<EscrowedStackItem> = Vec::new();
        let mut locked_pet_ids: Vec<u64> = Vec::new();

        match &payload {
            LifeCommissionPayload::ForgeEquip {
                recipe_id,
                appearance_id,
            } => {
                let reqs = collect_equip_forge_materials(spec, data, recipe_id, appearance_id)
                    .map_err(map_life_err)?;
                let costs: Vec<ItemCost> = reqs
                    .iter()
                    .map(|m| ItemCost::bag(m.item_id.clone(), m.count))
                    .collect();
                let consumed = tx_consume_items(tx, data, client_char_id, &costs, "life_commission_escrow")?;
                for c in consumed {
                    escrowed_items.push(EscrowedStackItem {
                        item_def_id: c.item_def_id,
                        bound_qty: c.bound_consumed,
                        unbound_qty: c.unbound_consumed,
                        legacy_pet_book_skill: None,
                    });
                }
            }
            LifeCommissionPayload::BrewMedicine { .. }
            | LifeCommissionPayload::CraftArtifact { .. }
            | LifeCommissionPayload::RefineArtifactEssence { .. } => {
                if let LifeCommissionPayload::CraftArtifact { artifact_id, .. } = &payload {
                    if data.artifact(artifact_id).is_none() {
                        return Err(DbError::rejected(GameErrorCode::BadRequest, "未知法器 ID"));
                    }
                }
                let costs: Vec<ItemCost> = recipe
                    .materials
                    .iter()
                    .map(|m| ItemCost::bag(m.item_id.clone(), m.count))
                    .collect();
                let consumed = tx_consume_items(tx, data, client_char_id, &costs, "life_commission_escrow")?;
                for c in consumed {
                    escrowed_items.push(EscrowedStackItem {
                        item_def_id: c.item_def_id,
                        bound_qty: c.bound_consumed,
                        unbound_qty: c.unbound_consumed,
                        legacy_pet_book_skill: None,
                    });
                }
            }
            LifeCommissionPayload::TameLearnBook {
                pet_id,
                low_skill_id,
                ..
            } => {
                let pet = load_taming_pet_in_tx(tx, data, *pet_id)?;
                if pet.owner_char_id != client_char_id {
                    return Err(DbError::rejected(GameErrorCode::PetNotFound, "非本人灵兽不可委造打书"));
                }
                if pet.snapshot.burn_active || pet.locked_for_listing || pet.snapshot.locked_for_commission {
                    return Err(DbError::rejected(
                        GameErrorCode::CommissionLockedOrExpired,
                        "燃魂或已锁定灵兽不可委造打书",
                    ));
                }
                let (book_cnt, stack_def) =
                    available_pet_book_in_tx(tx, data, client_char_id, low_skill_id)?;
                if book_cnt == 0 {
                    return Err(DbError::rejected(
                        GameErrorCode::InsufficientCurrency,
                        "背包缺少对应低级灵诀书",
                    ));
                }
                if let Some(def_id) = stack_def {
                    let consumed = tx_consume_items(
                        tx,
                        data,
                        client_char_id,
                        &[ItemCost::bag(def_id, 1)],
                        "life_commission_escrow",
                    )?;
                    for c in consumed {
                        escrowed_items.push(EscrowedStackItem {
                            item_def_id: c.item_def_id,
                            bound_qty: c.bound_consumed,
                            unbound_qty: c.unbound_consumed,
                            legacy_pet_book_skill: None,
                        });
                    }
                } else {
                    tx.execute(
                        "UPDATE character_pet_books SET count = count - 1
                         WHERE char_id = ?1 AND skill_id = ?2 AND count >= 1",
                        params![client_char_id as i64, low_skill_id.as_str()],
                    )?;
                    escrowed_items.push(EscrowedStackItem {
                        item_def_id: low_skill_id.clone(),
                        bound_qty: 0,
                        unbound_qty: 1,
                        legacy_pet_book_skill: Some(low_skill_id.clone()),
                    });
                }
                lock_pet_for_commission_in_tx(tx, client_char_id, *pet_id, now_ms)?;
                locked_pet_ids.push(*pet_id);
            }
            LifeCommissionPayload::TameFusePets {
                main_pet_id,
                sub_pet_id,
            } => {
                if main_pet_id == sub_pet_id {
                    return Err(DbError::rejected(GameErrorCode::BadRequest, "主副宠不可相同"));
                }
                for &pid in &[*main_pet_id, *sub_pet_id] {
                    let pet = load_taming_pet_in_tx(tx, data, pid)?;
                    if pet.owner_char_id != client_char_id {
                        return Err(DbError::rejected(GameErrorCode::PetNotFound, "非本人灵兽不可委造炼妖"));
                    }
                    if pet.snapshot.burn_active || pet.locked_for_listing || pet.snapshot.locked_for_commission {
                        return Err(DbError::rejected(
                            GameErrorCode::CommissionLockedOrExpired,
                            "燃魂或已锁定灵兽不可委造炼妖",
                        ));
                    }
                    lock_pet_for_commission_in_tx(tx, client_char_id, pid, now_ms)?;
                    locked_pet_ids.push(pid);
                }
            }
        }

        debit_silver_in_tx(tx, client_char_id, plan.total_escrow_silver)?;
        let escrow_bundle = EscrowBundle {
            fee_silver: plan.fee_silver,
            recipe_silver: plan.recipe_silver_cost,
            items: escrowed_items,
        };
        let payload_json = serde_json::to_string(&payload)?;
        let escrow_json = serde_json::to_string(&escrow_bundle)?;
        let pets_json = serde_json::to_string(&locked_pet_ids)?;

        tx.execute(
            "INSERT INTO life_commissions (
                client_char_id, target_crafter_char_id, accepted_crafter_char_id,
                profession, action_kind, payload_json, escrow_silver, escrow_items_json,
                locked_pet_ids_json, vigor_cost, status, result_json, expires_at, version, created_at, updated_at
             ) VALUES (?1, ?2, NULL, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'open', NULL, ?10, 1, ?11, ?11)",
            params![
                client_char_id as i64,
                target_crafter_char_id.map(|id| id as i64),
                life_skill_key(profession),
                action_key(action),
                payload_json,
                plan.total_escrow_silver as i64,
                escrow_json,
                pets_json,
                recipe.vigor_cost as i64,
                plan.expires_at_ms,
                now_ms
            ],
        )?;
        let commission_id: i64 = tx.query_row("SELECT last_insert_rowid()", (), |r| r.get(0))?;

        tx.execute(
            "INSERT INTO audit_logs (action_type, actor_char_id, entity_id, detail_json, created_at)
             VALUES ('life_commission_created', ?1, ?2, ?3, ?4)",
            params![
                client_char_id as i64,
                commission_id,
                format!(
                    r#"{{"profession":"{}","action":"{}","fee":{},"escrow":{}}}"#,
                    life_skill_key(profession),
                    action_key(action),
                    plan.fee_silver,
                    plan.total_escrow_silver
                ),
                now_ms
            ],
        )?;

        Ok(LifeCommissionView {
            commission_id: commission_id as u64,
            client_char_id,
            client_name,
            target_crafter_char_id,
            profession: domain_skill_to_wire(profession),
            action: domain_action_to_wire(action),
            payload: payload.clone(),
            fee_silver: plan.fee_silver,
            vigor_cost: recipe.vigor_cost,
            status: WireCommissionStatus::Open,
            expires_at_ms: plan.expires_at_ms,
            created_at_ms: now_ms,
        })
    })
}

fn lock_pet_for_commission_in_tx(
    tx: &TursoTx<'_>,
    owner_char_id: u64,
    pet_id: u64,
    now_ms: i64,
) -> Result<(), DbError> {
    let upd = tx.execute(
        "UPDATE character_pets
         SET locked_for_commission = 1, version = version + 1, updated_at = ?1
         WHERE pet_id = ?2 AND owner_char_id = ?3
           AND locked_for_commission = 0 AND locked_for_listing = 0
           AND burn_active = 0 AND destroyed_epoch IS NULL",
        params![now_ms, pet_id as i64, owner_char_id as i64],
    )?;
    if upd != 1 {
        return Err(DbError::rejected(
            GameErrorCode::CommissionLockedOrExpired,
            "灵兽状态冲突，无法锁定托管",
        ));
    }
    Ok(())
}

