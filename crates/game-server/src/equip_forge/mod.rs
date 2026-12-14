//! Authoritative server-side XianEquip craft -> identify lifecycle, plain-robe unequip,
//! and regional/challenge material + renewal-elixir reward dispatcher.

mod burn;
mod sacrifice;

use game_core::{
    compute_sacrifice_value, craft_unidentified_equipment_with_floor,
    identify_equipment as core_identify_equipment, DeterministicRng, GradeWeights, MaterialInventory,
};
use game_data::{EquipSlot, GameData};
use crate::db::{params, OptionalExtension, TursoTx as Transaction};
use shared_proto::{CharSnapshot, EquipSnapshot, GameErrorCode};

use crate::auth::{equip_slot_to_str, row_to_equip_instance, AuthCharService};
use crate::db::{
    equipment_row_from_sql, grade_str, now_unix_ms, tx_consume_crafting_materials_in_tx,
    tx_grant_burn_renewal_elixirs_in_tx, tx_grant_crafting_materials_in_tx, Database, DbError,
    EntityDomainTag, EquipmentRow, EQUIPMENT_SELECT_COLS,
};

pub use burn::{
    burn_equipment_and_sync, renew_equipment_burn_and_sync,
    settle_war_epoch_burned_equipment_in_tx,
};
pub use sacrifice::{
    consume_forge_sacrifice_pool_in_tx, load_forge_sacrifice_pool_conn,
    load_forge_sacrifice_pool_in_tx, sacrifice_equipment_for_forge_and_sync, ForgeSacrificeOutcome,
};

/// Starter regional material bundle granted on `CreateChar` so every newly created hero
/// begins in default plain white under-robe (`素白中衣`, 0 equipped outer gear) and can
/// immediately forge & identify their first Guofeng outfit.
pub fn starter_material_bundle() -> Vec<(String, u32)> {
    vec![
        ("mat_baicao_cloud_silk".into(), 6),
        ("mat_qingqiu_spirit_wood".into(), 6),
        ("mat_jianzhong_star_steel".into(), 6),
        ("mat_mozhu_ink_jade".into(), 6),
        ("mat_canglan_coral_iron".into(), 4),
        ("mat_leize_thunder_amber".into(), 4),
    ]
}

pub(crate) fn load_owned_equipment_in_tx(
    tx: &Transaction<'_>,
    char_id: u64,
    item_id: u64,
) -> Result<EquipmentRow, DbError> {
    let sql = format!("SELECT {EQUIPMENT_SELECT_COLS} FROM items_equipment WHERE item_id = ?1");
    let row = tx
        .query_row(&sql, [item_id as i64], equipment_row_from_sql)
        .optional()?
        .ok_or_else(|| DbError::rejected(GameErrorCode::ItemNotFound, "装备不存在"))?;
    if row.owner_char_id != char_id as i64 || row.location == "destroyed" {
        return Err(DbError::rejected(
            GameErrorCode::ItemNotFound,
            "非本人装备或已销毁",
        ));
    }
    Ok(row)
}

fn debit_silver_in_tx(tx: &Transaction<'_>, char_id: u64, cost: u64) -> Result<(), DbError> {
    if cost == 0 {
        return Ok(());
    }
    let updated = tx.execute(
        "UPDATE characters SET silver = silver - ?1, version = version + 1
         WHERE char_id = ?2 AND silver >= ?1",
        params![cost as i64, char_id as i64],
    )?;
    if updated != 1 {
        return Err(DbError::rejected(
            GameErrorCode::InsufficientCurrency,
            format!("银两不足，需要 {cost} 银两"),
        ));
    }
    Ok(())
}

