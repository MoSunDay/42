//! Thin WebSocket gateway handler for `ClientMsg::Life(LifeCommand)`.

use shared_proto::{ClientMsg, GameErrorCode, LifeCommand, LifeServerEvent, ServerMsg};
use std::sync::atomic::Ordering;

use tokio::sync::mpsc;

use crate::db::now_unix_ms;
use crate::life_adapter::commission_tx::{
    accept_and_execute_commission_tx, cancel_commission_tx, create_commission_tx, query_commissions,
};
use crate::life_adapter::leaderboard::query_leaderboard;
use crate::life_adapter::craft_tx::{
    execute_brew_medicine_tx, execute_craft_artifact_tx,
    execute_forge_equip_tx_with_sacrifice_flag, execute_refine_essence_tx, LifeActionExecResult,
};
use crate::life_adapter::profession_tx::{choose_profession_tx, respec_profession_tx};
use crate::life_adapter::profile::build_life_profile_view;
use crate::life_adapter::talisman::{craft_vigor_talisman_tx, use_vigor_talisman_tx};
use crate::life_adapter::taming_tx::{execute_tame_fuse_pets_tx, execute_tame_learn_book_tx};
use crate::net::session::OutboundCommand;

use super::GatewayState;

async fn send_action_or_err(
    out_tx: &mpsc::Sender<OutboundCommand>,
    res: Result<LifeActionExecResult, crate::db::DbError>,
) {
    match res {
        Ok(action_res) => {
            let _ = out_tx
                .send(OutboundCommand::Send(ServerMsg::Life(
                    action_res.into_server_event(),
                )))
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

async fn send_profile_or_err(
    out_tx: &mpsc::Sender<OutboundCommand>,
    res: Result<shared_proto::LifeProfileView, crate::db::DbError>,
) {
    match res {
        Ok(view) => {
            let _ = out_tx
                .send(OutboundCommand::Send(ServerMsg::Life(
                    LifeServerEvent::ProfileSnapshot(view),
                )))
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

fn action_seed(cid: u64, salt: u64) -> u64 {
    (now_unix_ms() as u64)
        ^ cid.wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ salt.wrapping_mul(0xBF58_476D_1CE4_E5B9)
}

pub(super) async fn handle(
    msg: ClientMsg,
    state: &GatewayState,
    active_session_id: Option<u64>,
    out_tx: &mpsc::Sender<OutboundCommand>,
) {
    let ClientMsg::Life(cmd) = msg else {
        return;
    };
    let Some(cid) = active_session_id
        .and_then(|sid| state.sessions.get_session_identity(sid))
        .and_then(|(_, cid)| cid)
    else {
        let _ = out_tx
            .send(OutboundCommand::Send(ServerMsg::Error {
                code: GameErrorCode::CharacterNotFound,
                message: "请先登录并创建角色".into(),
            }))
            .await;
        return;
    };

    // Any XianLife protocol interaction opts this character into live `VigorChanged` pushes.
    state.sessions.enable_life_events_for_char(cid);

    match cmd {
        LifeCommand::QueryProfile => {
            send_profile_or_err(out_tx, build_life_profile_view(&state.db, &state.data, cid)).await;
        }
        LifeCommand::ChooseProfession { kind } => {
            let res = choose_profession_tx(&state.db, &state.data, cid, kind);
            if res.is_ok() {
                let prof = match kind {
                    shared_proto::WireLifeSkillKind::EquipForge => "equip_forge",
                    shared_proto::WireLifeSkillKind::Alchemy => "alchemy",
                    shared_proto::WireLifeSkillKind::ArtifactCraft => "artifact_craft",
                    shared_proto::WireLifeSkillKind::BeastTaming => "beast_taming",
                };
                let _ = crate::guide_adapter::emit_and_notify(
                    &state.db, &state.data, &state.sessions, cid,
                    xianguide::GuideDomainEvent::LifeSkillLearned { profession: prof.into() },
                );
            }
            send_profile_or_err(out_tx, res).await;
        }
        LifeCommand::RespecProfession { target, confirmed } => {
            send_profile_or_err(
                out_tx,
                respec_profession_tx(&state.db, &state.data, cid, target, confirmed),
            )
            .await;
        }
        LifeCommand::ExecuteForgeEquip {
            recipe_id,
            appearance_id,
        } => {
            let seed = action_seed(cid, recipe_id.len() as u64 ^ appearance_id.len() as u64);
            let res = execute_forge_equip_tx_with_sacrifice_flag(
                &state.db,
                &state.data,
                cid,
                &recipe_id,
                &appearance_id,
                seed,
            );
            match res {
                Ok((action_res, sacrifice_consumed)) => {
                    let _ = crate::guide_adapter::emit_and_notify(
                        &state.db,
                        &state.data,
                        &state.sessions,
                        cid,
                        xianguide::GuideDomainEvent::LifeCraftCompleted {
                            profession: "equip_forge".into(),
                            recipe_id: recipe_id.clone(),
                        },
                    );
                    send_action_or_err(out_tx, Ok(action_res)).await;
                    if sacrifice_consumed {
                        if let Ok(snap) =
                            crate::auth::AuthCharService::build_char_snapshot(&state.db, &state.data, cid)
                        {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(snap))))
                                .await;
                        }
                    }
                }
                Err(e) => {
                    send_action_or_err(out_tx, Err(e)).await;
                }
            }
        }
        LifeCommand::ExecuteBrewMedicine { recipe_id } => {
            let seed = action_seed(cid, recipe_id.len() as u64);
            send_action_or_err(
                out_tx,
                execute_brew_medicine_tx(&state.db, &state.data, cid, &recipe_id, seed),
            )
            .await;
        }
        LifeCommand::ExecuteCraftArtifact {
            recipe_id,
            artifact_id,
        } => {
            let seed = action_seed(cid, artifact_id.len() as u64);
            send_action_or_err(
                out_tx,
                execute_craft_artifact_tx(
                    &state.db,
                    &state.data,
                    cid,
                    &recipe_id,
                    &artifact_id,
                    seed,
                ),
            )
            .await;
        }
        LifeCommand::ExecuteRefineEssence { recipe_id } => {
            let seed = action_seed(cid, recipe_id.len() as u64 ^ 0x55AA);
            send_action_or_err(
                out_tx,
                execute_refine_essence_tx(&state.db, &state.data, cid, &recipe_id, seed),
            )
            .await;
        }
        LifeCommand::ExecuteTameLearnBook {
            pet_id,
            low_skill_id,
            protected_skill_id,
        } => {
            let seed = action_seed(cid, pet_id);
            send_action_or_err(
                out_tx,
                execute_tame_learn_book_tx(
                    &state.db,
                    &state.data,
                    cid,
                    pet_id,
                    &low_skill_id,
                    protected_skill_id.as_deref(),
                    seed,
                ),
            )
            .await;
        }
        LifeCommand::ExecuteTameFusePets {
            main_pet_id,
            sub_pet_id,
        } => {
            let seed = action_seed(cid, main_pet_id ^ sub_pet_id.rotate_left(17));
            send_action_or_err(
                out_tx,
                execute_tame_fuse_pets_tx(&state.db, &state.data, cid, main_pet_id, sub_pet_id, seed),
            )
            .await;
        }
        LifeCommand::CraftVigorTalisman { count } => {
            match craft_vigor_talisman_tx(&state.db, &state.data, cid, count) {
                Ok(out) => {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::Life(
                            LifeServerEvent::TalismanCrafted {
                                talismans_crafted: out.talismans_crafted,
                                vigor_spent: out.vigor_spent,
                                silver_spent: out.silver_spent,
                                current_vigor: out.next_state.current_vigor,
                            },
                        )))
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
        LifeCommand::UseVigorTalisman { count } => {
            match use_vigor_talisman_tx(&state.db, &state.data, cid, count) {
                Ok(out) => {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::Life(
                            LifeServerEvent::TalismanUsed {
                                talismans_consumed: out.talismans_consumed,
                                vigor_restored: out.vigor_restored,
                                current_vigor: out.next_state.current_vigor,
                                daily_remaining_uses: out.daily_remaining_uses,
                            },
                        )))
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
        LifeCommand::CreateCommission {
            target_crafter_char_id,
            fee_silver,
            payload,
        } => match create_commission_tx(
            &state.db,
            &state.data,
            cid,
            target_crafter_char_id,
            fee_silver,
            payload,
        ) {
            Ok(order) => {
                let _ = out_tx
                    .send(OutboundCommand::Send(ServerMsg::Life(
                        LifeServerEvent::CommissionUpdated {
                            order,
                            summary: "仙坊代工委造单发布成功，资产已双锁托管".into(),
                        },
                    )))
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
        },
        LifeCommand::AcceptCommission { commission_id } => {
            let seed = action_seed(cid, commission_id);
            match accept_and_execute_commission_tx(&state.db, &state.data, cid, commission_id, seed)
            {
                Ok(settled) => {
                    let client_cid = settled.order.client_char_id;
                    let summary = format!(
                        "代工委造 #{} 已完成：{}（实得代工费 {}，税费 {}）",
                        settled.order.commission_id,
                        settled.action_result.summary,
                        settled.fee_split.crafter_net_silver,
                        settled.fee_split.tax_burned_silver
                    );
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::Life(
                            settled.action_result.into_server_event(),
                        )))
                        .await;
                    let evt = ServerMsg::Life(LifeServerEvent::CommissionUpdated {
                        order: settled.order,
                        summary,
                    });
                    let _ = out_tx.send(OutboundCommand::Send(evt.clone())).await;
                    if state.sessions.is_life_events_enabled(client_cid) {
                        state.sessions.send_to_char(client_cid, evt);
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
        LifeCommand::CancelCommission { commission_id } => {
            match cancel_commission_tx(&state.db, &state.data, cid, commission_id) {
                Ok(order) => {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::Life(
                            LifeServerEvent::CommissionUpdated {
                                order,
                                summary: "代工委造单已撤销，银两、材料与灵兽锁定已全额退还".into(),
                            },
                        )))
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
        LifeCommand::QueryCommissions {
            profession,
            mine_only,
        } => match query_commissions(&state.db, cid, profession, mine_only) {
            Ok(orders) => {
                let _ = out_tx
                    .send(OutboundCommand::Send(ServerMsg::Life(
                        LifeServerEvent::CommissionList { orders },
                    )))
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
        },
        LifeCommand::QueryLeaderboard {
            kind,
            page,
            page_size,
        } => {
            let next_epoch = state.current_war_epoch.load(Ordering::Relaxed).saturating_add(1);
            match query_leaderboard(
                &state.db,
                &state.data,
                kind,
                page,
                page_size,
                Some(cid),
                next_epoch,
            ) {
                Ok(board) => {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::Life(
                            LifeServerEvent::LeaderboardPage(board),
                        )))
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
    }
}
