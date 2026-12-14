//! Equipment salvage, equip, gem socket, potential activation, anchor jade & enlightenment handlers.

use std::sync::atomic::Ordering;
use std::sync::Arc;

use shared_proto::{ClientMsg, GameErrorCode, ServerMsg};
use tokio::sync::mpsc;

use crate::auth::AuthCharService;
use crate::economy::EconomyService;
use crate::equip_forge;
use crate::net::session::OutboundCommand;

use super::GatewayState;

pub(super) async fn handle(
    msg: ClientMsg,
    state: &Arc<GatewayState>,
    active_session_id: Option<u64>,
    out_tx: &mpsc::Sender<OutboundCommand>,
) {
    match msg {
        ClientMsg::SalvageBoundItem { item_id } => {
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
            match EconomyService::salvage_bound_equipment(
                &state.db,
                &state.data,
                cid,
                item_id,
            ) {
                Ok(out) => {
                    let _ = crate::guide_adapter::emit_and_notify(&state.db, &state.data, &state.sessions, cid, xianguide::GuideDomainEvent::BoundItemSalvaged);
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::ActivityFeedback {
                            activity_id: "salvage".into(),
                            summary: format!(
                                "分解绑定装备成功，获得灵尘 +{}（当前累计 {}）",
                                out.dust_gained, out.total_dust
                            ),
                            rewards_summary: vec![format!("灵尘 +{}", out.dust_gained)],
                        }))
                        .await;
                    if let Ok(snap) = AuthCharService::build_char_snapshot_at_day(
                        &state.db,
                        &state.data,
                        cid,
                        state.daily.current_day(),
                    ) {
                        let _ = out_tx
                            .send(OutboundCommand::Send(ServerMsg::CharSnapshot(
                                Box::new(snap),
                            )))
                            .await;
                    }
                }
                Err(e) => {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::Error {
                            code: e.error_code(),
                            message: e.to_string(),
                        }))
                        .await;
                }
            }
        }
        ClientMsg::EquipItem { item_id } => {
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
            match AuthCharService::equip_item_and_sync(
                &state.db,
                &state.data,
                cid,
                item_id,
            ) {
                Ok(snap) => {
                    let _ = crate::guide_adapter::emit_and_notify(&state.db, &state.data, &state.sessions, cid, xianguide::GuideDomainEvent::EquipEquipped { slot: "equip".into() });
                    sync_aoi_appearance(state, cid, &snap);
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(
                            snap,
                        ))))
                        .await;
                }
                Err(e) => {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::Error {
                            code: e.error_code(),
                            message: e.to_string(),
                        }))
                        .await;
                }
            }
        }
        ClientMsg::SocketGem {
            equip_id,
            gem_kind,
            target_level,
        } => {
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
            match AuthCharService::socket_gem_and_sync(
                &state.db,
                &state.data,
                cid,
                equip_id,
                gem_kind,
                target_level,
            ) {
                Ok(snap) => {
                    let _ = crate::guide_adapter::emit_and_notify(&state.db, &state.data, &state.sessions, cid, xianguide::GuideDomainEvent::GemSocketed { gem_kind: format!("{gem_kind:?}").to_ascii_lowercase(), level: target_level });
                    sync_aoi_appearance(state, cid, &snap);
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(
                            snap,
                        ))))
                        .await;
                }
                Err(e) => {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::Error {
                            code: e.error_code(),
                            message: e.to_string(),
                        }))
                        .await;
                }
            }
        }
        ClientMsg::ActivatePotential {
            equip_id,
            confirmed,
        } => {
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
            let epoch = state.current_war_epoch.load(Ordering::Relaxed);
            match AuthCharService::activate_potential_and_sync(
                &state.db,
                &state.data,
                cid,
                equip_id,
                confirmed,
                epoch,
            ) {
                Ok(snap) => {
                    state.world.update_entity_flags(cid, Some(true), None, None);
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(
                            snap,
                        ))))
                        .await;
                }
                Err(e) => {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::Error {
                            code: e.error_code(),
                            message: e.to_string(),
                        }))
                        .await;
                }
            }
        }
        ClientMsg::ApplySpiritAnchorJade { equip_id } => {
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
            match state
                .db
                .tx_apply_spirit_anchor_jade(cid as i64, equip_id as i64)
                .and_then(|_| {
                    AuthCharService::build_char_snapshot(&state.db, &state.data, cid)
                }) {
                Ok(snap) => {
                    sync_aoi_appearance(state, cid, &snap);
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(
                            snap,
                        ))))
                        .await;
                }
                Err(e) => {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::Error {
                            code: e.error_code(),
                            message: e.to_string(),
                        }))
                        .await;
                }
            }
        }
        ClientMsg::EnlightenEquip {
            equip_id,
            school,
            stone_grade,
        } => {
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
            match AuthCharService::enlighten_equip_and_sync(
                &state.db,
                &state.data,
                cid,
                equip_id,
                school,
                stone_grade,
            ) {
                Ok(snap) => {
                    let _ = crate::guide_adapter::emit_and_notify(&state.db, &state.data, &state.sessions, cid, xianguide::GuideDomainEvent::EquipEnlightened { school: format!("{school:?}").to_ascii_lowercase() });
                    sync_aoi_appearance(state, cid, &snap);
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(
                            snap,
                        ))))
                        .await;
                }
                Err(e) => {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::Error {
                            code: e.error_code(),
                            message: e.to_string(),
                        }))
                        .await;
                }
            }
        }
        ClientMsg::UnequipItem { slot } => {
            let Some(cid) = active_session_id
                .and_then(|sid| state.sessions.get_session_identity(sid))
                .and_then(|(_, cid)| cid)
            else {
                send_no_char(out_tx).await;
                return;
            };
            send_snap_or_err_with_aoi(
                state,
                cid,
                out_tx,
                equip_forge::unequip_slot_and_sync(&state.db, &state.data, cid, slot),
            )
            .await;
        }
        ClientMsg::CraftEquipment { appearance_id } => {
            let Some(cid) = active_session_id
                .and_then(|sid| state.sessions.get_session_identity(sid))
                .and_then(|(_, cid)| cid)
            else {
                send_no_char(out_tx).await;
                return;
            };
            match equip_forge::craft_equipment_and_sync(&state.db, &state.data, cid, &appearance_id)
            {
                Ok((blank, snap)) => {
                    let _ = crate::guide_adapter::emit_and_notify(&state.db, &state.data, &state.sessions, cid, xianguide::GuideDomainEvent::EquipCrafted { appearance_id: blank.appearance_id.clone() });
                    let floor_note = blank
                        .guaranteed_min_grade
                        .map(|g| format!("（祭炼保底：不低于{}）", g.zh_title()))
                        .unwrap_or_default();
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::ActivityFeedback {
                            activity_id: "craft_equipment".into(),
                            summary: format!(
                                "打造成功：获得未鉴定坯件「{}」{}，请前往鉴定揭晓天干品阶",
                                blank.name, floor_note
                            ),
                            rewards_summary: vec![format!("未鉴定装备「{}」{}×1", blank.name, floor_note)],
                        }))
                        .await;
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(snap))))
                        .await;
                }
                Err(e) => {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::Error {
                            code: e.error_code(),
                            message: e.to_string(),
                        }))
                        .await;
                }
            }
        }
        ClientMsg::SacrificeEquipmentForForge { item_id } => {
            let Some(cid) = active_session_id
                .and_then(|sid| state.sessions.get_session_identity(sid))
                .and_then(|(_, cid)| cid)
            else {
                send_no_char(out_tx).await;
                return;
            };
            match equip_forge::sacrifice_equipment_for_forge_and_sync(
                &state.db,
                &state.data,
                cid,
                item_id,
            ) {
                Ok((out, snap)) => {
                    let floor_desc = out
                        .pool
                        .guaranteed_min_grade
                        .map(|g| format!("不低于{}", g.zh_title()))
                        .unwrap_or_else(|| "无".to_string());
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::ActivityFeedback {
                            activity_id: "forge_sacrifice".into(),
                            summary: format!(
                                "祭炼成功：投入「{}」（+{} 祭炼值）｜已祭炼 丙×{} 乙×{} 甲×{}｜祭炼值 {}/{}｜当前保底：{}",
                                out.sacrificed_name,
                                out.added_value,
                                out.pool.bing_count,
                                out.pool.yi_count,
                                out.pool.jia_count,
                                out.pool.sacrifice_value,
                                out.pool.max_value,
                                floor_desc,
                            ),
                            rewards_summary: vec![format!(
                                "祭炼值 {}/{}（保底：{}）",
                                out.pool.sacrifice_value, out.pool.max_value, floor_desc
                            )],
                        }))
                        .await;
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(snap))))
                        .await;
                }
                Err(e) => {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::Error {
                            code: e.error_code(),
                            message: e.to_string(),
                        }))
                        .await;
                }
            }
        }
        ClientMsg::IdentifyEquipment { item_id } => {
            let Some(cid) = active_session_id
                .and_then(|sid| state.sessions.get_session_identity(sid))
                .and_then(|(_, cid)| cid)
            else {
                send_no_char(out_tx).await;
                return;
            };
            let seed = crate::db::now_unix_ms() as u64 ^ item_id;
            match equip_forge::identify_equipment_and_sync(&state.db, &state.data, cid, item_id, seed)
            {
                Ok((eq, snap)) => {
                    let _ = crate::guide_adapter::emit_and_notify(&state.db, &state.data, &state.sessions, cid, xianguide::GuideDomainEvent::EquipIdentified { slot: format!("{:?}", eq.slot).to_ascii_lowercase(), grade: format!("{:?}", eq.grade) });
                    let trade_tag = if eq.tradable { "可交易" } else { "绑定" };
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::ActivityFeedback {
                            activity_id: "identify_equipment".into(),
                            summary: format!("鉴定成功：「{}」（{}）", eq.name, trade_tag),
                            rewards_summary: vec![format!("{}（{}）", eq.name, trade_tag)],
                        }))
                        .await;
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(snap))))
                        .await;
                }
                Err(e) => {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::Error {
                            code: e.error_code(),
                            message: e.to_string(),
                        }))
                        .await;
                }
            }
        }
        ClientMsg::BurnEquipment { item_id, confirmed } => {
            let Some(cid) = active_session_id
                .and_then(|sid| state.sessions.get_session_identity(sid))
                .and_then(|(_, cid)| cid)
            else {
                send_no_char(out_tx).await;
                return;
            };
            let epoch = state.current_war_epoch.load(Ordering::Relaxed);
            send_snap_or_err_with_aoi(
                state,
                cid,
                out_tx,
                equip_forge::burn_equipment_and_sync(
                    &state.db,
                    &state.data,
                    cid,
                    item_id,
                    confirmed,
                    epoch,
                ),
            )
            .await;
        }
        ClientMsg::RenewEquipmentBurn { item_id } => {
            let Some(cid) = active_session_id
                .and_then(|sid| state.sessions.get_session_identity(sid))
                .and_then(|(_, cid)| cid)
            else {
                send_no_char(out_tx).await;
                return;
            };
            send_snap_or_err_with_aoi(
                state,
                cid,
                out_tx,
                equip_forge::renew_equipment_burn_and_sync(&state.db, &state.data, cid, item_id),
            )
            .await;
        }
        _ => {}
    }
}

