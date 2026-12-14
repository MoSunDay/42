//! Artifact equip/unequip/recharge, gem synth, pet loadout/wash, auto-combat & agent event handlers.

use std::sync::atomic::Ordering;
use std::sync::Arc;

use shared_proto::{ClientMsg, GameErrorCode, ServerMsg};
use tokio::sync::mpsc;

use crate::auth::AuthCharService;
use crate::db::now_unix_ms;
use crate::net::session::OutboundCommand;
use crate::pet_service;

use super::GatewayState;

pub(super) async fn handle(
    msg: ClientMsg,
    state: &Arc<GatewayState>,
    active_session_id: Option<u64>,
    out_tx: &mpsc::Sender<OutboundCommand>,
) {
    match msg {
        ClientMsg::EquipArtifact { item_id, slot_idx } => {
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
            match AuthCharService::equip_artifact_and_sync(
                &state.db,
                &state.data,
                cid,
                item_id,
                slot_idx,
            ) {
                Ok(snap) => {
                    let _ = crate::guide_adapter::emit_and_notify(&state.db, &state.data, &state.sessions, cid, xianguide::GuideDomainEvent::ArtifactEquipped { artifact_id: item_id.to_string(), slot_idx });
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
        ClientMsg::UnequipArtifact { slot_idx } => {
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
            match AuthCharService::unequip_artifact_and_sync(
                &state.db,
                &state.data,
                cid,
                slot_idx,
            ) {
                Ok(snap) => {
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
        ClientMsg::RechargeArtifact {
            target_slot_idx,
            sacrifice_item_id,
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
            match AuthCharService::recharge_artifact_slot_and_sync(
                &state.db,
                &state.data,
                cid,
                target_slot_idx,
                sacrifice_item_id,
            ) {
                Ok(snap) => {
                    let _ = crate::guide_adapter::emit_and_notify(&state.db, &state.data, &state.sessions, cid, xianguide::GuideDomainEvent::ArtifactRecharged { slot_idx: target_slot_idx, added_charges: 1 });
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
        ClientMsg::SynthGem { gem_kind, level } => {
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
            match AuthCharService::synth_gem_and_sync(
                &state.db,
                &state.data,
                cid,
                gem_kind,
                level,
            ) {
                Ok(snap) => {
                    let _ = crate::guide_adapter::emit_and_notify(&state.db, &state.data, &state.sessions, cid, xianguide::GuideDomainEvent::GemSynthed { gem_kind: format!("{gem_kind:?}").to_ascii_lowercase(), target_level: level.saturating_add(1) });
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
        ClientMsg::SetPetLoadout {
            pet_id,
            loadout_slot,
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
            match AuthCharService::set_pet_loadout_and_sync(
                &state.db,
                &state.data,
                cid,
                pet_id,
                loadout_slot,
            ) {
                Ok(snap) => {
                    let _ = crate::guide_adapter::emit_and_notify(&state.db, &state.data, &state.sessions, cid, xianguide::GuideDomainEvent::PetLoadoutSet { slot_idx: loadout_slot });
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
        ClientMsg::WashPetAptitude { pet_id } => {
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
            match AuthCharService::wash_pet_aptitude_and_sync(
                &state.db,
                &state.data,
                cid,
                pet_id,
            ) {
                Ok(snap) => {
                    let _ = crate::guide_adapter::emit_and_notify(&state.db, &state.data, &state.sessions, cid, xianguide::GuideDomainEvent::PetWashed);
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
        ClientMsg::FusePets {
            main_pet_id,
            sub_pet_id,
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
            let seed = (now_unix_ms() as u64) ^ main_pet_id.wrapping_mul(31) ^ sub_pet_id;
            match pet_service::fuse_pets_tx(&state.db, &state.data, cid, main_pet_id, sub_pet_id, seed) {
                Ok(res) => {
                    let _ = crate::guide_adapter::emit_and_notify(&state.db, &state.data, &state.sessions, cid, xianguide::GuideDomainEvent::PetFused { result_skill_count: res.new_pet.skills.len() as u8 });
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::PetFusionResult {
                            new_pet: res.new_pet,
                            consumed_ids: res.consumed_ids,
                            silver_balance: res.silver_balance,
                        }))
                        .await;
                    if let Ok(snap) = AuthCharService::build_char_snapshot(&state.db, &state.data, cid) {
                        let _ = out_tx
                            .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(snap))))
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
        ClientMsg::UsePetUpgradePill { pet_id } => {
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
            let seed = (now_unix_ms() as u64) ^ pet_id.wrapping_mul(131);
            match pet_service::use_upgrade_pill_tx(&state.db, &state.data, cid, pet_id, seed) {
                Ok(res) => {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::PetSkillUpgraded {
                            pet_id: res.pet_id,
                            from_skill_id: res.from_skill_id,
                            to_skill_id: res.to_skill_id,
                            old_grade: res.old_grade,
                            new_grade: res.new_grade,
                            new_rating_score: res.new_rating_score,
                            remaining_pills: res.remaining_pills,
                        }))
                        .await;
                    if let Ok(snap) = AuthCharService::build_char_snapshot(&state.db, &state.data, cid) {
                        let _ = out_tx
                            .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(snap))))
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
        ClientMsg::LearnPetBook { pet_id, skill_id } => {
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
            let seed = (now_unix_ms() as u64) ^ pet_id.wrapping_mul(313);
            match pet_service::learn_pet_book_tx(&state.db, &state.data, cid, pet_id, &skill_id, seed) {
                Ok(()) => {
                    let _ = crate::guide_adapter::emit_and_notify(&state.db, &state.data, &state.sessions, cid, xianguide::GuideDomainEvent::PetBookLearned { skill_id: skill_id.clone() });
                    if let Ok(snap) = AuthCharService::build_char_snapshot(&state.db, &state.data, cid) {
                        let _ = out_tx
                            .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(snap))))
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
        ClientMsg::IgnitePetBurn { pet_id, confirmed } => {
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
            match pet_service::ignite_pet_burn_tx(&state.db, &state.data, cid, pet_id, epoch, confirmed) {
                Ok(()) => {
                    if let Ok(snap) = AuthCharService::build_char_snapshot(&state.db, &state.data, cid) {
                        let _ = out_tx
                            .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(snap))))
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
        ClientMsg::ReleasePet { pet_id } => {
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
            match pet_service::release_pet_tx(&state.db, &state.data, cid, pet_id) {
                Ok(_) => {
                    if let Ok(snap) = AuthCharService::build_char_snapshot(&state.db, &state.data, cid) {
                        let _ = out_tx
                            .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(snap))))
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
        ClientMsg::SetAutoCombat { preset } => {
            let summary = format!("已更新自动作战预设：{preset:?}");
            let _ = out_tx
                .send(OutboundCommand::Send(ServerMsg::ActivityFeedback {
                    activity_id: "auto_combat".into(),
                    summary,
                    rewards_summary: vec![format!("{preset:?}")],
                }))
                .await;
        }
        ClientMsg::SubscribeAgentEvents { kinds } => {
            if let Some(cid) = active_session_id
                .and_then(|sid| state.sessions.get_session_identity(sid))
                .and_then(|(_, cid)| cid)
            {
                state.sessions.subscribe_agent_events(cid, &kinds);
            }
            let kind_names: Vec<String> =
                kinds.iter().map(|k| format!("{k:?}")).collect();
            let _ = out_tx
                .send(OutboundCommand::Send(ServerMsg::ActivityFeedback {
                    activity_id: "agent_events".into(),
                    summary: format!("已订阅事件唤醒：{}", kind_names.join(",")),
                    rewards_summary: kind_names,
                }))
                .await;
            // Immediate ChargeLow check if subscribed and any equipped artifact <= 2 charges
            if kinds.contains(&shared_proto::AgentEventKind::ChargeLow) {
                if let Some(cid) = active_session_id
                    .and_then(|sid| state.sessions.get_session_identity(sid))
                    .and_then(|(_, cid)| cid)
                {
                    if let Ok(snap) = AuthCharService::build_char_snapshot(
                        &state.db,
                        &state.data,
                        cid,
                    ) {
                        let low: Vec<_> = snap
                            .artifacts
                            .iter()
                            .filter(|a| a.equipped_slot.is_some() && a.charges <= 2)
                            .collect();
                        if !low.is_empty() {
                            let detail = serde_json::json!({
                                "low_artifacts": low.iter().map(|a| serde_json::json!({
                                    "slot": a.equipped_slot,
                                    "artifact_id": a.artifact_id,
                                    "charges": a.charges
                                })).collect::<Vec<_>>()
                            })
                            .to_string();
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::AgentAlert {
                                    kind: shared_proto::AgentEventKind::ChargeLow,
                                    summary: format!(
                                        "{} 件已装备法器剩余充能 <= 2，建议尽快同名充能",
                                        low.len()
                                    ),
                                    detail_json: detail,
                                }))
                                .await;
                        }
                    }
                }
            }
        }
        _ => {}
    }
}
