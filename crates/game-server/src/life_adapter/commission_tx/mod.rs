//! Dual-lock 仙坊代工委造 escrow DTOs, persistence loaders, refunds & listing queries.

pub mod create;
pub mod settle;

pub use create::{create_commission_tx, create_commission_tx_at};
pub use settle::{
    accept_and_execute_commission_tx, cancel_commission_tx, expire_overdue_commissions_tx,
    spawn_commission_expiry_sweeper, CommissionSettleOutcome,
};

use game_data::GameData;
use serde::{Deserialize, Serialize};
use shared_proto::{
    GameErrorCode, LifeCommissionPayload, LifeCommissionView, WireCommissionStatus,
    WireLifeActionKind, WireLifeSkillKind,
};
use xianlife::ports::{
    life_skill_key, CommissionOrder, CommissionStatus, LifeActionKind, LifeSkillKind,
};

use crate::db::{params, Database, DbError, OptionalExtension, TursoTx};
use crate::inventory::{tx_grant_items, ItemGrant};
use crate::life_adapter::{
    domain_skill_to_wire, parse_domain_profession, wire_skill_to_domain,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct EscrowedStackItem {
    pub item_def_id: String,
    pub bound_qty: u32,
    pub unbound_qty: u32,
    pub legacy_pet_book_skill: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct EscrowBundle {
    pub fee_silver: u64,
    pub recipe_silver: u64,
    pub items: Vec<EscrowedStackItem>,
}

pub(crate) struct LoadedCommissionRow {
    pub order: CommissionOrder,
    pub client_name: String,
    pub payload: LifeCommissionPayload,
    pub escrow_silver: u64,
    pub escrow: EscrowBundle,
    pub locked_pet_ids: Vec<u64>,
    pub vigor_cost: u32,
    pub version: i64,
    pub created_at_ms: i64,
}

pub(crate) const fn action_key(a: LifeActionKind) -> &'static str {
    match a {
        LifeActionKind::ForgeEquip => "forge_equip",
        LifeActionKind::BrewMedicine => "brew_medicine",
        LifeActionKind::CraftArtifact => "craft_artifact",
        LifeActionKind::RefineArtifactEssence => "refine_artifact_essence",
        LifeActionKind::TameLearnBook => "tame_learn_book",
        LifeActionKind::TameFusePets => "tame_fuse_pets",
    }
}

pub(crate) fn parse_action_key(raw: &str) -> Option<LifeActionKind> {
    match raw {
        "forge_equip" => Some(LifeActionKind::ForgeEquip),
        "brew_medicine" => Some(LifeActionKind::BrewMedicine),
        "craft_artifact" => Some(LifeActionKind::CraftArtifact),
        "refine_artifact_essence" => Some(LifeActionKind::RefineArtifactEssence),
        "tame_learn_book" => Some(LifeActionKind::TameLearnBook),
        "tame_fuse_pets" => Some(LifeActionKind::TameFusePets),
        _ => None,
    }
}

pub(crate) const fn domain_action_to_wire(a: LifeActionKind) -> WireLifeActionKind {
    match a {
        LifeActionKind::ForgeEquip => WireLifeActionKind::ForgeEquip,
        LifeActionKind::BrewMedicine => WireLifeActionKind::BrewMedicine,
        LifeActionKind::CraftArtifact => WireLifeActionKind::CraftArtifact,
        LifeActionKind::RefineArtifactEssence => WireLifeActionKind::RefineArtifactEssence,
        LifeActionKind::TameLearnBook => WireLifeActionKind::TameLearnBook,
        LifeActionKind::TameFusePets => WireLifeActionKind::TameFusePets,
    }
}

pub(crate) fn parse_commission_status(raw: &str) -> CommissionStatus {
    match raw {
        "open" => CommissionStatus::Open,
        "completed" => CommissionStatus::Completed,
        "cancelled" => CommissionStatus::Cancelled,
        _ => CommissionStatus::Expired,
    }
}

pub(crate) const fn domain_status_to_wire(s: CommissionStatus) -> WireCommissionStatus {
    match s {
        CommissionStatus::Open => WireCommissionStatus::Open,
        CommissionStatus::Completed => WireCommissionStatus::Completed,
        CommissionStatus::Cancelled => WireCommissionStatus::Cancelled,
        CommissionStatus::Expired => WireCommissionStatus::Expired,
    }
}

pub(crate) fn to_commission_view(
    row: &LoadedCommissionRow,
    status_override: Option<CommissionStatus>,
) -> LifeCommissionView {
    LifeCommissionView {
        commission_id: row.order.commission_id,
        client_char_id: row.order.client_char_id,
        client_name: row.client_name.clone(),
        target_crafter_char_id: row.order.target_crafter_char_id,
        profession: domain_skill_to_wire(row.order.profession),
        action: domain_action_to_wire(row.order.action),
        payload: row.payload.clone(),
        fee_silver: row.order.fee_silver,
        vigor_cost: row.vigor_cost,
        status: domain_status_to_wire(status_override.unwrap_or(row.order.status)),
        expires_at_ms: row.order.expires_at_ms,
        created_at_ms: row.created_at_ms,
    }
}

pub(crate) fn load_commission_in_tx(
    tx: &TursoTx<'_>,
    commission_id: u64,
) -> Result<LoadedCommissionRow, DbError> {
    #[allow(clippy::type_complexity)]
    let row: Option<(
        i64,
        String,
        Option<i64>,
        String,
        String,
        String,
        i64,
        String,
        String,
        i64,
        String,
        i64,
        i64,
        i64,
    )> = tx
        .query_row(
            "SELECT lc.client_char_id, c.name, lc.target_crafter_char_id,
                    lc.profession, lc.action_kind, lc.payload_json,
                    lc.escrow_silver, lc.escrow_items_json, lc.locked_pet_ids_json,
                    lc.vigor_cost, lc.status, lc.expires_at, lc.version, lc.created_at
             FROM life_commissions lc
             JOIN characters c ON c.char_id = lc.client_char_id
             WHERE lc.commission_id = ?1",
            params![commission_id as i64],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                    r.get(8)?,
                    r.get(9)?,
                    r.get(10)?,
                    r.get(11)?,
                    r.get(12)?,
                    r.get(13)?,
                ))
            },
        )
        .optional()?;

    let Some((
        client_cid,
        client_name,
        target_cid,
        prof_raw,
        act_raw,
        payload_json,
        escrow_silver,
        escrow_json,
        pets_json,
        vigor_cost,
        status_raw,
        expires_at_ms,
        version,
        created_at_ms,
    )) = row
    else {
        return Err(DbError::rejected(
            GameErrorCode::CommissionLockedOrExpired,
            "仙坊代工委造单不存在",
        ));
    };

    let profession = parse_domain_profession(Some(&prof_raw)).unwrap_or(LifeSkillKind::EquipForge);
    let action = parse_action_key(&act_raw).unwrap_or(LifeActionKind::ForgeEquip);
    let payload: LifeCommissionPayload = serde_json::from_str(&payload_json)?;
    let escrow: EscrowBundle = serde_json::from_str(&escrow_json)?;
    let locked_pet_ids: Vec<u64> = serde_json::from_str(&pets_json)?;
    let status = parse_commission_status(&status_raw);

    Ok(LoadedCommissionRow {
        order: CommissionOrder {
            commission_id,
            client_char_id: client_cid as u64,
            target_crafter_char_id: target_cid.map(|v| v as u64),
            profession,
            action,
            fee_silver: escrow.fee_silver,
            status,
            expires_at_ms,
        },
        client_name,
        payload,
        escrow_silver: escrow_silver.max(0) as u64,
        escrow,
        locked_pet_ids,
        vigor_cost: vigor_cost.max(1) as u32,
        version,
        created_at_ms,
    })
}

