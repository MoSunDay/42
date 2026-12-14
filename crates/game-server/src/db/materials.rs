//! Pure SQL projection helpers for five-tier equipment rows plus ACID transactions
//! for regional crafting materials (`character_materials`) and burn-renewal elixirs (`九转续燃灵药`).

use shared_proto::GameErrorCode;

use crate::db::{
    now_unix_ms, params, Database, DbError, EquipmentRow, TursoRow as Row, TursoTx as Transaction,
};

/// Authoritative 27-column projection matching [`equipment_row_from_sql`].
pub const EQUIPMENT_SELECT_COLS: &str = "\
    item_id, owner_char_id, slot, name, grade, appearance_id, identified, \
    primary_value, secondary_value, affixes_json, gem_kind, gem_level, \
    potential_active, activated_war_epoch, extension_charges, \
    burn_active, burn_war_epoch, burn_renewal_charges, burn_withered_epoch, \
    enlightenment_json, tradable, location, destroyed_epoch, version, crafter_name, crafter_badge, \
    guaranteed_min_grade";

/// Pure lookup for the canonical default Guofeng 3D appearance ID of a slot.
pub fn default_appearance_id_for_slot(slot: &str) -> &'static str {
    match slot {
        "weapon" => "app_weapon_qingfeng_sword",
        "helmet" => "app_helmet_qingyun_crown",
        "armor" => "app_armor_qingyun_robe",
        "necklace" => "app_neck_qingyun_ribbon",
        "belt" => "app_belt_qingyun_sash",
        "boots" => "app_boots_qingyun_cloud",
        _ => "app_armor_qingyun_robe",
    }
}

/// Pure SQL row decoder paired with [`EQUIPMENT_SELECT_COLS`].
pub fn equipment_row_from_sql(r: &Row) -> Result<EquipmentRow, turso::Error> {
    let slot: String = r.get(2)?;
    let raw_app: String = r.get(5)?;
    let appearance_id = if raw_app.trim().is_empty() {
        default_appearance_id_for_slot(&slot).to_string()
    } else {
        raw_app
    };
    Ok(EquipmentRow {
        item_id: r.get(0)?,
        owner_char_id: r.get(1)?,
        slot,
        name: r.get(3)?,
        grade: r.get(4)?,
        appearance_id,
        identified: r.get::<_, i64>(6)? != 0,
        primary_value: r.get(7)?,
        secondary_value: r.get(8)?,
        affixes_json: r.get(9)?,
        gem_kind: r.get(10)?,
        gem_level: r.get(11)?,
        potential_active: r.get::<_, i64>(12)? != 0,
        activated_war_epoch: r.get(13)?,
        extension_charges: r.get(14)?,
        burn_active: r.get::<_, i64>(15)? != 0,
        burn_war_epoch: r.get(16)?,
        burn_renewal_charges: r.get(17)?,
        burn_withered_epoch: r.get(18)?,
        enlightenment_json: r.get(19)?,
        tradable: r.get::<_, i64>(20)? != 0,
        location: r.get(21)?,
        destroyed_epoch: r.get(22)?,
        version: r.get(23)?,
        crafter_name: r.get(24)?,
        crafter_badge: r.get(25)?,
        guaranteed_min_grade: r.get(26)?,
    })
}

/// Grant crafting materials inside an existing ACID transaction.
pub fn tx_grant_crafting_materials_in_tx(
    tx: &Transaction<'_>,
    char_id: i64,
    materials: &[(String, u32)],
) -> Result<(), DbError> {
    let now = now_unix_ms();
    for (mat_id, count) in materials {
        if *count == 0 {
            continue;
        }
        tx.execute(
            "INSERT INTO character_materials (owner_char_id, material_id, count, updated_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(owner_char_id, material_id)
             DO UPDATE SET count = count + excluded.count, updated_at = excluded.updated_at",
            params![char_id, mat_id, *count as i64, now],
        )?;
    }
    Ok(())
}

