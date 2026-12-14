//! Async RPC runner for `xianmeng-cli life ...` commands with single-JSON output.

use serde_json::json;
use shared_proto::{ClientMsg, GameErrorCode, LifeCommand, LifeServerEvent, ServerMsg};

use crate::cli::CliArgs;
use crate::cli_life::{
    build_life_commission_payload, parse_life_kind, LifeAction, LifeCommissionAction,
    LifeTalismanAction,
};
use crate::output::CliOutput;

use super::{connect_and_authenticate, recv_matching};

async fn exec_life_rpc<F>(args: &CliArgs, cmd: &str, msg: LifeCommand, matcher: F) -> CliOutput
where
    F: Fn(&LifeServerEvent) -> bool,
{
    let mut conn = match connect_and_authenticate(args, cmd).await {
        Ok(c) => c,
        Err(o) => return o,
    };
    if let Err(e) = conn.ws.send_msg(&ClientMsg::Life(msg)).await {
        return CliOutput::network_err(cmd, e);
    }
    let resp = match recv_matching(&mut conn.ws, cmd, |m| match m {
        ServerMsg::Life(ev) => matcher(ev),
        _ => false,
    })
    .await
    {
        Ok(v) => v,
        Err(o) => return o,
    };
    conn.ws.close().await;
    match resp {
        ServerMsg::Life(ev) => match serde_json::to_value(&ev) {
            Ok(v) => CliOutput::ok(cmd, v),
            Err(e) => CliOutput::network_err(cmd, format!("serialize life event failed: {e}")),
        },
        _ => unreachable!(),
    }
}