pub(crate) fn restore_escrow_items_in_tx(
    tx: &TursoTx<'_>,
    data: &GameData,
    client_char_id: u64,
    items: &[EscrowedStackItem],
    reason: &str,
) -> Result<(), DbError> {
    let mut grants: Vec<ItemGrant> = Vec::new();
    for it in items {
        if let Some(skill_id) = &it.legacy_pet_book_skill {
            tx.execute(
                "INSERT INTO character_pet_books (char_id, skill_id, count) VALUES (?1, ?2, 1)
                 ON CONFLICT(char_id, skill_id) DO UPDATE SET count = count + 1",
                params![client_char_id as i64, skill_id.as_str()],
            )?;
        } else {
            if it.bound_qty > 0 {
                grants.push(ItemGrant::bound(it.item_def_id.clone(), it.bound_qty));
            }
            if it.unbound_qty > 0 {
                let mut g = ItemGrant::new(it.item_def_id.clone(), it.unbound_qty);
                g.bound_override = Some(false);
                grants.push(g);
            }
        }
    }
    if !grants.is_empty() {
        tx_grant_items(tx, data, client_char_id, &grants, reason)?;
    }
    Ok(())
}

pub(crate) fn unlock_pets_in_tx(
    tx: &TursoTx<'_>,
    owner_char_id: u64,
    pet_ids: &[u64],
    now_ms: i64,
) -> Result<(), DbError> {
    for &pid in pet_ids {
        tx.execute(
            "UPDATE character_pets SET locked_for_commission = 0, version = version + 1, updated_at = ?1
             WHERE pet_id = ?2 AND owner_char_id = ?3 AND locked_for_commission = 1",
            params![now_ms, pid as i64, owner_char_id as i64],
        )?;
    }
    Ok(())
}

