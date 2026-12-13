//! Per-unit & team batch turn command submission, AI backfill & authoritative resolution.

use game_ai::{CombatProfile, TeamDecisionPlanner};
use game_data::GameData;
use crate::db::params;
use shared_proto::{BattleSide, BattleSnapshot, GameErrorCode, ServerMsg, TurnCommand, UnitRef};

use crate::auth::AuthCharService;
use crate::db::{now_unix_ms, Database};
use crate::net::session::SessionManager;
use crate::world::WorldManager;

use super::command_marks::prune_downed_marks_after_turn;
use super::rewards::grant_interactive_pve_rewards;
use super::PvpBattleManager;

impl PvpBattleManager {
    /// Submit a participant's turn command (`char_cmd` + optional `pet_cmd`).
    #[allow(clippy::too_many_arguments)]
    pub fn submit_turn_command(
        &self,
        db: &Database,
        data: &GameData,
        world: &WorldManager,
        sessions: &SessionManager,
        char_id: u64,
        battle_id: u64,
        turn: u16,
        char_cmd: TurnCommand,
        pet_cmd: Option<TurnCommand>,
    ) -> Result<(), GameErrorCode> {
        let hero_ref = {
            let guard = self.battles.lock().unwrap();
            let Some(battle) = guard.get(&battle_id) else {
                return Err(GameErrorCode::BattleNotFound);
            };
            let Some(&uref) = battle.participants.get(&char_id) else {
                return Err(GameErrorCode::BattleNotFound);
            };
            uref
        };
        let mut commands = vec![(hero_ref, char_cmd)];
        if let Some(pcmd) = pet_cmd {
            commands.push((
                UnitRef {
                    side: hero_ref.side,
                    slot: hero_ref.slot + 5,
                },
                pcmd,
            ));
        }
        self.submit_team_turn_commands(
            db, data, world, sessions, char_id, battle_id, turn, commands,
        )
    }

