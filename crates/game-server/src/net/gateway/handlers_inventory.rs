//! Authoritative WS gateway handler for unified `ClientMsg::Inventory(InventoryAction)`.

use std::sync::Arc;

use shared_proto::{
    ClientMsg, GameErrorCode, InventoryAction, InventoryMoveTarget, InventorySalvageTarget,
    ItemContainer, ServerMsg,
};
use tokio::sync::mpsc;

use crate::auth::AuthCharService;
use crate::db::{EntityDomainTag, ItemUid};
use crate::inventory::{
    move_container, open_container, salvage_items, use_item, ContainerKind, MoveTarget,
    SalvageTarget, UseTarget,
};
use crate::net::session::OutboundCommand;

use super::GatewayState;

fn map_container(c: ItemContainer) -> Result<ContainerKind, GameErrorCode> {
    match c {
        ItemContainer::Bag => Ok(ContainerKind::Bag),
        ItemContainer::Warehouse => Ok(ContainerKind::Warehouse),
        _ => Err(GameErrorCode::BadRequest),
    }
}

pub(super) async fn handle(
    msg: ClientMsg,
    state: &Arc<GatewayState>,
    active_session_id: Option<u64>,
    out_tx: &mpsc::Sender<OutboundCommand>,
) {
    let ClientMsg::Inventory(action) = msg else {
        return;
    };
    let Some(cid) = active_session_id
        .and_then(|sid| state.sessions.get_session_identity(sid))
        .and_then(|(_, cid)| cid)
    else {
        let _ = out_tx
            .send(OutboundCommand::Send(ServerMsg::Error {
                code: GameErrorCode::CharacterNotFound,
                message: "请先创建角色".into(),
            }))
            .await;
        return;
    };

    let summary_res: Result<String, (GameErrorCode, String)> = match action {
        InventoryAction::QueryInventory => Ok("已同步最新背包与仙府仓库".into()),
        InventoryAction::SortContainer { container } => Ok(format!(
            "已按天干品阶与类目顺序整理{}",
            if container == ItemContainer::Warehouse { "仙府仓库" } else { "乾坤百宝袋" }
        )),
        InventoryAction::MoveContainer { target, from, to } => {
            let from_k = match map_container(from) {
                Ok(k) => k,
                Err(code) => {
                    send_err(out_tx, code, "仅支持在背包与仙府仓库间存取").await;
                    return;
                }
            };
            let to_k = match map_container(to) {
                Ok(k) => k,
                Err(code) => {
                    send_err(out_tx, code, "仅支持在背包与仙府仓库间存取").await;
                    return;
                }
            };
            let mapped = match target {
                InventoryMoveTarget::Stack { item_def_id, bound, qty } => {
                    MoveTarget::Stack { item_def_id, bound, qty }
                }
                InventoryMoveTarget::Instance { item_uid } => MoveTarget::Instance { item_uid },
            };
            move_container(&state.db, &state.data, cid, &mapped, from_k, to_k)
                .map(|o| {
                    let dst = if to_k == ContainerKind::Warehouse { "仙府仓库" } else { "乾坤百宝袋" };
                    format!("已将 {} ×{} 移入{dst}", o.item_def_id, o.moved_qty)
                })
                .map_err(|e| (e.error_code(), e.to_string()))
        }
        InventoryAction::UseItem { item_def_id, qty, target_uid } => {
            let target = match target_uid {
                None => UseTarget::SelfCharacter,
                Some(uid) if ItemUid::domain(uid) == Some(EntityDomainTag::Pet) => UseTarget::Pet { pet_id: uid },
                Some(uid) if ItemUid::domain(uid) == Some(EntityDomainTag::Equipment) => {
                    UseTarget::Equipment { item_uid: uid }
                }
                Some(uid) => {
                    // Fallback inspection via ItemDef usable_context for legacy untagged IDs
                    match state.data.items.resolve(&item_def_id).map(|d| d.usable_context) {
                        Some(game_data::UsableContext::TargetPet) => UseTarget::Pet { pet_id: uid },
                        _ => UseTarget::Equipment { item_uid: uid },
                    }
                }
            };
            let seed = (crate::db::now_unix_ms() as u64) ^ cid.wrapping_mul(0x9E37_79B9);
            use_item(&state.db, &state.data, cid, &item_def_id, qty, target, seed)
                .map(|o| o.effect_summary)
                .map_err(|e| (e.error_code(), e.to_string()))
        }
        InventoryAction::OpenContainerItem {
            item_def_id,
            qty,
            choice_item_def_id,
        } => {
            let seed = (crate::db::now_unix_ms() as u64) ^ cid.wrapping_mul(0x517C_C1B7);
            open_container(
                &state.db,
                &state.data,
                cid,
                &item_def_id,
                qty,
                choice_item_def_id.as_deref(),
                seed,
            )
            .map(|o| o.summary)
            .map_err(|e| (e.error_code(), e.to_string()))
        }
        InventoryAction::BatchSalvage { targets } => {
            let mapped: Vec<SalvageTarget> = targets
                .into_iter()
                .map(|t| match t {
                    InventorySalvageTarget::Equipment { item_uid } => SalvageTarget::Equipment { item_uid },
                    InventorySalvageTarget::Stack { item_def_id, bound, qty } => {
                        SalvageTarget::Stack { item_def_id, bound, qty }
                    }
                })
                .collect();
            salvage_items(&state.db, &state.data, cid, &mapped)
                .map(|o| {
                    let _ = crate::guide_adapter::emit_and_notify(
                        &state.db,
                        &state.data,
                        &state.sessions,
                        cid,
                        xianguide::GuideDomainEvent::BoundItemSalvaged,
                    );
                    format!(
                        "批量分解 {} 件绑定物品，获得熔炼灵尘 +{}（当前累计 {}）",
                        o.salvaged_count, o.dust_gained, o.total_dust
                    )
                })
                .map_err(|e| (e.error_code(), e.to_string()))
        }
    };

    match summary_res {
        Ok(summary) => match AuthCharService::build_char_snapshot(&state.db, &state.data, cid) {
            Ok(snap) => {
                let inv = snap.inventory.clone();
                let _ = out_tx
                    .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(snap))))
                    .await;
                let _ = out_tx
                    .send(OutboundCommand::Send(ServerMsg::InventoryFeedback {
                        summary,
                        inventory: inv,
                    }))
                    .await;
            }
            Err(e) => send_err(out_tx, e.error_code(), e.to_string()).await,
        },
        Err((code, message)) => send_err(out_tx, code, message).await,
    }
}

async fn send_err(out_tx: &mpsc::Sender<OutboundCommand>, code: GameErrorCode, message: impl Into<String>) {
    let _ = out_tx
        .send(OutboundCommand::Send(ServerMsg::Error {
            code,
            message: message.into(),
        }))
        .await;
}
