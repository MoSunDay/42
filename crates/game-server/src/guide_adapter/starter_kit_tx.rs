//! Authoritative ACID starter-kit delivery with strict bound anti-arbitrage enforcement
//! and zero-silver soft-lock recovery substitutes.

use game_core::pets::generate_pet;
use game_core::rng::DeterministicRng;
use game_data::{GameData, Grade, ItemDomainRef};
use shared_proto::GameErrorCode;
use xianguide::{request_starter_kit, GuideProgressState};

use crate::db::{params, Database, DbError, EntityDomainTag};
use crate::guide_adapter::store::{
    ensure_guide_state_in_tx, guide_err_to_db, insert_step_log_in_tx, save_guide_state_in_tx,
};
use crate::inventory::{tx_grant_items, GrantedEntry, ItemGrant};
use crate::pet_service::insert_pet_in_tx;

/// Authoritative receipt returned after granting a bound newbie-guide starter kit.
#[derive(Debug, Clone)]
pub struct StarterKitReceipt {
    pub step_id: String,
    pub kit_id: String,
    pub silver: u64,
    pub is_recovery: bool,
    pub granted_items: Vec<GrantedEntry>,
    pub granted_pet_ids: Vec<u64>,
    pub granted_equip_ids: Vec<u64>,
    pub summary: String,
    pub next_state: GuideProgressState,
}