/// Atomically verify and consume required crafting materials inside a transaction.
pub fn tx_consume_crafting_materials_in_tx(
    tx: &Transaction<'_>,
    char_id: i64,
    required: &[(String, u32)],
) -> Result<(), DbError> {
    let now = now_unix_ms();
    for (mat_id, need) in required {
        if *need == 0 {
            continue;
        }
        let updated = tx.execute(
            "UPDATE character_materials
             SET count = count - ?1, updated_at = ?2
             WHERE owner_char_id = ?3 AND material_id = ?4 AND count >= ?1",
            params![*need as i64, now, char_id, mat_id],
        )?;
        if updated != 1 {
            return Err(DbError::rejected(
                GameErrorCode::InsufficientCurrency,
                format!("insufficient crafting material '{mat_id}' (need {need})"),
            ));
        }
    }
    Ok(())
}

/// Grant burn-renewal elixirs (`九转续燃灵药`) inside an existing ACID transaction.
pub fn tx_grant_burn_renewal_elixirs_in_tx(
    tx: &Transaction<'_>,
    char_id: i64,
    count: i64,
) -> Result<i64, DbError> {
    let updated = tx.execute(
        "UPDATE characters SET burn_renewal_elixirs = burn_renewal_elixirs + ?1, version = version + 1
         WHERE char_id = ?2",
        params![count, char_id],
    )?;
    if updated != 1 {
        return Err(DbError::rejected(
            GameErrorCode::CharacterNotFound,
            format!("character {char_id} not found"),
        ));
    }
    Ok(tx.query_row(
        "SELECT burn_renewal_elixirs FROM characters WHERE char_id = ?1",
        [char_id],
        |r| r.get(0),
    )?)
}

/// Consume one burn-renewal elixir inside an existing ACID transaction.
pub fn tx_consume_burn_renewal_elixir_in_tx(
    tx: &Transaction<'_>,
    char_id: i64,
) -> Result<i64, DbError> {
    let updated = tx.execute(
        "UPDATE characters
         SET burn_renewal_elixirs = burn_renewal_elixirs - 1, version = version + 1
         WHERE char_id = ?1 AND burn_renewal_elixirs >= 1",
        [char_id],
    )?;
    if updated != 1 {
        return Err(DbError::rejected(
            GameErrorCode::InsufficientCurrency,
            "insufficient 九转续燃灵药 (burn_renewal_elixirs)",
        ));
    }
    Ok(tx.query_row(
        "SELECT burn_renewal_elixirs FROM characters WHERE char_id = ?1",
        [char_id],
        |r| r.get(0),
    )?)
}

impl Database {
    pub fn tx_grant_crafting_material(
        &self,
        char_id: i64,
        material_id: &str,
        count: u32,
    ) -> Result<u32, DbError> {
        self.with_immediate_tx(|tx| {
            tx_grant_crafting_materials_in_tx(tx, char_id, &[(material_id.to_string(), count)])?;
            let total: i64 = tx.query_row(
                "SELECT count FROM character_materials WHERE owner_char_id = ?1 AND material_id = ?2",
                params![char_id, material_id],
                |r| r.get(0),
            )?;
            Ok(total as u32)
        })
    }

    pub fn get_materials_for_char(&self, char_id: i64) -> Result<Vec<(String, u32)>, DbError> {
        self.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT material_id, count FROM character_materials
                 WHERE owner_char_id = ?1 AND count > 0
                 ORDER BY material_id ASC",
            )?;
            let rows = stmt
                .query_map([char_id], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as u32))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        })
    }

    pub fn tx_grant_burn_renewal_elixirs(&self, char_id: i64, count: i64) -> Result<i64, DbError> {
        self.with_immediate_tx(|tx| tx_grant_burn_renewal_elixirs_in_tx(tx, char_id, count))
    }
}
