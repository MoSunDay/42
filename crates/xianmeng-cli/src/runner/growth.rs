//! Equipment, Gems, Potential Activation, Taixu Jade, Artifacts, Pets & Medicines CLI handlers.

use game_data::GameData;
use serde_json::json;
use shared_proto::{CharSnapshot, ClientMsg, GameErrorCode, MarketItemPayload, ServerMsg};

use crate::cli::*;
use crate::output::{build_compact_state_summary, CliOutput};

use super::{connect_and_authenticate, recv_matching, run_char_mutation};

pub(super) async fn handle_growth(args: &CliArgs, data: &GameData) -> CliOutput {
    match &args.command {
        CliCommand::Equip { item_id } => {
            run_char_mutation(args, data, "equip", ClientMsg::EquipItem { item_id: *item_id }).await
        }

        CliCommand::Gem { action } => match action {
            GemAction::Synth { kind, level } => match parse_gem_kind(kind) {
                Ok(gem_kind) => {
                    run_char_mutation(
                        args,
                        data,
                        "gem.synth",
                        ClientMsg::SynthGem {
                            gem_kind,
                            level: *level,
                        },
                    )
                    .await
                }
                Err(e) => CliOutput::business_err("gem.synth", Some(GameErrorCode::BadRequest), e),
            },
            GemAction::Socket {
                equip_id,
                kind,
                level,
            } => match parse_gem_kind(kind) {
                Ok(gem_kind) => {
                    run_char_mutation(
                        args,
                        data,
                        "gem.socket",
                        ClientMsg::SocketGem {
                            equip_id: *equip_id,
                            gem_kind,
                            target_level: *level,
                        },
                    )
                    .await
                }
                Err(e) => CliOutput::business_err("gem.socket", Some(GameErrorCode::BadRequest), e),
            },
            GemAction::ActivatePotential { equip_id, confirm } => {
                if !confirm {
                    return CliOutput::business_err(
                        "gem.activate-potential",
                        Some(GameErrorCode::PotentialConfirmationRequired),
                        "激活装备潜能须显式传入 --confirm 确认帮战结束后自动销毁风险",
                    );
                }
                run_char_mutation(
                    args,
                    data,
                    "gem.activate-potential",
                    ClientMsg::ActivatePotential {
                        equip_id: *equip_id,
                        confirmed: true,
                    },
                )
                .await
            }
        },

        CliCommand::Jade {
            action: JadeAction::Extend { equip_id },
        } => {
            run_char_mutation(
                args,
                data,
                "jade.extend",
                ClientMsg::ApplySpiritAnchorJade {
                    equip_id: *equip_id,
                },
            )
            .await
        }

        CliCommand::Enlighten {
            equip_id,
            school,
            grade,
        } => {
            let sc = match parse_enlightenment_school(school) {
                Ok(v) => v,
                Err(e) => return CliOutput::business_err("enlighten", Some(GameErrorCode::BadRequest), e),
            };
            let gr = match parse_grade(grade) {
                Ok(v) => v,
                Err(e) => return CliOutput::business_err("enlighten", Some(GameErrorCode::BadRequest), e),
            };
            run_char_mutation(
                args,
                data,
                "enlighten",
                ClientMsg::EnlightenEquip {
                    equip_id: *equip_id,
                    school: sc,
                    stone_grade: gr,
                },
            )
            .await
        }

        CliCommand::ForgeSacrifice { item_id } => {
            run_char_mutation(
                args,
                data,
                "forge-sacrifice",
                ClientMsg::SacrificeEquipmentForForge { item_id: *item_id },
            )
            .await
        }

        CliCommand::Salvage { item_id } => {
            let cmd = "salvage";
            let mut conn = match connect_and_authenticate(args, cmd).await {
                Ok(c) => c,
                Err(o) => return o,
            };
            if let Err(e) = conn
                .ws
                .send_msg(&ClientMsg::SalvageBoundItem { item_id: *item_id })
                .await
            {
                return CliOutput::network_err(cmd, e);
            }
            let msg = match recv_matching(&mut conn.ws, cmd, |m| {
                matches!(m, ServerMsg::ActivityFeedback { .. } | ServerMsg::CharSnapshot(_))
            })
            .await
            {
                Ok(v) => v,
                Err(o) => return o,
            };
            conn.ws.close().await;
            match msg {
                ServerMsg::ActivityFeedback {
                    summary,
                    rewards_summary,
                    ..
                } => CliOutput::ok(cmd, json!({ "summary": summary, "rewards": rewards_summary })),
                ServerMsg::CharSnapshot(snap) => {
                    CliOutput::ok(cmd, build_compact_state_summary(&snap, data))
                }
                _ => unreachable!(),
            }
        }

        CliCommand::Artifact { action } => match action {
            ArtifactAction::Equip { item_id, slot } => {
                run_char_mutation(
                    args,
                    data,
                    "artifact.equip",
                    ClientMsg::EquipArtifact {
                        item_id: *item_id,
                        slot_idx: *slot,
                    },
                )
                .await
            }
            ArtifactAction::Unequip { slot } => {
                run_char_mutation(
                    args,
                    data,
                    "artifact.unequip",
                    ClientMsg::UnequipArtifact { slot_idx: *slot },
                )
                .await
            }
            ArtifactAction::Recharge { slot, sacrifice_id } => {
                run_char_mutation(
                    args,
                    data,
                    "artifact.recharge",
                    ClientMsg::RechargeArtifact {
                        target_slot_idx: *slot,
                        sacrifice_item_id: *sacrifice_id,
                    },
                )
                .await
            }
        },

        CliCommand::Pet { action } => {
            super::pet_v2::execute_pet_v2_action(args, data, action).await
        }

        CliCommand::Medicine {
            action: MedicineAction::Restock { min_total },
        } => {
            let cmd = "medicine.restock";
            let mut conn = match connect_and_authenticate(args, cmd).await {
                Ok(c) => c,
                Err(o) => return o,
            };
            let Some(mut snap) = conn.char_snap.clone() else {
                conn.ws.close().await;
                return CliOutput::business_err(
                    cmd,
                    Some(GameErrorCode::CharacterNotFound),
                    "no character created",
                );
            };
            let mut bought_listings = Vec::<u64>::new();
            let current_total = |s: &CharSnapshot| -> u32 {
                s.medicines.iter().map(|m| m.count).sum()
            };
            if current_total(&snap) < *min_total
                && conn
                    .ws
                    .send_msg(&ClientMsg::MarketQuery {
                        grade_filter: None,
                        keyword: None,
                    })
                    .await
                    .is_ok()
                {
                    if let Ok(ServerMsg::MarketListings { listings }) =
                        recv_matching(&mut conn.ws, cmd, |m| {
                            matches!(m, ServerMsg::MarketListings { .. })
                        })
                        .await
                    {
                        for l in listings {
                            if current_total(&snap) >= *min_total {
                                break;
                            }
                            if l.seller_char_id != snap.char_id
                                && l.price_silver <= snap.silver
                                && matches!(l.item, MarketItemPayload::Medicine { .. })
                                && conn
                                    .ws
                                    .send_msg(&ClientMsg::MarketBuy {
                                        listing_id: l.listing_id,
                                    })
                                    .await
                                    .is_ok()
                                {
                                    if let Ok(ServerMsg::MarketTradeOk { .. }) =
                                        recv_matching(&mut conn.ws, cmd, |m| {
                                            matches!(m, ServerMsg::MarketTradeOk { .. })
                                        })
                                        .await
                                    {
                                        bought_listings.push(l.listing_id);
                                        if let Ok(ServerMsg::CharSnapshot(updated)) =
                                            recv_matching(&mut conn.ws, cmd, |m| {
                                                matches!(m, ServerMsg::CharSnapshot(_))
                                            })
                                            .await
                                        {
                                            snap = *updated;
                                        }
                                    }
                                }
                        }
                    }
                }
            conn.ws.close().await;
            let total = current_total(&snap);
            CliOutput::ok(
                cmd,
                json!({
                    "total_medicines": total,
                    "min_required": min_total,
                    "war_ready": total >= *min_total,
                    "bought_listings": bought_listings,
                    "stacks": snap.medicines
                }),
            )
        }

        _ => unreachable!(),
    }
}
