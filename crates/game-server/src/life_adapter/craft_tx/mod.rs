//! Single-transaction ACID executors for Equipment Forging, Alchemy Brewing,
//! Artifact Casting, and Spirit Essence Refinement (split by track <= 400 lines/file).

pub mod artifact;
pub mod equip_alchemy;

pub use artifact::{
    execute_craft_artifact_in_tx, execute_craft_artifact_tx, execute_refine_essence_in_tx,
    execute_refine_essence_tx,
};
pub use equip_alchemy::{
    execute_brew_medicine_in_tx, execute_brew_medicine_tx, execute_forge_equip_in_tx,
    execute_forge_equip_tx, execute_forge_equip_tx_with_sacrifice_flag,
};

use game_data::Grade;
use shared_proto::{GameErrorCode, LifeProfileView, LifeServerEvent, WireLifeActionKind};

use crate::db::{params, DbError, TursoTx};

/// Unified result emitted by all 4 life-skill transaction executors (`craft_tx` & `taming_tx`).
#[derive(Debug, Clone)]
pub struct LifeActionExecResult {
    pub action: WireLifeActionKind,
    pub vigor_spent: u32,
    pub score_gained: u64,
    pub bonus_bps_applied: u32,
    pub result_grade: Option<Grade>,
    pub created_uid: Option<u64>,
    pub output_item_def_id: Option<String>,
    pub output_quantity: u32,
    pub double_yield_triggered: bool,
    pub summary: String,
    pub profile: LifeProfileView,
}

impl LifeActionExecResult {
    pub fn into_server_event(self) -> LifeServerEvent {
        LifeServerEvent::ActionResult {
            action: self.action,
            vigor_spent: self.vigor_spent,
            score_gained: self.score_gained,
            bonus_bps_applied: self.bonus_bps_applied,
            result_grade: self.result_grade,
            created_uid: self.created_uid,
            output_item_def_id: self.output_item_def_id,
            output_quantity: self.output_quantity,
            double_yield_triggered: self.double_yield_triggered,
            summary: self.summary,
            profile: self.profile,
        }
    }
}

pub(crate) fn read_silver_in_tx(tx: &TursoTx<'_>, char_id: u64) -> Result<u64, DbError> {
    let val: i64 = tx.query_row(
        "SELECT silver FROM characters WHERE char_id = ?1",
        params![char_id as i64],
        |r| r.get(0),
    )?;
    Ok(val.max(0) as u64)
}

pub(crate) fn debit_silver_in_tx(tx: &TursoTx<'_>, char_id: u64, amount: u64) -> Result<(), DbError> {
    if amount == 0 {
        return Ok(());
    }
    let upd = tx.execute(
        "UPDATE characters SET silver = silver - ?1, version = version + 1
         WHERE char_id = ?2 AND silver >= ?1",
        params![amount as i64, char_id as i64],
    )?;
    if upd != 1 {
        return Err(DbError::rejected(
            GameErrorCode::InsufficientCurrency,
            "银两不足或扣款并发冲突",
        ));
    }
    Ok(())
}
