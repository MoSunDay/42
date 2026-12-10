//! Async execution engine for `xianmeng-cli`, mapping every command cleanly to
//! live binary WebSocket RPCs against `game-server` and stable exit codes (`0 / 1 / 2 / 3`).

use std::time::{Duration, Instant};

use game_data::{GameData, Grade};
use serde_json::{json, Value};
use shared_proto::{
    CharSnapshot, ClientMsg, GameErrorCode, GuildCommand, MarketItemPayload, ServerMsg,
};

use crate::cli::*;
use crate::output::{build_compact_state_summary, cli_json_schema, CliOutput};
use crate::transport::{CliWsClient, SavedSession};

const RPC_TIMEOUT: Duration = Duration::from_secs(5);

pub(crate) struct AuthedConn {
    pub(crate) ws: CliWsClient,
    pub(crate) token: String,
    pub(crate) char_snap: Option<CharSnapshot>,
}

fn resolve_server_and_session(args: &CliArgs) -> Result<(String, Option<SavedSession>), String> {
    let saved = match &args.session_file {
        Some(p) if p.exists() => Some(SavedSession::load(p)?),
        _ => None,
    };
    let server = args
        .server
        .clone()
        .or_else(|| std::env::var("XIANMENG_SERVER").ok())
        .or_else(|| saved.as_ref().map(|s| s.server.clone()))
        .unwrap_or_else(|| "127.0.0.1:8080".into());
    Ok((server, saved))
}

pub(crate) async fn connect_and_authenticate(args: &CliArgs, cmd_name: &str) -> Result<AuthedConn, CliOutput> {
    let (server, saved) =
        resolve_server_and_session(args).map_err(|e| CliOutput::network_err(cmd_name, e))?;
    let mut ws = CliWsClient::connect(&server)
        .await
        .map_err(|e| CliOutput::network_err(cmd_name, e))?;

    let token_opt = args
        .token
        .clone()
        .or_else(|| std::env::var("XIANMENG_TOKEN").ok())
        .or_else(|| saved.as_ref().map(|s| s.token.clone()));

    let username_opt = args
        .username
        .clone()
        .or_else(|| std::env::var("XIANMENG_USER").ok());
    let password_opt = args
        .password
        .clone()
        .or_else(|| std::env::var("XIANMENG_PASS").ok());

    let login_msg = if let (Some(u), Some(p)) = (username_opt, password_opt) {
        ClientMsg::Login {
            username: u,
            password: p,
        }
    } else if let Some(tok) = token_opt {
        ClientMsg::ResumeSession { token: tok }
    } else {
        return Err(CliOutput::network_err(
            cmd_name,
            "missing auth credentials: provide --token, --session-file, or --username + --password",
        ));
    };

    ws.send_msg(&login_msg)
        .await
        .map_err(|e| CliOutput::network_err(cmd_name, e))?;

    let (session_token, has_char) = loop {
        match ws.recv_msg_timeout(RPC_TIMEOUT).await {
            Ok(Some(ServerMsg::LoginOk {
                session_token: tok,
                has_char: hc,
            })) => break (tok, hc),
            Ok(Some(ServerMsg::Error { code, message })) => {
                return Err(CliOutput::business_err(cmd_name, Some(code), message));
            }
            Ok(Some(_)) => continue,
            Ok(None) => return Err(CliOutput::network_err(cmd_name, "timeout waiting for LoginOk")),
            Err(e) => return Err(CliOutput::network_err(cmd_name, e)),
        }
    };

    let mut char_snap = None;
    if has_char {
        loop {
            match ws.recv_msg_timeout(RPC_TIMEOUT).await {
                Ok(Some(ServerMsg::CharSnapshot(snap))) => {
                    char_snap = Some(*snap);
                    break;
                }
                Ok(Some(ServerMsg::Error { code, message })) => {
                    return Err(CliOutput::business_err(cmd_name, Some(code), message));
                }
                Ok(Some(_)) => continue,
                Ok(None) => {
                    return Err(CliOutput::network_err(
                        cmd_name,
                        "timeout waiting for CharSnapshot after login",
                    ))
                }
                Err(e) => return Err(CliOutput::network_err(cmd_name, e)),
            }
        }
    }

    if let Some(sf) = &args.session_file {
        let _ = SavedSession {
            server,
            token: session_token.clone(),
            username: args
                .username
                .clone()
                .or_else(|| saved.as_ref().and_then(|s| s.username.clone())),
            char_id: char_snap.as_ref().map(|c| c.char_id),
        }
        .save(sf);
    }

    Ok(AuthedConn {
        ws,
        token: session_token,
        char_snap,
    })
}

