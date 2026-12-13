//! Inventory inspection, Map PVP/AOI scan & World movement CLI handlers.

use std::time::Duration;

use game_data::{GameData, Grade};
use serde_json::{json, Value};
use shared_proto::{ClientMsg, GameErrorCode, ServerMsg};

use crate::cli::*;
use crate::output::CliOutput;

use super::{connect_and_authenticate, recv_matching};

pub(super) async fn handle_world_nav(args: &CliArgs, data: &GameData) -> CliOutput {
    match &args.command {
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
            let conn = match connect_and_authenticate(args, cmd).await {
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
                            Grade::Jia
                        } else if g.level >= data.gems.tradable_min_level {
                            Grade::Yi
                        } else if g.level >= 3 {
                            Grade::Bing
                        } else {
                            Grade::Ding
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
            let include_jade = matches_grade(Grade::Jia);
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

        CliCommand::Map {
            action: MapAction::Scan { map },
        } => {
            let cmd = "map.scan";
            let mut conn = match connect_and_authenticate(args, cmd).await {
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
            let mut conn = match connect_and_authenticate(args, cmd).await {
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

        _ => unreachable!(),
    }
}
