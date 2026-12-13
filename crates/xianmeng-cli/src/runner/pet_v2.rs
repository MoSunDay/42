//! Pet System v2 atomic CLI handlers (`pet fuse`, `pet upgrade-pill`, `pet learn-book`,
//! `pet burn`, `pet release`) wired cleanly to live binary WebSocket `ClientMsg` RPCs.

use game_data::GameData;
use serde_json::json;
use shared_proto::{ClientMsg, GameErrorCode, ServerMsg};

use crate::cli::{CliArgs, PetAction};
use crate::output::CliOutput;

use super::{connect_and_authenticate, recv_matching, run_char_mutation};

pub(super) async fn execute_pet_v2_action(
    args: &CliArgs,
    data: &GameData,
    action: &PetAction,
) -> CliOutput {
    match action {
        PetAction::Equip { pet_id, slot } => {
            run_char_mutation(
                args,
                data,
                "pet.equip",
                ClientMsg::SetPetLoadout {
                    pet_id: *pet_id,
                    loadout_slot: *slot,
                },
            )
            .await
        }
        PetAction::Wash { pet_id } => {
            run_char_mutation(
                args,
                data,
                "pet.wash",
                ClientMsg::WashPetAptitude { pet_id: *pet_id },
            )
            .await
        }
        PetAction::Fuse {
            main_pet_id,
            sub_pet_id,
        } => {
            let cmd = "pet.fuse";
            let mut conn = match connect_and_authenticate(args, cmd).await {
                Ok(c) => c,
                Err(o) => return o,
            };
            if let Err(e) = conn
                .ws
                .send_msg(&ClientMsg::FusePets {
                    main_pet_id: *main_pet_id,
                    sub_pet_id: *sub_pet_id,
                })
                .await
            {
                conn.ws.close().await;
                return CliOutput::network_err(cmd, e);
            }
            let res = recv_matching(&mut conn.ws, cmd, |m| {
                matches!(m, ServerMsg::PetFusionResult { .. })
            })
            .await;
            conn.ws.close().await;
            match res {
                Ok(ServerMsg::PetFusionResult {
                    new_pet,
                    consumed_ids,
                    silver_balance,
                }) => CliOutput::ok(
                    cmd,
                    json!({
                        "new_pet_id": new_pet.pet_id,
                        "name": new_pet.name,
                        "archetype_id": new_pet.archetype_id,
                        "grade": new_pet.grade,
                        "grade_title": new_pet.grade.zh_title(),
                        "aptitude": new_pet.aptitude,
                        "rating_score": new_pet.rating_score,
                        "skills": new_pet.skills,
                        "generation": new_pet.generation,
                        "consumed_ids": consumed_ids,
                        "silver_balance": silver_balance,
                    }),
                ),
                Err(o) => o,
                _ => CliOutput::network_err(cmd, "unexpected fusion response"),
            }
        }
        PetAction::UpgradePill { pet_id } => {
            let cmd = "pet.upgrade-pill";
            let mut conn = match connect_and_authenticate(args, cmd).await {
                Ok(c) => c,
                Err(o) => return o,
            };
            if let Err(e) = conn
                .ws
                .send_msg(&ClientMsg::UsePetUpgradePill { pet_id: *pet_id })
                .await
            {
                conn.ws.close().await;
                return CliOutput::network_err(cmd, e);
            }
            let res = recv_matching(&mut conn.ws, cmd, |m| {
                matches!(m, ServerMsg::PetSkillUpgraded { .. })
            })
            .await;
            conn.ws.close().await;
            match res {
                Ok(ServerMsg::PetSkillUpgraded {
                    pet_id,
                    from_skill_id,
                    to_skill_id,
                    old_grade,
                    new_grade,
                    new_rating_score,
                    remaining_pills,
                }) => CliOutput::ok(
                    cmd,
                    json!({
                        "pet_id": pet_id,
                        "from_skill_id": from_skill_id,
                        "to_skill_id": to_skill_id,
                        "old_grade": old_grade.zh_title(),
                        "new_grade": new_grade.zh_title(),
                        "new_rating_score": new_rating_score,
                        "remaining_pills": remaining_pills,
                    }),
                ),
                Err(o) => o,
                _ => CliOutput::network_err(cmd, "unexpected upgrade pill response"),
            }
        }
        PetAction::LearnBook { pet_id, skill_id } => {
            run_char_mutation(
                args,
                data,
                "pet.learn-book",
                ClientMsg::LearnPetBook {
                    pet_id: *pet_id,
                    skill_id: skill_id.clone(),
                },
            )
            .await
        }
        PetAction::Burn { pet_id, confirm } => {
            if !confirm {
                return CliOutput::business_err(
                    "pet.burn",
                    Some(GameErrorCode::PotentialConfirmationRequired),
                    "燃魂需显式传入 --confirm 确认（世界级帮战结算后该灵兽将永久消失）",
                );
            }
            run_char_mutation(
                args,
                data,
                "pet.burn",
                ClientMsg::IgnitePetBurn {
                    pet_id: *pet_id,
                    confirmed: true,
                },
            )
            .await
        }
        PetAction::Release { pet_id } => {
            run_char_mutation(
                args,
                data,
                "pet.release",
                ClientMsg::ReleasePet { pet_id: *pet_id },
            )
            .await
        }
    }
}