async fn recv_matching<F>(
    ws: &mut CliWsClient,
    cmd_name: &str,
    mut matcher: F,
) -> Result<ServerMsg, CliOutput>
where
    F: FnMut(&ServerMsg) -> bool,
{
    let deadline = Instant::now() + RPC_TIMEOUT;
    loop {
        let rem = deadline.saturating_duration_since(Instant::now());
        if rem.is_zero() {
            return Err(CliOutput::network_err(
                cmd_name,
                "timed out waiting for server response",
            ));
        }
        match ws.recv_msg_timeout(rem).await {
            Ok(Some(ServerMsg::Error { code, message })) => {
                return Err(CliOutput::business_err(cmd_name, Some(code), message));
            }
            Ok(Some(msg)) => {
                if matcher(&msg) {
                    return Ok(msg);
                }
            }
            Ok(None) => {
                return Err(CliOutput::network_err(
                    cmd_name,
                    "timed out waiting for server response",
                ));
            }
            Err(e) => return Err(CliOutput::network_err(cmd_name, e)),
        }
    }
}

/// Primary programmatic entrypoint for `xianmeng-cli`.
pub async fn execute_cli(args: CliArgs) -> CliOutput {
    let data = match GameData::load_embedded() {
        Ok(d) => d,
        Err(e) => return CliOutput::network_err("init", format!("failed to load game data: {e}")),
    };

    match &args.command {
        CliCommand::Schema => CliOutput::ok("schema", cli_json_schema()),

        CliCommand::Auth { action } => handle_auth(&args, action).await,

        CliCommand::State {
            action: StateAction::Summary,
        } => {
            let cmd = "state.summary";
            let conn = match connect_and_authenticate(&args, cmd).await {
                Ok(c) => c,
                Err(o) => return o,
            };
            let Some(snap) = conn.char_snap else {
                return CliOutput::business_err(
                    cmd,
                    Some(GameErrorCode::CharacterNotFound),
                    "no character created yet for this account",
                );
            };
            conn.ws.close().await;
            CliOutput::ok(cmd, build_compact_state_summary(&snap, &data))
        }

        CliCommand::Inventory {
            action: InventoryAction::List { grade },
        } => {
            let cmd = "inventory.list";
            let grades: Option<Vec<Grade>> = match grade {
                Some(g) => match parse_grades_csv(g) {
                    Ok(v) => Some(v),
                    Err(e) => return CliOutput::business_err(cmd, Some(GameErrorCode::BadRequest), e),
                },
                None => None,
            };
            let conn = match connect_and_authenticate(&args, cmd).await {
                Ok(c) => c,
                Err(o) => return o,
            };
            let Some(snap) = conn.char_snap else {
                return CliOutput::business_err(
                    cmd,
                    Some(GameErrorCode::CharacterNotFound),
                    "no character created",
                );
            };
            conn.ws.close().await;

            let matches_grade = |g: Grade| match &grades {
                Some(list) => list.contains(&g),
                None => true,
            };
            let equipment: Vec<Value> = snap
                .equipment
                .iter()
                .filter(|e| matches_grade(e.grade))
                .map(|e| {
                    json!({
                        "item_id": e.item_id,
                        "slot": format!("{:?}", e.slot),
                        "name": e.name,
                        "grade": format!("{:?}", e.grade),
                        "equipped": e.equipped,
                        "tradable": e.tradable,
                        "gem_level": e.gem_level,
                        "potential_active": e.potential_active,
                        "extension_charges": e.extension_charges
                    })
                })
                .collect();
            let artifacts: Vec<Value> = snap
                .artifacts
                .iter()
                .filter(|a| matches_grade(a.grade))
                .map(|a| {
                    json!({
                        "item_id": a.item_id,
                        "artifact_id": a.artifact_id,
                        "grade": format!("{:?}", a.grade),
                        "charges": a.charges,
                        "max_charges": a.max_charges,
                        "equipped_slot": a.equipped_slot,
                        "tradable": a.tradable
                    })
                })
                .collect();
            let pets: Vec<Value> = snap
                .pets
                .iter()
                .filter(|p| matches_grade(p.grade))
                .map(|p| {
                    json!({
                        "pet_id": p.pet_id,
                        "name": p.name,
                        "grade": format!("{:?}", p.grade),
                        "aptitude": p.aptitude,
                        "loadout_slot": p.loadout_slot,
                        "tradable": p.tradable
                    })
                })
                .collect();
            let gems: Vec<Value> = snap
                .gems
                .iter()
                .filter(|g| match &grades {
                    Some(list) => {
                        let eff = if g.level >= 7 {
                            Grade::S
                        } else if g.level >= data.gems.tradable_min_level {
                            Grade::A
                        } else if g.level >= 3 {
                            Grade::B
                        } else {
                            Grade::C
                        };
                        list.contains(&eff)
                    }
                    None => true,
                })
                .map(|g| {
                    json!({
                        "gem_kind": format!("{:?}", g.gem_kind),
                        "level": g.level,
                        "count": g.count,
                        "tradable": g.tradable
                    })
                })
                .collect();
            let include_jade = matches_grade(Grade::S);
            CliOutput::ok(
                cmd,
                json!({
                    "silver": snap.silver,
                    "spirit_anchor_jades": if include_jade { snap.spirit_anchor_jades } else { 0 },
                    "equipment": equipment,
                    "artifacts": artifacts,
                    "pets": pets,
                    "gems": gems
                }),
            )
        }

        CliCommand::Market { action } => handle_market(&args, action).await,

        CliCommand::Map {
            action: MapAction::Scan { map },
        } => {
            let cmd = "map.scan";
            let mut conn = match connect_and_authenticate(&args, cmd).await {
                Ok(c) => c,
                Err(o) => return o,
            };
            let target_map = map
                .clone()
                .or_else(|| conn.char_snap.as_ref().map(|c| c.map_id.clone()))
                .unwrap_or_else(|| "M01".into());
            if let Err(e) = conn
                .ws
                .send_msg(&ClientMsg::EnterMap {
                    map_id: target_map.clone(),
                })
                .await
            {
                return CliOutput::network_err(cmd, e);
            }
            let msg = match recv_matching(&mut conn.ws, cmd, |m| {
                matches!(m, ServerMsg::MapEntered { .. })
            })
            .await
            {
                Ok(m) => m,
                Err(o) => return o,
            };
            conn.ws.close().await;
            match msg {
                ServerMsg::MapEntered {
                    map_id,
                    is_pvp,
                    owner_guild_id,
                    owner_guild_name,
                    entities,
                } => CliOutput::ok(
                    cmd,
                    json!({
                        "map_id": map_id,
                        "is_pvp": is_pvp,
                        "owner_guild_id": owner_guild_id,
                        "owner_guild_name": owner_guild_name,
                        "entity_count": entities.len(),
                        "entities": entities.into_iter().map(|e| json!({
                            "char_id": e.char_id,
                            "name": e.name,
                            "class": format!("{:?}", e.class_id),
                            "pos": [e.pos_x, e.pos_y],
                            "guild_id": e.guild_id,
                            "is_map_owner_guild": e.is_map_owner_guild,
                            "in_battle": e.in_battle,
                            "has_potential_aura": e.has_potential_aura
                        })).collect::<Vec<_>>()
                    }),
                ),
                _ => unreachable!(),
            }
        }

        CliCommand::Move { map, x, y } => {
            let cmd = "move";
            if map.is_none() && (x.is_none() || y.is_none()) {
                return CliOutput::business_err(
                    cmd,
                    Some(GameErrorCode::BadRequest),
                    "provide --map and/or both --x and --y",
                );
            }
            let mut conn = match connect_and_authenticate(&args, cmd).await {
                Ok(c) => c,
                Err(o) => return o,
            };
            let mut cur_map = conn
                .char_snap
                .as_ref()
                .map(|c| c.map_id.clone())
                .unwrap_or_else(|| "M01".into());
            let mut is_pvp = false;
            if let Some(m) = map {
                if let Err(e) = conn.ws.send_msg(&ClientMsg::EnterMap { map_id: m.clone() }).await {
                    return CliOutput::network_err(cmd, e);
                }
                let entered = match recv_matching(&mut conn.ws, cmd, |msg| {
                    matches!(msg, ServerMsg::MapEntered { .. })
                })
                .await
                {
                    Ok(v) => v,
                    Err(o) => return o,
                };
                if let ServerMsg::MapEntered {
                    map_id,
                    is_pvp: pvp,
                    ..
                } = entered
                {
                    cur_map = map_id;
                    is_pvp = pvp;
                }
            }
            if let (Some(tx), Some(ty)) = (*x, *y) {
                if map.is_none() {
                    // Ensure character is registered in WorldManager on current map before MoveTo
                    let _ = conn
                        .ws
                        .send_msg(&ClientMsg::EnterMap {
                            map_id: cur_map.clone(),
                        })
                        .await;
                    let _ = recv_matching(&mut conn.ws, cmd, |msg| {
                        matches!(msg, ServerMsg::MapEntered { .. })
                    })
                    .await;
                }
                if let Err(e) = conn.ws.send_msg(&ClientMsg::MoveTo { x: tx, y: ty }).await {
                    return CliOutput::network_err(cmd, e);
                }
                // Check for immediate Error or AoiSync
                match conn.ws.recv_msg_timeout(Duration::from_millis(250)).await {
                    Ok(Some(ServerMsg::Error { code, message })) => {
                        return CliOutput::business_err(cmd, Some(code), message);
                    }
                    Err(e) => return CliOutput::network_err(cmd, e),
                    _ => {}
                }
            }
            conn.ws.close().await;
            CliOutput::ok(
                cmd,
                json!({
                    "map_id": cur_map,
                    "is_pvp": is_pvp,
                    "x": x,
                    "y": y
                }),
            )
        }

        CliCommand::Equip { item_id } => {
            run_char_mutation(&args, &data, "equip", ClientMsg::EquipItem { item_id: *item_id }).await
        }

        CliCommand::Gem { action } => match action {
            GemAction::Synth { kind, level } => match parse_gem_kind(kind) {
                Ok(gem_kind) => {
                    run_char_mutation(
                        &args,
                        &data,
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
                        &args,
                        &data,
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
                    &args,
                    &data,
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
                &args,
                &data,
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
                &args,
                &data,
                "enlighten",
                ClientMsg::EnlightenEquip {
                    equip_id: *equip_id,
                    school: sc,
                    stone_grade: gr,
                },
            )
            .await
        }

        CliCommand::Salvage { item_id } => {
            let cmd = "salvage";
            let mut conn = match connect_and_authenticate(&args, cmd).await {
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
                    CliOutput::ok(cmd, build_compact_state_summary(&snap, &data))
                }
                _ => unreachable!(),
            }
        }

        CliCommand::Artifact { action } => match action {
            ArtifactAction::Equip { item_id, slot } => {
                run_char_mutation(
                    &args,
                    &data,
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
                    &args,
                    &data,
                    "artifact.unequip",
                    ClientMsg::UnequipArtifact { slot_idx: *slot },
                )
                .await
            }
            ArtifactAction::Recharge { slot, sacrifice_id } => {
                run_char_mutation(
                    &args,
                    &data,
                    "artifact.recharge",
                    ClientMsg::RechargeArtifact {
                        target_slot_idx: *slot,
                        sacrifice_item_id: *sacrifice_id,
                    },
                )
                .await
            }
        },

        CliCommand::Pet { action } => match action {
            PetAction::Equip { pet_id, slot } => {
                run_char_mutation(
                    &args,
                    &data,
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
                    &args,
                    &data,
                    "pet.wash",
                    ClientMsg::WashPetAptitude { pet_id: *pet_id },
                )
                .await
            }
        },

        CliCommand::Medicine {
            action: MedicineAction::Restock { min_total },
        } => {
            let cmd = "medicine.restock";
            let mut conn = match connect_and_authenticate(&args, cmd).await {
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
            if current_total(&snap) < *min_total {
                if conn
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
                            {
                                if conn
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

        CliCommand::Guild { action } => handle_guild(&args, action).await,

        CliCommand::War {
            action: WarAction::Status,
        } => {
            let cmd = "war.status";
            let mut conn = match connect_and_authenticate(&args, cmd).await {
                Ok(c) => c,
                Err(o) => return o,
            };
            if let Err(e) = conn.ws.send_msg(&ClientMsg::QueryGuildWar).await {
                return CliOutput::network_err(cmd, e);
            }
            let msg = match recv_matching(&mut conn.ws, cmd, |m| {
                matches!(m, ServerMsg::GuildWarStatus { .. })
            })
            .await
            {
                Ok(v) => v,
                Err(o) => return o,
            };
            conn.ws.close().await;
            match msg {
                ServerMsg::GuildWarStatus {
                    war_epoch,
                    stage,
                    maps,
                } => CliOutput::ok(
                    cmd,
                    json!({
                        "war_epoch": war_epoch,
                        "stage": format!("{stage:?}"),
                        "maps": maps
                    }),
                ),
                _ => unreachable!(),
            }
        }

        CliCommand::Pvp {
            action: PvpAction::Challenge { target_char_id },
        } => {
            let cmd = "pvp.challenge";
            let mut conn = match connect_and_authenticate(&args, cmd).await {
                Ok(c) => c,
                Err(o) => return o,
            };
            // Ensure caller is entered in its current map before initiating PVP
            if let Some(cur_map) = conn.char_snap.as_ref().map(|c| c.map_id.clone()) {
                let _ = conn.ws.send_msg(&ClientMsg::EnterMap { map_id: cur_map }).await;
                let _ = recv_matching(&mut conn.ws, cmd, |m| {
                    matches!(m, ServerMsg::MapEntered { .. })
                })
                .await;
            }
            if let Err(e) = conn
                .ws
                .send_msg(&ClientMsg::InitiatePvp {
                    target_char_id: *target_char_id,
                })
                .await
            {
                return CliOutput::network_err(cmd, e);
            }
            let msg = match recv_matching(&mut conn.ws, cmd, |m| {
                matches!(m, ServerMsg::BattleStart(_))
            })
            .await
            {
                Ok(v) => v,
                Err(o) => return o,
            };
            conn.ws.close().await;
            match msg {
                ServerMsg::BattleStart(b) => CliOutput::ok(
                    cmd,
                    json!({
                        "battle_id": b.battle_id,
                        "turn": b.turn,
                        "context": b.context,
                        "unit_count": b.units.len()
                    }),
                ),
                _ => unreachable!(),
            }
        }

        CliCommand::AutoCombat {
            action: AutoCombatAction::Set { preset },
        } => {
            let cmd = "auto-combat.set";
            let p = match parse_auto_combat_preset(preset) {
                Ok(v) => v,
                Err(e) => return CliOutput::business_err(cmd, Some(GameErrorCode::BadRequest), e),
            };
            let mut conn = match connect_and_authenticate(&args, cmd).await {
                Ok(c) => c,
                Err(o) => return o,
            };
            if let Err(e) = conn
                .ws
                .send_msg(&ClientMsg::SetAutoCombat { preset: p })
                .await
            {
                return CliOutput::network_err(cmd, e);
            }
            let msg = match recv_matching(&mut conn.ws, cmd, |m| {
                matches!(m, ServerMsg::ActivityFeedback { .. })
            })
            .await
            {
                Ok(v) => v,
                Err(o) => return o,
            };
            conn.ws.close().await;
            match msg {
                ServerMsg::ActivityFeedback { summary, .. } => {
                    CliOutput::ok(cmd, json!({ "preset": format!("{p:?}"), "summary": summary }))
                }
                _ => unreachable!(),
            }
        }

        CliCommand::Events {
            action: EventsAction::Wait { on, timeout, map },
        } => {
            let cmd = "events.wait";
            let kinds = match parse_event_kinds_csv(on) {
                Ok(k) => k,
                Err(e) => return CliOutput::business_err(cmd, Some(GameErrorCode::BadRequest), e),
            };
            let mut conn = match connect_and_authenticate(&args, cmd).await {
                Ok(c) => c,
                Err(o) => return o,
            };
            if let Some(m) = map {
                if let Err(e) = conn.ws.send_msg(&ClientMsg::EnterMap { map_id: m.clone() }).await {
                    return CliOutput::network_err(cmd, e);
                }
                let _ = recv_matching(&mut conn.ws, cmd, |msg| {
                    matches!(msg, ServerMsg::MapEntered { .. })
                })
                .await;
            }
            if let Err(e) = conn
                .ws
                .send_msg(&ClientMsg::SubscribeAgentEvents {
                    kinds: kinds.clone(),
                })
                .await
            {
                return CliOutput::network_err(cmd, e);
            }

            let deadline = Instant::now() + Duration::from_secs(*timeout);
            loop {
                let rem = deadline.saturating_duration_since(Instant::now());
                if rem.is_zero() {
                    conn.ws.close().await;
                    return CliOutput::ok(
                        cmd,
                        json!({
                            "timed_out": true,
                            "event": Value::Null
                        }),
                    );
                }
                match conn.ws.recv_msg_timeout(rem).await {
                    Ok(Some(ServerMsg::AgentAlert {
                        kind,
                        summary,
                        detail_json,
                    })) => {
                        if kinds.contains(&kind) {
                            let detail: Value = serde_json::from_str(&detail_json)
                                .unwrap_or_else(|_| Value::String(detail_json));
                            conn.ws.close().await;
                            return CliOutput::interrupt(
                                cmd,
                                json!({
                                    "timed_out": false,
                                    "event": {
                                        "kind": format!("{kind:?}"),
                                        "summary": summary,
                                        "detail": detail
                                    }
                                }),
                            );
                        }
                    }
                    Ok(Some(ServerMsg::Error { code, message })) => {
                        conn.ws.close().await;
                        return CliOutput::business_err(cmd, Some(code), message);
                    }
                    Ok(Some(_)) => continue,
                    Ok(None) => {
                        conn.ws.close().await;
                        return CliOutput::ok(
                            cmd,
                            json!({
                                "timed_out": true,
                                "event": Value::Null
                            }),
                        );
                    }
                    Err(e) => {
                        return CliOutput::network_err(cmd, e);
                    }
                }
            }
        }

        CliCommand::Auto { action } => crate::playbook::execute_auto_playbook(&args, &data, action).await,

        CliCommand::Agent { action } => handle_agent(&args, action).await,
    }
}

async fn handle_auth(args: &CliArgs, action: &AuthAction) -> CliOutput {
    match action {
        AuthAction::Register { username, password } => {
            let cmd = "auth.register";
            let (server, _) = match resolve_server_and_session(args) {
                Ok(v) => v,
                Err(e) => return CliOutput::network_err(cmd, e),
            };
            let mut ws = match CliWsClient::connect(&server).await {
                Ok(w) => w,
                Err(e) => return CliOutput::network_err(cmd, e),
            };
            if let Err(e) = ws
                .send_msg(&ClientMsg::Register {
                    username: username.clone(),
                    password: password.clone(),
                })
                .await
            {
                return CliOutput::network_err(cmd, e);
            }
            let msg = match recv_matching(&mut ws, cmd, |m| matches!(m, ServerMsg::LoginOk { .. })).await {
                Ok(v) => v,
                Err(o) => return o,
            };
            ws.close().await;
            match msg {
                ServerMsg::LoginOk {
                    session_token,
                    has_char,
                } => {
                    if let Some(sf) = &args.session_file {
                        let _ = SavedSession {
                            server,
                            token: session_token.clone(),
                            username: Some(username.clone()),
                            char_id: None,
                        }
                        .save(sf);
                    }
                    CliOutput::ok(
                        cmd,
                        json!({
                            "username": username,
                            "token": session_token,
                            "has_char": has_char
                        }),
                    )
                }
                _ => unreachable!(),
            }
        }
        AuthAction::Login { username, password } => {
            let cmd = "auth.login";
            let (server, _) = match resolve_server_and_session(args) {
                Ok(v) => v,
                Err(e) => return CliOutput::network_err(cmd, e),
            };
            let mut ws = match CliWsClient::connect(&server).await {
                Ok(w) => w,
                Err(e) => return CliOutput::network_err(cmd, e),
            };
            if let Err(e) = ws
                .send_msg(&ClientMsg::Login {
                    username: username.clone(),
                    password: password.clone(),
                })
                .await
            {
                return CliOutput::network_err(cmd, e);
            }
            let msg = match recv_matching(&mut ws, cmd, |m| matches!(m, ServerMsg::LoginOk { .. })).await {
                Ok(v) => v,
                Err(o) => return o,
            };
            let (token, has_char) = match msg {
                ServerMsg::LoginOk {
                    session_token,
                    has_char,
                } => (session_token, has_char),
                _ => unreachable!(),
            };
            let mut char_id = None;
            if has_char {
                if let Ok(ServerMsg::CharSnapshot(snap)) =
                    recv_matching(&mut ws, cmd, |m| matches!(m, ServerMsg::CharSnapshot(_))).await
                {
                    char_id = Some(snap.char_id);
                }
            }
            ws.close().await;
            if let Some(sf) = &args.session_file {
                let _ = SavedSession {
                    server,
                    token: token.clone(),
                    username: Some(username.clone()),
                    char_id,
                }
                .save(sf);
            }
            CliOutput::ok(
                cmd,
                json!({
                    "username": username,
                    "token": token,
                    "has_char": has_char,
                    "char_id": char_id
                }),
            )
        }
        AuthAction::CreateChar { name, class } => {
            let cmd = "auth.create-char";
            let class_id = match parse_class_id(class) {
                Ok(c) => c,
                Err(e) => return CliOutput::business_err(cmd, Some(GameErrorCode::BadRequest), e),
            };
            let mut conn = match connect_and_authenticate(args, cmd).await {
                Ok(c) => c,
                Err(o) => return o,
            };
            if let Err(e) = conn
                .ws
                .send_msg(&ClientMsg::CreateChar {
                    name: name.clone(),
                    class_id,
                })
                .await
            {
                return CliOutput::network_err(cmd, e);
            }
            let msg =
                match recv_matching(&mut conn.ws, cmd, |m| matches!(m, ServerMsg::CharSnapshot(_)))
                    .await
                {
                    Ok(v) => v,
                    Err(o) => return o,
                };
            conn.ws.close().await;
            match msg {
                ServerMsg::CharSnapshot(snap) => {
                    if let Some(sf) = &args.session_file {
                        if let Ok((server, saved)) = resolve_server_and_session(args) {
                            let _ = SavedSession {
                                server,
                                token: conn.token,
                                username: saved.and_then(|s| s.username),
                                char_id: Some(snap.char_id),
                            }
                            .save(sf);
                        }
                    }
                    CliOutput::ok(
                        cmd,
                        json!({
                            "char_id": snap.char_id,
                            "name": snap.name,
                            "class": format!("{:?}", snap.class_id),
                            "unlocked_skills": snap.unlocked_skills.len(),
                            "skill_points_total": snap.skill_points_total
                        }),
                    )
                }
                _ => unreachable!(),
            }
        }
        AuthAction::Talents { alloc } => {
            let cmd = "auth.talents";
            let allocations = match parse_talent_allocs(alloc) {
                Ok(v) => v,
                Err(e) => return CliOutput::business_err(cmd, Some(GameErrorCode::BadRequest), e),
            };
            let data = GameData::load_embedded().unwrap();
            run_char_mutation(args, &data, cmd, ClientMsg::AllocateTalents { allocations }).await
        }
    }
}

async fn handle_market(args: &CliArgs, action: &MarketAction) -> CliOutput {
    match action {
        MarketAction::Quote {
            category,
            grade,
            keyword,
        } => {
            let cmd = "market.quote";
            let grade_filter = match grade {
                Some(g) => match parse_grade(g) {
                    Ok(v) => Some(v),
                    Err(e) => return CliOutput::business_err(cmd, Some(GameErrorCode::BadRequest), e),
                },
                None => None,
            };
            let mut conn = match connect_and_authenticate(args, cmd).await {
                Ok(c) => c,
                Err(o) => return o,
            };
            if let Err(e) = conn
                .ws
                .send_msg(&ClientMsg::MarketQuery {
                    grade_filter,
                    keyword: keyword.clone(),
                })
                .await
            {
                return CliOutput::network_err(cmd, e);
            }
            let msg = match recv_matching(&mut conn.ws, cmd, |m| {
                matches!(m, ServerMsg::MarketListings { .. })
            })
            .await
            {
                Ok(v) => v,
                Err(o) => return o,
            };
            conn.ws.close().await;
            match msg {
                ServerMsg::MarketListings { listings } => {
                    let cat_filter = category.as_deref().map(|s| s.trim().to_lowercase());
                    let filtered: Vec<_> = listings
                        .into_iter()
                        .filter(|l| {
                            let Some(ref cf) = cat_filter else {
                                return true;
                            };
                            let lcat = match l.item {
                                MarketItemPayload::Equipment(_) => "equipment",
                                MarketItemPayload::Artifact(_) => "artifact",
                                MarketItemPayload::Pet(_) => "pet",
                                MarketItemPayload::Gem { .. } => "gem",
                                MarketItemPayload::SpiritAnchorJade { .. } => "jade",
                                MarketItemPayload::EnlightenmentStone { .. } => "enlightenment",
                                MarketItemPayload::Medicine { .. } => "medicine",
                            };
                            lcat == cf
                        })
                        .collect();
                    let mut prices: Vec<u64> = filtered.iter().map(|l| l.price_silver).collect();
                    prices.sort_unstable();
                    let min_p = prices.first().copied();
                    let max_p = prices.last().copied();
                    let median_p = if prices.is_empty() {
                        None
                    } else {
                        Some(prices[prices.len() / 2])
                    };
                    CliOutput::ok(
                        cmd,
                        json!({
                            "count": filtered.len(),
                            "min_price": min_p,
                            "median_price": median_p,
                            "max_price": max_p,
                            "listings": filtered.into_iter().map(|l| json!({
                                "listing_id": l.listing_id,
                                "seller_char_id": l.seller_char_id,
                                "seller_name": l.seller_name,
                                "grade": format!("{:?}", l.grade),
                                "price_silver": l.price_silver,
                                "item": l.item
                            })).collect::<Vec<_>>()
                        }),
                    )
                }
                _ => unreachable!(),
            }
        }
        MarketAction::List { item_id, price } => {
            let cmd = "market.list";
            let mut conn = match connect_and_authenticate(args, cmd).await {
                Ok(c) => c,
                Err(o) => return o,
            };
            if let Err(e) = conn
                .ws
                .send_msg(&ClientMsg::MarketListItem {
                    item_id: *item_id,
                    price_silver: *price,
                })
                .await
            {
                return CliOutput::network_err(cmd, e);
            }
            let msg = match recv_matching(&mut conn.ws, cmd, |m| {
                matches!(m, ServerMsg::MarketTradeOk { .. })
            })
            .await
            {
                Ok(v) => v,
                Err(o) => return o,
            };
            conn.ws.close().await;
            match msg {
                ServerMsg::MarketTradeOk {
                    listing_id,
                    silver_balance,
                } => CliOutput::ok(
                    cmd,
                    json!({
                        "listing_id": listing_id,
                        "silver_balance": silver_balance
                    }),
                ),
                _ => unreachable!(),
            }
        }
        MarketAction::Buy { listing_id } => {
            let cmd = "market.buy";
            let mut conn = match connect_and_authenticate(args, cmd).await {
                Ok(c) => c,
                Err(o) => return o,
            };
            if let Err(e) = conn
                .ws
                .send_msg(&ClientMsg::MarketBuy {
                    listing_id: *listing_id,
                })
                .await
            {
                return CliOutput::network_err(cmd, e);
            }
            let msg = match recv_matching(&mut conn.ws, cmd, |m| {
                matches!(m, ServerMsg::MarketTradeOk { .. })
            })
            .await
            {
                Ok(v) => v,
                Err(o) => return o,
            };
            conn.ws.close().await;
            match msg {
                ServerMsg::MarketTradeOk {
                    listing_id,
                    silver_balance,
                } => CliOutput::ok(
                    cmd,
                    json!({
                        "listing_id": listing_id,
                        "silver_balance": silver_balance
                    }),
                ),
                _ => unreachable!(),
            }
        }
        MarketAction::Cancel { listing_id } => {
            let cmd = "market.cancel";
            let mut conn = match connect_and_authenticate(args, cmd).await {
                Ok(c) => c,
                Err(o) => return o,
            };
            if let Err(e) = conn
                .ws
                .send_msg(&ClientMsg::MarketCancel {
                    listing_id: *listing_id,
                })
                .await
            {
                return CliOutput::network_err(cmd, e);
            }
            let msg = match recv_matching(&mut conn.ws, cmd, |m| {
                matches!(m, ServerMsg::MarketTradeOk { .. })
            })
            .await
            {
                Ok(v) => v,
                Err(o) => return o,
            };
            conn.ws.close().await;
            match msg {
                ServerMsg::MarketTradeOk {
                    listing_id,
                    silver_balance,
                } => CliOutput::ok(
                    cmd,
                    json!({
                        "listing_id": listing_id,
                        "silver_balance": silver_balance
                    }),
                ),
                _ => unreachable!(),
            }
        }
    }
}

async fn handle_guild(args: &CliArgs, action: &GuildAction) -> CliOutput {
    let (cmd, gcmd) = match action {
        GuildAction::Status => ("guild.status", GuildCommand::Query),
        GuildAction::Create { name } => ("guild.create", GuildCommand::Create { name: name.clone() }),
        GuildAction::Join { guild_id } => ("guild.join", GuildCommand::Apply { guild_id: *guild_id }),
        GuildAction::Approve { char_id } => {
            ("guild.approve", GuildCommand::Approve { char_id: *char_id })
        }
        GuildAction::Kick { char_id } => ("guild.kick", GuildCommand::Kick { char_id: *char_id }),
        GuildAction::SetRank { char_id, rank } => match parse_guild_rank(rank) {
            Ok(r) => (
                "guild.set-rank",
                GuildCommand::SetRank {
                    char_id: *char_id,
                    rank: r,
                },
            ),
            Err(e) => return CliOutput::business_err("guild.set-rank", Some(GameErrorCode::BadRequest), e),
        },
        GuildAction::SetNotice { notice } => (
            "guild.set-notice",
            GuildCommand::SetNotice {
                notice: notice.clone(),
            },
        ),
        GuildAction::Leave => ("guild.leave", GuildCommand::Leave),
        GuildAction::Chat { message } => (
            "guild.chat",
            GuildCommand::Chat {
                message: message.clone(),
            },
        ),
        GuildAction::WarSignup { map } => (
            "guild.war-signup",
            GuildCommand::SignupWar {
                target_map_id: map.clone(),
            },
        ),
    };

    let mut conn = match connect_and_authenticate(args, cmd).await {
        Ok(c) => c,
        Err(o) => return o,
    };
    if let Err(e) = conn.ws.send_msg(&ClientMsg::Guild(gcmd)).await {
        return CliOutput::network_err(cmd, e);
    }

    let msg = match recv_matching(&mut conn.ws, cmd, |m| {
        matches!(
            m,
            ServerMsg::GuildSnapshot(_)
                | ServerMsg::ActivityFeedback { .. }
                | ServerMsg::GuildChatBroadcast { .. }
                | ServerMsg::GuildWarStatus { .. }
                | ServerMsg::CharSnapshot(_)
        )
    })
    .await
    {
        Ok(v) => v,
        Err(o) => return o,
    };
    conn.ws.close().await;

    match msg {
        ServerMsg::GuildSnapshot(view) => CliOutput::ok(cmd, json!(view)),
        ServerMsg::ActivityFeedback { summary, .. } => CliOutput::ok(cmd, json!({ "summary": summary })),
        ServerMsg::GuildChatBroadcast {
            sender_char_id,
            sender_name,
            message,
        } => CliOutput::ok(
            cmd,
            json!({
                "sender_char_id": sender_char_id,
                "sender_name": sender_name,
                "message": message
            }),
        ),
        ServerMsg::GuildWarStatus {
            war_epoch,
            stage,
            maps,
        } => CliOutput::ok(
            cmd,
            json!({
                "war_epoch": war_epoch,
                "stage": format!("{stage:?}"),
                "maps": maps
            }),
        ),
        ServerMsg::CharSnapshot(snap) => CliOutput::ok(cmd, json!({ "char_id": snap.char_id, "guild_id": snap.guild_id })),
        _ => unreachable!(),
    }
}

async fn run_char_mutation(
    args: &CliArgs,
    data: &GameData,
    cmd: &str,
    msg: ClientMsg,
) -> CliOutput {
    let mut conn = match connect_and_authenticate(args, cmd).await {
        Ok(c) => c,
        Err(o) => return o,
    };
    if let Err(e) = conn.ws.send_msg(&msg).await {
        return CliOutput::network_err(cmd, e);
    }
    let resp = match recv_matching(&mut conn.ws, cmd, |m| matches!(m, ServerMsg::CharSnapshot(_))).await
    {
        Ok(v) => v,
        Err(o) => return o,
    };
    conn.ws.close().await;
    match resp {
        ServerMsg::CharSnapshot(snap) => {
            CliOutput::ok(cmd, build_compact_state_summary(&snap, data))
        }
        _ => unreachable!(),
    }
}

async fn handle_agent(args: &CliArgs, action: &AgentAction) -> CliOutput {
    match action {
        AgentAction::Personas => {
            let personas = crate::agent_loop::load_personas();
            CliOutput::ok("agent.personas", json!({ "count": personas.len(), "personas": personas }))
        }
        AgentAction::Skill => CliOutput::ok(
            "agent.skill",
            json!({
                "path": "skills/xianmeng-player/SKILL.md",
                "bytes": crate::agent_loop::XIANMENG_SKILL_MD.len(),
                "personas_count": crate::agent_loop::load_personas().len()
            }),
        ),
        AgentAction::Run {
            persona,
            sim_hours,
            max_llm_per_hour,
            cycles,
            opencoder_server,
            enable_events_wait,
        } => {
            let cmd = "agent.run";
            let Some(p) = crate::agent_loop::find_persona(persona) else {
                return CliOutput::business_err(
                    cmd,
                    Some(GameErrorCode::BadRequest),
                    format!("unknown persona '{persona}'"),
                );
            };
            let Some(session_file) = args.session_file.clone() else {
                return CliOutput::network_err(
                    cmd,
                    "agent run requires --session-file pointing to an authenticated session",
                );
            };
            let cfg = crate::agent_loop::AgentLoopConfig {
                session_file,
                persona: p,
                sim_hours: *sim_hours,
                max_llm_calls_per_hour: *max_llm_per_hour,
                cycles: *cycles,
                enable_events_wait: *enable_events_wait,
            };
            let res = if let Some(url) = opencoder_server {
                let backend = crate::agent_loop::OpenCoderCliBackend {
                    command_bin: "opencoder-cli".into(),
                    server_url: url.clone(),
                    skill_path: std::path::PathBuf::from("skills/xianmeng-player/SKILL.md"),
                };
                Box::pin(crate::agent_loop::run_strategic_agent_loop(&cfg, &backend)).await
            } else {
                let backend = crate::agent_loop::PersonaStrategicReasoner::default();
                Box::pin(crate::agent_loop::run_strategic_agent_loop(&cfg, &backend)).await
            };
            match res {
                Ok(summary) => CliOutput::ok(cmd, json!(summary)),
                Err(e) => CliOutput::network_err(cmd, e),
            }
        }
    }
}