/// Query open public/targeted commissions or a character's own historical commissions.
pub fn query_commissions(
    db: &Database,
    viewer_char_id: u64,
    profession: Option<WireLifeSkillKind>,
    mine_only: bool,
) -> Result<Vec<LifeCommissionView>, DbError> {
    let prof_filter = profession.map(|w| life_skill_key(wire_skill_to_domain(w)));
    db.with_conn(|c| {
        let mut stmt = c.prepare(
            "SELECT lc.commission_id, lc.client_char_id, c.name, lc.target_crafter_char_id,
                    lc.profession, lc.action_kind, lc.payload_json, lc.escrow_items_json,
                    lc.vigor_cost, lc.status, lc.expires_at, lc.created_at
             FROM life_commissions lc
             JOIN characters c ON c.char_id = lc.client_char_id
             WHERE (?1 = 0 OR lc.client_char_id = ?2 OR lc.accepted_crafter_char_id = ?2 OR lc.target_crafter_char_id = ?2)
               AND (?1 = 1 OR lc.status = 'open')
               AND (?3 IS NULL OR lc.profession = ?3)
             ORDER BY lc.commission_id DESC
             LIMIT 100",
        )?;
        let mut rows = stmt.query(params![
            if mine_only { 1i64 } else { 0i64 },
            viewer_char_id as i64,
            prof_filter
        ])?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            let prof_raw: String = r.get(4)?;
            let act_raw: String = r.get(5)?;
            let payload_json: String = r.get(6)?;
            let escrow_json: String = r.get(7)?;
            let status_raw: String = r.get(9)?;
            let prof = parse_domain_profession(Some(&prof_raw)).unwrap_or(LifeSkillKind::EquipForge);
            let act = parse_action_key(&act_raw).unwrap_or(LifeActionKind::ForgeEquip);
            let payload: LifeCommissionPayload = serde_json::from_str(&payload_json)?;
            let escrow: EscrowBundle = serde_json::from_str(&escrow_json)?;
            out.push(LifeCommissionView {
                commission_id: r.get::<_, i64>(0)? as u64,
                client_char_id: r.get::<_, i64>(1)? as u64,
                client_name: r.get(2)?,
                target_crafter_char_id: r.get::<_, Option<i64>>(3)?.map(|v| v as u64),
                profession: domain_skill_to_wire(prof),
                action: domain_action_to_wire(act),
                payload,
                fee_silver: escrow.fee_silver,
                vigor_cost: r.get::<_, i64>(8)?.max(1) as u32,
                status: domain_status_to_wire(parse_commission_status(&status_raw)),
                expires_at_ms: r.get(10)?,
                created_at_ms: r.get(11)?,
            });
        }
        Ok(out)
    })
}