/// Atomically grant a step's bound training starter kit (or zero-silver recovery substitute).
///
/// Anti-arbitrage redlines enforced unconditionally:
/// - Every granted stackable or unique-instance item enforces `bound_override = Some(true)`.
/// - Every tutorial artifact forces `grade_override = Some(Grade::Ding)` (`tradable = 0`).
/// - Chapter 4's `kit_ch4_pet_growth` primary grant spawns two bound Ding-grade embryo pets
///   (`tradable = false`) so novices can practice `FusePets` without silver lock or arbitrage.
pub fn grant_starter_kit_tx(
    db: &Database,
    data: &GameData,
    char_id: u64,
    step_id: &str,
    recovery_if_claimed: bool,
    now_ms: i64,
) -> Result<StarterKitReceipt, DbError> {
    db.with_immediate_tx(|tx| {
        let current = ensure_guide_state_in_tx(tx, data, char_id, now_ms)?.ok_or_else(|| {
            DbError::rejected(GameErrorCode::CharacterNotFound, "角色不存在")
        })?;
        let grant = request_starter_kit(
            &data.newbie_guide,
            &current,
            step_id,
            recovery_if_claimed,
            now_ms,
        )
        .map_err(guide_err_to_db)?;

        let item_grants: Vec<ItemGrant> = grant
            .items
            .iter()
            .map(|g| {
                let is_artifact = data
                    .items
                    .resolve(&g.item_def_id)
                    .is_some_and(|d| matches!(d.domain_ref, ItemDomainRef::Artifact { .. }));
                ItemGrant {
                    item_def_id: g.item_def_id.clone(),
                    qty: g.count,
                    grade_override: if is_artifact { Some(Grade::Ding) } else { None },
                    bound_override: Some(true),
                    initial_charges: if is_artifact { Some(6) } else { None },
                }
            })
            .collect();

        let source_tag = if grant.is_recovery_replacement {
            format!("guide_kit_recovery:{step_id}")
        } else {
            format!("guide_kit:{step_id}")
        };
        let granted_items = tx_grant_items(tx, data, char_id, &item_grants, &source_tag)?;

        if grant.silver > 0 && !grant.is_recovery_replacement {
            tx.execute(
                "UPDATE characters SET silver = silver + ?1 WHERE char_id = ?2",
                params![grant.silver as i64, char_id as i64],
            )?;
        }

        // Primary grant for Chapter 3 equip forge includes 1 bound Wu-grade spare tutorial blank
        // so novices can always practice `SalvageBoundItem` even if their identified gear is Bing+.
        let mut granted_equip_ids = Vec::new();
        if grant.kit_id == "kit_ch3_equip_forge" && !grant.is_recovery_replacement {
            let eq_uid = db.uid_allocator().next_in_tx(tx, EntityDomainTag::Equipment)?.raw();
            tx.execute(
                "INSERT INTO items_equipment (
                    item_id, owner_char_id, slot, name, grade, appearance_id, identified,
                    primary_value, secondary_value, affixes_json, gem_kind, gem_level,
                    potential_active, activated_war_epoch, extension_charges,
                    burn_active, burn_war_epoch, burn_renewal_charges, burn_withered_epoch,
                    enlightenment_json, tradable, location, destroyed_epoch, version, updated_at
                 ) VALUES (?1, ?2, 'armor', '教学冗余·青云流霜道袍（绑定坯）', 'Wu',
                           'app_armor_qingyun_robe', 0, 0, 0, '[]', NULL, 0, 0, NULL, 0,
                           0, NULL, 0, NULL, NULL, 0, 'bag', NULL, 1, ?3)",
                params![eq_uid as i64, char_id as i64, now_ms],
            )?;
            granted_equip_ids.push(eq_uid);
        }

        // Primary grant for Chapter 4 pet growth includes 2 bound Ding embryo pets for FusePets practice.
        let mut granted_pet_ids = Vec::new();
        if grant.kit_id == "kit_ch4_pet_growth" && !grant.is_recovery_replacement {
            let mut rng = DeterministicRng::new(
                char_id.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (now_ms as u64),
            );
            for archetype_id in ["pet_yunling", "pet_xuanjia_turtle"] {
                let pet_uid = db.uid_allocator().next_in_tx(tx, EntityDomainTag::Pet)?;
                let mut pet = generate_pet(data, pet_uid.raw(), archetype_id, Grade::Ding, &mut rng)
                    .map_err(|e| DbError::rejected(GameErrorCode::InternalError, e.to_string()))?;
                pet.tradable = false;
                insert_pet_in_tx(tx, char_id, &pet, None, Some("{\"source\":\"guide_embryo\"}"))?;
                granted_pet_ids.push(pet.pet_id);
            }
        }

        save_guide_state_in_tx(tx, char_id, &grant.next_state)?;
        let payload = serde_json::json!({
            "kit_id": grant.kit_id,
            "silver": grant.silver,
            "is_recovery": grant.is_recovery_replacement,
            "items": granted_items.len(),
            "pets": granted_pet_ids.len(),
            "equips": granted_equip_ids.len(),
        })
        .to_string();
        insert_step_log_in_tx(
            tx,
            char_id,
            step_id,
            "starter_kit_granted",
            0,
            false,
            &payload,
            now_ms,
            false,
        )?;

        let summary = format_kit_summary(
            data,
            &grant.items,
            grant.silver,
            granted_pet_ids.len(),
            granted_equip_ids.len(),
            grant.is_recovery_replacement,
        );

        Ok(StarterKitReceipt {
            step_id: grant.step_id,
            kit_id: grant.kit_id,
            silver: grant.silver,
            is_recovery: grant.is_recovery_replacement,
            granted_items,
            granted_pet_ids,
            granted_equip_ids,
            summary,
            next_state: grant.next_state,
        })
    })
}

fn format_kit_summary(
    data: &GameData,
    items: &[game_data::GuideItemGrant],
    silver: u64,
    pet_count: usize,
    equip_count: usize,
    is_recovery: bool,
) -> String {
    let mut parts = Vec::new();
    if silver > 0 {
        parts.push(format!("银两 +{silver}"));
    }
    for it in items {
        let name = data
            .items
            .resolve(&it.item_def_id)
            .map(|d| d.name.as_str())
            .unwrap_or(it.item_def_id.as_str());
        parts.push(format!("绑定{name} ×{}", it.count));
    }
    if equip_count > 0 {
        parts.push(format!("绑定教学练习装备坯 ×{equip_count}"));
    }
    if pet_count > 0 {
        parts.push(format!("绑定教学合宠胚宠 ×{pet_count}"));
    }
    let prefix = if is_recovery {
        "零银两教学补领："
    } else {
        "教学防呆补给："
    };
    format!("{prefix}{}", parts.join("，"))
}