fn sync_aoi_appearance(state: &Arc<GatewayState>, cid: u64, snap: &shared_proto::CharSnapshot) {
    let has_pot = snap.equipment.iter().any(|e| e.equipped && e.potential_active);
    let apps = shared_proto::extract_equipped_appearances(&snap.equipment);
    state.world.update_entity_appearance(cid, apps, Some(has_pot));
}

async fn send_no_char(out_tx: &mpsc::Sender<OutboundCommand>) {
    let _ = out_tx
        .send(OutboundCommand::Send(ServerMsg::Error {
            code: GameErrorCode::CharacterNotFound,
            message: "请先创建角色".into(),
        }))
        .await;
}

async fn send_snap_or_err_with_aoi(
    state: &Arc<GatewayState>,
    cid: u64,
    out_tx: &mpsc::Sender<OutboundCommand>,
    res: Result<shared_proto::CharSnapshot, crate::db::DbError>,
) {
    match res {
        Ok(
snap) => {
            sync_aoi_appearance(state, cid, &snap);
            let _ = out_tx
                .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(snap))))
                .await;
        }
        Err(e) => {
            let _ = out_tx
                .send(OutboundCommand::Send(ServerMsg::Error {
                    code: e.error_code(),
                    message: e.to_string(),
                }))
                .await;
        }
    }
}