pub(super) async fn handle_life(args: &CliArgs, action: &LifeAction) -> CliOutput {
    match action {
        LifeAction::Profile => {
            exec_life_rpc(args, "life.profile", LifeCommand::QueryProfile, |ev| {
                matches!(ev, LifeServerEvent::ProfileSnapshot(_))
            })
            .await
        }
        LifeAction::Learn { kind } => {
            let parsed = match parse_life_kind(kind) {
                Ok(k) => k,
                Err(e) => return CliOutput::business_err("life.learn", Some(GameErrorCode::BadRequest), e),
            };
            exec_life_rpc(
                args,
                "life.learn",
                LifeCommand::ChooseProfession { kind: parsed },
                |ev| matches!(ev, LifeServerEvent::ProfileSnapshot(_)),
            )
            .await
        }
        LifeAction::Respec { kind, confirmed } => {
            let parsed = match parse_life_kind(kind) {
                Ok(k) => k,
                Err(e) => return CliOutput::business_err("life.respec", Some(GameErrorCode::BadRequest), e),
            };
            exec_life_rpc(
                args,
                "life.respec",
                LifeCommand::RespecProfession {
                    target: parsed,
                    confirmed: *confirmed,
                },
                |ev| matches!(ev, LifeServerEvent::ProfileSnapshot(_)),
            )
            .await
        }
        LifeAction::Leaderboard {
            kind,
            page,
            page_size,
        } => {
            let parsed = match parse_life_kind(kind) {
                Ok(k) => k,
                Err(e) => {
                    return CliOutput::business_err(
                        "life.leaderboard",
                        Some(GameErrorCode::BadRequest),
                        e,
                    )
                }
            };
            exec_life_rpc(
                args,
                "life.leaderboard",
                LifeCommand::QueryLeaderboard {
                    kind: parsed,
                    page: *page,
                    page_size: *page_size,
                },
                |ev| matches!(ev, LifeServerEvent::LeaderboardPage(_)),
            )
            .await
        }
        LifeAction::Craft {
            action,
            recipe,
            appearance,
            artifact,
            pet_id,
            skill,
            protect,
            sub_pet_id,
        } => {
            let payload = match build_life_commission_payload(
                action,
                recipe.as_deref(),
                appearance.as_deref(),
                artifact.as_deref(),
                *pet_id,
                skill.as_deref(),
                protect.as_deref(),
                *sub_pet_id,
            ) {
                Ok(p) => p,
                Err(e) => return CliOutput::business_err("life.craft", Some(GameErrorCode::BadRequest), e),
            };
            let wire_cmd = match payload {
                shared_proto::LifeCommissionPayload::ForgeEquip {
                    recipe_id,
                    appearance_id,
                } => LifeCommand::ExecuteForgeEquip {
                    recipe_id,
                    appearance_id,
                },
                shared_proto::LifeCommissionPayload::BrewMedicine { recipe_id } => {
                    LifeCommand::ExecuteBrewMedicine { recipe_id }
                }
                shared_proto::LifeCommissionPayload::CraftArtifact {
                    recipe_id,
                    artifact_id,
                } => LifeCommand::ExecuteCraftArtifact {
                    recipe_id,
                    artifact_id,
                },
                shared_proto::LifeCommissionPayload::RefineArtifactEssence { recipe_id } => {
                    LifeCommand::ExecuteRefineEssence { recipe_id }
                }
                shared_proto::LifeCommissionPayload::TameLearnBook {
                    pet_id,
                    low_skill_id,
                    protected_skill_id,
                } => LifeCommand::ExecuteTameLearnBook {
                    pet_id,
                    low_skill_id,
                    protected_skill_id,
                },
                shared_proto::LifeCommissionPayload::TameFusePets {
                    main_pet_id,
                    sub_pet_id,
                } => LifeCommand::ExecuteTameFusePets {
                    main_pet_id,
                    sub_pet_id,
                },
            };
            exec_life_rpc(args, "life.craft", wire_cmd, |ev| {
                matches!(ev, LifeServerEvent::ActionResult { .. })
            })
            .await
        }
        LifeAction::Talisman { action } => match action {
            LifeTalismanAction::Craft { count } => {
                exec_life_rpc(
                    args,
                    "life.talisman.craft",
                    LifeCommand::CraftVigorTalisman { count: *count },
                    |ev| matches!(ev, LifeServerEvent::TalismanCrafted { .. }),
                )
                .await
            }
            LifeTalismanAction::Use { count } => {
                exec_life_rpc(
                    args,
                    "life.talisman.use",
                    LifeCommand::UseVigorTalisman { count: *count },
                    |ev| matches!(ev, LifeServerEvent::TalismanUsed { .. }),
                )
                .await
            }
        },
        LifeAction::Commissions { kind, open, mine } => {
            let prof = match kind.as_deref() {
                Some(k) => match parse_life_kind(k) {
                    Ok(v) => Some(v),
                    Err(e) => {
                        return CliOutput::business_err(
                            "life.commissions",
                            Some(GameErrorCode::BadRequest),
                            e,
                        )
                    }
                },
                None => None,
            };
            let mine_only = *mine && !*open;
            let out = exec_life_rpc(
                args,
                "life.commissions",
                LifeCommand::QueryCommissions {
                    profession: prof,
                    mine_only,
                },
                |ev| matches!(ev, LifeServerEvent::CommissionList { .. }),
            )
            .await;
            if out.ok {
                CliOutput::ok(
                    "life.commissions",
                    json!({ "mine_only": mine_only, "result": out.data }),
                )
            } else {
                out
            }
        }
        LifeAction::Commission { action } => match action {
            LifeCommissionAction::Create {
                action,
                fee,
                target_crafter,
                recipe,
                appearance,
                artifact,
                pet_id,
                skill,
                protect,
                sub_pet_id,
            } => {
                let payload = match build_life_commission_payload(
                    action,
                    recipe.as_deref(),
                    appearance.as_deref(),
                    artifact.as_deref(),
                    *pet_id,
                    skill.as_deref(),
                    protect.as_deref(),
                    *sub_pet_id,
                ) {
                    Ok(p) => p,
                    Err(e) => {
                        return CliOutput::business_err(
                            "life.commission.create",
                            Some(GameErrorCode::BadRequest),
                            e,
                        )
                    }
                };
                exec_life_rpc(
                    args,
                    "life.commission.create",
                    LifeCommand::CreateCommission {
                        target_crafter_char_id: *target_crafter,
                        fee_silver: *fee,
                        payload,
                    },
                    |ev| matches!(ev, LifeServerEvent::CommissionUpdated { .. }),
                )
                .await
            }
            LifeCommissionAction::Accept { id } => {
                exec_life_rpc(
                    args,
                    "life.commission.accept",
                    LifeCommand::AcceptCommission { commission_id: *id },
                    |ev| matches!(ev, LifeServerEvent::CommissionUpdated { .. }),
                )
                .await
            }
            LifeCommissionAction::Cancel { id } => {
                exec_life_rpc(
                    args,
                    "life.commission.cancel",
                    LifeCommand::CancelCommission { commission_id: *id },
                    |ev| matches!(ev, LifeServerEvent::CommissionUpdated { .. }),
                )
                .await
            }
        },
    }
}