    /// Submit turn commands for every player-controlled unit (hero, active pet, and PVE allies).
    /// When all alive human participants have submitted, populates AI commands for enemies and any
    /// remaining uncommanded units via `game-ai`, resolves the turn deterministically, persists any
    /// PVP artifact charge deductions or PVE loot rewards to SQLite, and broadcasts
    /// `TurnResolution` (+ `BattleEnd` & refreshed `CharSnapshot` if finished) to all participants.
    #[allow(clippy::too_many_arguments)]
    pub fn submit_team_turn_commands(
        &self,
        db: &Database,
        data: &GameData,
        world: &WorldManager,
        sessions: &SessionManager,
        char_id: u64,
        battle_id: u64,
        turn: u16,
        commands: Vec<(UnitRef, TurnCommand)>,
    ) -> Result<(), GameErrorCode> {
        let mut broadcast_msgs: Vec<(u64, ServerMsg)> = Vec::new();
        let mut charge_updates: Vec<(u64, u16)> = Vec::new();
        let mut finished_participants: Vec<u64> = Vec::new();
        let mut updated_snap_for_sessions: Vec<(u64, Option<BattleSnapshot>)> = Vec::new();
        let mut pve_reward_grant: Option<(Vec<u64>, String, u64)> = None;

        {
            let mut guard = self.battles.lock().unwrap();
            let Some(battle) = guard.get_mut(&battle_id) else {
                return Err(GameErrorCode::BattleNotFound);
            };
            let Some(&hero_ref) = battle.participants.get(&char_id) else {
                return Err(GameErrorCode::BattleNotFound);
            };
            if battle.engine.turn() != turn {
                return Err(GameErrorCode::BadRequest);
            }

            let is_pve = battle.pve_encounter.is_some();
            let multi_human = battle.participants.len() > 1;
            let own_pet_ref = UnitRef {
                side: hero_ref.side,
                slot: hero_ref.slot + 5,
            };

            for (uref, cmd) in commands {
                if uref.side != hero_ref.side {
                    return Err(GameErrorCode::InvalidTarget);
                }
                // In PVP OR multi-human PVE, each human strictly commands ONLY their own hero + active pet
                if (!is_pve || multi_human) && uref != hero_ref && uref != own_pet_ref {
                    return Err(GameErrorCode::InvalidTarget);
                }
                let alive = battle.engine.unit(uref).is_some_and(|u| u.alive);
                if alive {
                    battle
                        .engine
                        .submit_command(uref, cmd)
                        .map_err(|e| e.error_code())?;
                } else if matches!(cmd, TurnCommand::Retreat) && is_pve {
                    if let Some(first_ally) = battle
                        .engine
                        .alive_units_on_side(hero_ref.side)
                        .into_iter()
                        .next()
                    {
                        let _ = battle.engine.submit_command(first_ally, TurnCommand::Retreat);
                    }
                }
            }
            battle.submitted_this_turn.insert(char_id);

            // Check whether every human participant (alive, or acting for surviving team in PVE) has submitted
            let all_humans_ready = battle.participants.iter().all(|(&cid, &uref)| {
                let alive = battle.engine.unit(uref).is_some_and(|u| u.alive);
                let is_pve = battle.pve_encounter.is_some();
                (!alive && !is_pve) || battle.submitted_this_turn.contains(&cid)
            });

            if all_humans_ready {
                // Fill deterministic AI decisions for all uncommanded alive units (enemies, AI allies, auto pets)
                let no_enemy_med_spam = matches!(
                    battle.pve_encounter.as_deref(),
                    Some("dao_sparring" | "tower_trial")
                );
                for side in [BattleSide::TeamA, BattleSide::TeamB] {
                    let has_uncommanded = battle
                        .engine
                        .alive_units_on_side(side)
                        .into_iter()
                        .any(|uref| battle.engine.pending_command(uref).is_none());
                    if has_uncommanded {
                        let plan = TeamDecisionPlanner::decide_team_turn(
                            &battle.engine,
                            data,
                            side,
                            CombatProfile::Balanced,
                        );
                        for (uref, action) in plan.decisions {
                            if battle.engine.pending_command(uref).is_none() {
                                let cmd = if no_enemy_med_spam
                                    && side == BattleSide::TeamB
                                    && matches!(action.command, TurnCommand::UseMedicine { .. })
                                {
                                    // Keep starter PVE sparring & tower fights brisk (no 10x enemy revive loop!)
                                    battle
                                        .engine
                                        .alive_units_on_side(BattleSide::TeamA)
                                        .into_iter()
                                        .next()
                                        .map(|target| TurnCommand::BasicAttack { target })
                                        .unwrap_or(TurnCommand::Defend)
                                } else {
                                    action.command
                                };
                                let _ = battle.engine.submit_command(uref, cmd);
                            }
                        }
                    }
                }

                let res = battle
                    .engine
                    .resolve_turn(data)
                    .map_err(|e| e.error_code())?;
                battle.submitted_this_turn.clear();

                // Sync PVP artifact charge reductions back to SQLite `character_artifacts`
                if battle.engine.context().is_pvp() {
                    for (&(uref, slot_idx), &item_id) in &battle.artifact_db_ids {
                        if let Some(u) = battle.engine.unit(uref) {
                            if let Some(art) = u.artifacts.get(slot_idx as usize) {
                                charge_updates.push((item_id, art.charges));
                            }
                        }
                    }
                }

                let participant_ids: Vec<u64> = battle.participants.keys().copied().collect();
                for &cid in &participant_ids {
                    broadcast_msgs.push((
                        cid,
                        ServerMsg::TurnResolution {
                            battle_id,
                            turn: res.turn,
                            events: res.events.clone(),
                            snapshot: res.snapshot.clone(),
                        },
                    ));
                }

                if res.finished {
                    let pve_tag = battle.pve_encounter.clone();
                    let seed = battle.engine.seed();
                    if let Some(enc) = pve_tag {
                        if res.winner == Some(BattleSide::TeamA) {
                            let team_a_humans: Vec<u64> = battle
                                .participants
                                .iter()
                                .filter(|(_, u)| u.side == BattleSide::TeamA)
                                .map(|(&cid, _)| cid)
                                .collect();
                            pve_reward_grant = Some((team_a_humans, enc, seed));
                        } else {
                            for &cid in &participant_ids {
                                broadcast_msgs.push((
                                    cid,
                                    ServerMsg::BattleEnd {
                                        battle_id,
                                        winner: res.winner,
                                        rewards_summary: vec!["切磋惜败（无消耗，可调整专精与灵兽再战）".into()],
                                    },
                                ));
                                updated_snap_for_sessions.push((cid, None));
                            }
                        }
                    } else {
                        for &cid in &participant_ids {
                            broadcast_msgs.push((
                                cid,
                                ServerMsg::BattleEnd {
                                    battle_id,
                                    winner: res.winner,
                                    rewards_summary: vec!["野外 PVP 战斗结束".into()],
                                },
                            ));
                            updated_snap_for_sessions.push((cid, None));
                        }
                    }
                    finished_participants = participant_ids;
                    guard.remove(&battle_id);
                } else {
                    let pruned_mark_msgs = prune_downed_marks_after_turn(battle_id, battle);
                    broadcast_msgs.extend(pruned_mark_msgs);
                    for &cid in &participant_ids {
                        updated_snap_for_sessions.push((cid, Some(res.snapshot.clone())));
                    }
                }
            }
        }

        // Persist interactive PVE victory rewards atomically outside battle lock for ALL TeamA humans
        if let Some((winner_cids, enc, seed)) = pve_reward_grant {
            for (idx, winner_cid) in winner_cids.into_iter().enumerate() {
                let rewards = grant_interactive_pve_rewards(
                    db,
                    data,
                    winner_cid,
                    &enc,
                    seed ^ (idx as u64).wrapping_mul(0x9E37_79B9),
                )
                .unwrap_or_else(|_| vec!["实战切磋胜利！".into()]);
                broadcast_msgs.push((
                    winner_cid,
                    ServerMsg::BattleEnd {
                        battle_id,
                        winner: Some(BattleSide::TeamA),
                        rewards_summary: rewards,
                    },
                ));
                updated_snap_for_sessions.push((winner_cid, None));
                if let Ok(refreshed) = AuthCharService::build_char_snapshot(db, data, winner_cid) {
                    broadcast_msgs.push((winner_cid, ServerMsg::CharSnapshot(Box::new(refreshed))));
                }
            }
        }

        // Persist updated PVP artifact charges outside battle lock
        if !charge_updates.is_empty() {
            let _ = db.with_immediate_tx(|tx| {
                let now = now_unix_ms();
                for &(item_id, new_charges) in &charge_updates {
                    tx.execute(
                        "UPDATE character_artifacts SET charges = ?1, updated_at = ?2 WHERE item_id = ?3",
                        params![new_charges as i64, now, item_id as i64],
                    )?;
                }
                Ok(())
            });
        }

        for (cid, snap_opt) in updated_snap_for_sessions {
            sessions.set_active_battle_by_char(cid, snap_opt);
        }
        for cid in finished_participants {
            world.update_entity_flags(cid, None, Some(false), None);
        }
        for (cid, msg) in broadcast_msgs {
            world.send_to_char(cid, msg);
        }

        Ok(())
    }
}

