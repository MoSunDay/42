//! Authoritative item-use dispatcher (`tx_use_item`) for treasures, elixirs, pet skill books,
//! medicines, and containers backed by `InventoryService` atomic consumption & ledger logging.

use game_core::{
    apply_skill_upgrade_pill, check_usable_in_context, learn_low_pet_book, wash_pet_aptitude,
    DeterministicRng, GradeWeights,
};
use game_data::{GameData, ItemDomainRef, UsableContext};
use shared_proto::GameErrorCode;

use crate::db::{grade_str, now_unix_ms, params, DbError, TursoTx};
use crate::pet_service::load_live_pet_in_tx;

use super::container_ops::tx_open_container;
use super::stack_ops::tx_consume_items;
use super::{ContainerKind, GrantedEntry, ItemCost, UseItemOutcome, UseTarget};

/// Atomically consume and apply an item from `bag` inside an active ACID transaction.
pub fn tx_use_item(
    tx: &TursoTx<'_>,
    data: &GameData,
    char_id: u64,
    item_def_id: &str,
    qty: u32,
    target: UseTarget,
    seed: u64,
) -> Result<UseItemOutcome, DbError> {
    if qty == 0 {
        return Err(DbError::rejected(GameErrorCode::BadRequest, "使用数量必须大于 0"));
    }
    let def = data.items.resolve(item_def_id).ok_or_else(|| {
        DbError::rejected(GameErrorCode::BadRequest, format!("未知物品 '{item_def_id}'"))
    })?;
    let actual_ctx = match (&def.domain_ref, &target) {
        (ItemDomainRef::Container { .. }, _) => UsableContext::OpenContainer,
        (_, UseTarget::Equipment { .. }) => UsableContext::TargetEquipment,
        (_, UseTarget::Pet { .. }) => UsableContext::TargetPet,
        (_, UseTarget::ContainerChoice { .. }) => UsableContext::OpenContainer,
        (_, UseTarget::SelfCharacter) => UsableContext::WorldOnly,
    };
    check_usable_in_context(def, actual_ctx)
        .map_err(|e| DbError::rejected(GameErrorCode::BadRequest, e.to_string()))?;

    let cost = [ItemCost {
        item_def_id: def.id.as_str().to_string(),
        qty,
        container: ContainerKind::Bag,
    }];

    match &def.domain_ref {
        ItemDomainRef::SpiritAnchorJade => {
            let UseTarget::Equipment { item_uid } = target else {
                return Err(DbError::rejected(GameErrorCode::BadRequest, "使用太虚定灵玉需指定目标装备"));
            };
            tx_consume_items(tx, data, char_id, &cost, "use_spirit_anchor_jade")?;
            let upd = tx.execute(
                "UPDATE items_equipment
                 SET extension_charges = extension_charges + ?1, version = version + 1, updated_at = ?2
                 WHERE item_id = ?3 AND owner_char_id = ?4 AND potential_active = 1 AND destroyed_epoch IS NULL",
                params![qty as i64, now_unix_ms(), item_uid as i64, char_id as i64],
            )?;
            if upd != 1 {
                return Err(DbError::rejected(
                    GameErrorCode::BadRequest,
                    "目标装备不存在或未激活潜能，无法喂食太虚定灵玉",
                ));
            }
            Ok(UseItemOutcome {
                item_def_id: def.id.as_str().to_string(),
                qty_consumed: qty,
                effect_summary: format!("装备 #{item_uid} 帮战销毁周期顺延 +{qty} 期"),
                granted: Vec::new(),
            })
        }
        ItemDomainRef::BurnRenewalElixir => {
            let UseTarget::Equipment { item_uid } = target else {
                return Err(DbError::rejected(GameErrorCode::BadRequest, "使用九转续燃灵药需指定目标装备"));
            };
            tx_consume_items(tx, data, char_id, &cost, "use_burn_renewal_elixir")?;
            let upd = tx.execute(
                "UPDATE items_equipment
                 SET burn_renewal_charges = burn_renewal_charges + ?1, version = version + 1, updated_at = ?2
                 WHERE item_id = ?3 AND owner_char_id = ?4 AND burn_active = 1 AND destroyed_epoch IS NULL",
                params![qty as i64, now_unix_ms(), item_uid as i64, char_id as i64],
            )?;
            if upd != 1 {
                return Err(DbError::rejected(
                    GameErrorCode::BadRequest,
                    "目标装备不存在或未处于燃烧状态，无法续燃",
                ));
            }
            Ok(UseItemOutcome {
                item_def_id: def.id.as_str().to_string(),
                qty_consumed: qty,
                effect_summary: format!("装备 #{item_uid} 燃烧 +10% 续期 +{qty} 期"),
                granted: Vec::new(),
            })
        }
        ItemDomainRef::PetUpgradePill => {
            if qty != 1 {
                return Err(DbError::rejected(GameErrorCode::BadRequest, "化灵丹每次仅支持服用 1 枚"));
            }
            let UseTarget::Pet { pet_id } = target else {
                return Err(DbError::rejected(GameErrorCode::BadRequest, "服用化灵丹需指定目标灵兽"));
            };
            tx_consume_items(tx, data, char_id, &cost, "use_pet_upgrade_pill")?;
            let mut loaded = load_live_pet_in_tx(tx, data, pet_id)?;
            if loaded.owner_char_id != char_id || loaded.locked_for_listing {
                return Err(DbError::rejected(GameErrorCode::PetNotFound, "灵兽不存在或挂单锁定中"));
            }
            let mut pills = 1u32;
            let mut rng = DeterministicRng::new(seed ^ pet_id.wrapping_mul(131));
            let out = apply_skill_upgrade_pill(data, &mut loaded.pet, &mut pills, &mut rng)
                .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;
            persist_pet_mutation_in_tx(tx, pet_id, &loaded.pet, loaded.version)?;
            Ok(UseItemOutcome {
                item_def_id: def.id.as_str().to_string(),
                qty_consumed: 1,
                effect_summary: format!("灵兽技能进阶：{} -> {}（评分 {}）", out.from_skill_id, out.to_skill_id, out.new_rating_score),
                granted: Vec::new(),
            })
        }
        ItemDomainRef::PetWashPill => {
            if qty != 1 {
                return Err(DbError::rejected(GameErrorCode::BadRequest, "洗髓丹每次仅支持使用 1 枚"));
            }
            let UseTarget::Pet { pet_id } = target else {
                return Err(DbError::rejected(GameErrorCode::BadRequest, "使用净灵洗髓丹需指定目标灵兽"));
            };
            tx_consume_items(tx, data, char_id, &cost, "use_pet_wash_pill")?;
            let mut loaded = load_live_pet_in_tx(tx, data, pet_id)?;
            if loaded.owner_char_id != char_id || loaded.locked_for_listing {
                return Err(DbError::rejected(GameErrorCode::PetNotFound, "灵兽不存在或挂单锁定中"));
            }
            let mut pills = 1u32;
            let mut rng = DeterministicRng::new(seed ^ pet_id.wrapping_mul(257));
            let (new_g, new_apt) = wash_pet_aptitude(
                data,
                &mut loaded.pet,
                &mut pills,
                GradeWeights::from_craft_config(&data.economy.salvage_and_craft),
                &mut rng,
            )
            .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;
            persist_pet_mutation_in_tx(tx, pet_id, &loaded.pet, loaded.version)?;
            Ok(UseItemOutcome {
                item_def_id: def.id.as_str().to_string(),
                qty_consumed: 1,
                effect_summary: format!("灵兽洗髓重塑为 {}品 · 资质 {new_apt}", new_g.zh_name()),
                granted: Vec::new(),
            })
        }
        ItemDomainRef::PetSkillBook { skill_id } => {
            if qty != 1 {
                return Err(DbError::rejected(GameErrorCode::BadRequest, "打书每次仅支持使用 1 本灵诀"));
            }
            let UseTarget::Pet { pet_id } = target else {
                return Err(DbError::rejected(GameErrorCode::BadRequest, "研习灵诀典籍需指定目标灵兽"));
            };
            tx_consume_items(tx, data, char_id, &cost, "use_pet_skill_book")?;
            let mut loaded = load_live_pet_in_tx(tx, data, pet_id)?;
            if loaded.owner_char_id != char_id || loaded.locked_for_listing || loaded.pet.burn_active {
                return Err(DbError::rejected(GameErrorCode::ItemLockedInTrade, "灵兽状态不可打书"));
            }
            let mut cnt = 1u32;
            let mut rng = DeterministicRng::new(seed ^ pet_id.wrapping_mul(313));
            learn_low_pet_book(data, &mut loaded.pet, skill_id, &mut cnt, &mut rng)
                .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;
            persist_pet_mutation_in_tx(tx, pet_id, &loaded.pet, loaded.version)?;
            Ok(UseItemOutcome {
                item_def_id: def.id.as_str().to_string(),
                qty_consumed: 1,
                effect_summary: format!("灵兽 #{pet_id} 研习灵诀 '{skill_id}'"),
                granted: Vec::new(),
            })
        }
        ItemDomainRef::Container { .. } => {
            let chosen = match &target {
                UseTarget::ContainerChoice { choice_item_def_id } => choice_item_def_id.as_deref(),
                _ => None,
            };
            let out = tx_open_container(tx, data, char_id, def.id.as_str(), qty, chosen, seed)?;
            let granted = out
                .rewards
                .into_iter()
                .map(|r| GrantedEntry {
                    item_def_id: r.item_def_id,
                    item_uid: r.item_uid,
                    qty: r.qty,
                    bound: r.bound,
                    balance_after: 0,
                })
                .collect();
            Ok(UseItemOutcome {
                item_def_id: out.container_item_def_id,
                qty_consumed: out.qty_opened,
                effect_summary: out.summary,
                granted,
            })
        }
        ItemDomainRef::VigorTalisman { .. } => {
            let out = crate::life_adapter::talisman::use_vigor_talisman_in_tx(tx, data, char_id, qty)?;
            Ok(UseItemOutcome {
                item_def_id: def.id.as_str().to_string(),
                qty_consumed: out.talismans_consumed,
                effect_summary: format!(
                    "使用了「{}」×{}，精力 +{}（当前 {}，今日剩余可用 {} 张）",
                    def.name, out.talismans_consumed, out.vigor_restored,
                    out.next_state.current_vigor, out.daily_remaining_uses
                ),
                granted: Vec::new(),
            })
        }
        ItemDomainRef::Medicine { .. } => {
            tx_consume_items(tx, data, char_id, &cost, "use_world_medicine")?;
            Ok(UseItemOutcome {
                item_def_id: def.id.as_str().to_string(),
                qty_consumed: qty,
                effect_summary: format!("战外服用了「{}」×{qty}", def.name),
                granted: Vec::new(),
            })
        }
        _ => Err(DbError::rejected(
            GameErrorCode::BadRequest,
            format!("物品 '{}' 当前不支持直接使用", def.name),
        )),
    }
}

fn persist_pet_mutation_in_tx(
    tx: &TursoTx<'_>,
    pet_id: u64,
    pet: &game_core::PetInstance,
    expected_version: i64,
) -> Result<(), DbError> {
    let skills_json = serde_json::to_string(&pet.skills)?;
    let upd = tx.execute(
        "UPDATE character_pets
         SET skills_json = ?1, grade = ?2, aptitude = ?3, rating_score = ?4,
             tradable = ?5, version = version + 1, updated_at = ?6
         WHERE pet_id = ?7 AND version = ?8",
        params![
            skills_json,
            grade_str(pet.grade),
            pet.aptitude as i64,
            pet.rating_score as i64,
            if pet.tradable && !pet.burn_active { 1i64 } else { 0i64 },
            now_unix_ms(),
            pet_id as i64,
            expected_version
        ],
    )?;
    if upd != 1 {
        return Err(DbError::rejected(GameErrorCode::ItemLockedInTrade, "灵兽状态并发写入冲突"));
    }
    Ok(())
}