/// Craft an UNIDENTIFIED equipment blank for the chosen 3D `appearance_id` by consuming
/// its exact regional crafting materials and silver fee.
pub fn craft_equipment_and_sync(
    db: &Database,
    data: &GameData,
    char_id: u64,
    appearance_id: &str,
) -> Result<(EquipSnapshot, CharSnapshot), DbError> {
    let app = data.equipment_appearance(appearance_id).ok_or_else(|| {
        DbError::rejected(
            GameErrorCode::BadRequest,
            format!("未知装备外观造型 '{appearance_id}'"),
        )
    })?;
    let required: Vec<(String, u32)> = app
        .required_materials
        .iter()
        .map(|r| (r.material_id.clone(), r.count))
        .collect();
    let silver_cost = data.equipment.craft_rules.craft_cost_silver;
    let item_id = db.next_item_uid(EntityDomainTag::Equipment)?.raw();

    let snap_eq = db.with_immediate_tx(|tx| {
        tx_consume_crafting_materials_in_tx(tx, char_id as i64, &required)?;
        debit_silver_in_tx(tx, char_id, silver_cost)?;
        let (consumed_pool, min_grade) = consume_forge_sacrifice_pool_in_tx(tx, char_id)?;

        let mut preview_inv = MaterialInventory::new();
        for (mid, cnt) in &required {
            preview_inv.add(mid.clone(), *cnt);
        }
        let blank = craft_unidentified_equipment_with_floor(
            data,
            item_id,
            appearance_id,
            &mut preview_inv,
            min_grade,
        )
        .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;

        let now = now_unix_ms();
        let min_grade_col = min_grade.map(|g| grade_str(g).to_string());
        tx.execute(
            "INSERT INTO items_equipment (
                item_id, owner_char_id, slot, name, grade, appearance_id, identified,
                primary_value, secondary_value, affixes_json, gem_kind, gem_level,
                potential_active, activated_war_epoch, extension_charges,
                burn_active, burn_war_epoch, burn_renewal_charges, burn_withered_epoch,
                enlightenment_json, tradable, location, destroyed_epoch, version, updated_at,
                guaranteed_min_grade
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, 0, 0, '[]', NULL, 0, 0, NULL, 0, 0, NULL, 0, NULL, NULL, 0, 'bag', NULL, 1, ?7, ?8)",
            params![
                item_id as i64,
                char_id as i64,
                equip_slot_to_str(blank.slot),
                blank.name,
                grade_str(blank.grade),
                blank.appearance_id,
                now,
                min_grade_col
            ],
        )?;
        let floor_json = min_grade
            .map(|g| format!(r#""{}""#, grade_str(g)))
            .unwrap_or_else(|| "null".to_string());
        tx.execute(
            "INSERT INTO audit_logs (action_type, actor_char_id, entity_id, detail_json, created_at)
             VALUES ('craft_unidentified_equipment', ?1, ?2, ?3, ?4)",
            params![
                char_id as i64,
                item_id as i64,
                format!(
                    r#"{{"appearance_id":"{}","slot":"{}","guaranteed_min_grade":{},"sacrifice_value":{},"bing_count":{},"yi_count":{},"jia_count":{}}}"#,
                    blank.appearance_id,
                    equip_slot_to_str(blank.slot),
                    floor_json,
                    compute_sacrifice_value(consumed_pool),
                    consumed_pool.bing_count,
                    consumed_pool.yi_count,
                    consumed_pool.jia_count
                ),
                now
            ],
        )?;
        Ok(blank.to_snapshot())
    })?;

    let char_snap = AuthCharService::build_char_snapshot(db, data, char_id)?;
    Ok((snap_eq, char_snap))
}

/// Appraise/identify an owned unidentified blank into a five-tier (`戊..甲`) deterministic-stat
/// piece (`tradable = grade.is_tradable()`, tradable starting from Bing / 丙品 upward).
pub fn identify_equipment_and_sync(
    db: &Database,
    data: &GameData,
    char_id: u64,
    item_id: u64,
    seed: u64,
) -> Result<(EquipSnapshot, CharSnapshot), DbError> {
    let silver_cost = data.equipment.craft_rules.identify_cost_silver;
    let cfg = &data.economy.salvage_and_craft;
    let weights = GradeWeights {
        wu: cfg.craft_grade_weight_wu,
        ding: cfg.craft_grade_weight_ding,
        bing: cfg.craft_grade_weight_bing,
        yi: cfg.craft_grade_weight_yi,
        jia: cfg.craft_grade_weight_jia,
    };

    let identified_snap = db.with_immediate_tx(|tx| {
        let row = load_owned_equipment_in_tx(tx, char_id, item_id)?;
        if row.location != "bag" {
            return Err(DbError::rejected(
                GameErrorCode::ItemLockedInTrade,
                "仅背包中的未鉴定装备坯件可进行鉴定",
            ));
        }
        let mut inst = row_to_equip_instance(&row)?;
        let applied_floor = inst.guaranteed_min_grade;
        let mut rng = DeterministicRng::new(seed ^ item_id.wrapping_mul(0x9E37_79B9) ^ char_id);
        core_identify_equipment(data, &mut inst, weights, &mut rng)
            .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;
        debit_silver_in_tx(tx, char_id, silver_cost)?;

        let now = now_unix_ms();
        let updated = tx.execute(
            "UPDATE items_equipment
             SET name = ?1, grade = ?2, identified = 1, primary_value = ?3, secondary_value = ?4,
                 affixes_json = '[]', tradable = ?5, guaranteed_min_grade = NULL,
                 version = version + 1, updated_at = ?6
             WHERE item_id = ?7 AND version = ?8",
            params![
                inst.name,
                grade_str(inst.grade),
                inst.primary_value as i64,
                inst.secondary_value as i64,
                if inst.tradable { 1 } else { 0 },
                now,
                item_id as i64,
                row.version
            ],
        )?;
        if updated != 1 {
            return Err(DbError::rejected(
                GameErrorCode::ItemLockedInTrade,
                "鉴定发生并发修改，请重试",
            ));
        }
        tx.execute(
            "INSERT INTO audit_logs (action_type, actor_char_id, entity_id, detail_json, created_at)
             VALUES ('identify_equipment', ?1, ?2, ?3, ?4)",
            params![
                char_id as i64,
                item_id as i64,
                format!(
                    r#"{{"grade":"{}","appearance_id":"{}","tradable":{},"guaranteed_min_grade":{}}}"#,
                    grade_str(inst.grade),
                    inst.appearance_id,
                    inst.tradable,
                    applied_floor
                        .map(|g| format!(r#""{}""#, grade_str(g)))
                        .unwrap_or_else(|| "null".to_string())
                ),
                now
            ],
        )?;
        Ok(inst.to_snapshot())
    })?;

    let char_snap = AuthCharService::build_char_snapshot(db, data, char_id)?;
    Ok((identified_snap, char_snap))
}

/// Convenience helper executing the authoritative Craft -> Identify -> Equip pipeline for a chosen
/// `appearance_id` (requires the character to own the recipe materials & silver).
pub fn craft_identify_and_equip(
    db: &Database,
    data: &GameData,
    char_id: u64,
    appearance_id: &str,
    seed: u64,
) -> Result<(u64, CharSnapshot), DbError> {
    let (blank, _) = craft_equipment_and_sync(db, data, char_id, appearance_id)?;
    let (ident, _) = identify_equipment_and_sync(db, data, char_id, blank.item_id, seed)?;
    let snap = AuthCharService::equip_item_and_sync(db, data, char_id, ident.item_id)?;
    Ok((ident.item_id, snap))
}

/// Unequip a slot back into bag so the hero cleanly reveals the default plain white under-robe (`素白中衣`).
pub fn unequip_slot_and_sync(
    db: &Database,
    data: &GameData,
    char_id: u64,
    slot: EquipSlot,
) -> Result<CharSnapshot, DbError> {
    db.with_immediate_tx(|tx| {
        let now = now_unix_ms();
        tx.execute(
            "UPDATE items_equipment
             SET location = 'bag', version = version + 1, updated_at = ?1
             WHERE owner_char_id = ?2 AND slot = ?3 AND location = 'equipped'",
            params![now, char_id as i64, equip_slot_to_str(slot)],
        )?;
        Ok(())
    })?;
    AuthCharService::build_char_snapshot(db, data, char_id)
}

/// Pure data-driven regional/challenge crafting material + `九转续燃灵药` reward granter.
/// Drives drops directly from `equipment.toml` (`[[crafting_materials]]` + `[burn_rules]`).
pub fn grant_activity_materials_in_tx(
    tx: &Transaction<'_>,
    data: &GameData,
    char_id: u64,
    map_id: Option<&str>,
    activity_id: &str,
    seed: u64,
) -> Result<Vec<String>, DbError> {
    let mut rng = DeterministicRng::new(seed ^ char_id.wrapping_mul(0x517C_C1B7));
    let mut matched: Vec<(&str, &str)> = data
        .equipment
        .crafting_materials
        .iter()
        .filter(|m| {
            m.source_activities.iter().any(|a| a == activity_id)
                || map_id.is_some_and(|mid| m.source_maps.iter().any(|sm| sm == mid))
        })
        .map(|m| (m.id.as_str(), m.name.as_str()))
        .collect();
    if matched.is_empty() {
        if let Some(first) = data.equipment.crafting_materials.first() {
            matched.push((first.id.as_str(), first.name.as_str()));
        }
    }

    let mut grants: Vec<(String, u32)> = Vec::new();
    let mut lines: Vec<String> = Vec::new();
    let pick_count = matched.len().min(2);
    for idx in 0..pick_count {
        let pick = ((rng.next_u64() as usize) + idx) % matched.len();
        let (mid, mname) = matched[pick];
        if grants.iter().any(|(g, _)| g == mid) {
            continue;
        }
        let qty = 2 + (rng.next_u64() % 2) as u32;
        grants.push((mid.to_string(), qty));
        lines.push(format!("打造材料「{mname}」×{qty}"));
    }
    tx_grant_crafting_materials_in_tx(tx, char_id as i64, &grants)?;

    let burn = &data.equipment.burn_rules;
    let eligible_elixir = burn.renewal_elixir_source_activities.iter().any(|a| a == activity_id)
        || map_id.is_some_and(|mid| burn.renewal_elixir_source_maps.iter().any(|sm| sm == mid));
    if eligible_elixir {
        let drop_elixir = activity_id == "hexagram_trials"
            || activity_id == "five_peaks_purge"
            || activity_id == "spirit_convoy"
            || (rng.next_u64() % 100) < 35;
        if drop_elixir {
            tx_grant_burn_renewal_elixirs_in_tx(tx, char_id as i64, 1)?;
            lines.push(format!("续燃至宝「{}」×1", burn.renewal_elixir_name));
        }
    }

    Ok(lines)
}
