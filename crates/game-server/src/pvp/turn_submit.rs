//! Per-unit & team batch turn command submission, AI backfill & authoritative resolution.

use game_ai::{CombatProfile, TeamDecisionPlanner};
use game_data::{ChallengeStar, DialogueChallengeKind, GameData};
use crate::db::params;
use shared_proto::{BattleSide, BattleSnapshot, GameErrorCode, ServerMsg, TurnCommand, UnitRef};

use crate::auth::AuthCharService;
use crate::db::{now_unix_ms, Database};
use crate::net::session::SessionManager;
use crate::pet_realm::battle_bridge::{
    consume_turn_capture_tools, pet_instance_to_snapshot, settle_pet_realm_battle_with_star,
    validate_capture_commands_before_submit, PetRealmSettlementRequest,
};
use crate::pet_realm::PetRealmManager;
use crate::world::WorldManager;

use super::command_marks::prune_downed_marks_after_turn;
use super::rewards::grant_interactive_pve_rewards;
use super::PvpBattleManager;

struct PveRewardGrant {
    winner_cids: Vec<u64>,
    encounter: String,
    challenge_kind: Option<DialogueChallengeKind>,
    challenge_star: Option<ChallengeStar>,
    quota_day: i64,
    turns_played: u16,
    seed: u64,
}

impl PvpBattleManager {
    /// Submit a participant's turn command (`char_cmd` + optional `pet_cmd`).
    #[allow(clippy::too_many_arguments)]
    pub fn submit_turn_command(
        &self,
        db: &Database,
        data: &GameData,
        world: &WorldManager,
        sessions: &SessionManager,
        pet_realm: &PetRealmManager,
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
            db, data, world, sessions, pet_realm, char_id, battle_id, turn, commands,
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
        pet_realm: &PetRealmManager,
        char_id: u64,
        battle_id: u64,
        turn: u16,
        commands: Vec<(UnitRef, TurnCommand)>,
    ) -> Result<(), GameErrorCode> {
        let mut broadcast_msgs: Vec<(u64, ServerMsg)> = Vec::new();
        let mut charge_updates: Vec<(u64, u16)> = Vec::new();
        let mut finished_participants: Vec<u64> = Vec::new();
        let mut updated_snap_for_sessions: Vec<(u64, Option<BattleSnapshot>)> = Vec::new();
        let mut pve_reward_grant: Option<PveRewardGrant> = None;
        let mut npc_pk_settlement: Option<(super::NpcPkBattleMeta, bool)> = None;
        let mut npc_companion_win: Option<(u64, Vec<String>)> = None;
        let mut vigor_batch: Option<crate::life_adapter::battle_vigor::BattleVigorBatch> = None;
        let mut hourly_spawn_finish: Option<(u64, String, bool, Option<u64>, bool)> = None;
        let mut turn_tools_spent: Vec<(u64, String)> = Vec::new();
        let mut pet_realm_settlement: Option<(PetRealmSettlementRequest, Option<ChallengeStar>)> = None;
        let mut vigor_star_ctx: Option<(DialogueChallengeKind, ChallengeStar)> = None;

        // Pre-validate CapturePet commands (actor, capturable target, <20 pet roster cap, bag tool count)
        if commands
            .iter()
            .any(|(_, cmd)| matches!(cmd, TurnCommand::CapturePet { .. }))
        {
            let in_battle_caps = {
                let guard = self.battles.lock().unwrap();
                let Some(battle) = guard.get(&battle_id) else {
                    return Err(GameErrorCode::BattleNotFound);
                };
                let Some(&hero_ref) = battle.participants.get(&char_id) else {
                    return Err(GameErrorCode::BattleNotFound);
                };
                for &(uref, ref cmd) in &commands {
                    if let TurnCommand::CapturePet { target, .. } = cmd {
                        if uref != hero_ref {
                            return Err(GameErrorCode::BadRequest);
                        }
                        let capturable_target = battle.engine.unit(*target).is_some_and(|u| {
                            u.alive
                                && u.unit_ref.side != hero_ref.side
                                && u.wild_capture_meta.as_ref().is_some_and(|m| m.capturable)
                        });
                        if !capturable_target {
                            return Err(GameErrorCode::TargetNotCapturable);
                        }
                    }
                }
                battle
                    .engine
                    .captured_pets()
                    .iter()
                    .filter(|c| c.capturer_unit == hero_ref)
                    .count()
            };
            validate_capture_commands_before_submit(db, data, char_id, in_battle_caps, &commands)?;
        }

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

            let is_pve = battle.pve_encounter.is_some() || matches!(battle.engine.context(), shared_proto::BattleContext::PetRealm { .. });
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
                let can_queue = battle.engine.unit(uref).is_some_and(|u| {
                    !u.departed
                        && (u.alive
                            || (!u.is_pet
                                && u.death_policy == shared_proto::DeathExitPolicy::StayCorpse))
                });
                if !alive && matches!(cmd, TurnCommand::Retreat) && is_pve {
                    if let Some(first_ally) = battle
                        .engine
                        .alive_units_on_side(hero_ref.side)
                        .into_iter()
                        .next()
                    {
                        let _ = battle.engine.submit_command(first_ally, TurnCommand::Retreat);
                    }
                } else if can_queue {
                    battle
                        .engine
                        .submit_command(uref, cmd)
                        .map_err(|e| e.error_code())?;
                }
            }
            battle.submitted_this_turn.insert(char_id);

            // Check whether every human participant (alive, revivable while side survives, or PVE) has submitted
            let all_humans_ready = battle.participants.iter().all(|(&cid, &uref)| {
                let can_queue = battle.engine.unit(uref).is_some_and(|u| {
                    !u.departed
                        && (u.alive
                            || (!u.is_pet
                                && u.death_policy == shared_proto::DeathExitPolicy::StayCorpse))
                });
                let is_pve = battle.pve_encounter.is_some()
                    || matches!(battle.engine.context(), shared_proto::BattleContext::PetRealm { .. });
                let side_has_alive = !battle.engine.alive_units_on_side(uref.side).is_empty();
                let must_submit = is_pve || (can_queue && side_has_alive);
                !must_submit || battle.submitted_this_turn.contains(&cid)
            });

            if all_humans_ready {
                // Keep 灵舟护航 escort core in pure defensive stance
                if let Some(escort_ref) = battle
                    .pve_driver
                    .as_ref()
                    .and_then(super::pve_mechanics::convoy_escort_unit)
                {
                    if battle.engine.unit(escort_ref).is_some_and(|u| u.alive && !u.departed)
                        && battle.engine.pending_command(escort_ref).is_none()
                    {
                        let _ = battle.engine.submit_command(escort_ref, TurnCommand::Defend);
                    }
                }

                // Fill deterministic AI decisions for all uncommanded alive units (enemies, AI allies, auto pets)
                let no_enemy_med_spam = matches!(
                    battle.pve_encounter.as_deref(),
                    Some("dao_sparring" | "tower_trial")
                );
                let mut scripted_pre_events = Vec::new();
                let active_star = battle
                    .challenge_star
                    .unwrap_or(game_data::ChallengeStar::Star4Bing);
                for side in [BattleSide::TeamA, BattleSide::TeamB] {
                    let has_uncommanded = battle
                        .engine
                        .alive_units_on_side(side)
                        .into_iter()
                        .any(|uref| battle.engine.pending_command(uref).is_none());
                    if has_uncommanded {
                        let is_hourly_pet_realm_team_b = side == BattleSide::TeamB
                            && matches!(
                                battle.engine.context(),
                                shared_proto::BattleContext::PetRealm {
                                    is_hourly_boss: true,
                                    ..
                                }
                            );
                        let plan = if is_hourly_pet_realm_team_b {
                            game_ai::decide_pet_realm_guardian_turn(
                                &battle.engine,
                                data,
                                side,
                                &battle.pet_realm_telemetry,
                            )
                        } else if side == BattleSide::TeamB {
                            if let Some(driver) = battle.pve_driver.as_mut() {
                                let (p, pre) = super::pve_mechanics::decide_pve_enemy_turn(
                                    driver,
                                    &mut battle.engine,
                                    data,
                                    active_star,
                                );
                                scripted_pre_events.extend(pre);
                                p
                            } else {
                                TeamDecisionPlanner::decide_team_turn(
                                    &battle.engine,
                                    data,
                                    side,
                                    CombatProfile::Balanced,
                                )
                            }
                        } else {
                            TeamDecisionPlanner::decide_team_turn(
                                &battle.engine,
                                data,
                                side,
                                CombatProfile::Balanced,
                            )
                        };
                        for (uref, action) in plan.decisions {
                            if battle.engine.pending_command(uref).is_none() {
                                let cmd = if no_enemy_med_spam
                                    && side == BattleSide::TeamB
                                    && matches!(action.command, TurnCommand::UseMedicine { .. })
                                {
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

                let any_human_retreated = battle
                    .participants
                    .values()
                    .any(|&u| matches!(battle.engine.pending_command(u), Some(TurnCommand::Retreat)));
                let prev_tools_len = battle.engine.capture_tools_consumed().len();
                let prev_captures_len = battle.engine.captured_pets().len();
                let mut res = battle
                    .engine
                    .resolve_turn(data)
                    .map_err(|e| e.error_code())?;
                if !scripted_pre_events.is_empty() {
                    scripted_pre_events.append(&mut res.events);
                    res.events = scripted_pre_events;
                }
                if let Some(driver) = battle.pve_driver.as_mut() {
                    super::pve_mechanics::observe_pve_turn_events(driver, res.turn, &res.events);
                }
                battle.submitted_this_turn.clear();
                if matches!(
                    battle.engine.context(),
                    shared_proto::BattleContext::PetRealm {
                        is_hourly_boss: true,
                        ..
                    }
                ) {
                    battle.pet_realm_telemetry.observe_turn(
                        BattleSide::TeamB,
                        res.turn,
                        &res.events,
                    );
                }

                for spent in &battle.engine.capture_tools_consumed()[prev_tools_len..] {
                    if let Some((&cid, _)) = battle
                        .participants
                        .iter()
                        .find(|(_, &u)| u == spent.actor)
                    {
                        turn_tools_spent.push((cid, spent.item_def_id.clone()));
                    }
                }
                if !res.finished {
                    for cap in &battle.engine.captured_pets()[prev_captures_len..] {
                        if cap.escrowed_until_victory {
                            if let Some((&cid, _)) = battle
                                .participants
                                .iter()
                                .find(|(_, &u)| u == cap.capturer_unit)
                            {
                                broadcast_msgs.push((
                                    cid,
                                    ServerMsg::PetCapturedNotice {
                                        pet: pet_instance_to_snapshot(data, &cap.pet),
                                        source: "hourly_boss_escrow".into(),
                                        escrowed: true,
                                    },
                                ));
                            }
                        }
                    }
                }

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
                    let bkind = if pve_tag.as_deref() == Some("dao_sparring") {
                        xianlife::ports::BattleKind::DaoSparring
                    } else if pve_tag.is_some()
                        || matches!(
                            battle.engine.context(),
                            shared_proto::BattleContext::PetRealm { .. }
                        )
                    {
                        xianlife::ports::BattleKind::InteractivePve
                    } else {
                        xianlife::ports::BattleKind::PvpWild
                    };
                    let mut winners = Vec::new();
                    let mut losers = Vec::new();
                    for (&cid, uref) in &battle.participants {
                        if res.winner == Some(uref.side) {
                            winners.push(cid);
                        } else {
                            losers.push(cid);
                        }
                    }
                    vigor_star_ctx = battle.challenge_kind.zip(battle.challenge_star);
                    vigor_batch = Some(crate::life_adapter::battle_vigor::BattleVigorBatch {
                        battle_id,
                        battle_kind: bkind,
                        total_turns: res.turn,
                        loser_retreated: any_human_retreated,
                        winners,
                        losers,
                    });
                    if let shared_proto::BattleContext::PetRealm {
                        map_id,
                        is_hourly_boss: true,
                        spawn_id: Some(sid),
                    } = battle.engine.context()
                    {
                        let team_a_won = res.winner == Some(BattleSide::TeamA);
                        let winner_cid = battle
                            .participants
                            .iter()
                            .find(|(_, u)| u.side == BattleSide::TeamA)
                            .map(|(&cid, _)| cid);
                        let was_captured = team_a_won
                            && battle.engine.captured_pets().iter().any(|c| {
                                c.escrowed_until_victory && c.capturer_unit.side == BattleSide::TeamA
                            });
                        hourly_spawn_finish =
                            Some((*sid, map_id.clone(), team_a_won, winner_cid, was_captured));
                    }
                    let seed = battle.engine.seed();
                    if let Some(pk_meta) = battle.npc_pk_duel.clone() {
                        npc_pk_settlement = Some((pk_meta, res.winner == Some(BattleSide::TeamA)));
                    } else if let Some(enc) = pve_tag {
                        if res.winner == Some(BattleSide::TeamA) && !battle.npc_companion_ids.is_empty() {
                            if let Some((&leader_cid, _)) = battle
                                .participants
                                .iter()
                                .find(|(_, u)| u.side == BattleSide::TeamA && u.slot == 0)
                                .or_else(|| battle.participants.iter().find(|(_, u)| u.side == BattleSide::TeamA))
                            {
                                npc_companion_win = Some((leader_cid, battle.npc_companion_ids.clone()));
                            }
                        }
                        if res.winner == Some(BattleSide::TeamA) {
                            let team_a_humans: Vec<u64> = battle
                                .participants
                                .iter()
                                .filter(|(_, u)| u.side == BattleSide::TeamA)
                                .map(|(&cid, _)| cid)
                                .collect();
                            let quota_day = battle.quota_day.unwrap_or_else(|| {
                                crate::daily::server_reset_day_from_unix_ms(now_unix_ms())
                            });
                            pve_reward_grant = Some(PveRewardGrant {
                                winner_cids: team_a_humans,
                                encounter: enc,
                                challenge_kind: battle.challenge_kind,
                                challenge_star: battle.challenge_star,
                                quota_day,
                                turns_played: res.turn,
                                seed,
                            });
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
                    } else if let shared_proto::BattleContext::PetRealm {
                        map_id,
                        is_hourly_boss,
                        spawn_id,
                    } = battle.engine.context().clone()
                    {
                        let team_a_humans: Vec<u64> = battle
                            .participants
                            .iter()
                            .filter(|(_, u)| u.side == BattleSide::TeamA)
                            .map(|(&cid, _)| cid)
                            .collect();
                        let effective_captures = battle
                            .engine
                            .effective_captured_pets()
                            .into_iter()
                            .filter_map(|cap| {
                                battle
                                    .participants
                                    .iter()
                                    .find(|(_, &u)| u == cap.capturer_unit)
                                    .map(|(&cid, _)| (cid, cap.clone()))
                            })
                            .collect();
                        let forfeited_escrow_count = if res.winner != Some(BattleSide::TeamA) {
                            battle
                                .engine
                                .captured_pets()
                                .iter()
                                .filter(|c| c.escrowed_until_victory && c.capturer_unit.side == BattleSide::TeamA)
                                .count()
                        } else {
                            0
                        };
                        let pr_star = battle.challenge_star;
                        pet_realm_settlement = Some((PetRealmSettlementRequest {
                            battle_id,
                            map_id,
                            is_hourly_boss,
                            spawn_id,
                            seed,
                            today: crate::daily::server_reset_day_from_unix_ms(now_unix_ms()),
                            winner: res.winner,
                            retreated_side: battle.engine.retreated_side(),
                            team_a_humans,
                            effective_captures,
                            forfeited_escrow_count,
                        }, pr_star));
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

        // Atomically deduct any capture tools actually spent on this resolved turn
        let tool_changed_chars = consume_turn_capture_tools(db, data, &turn_tools_spent);
        if pet_realm_settlement.is_none() {
            for cid in tool_changed_chars {
                if let Ok(refreshed) = AuthCharService::build_char_snapshot(db, data, cid) {
                    broadcast_msgs.push((cid, ServerMsg::CharSnapshot(Box::new(refreshed))));
                }
            }
        }

        // Persist PetRealm battle captures (`ItemUid` + `character_pets` + logs) & progression loot
        if let Some((req, pr_star)) = pet_realm_settlement {
            let settled = settle_pet_realm_battle_with_star(db, data, &req, pr_star).unwrap_or_default();
            broadcast_msgs.extend(settled.capture_notices);
            for cid in &req.team_a_humans {
                let summary = settled
                    .per_char_summaries
                    .get(cid)
                    .cloned()
                    .filter(|v| !v.is_empty())
                    .unwrap_or_else(|| vec!["万灵栖境战斗结束".into()]);
                broadcast_msgs.push((
                    *cid,
                    ServerMsg::BattleEnd {
                        battle_id,
                        winner: req.winner,
                        rewards_summary: summary,
                    },
                ));
                updated_snap_for_sessions.push((*cid, None));
                if let Ok(refreshed) = AuthCharService::build_char_snapshot(db, data, *cid) {
                    broadcast_msgs.push((*cid, ServerMsg::CharSnapshot(Box::new(refreshed))));
                }
            }
        }

        // Finalize or roll back engaged L01 hourly visible spawn outside battle lock
        if let Some((sid, map_id, team_a_won, winner_cid, was_captured)) = hourly_spawn_finish {
            if let Ok(Some((view, notice))) = pet_realm.finish_engaged_spawn(
                db,
                data,
                sid,
                team_a_won,
                winner_cid,
                was_captured,
                now_unix_ms().max(0) as u64,
            ) {
                crate::pet_realm::hourly_broadcast::broadcast_spawn_state_update(
                    world, &map_id, view, notice,
                );
            }
        }

        // Settle dialogue-triggered NPC PK duel outside battle lock (zero daily-quota / durability cost!)
        if let Some((meta, player_won)) = npc_pk_settlement {
            let (aff_delta, silver_gain) = if player_won {
                (xianbond::PK_WIN_AFFINITY_GAIN as i16, meta.reward_silver)
            } else {
                (xianbond::PK_LOSS_AFFINITY_GAIN as i16, (meta.reward_silver / 3).max(150))
            };
            let updated_bond = db
                .apply_npc_event_settlement(
                    meta.char_id,
                    meta.reset_day,
                    &meta.npc_id,
                    aff_delta,
                    silver_gain,
                    Some(player_won),
                )
                .unwrap_or_default();
            let (npc_name, npc_reply) = data
                .npc(&meta.npc_id)
                .map(|n| {
                    (
                        n.name.as_str(),
                        if player_won { n.pk_defeat_line.as_str() } else { n.pk_victory_line.as_str() },
                    )
                })
                .unwrap_or(("道友", "切磋甚欢！"));
            let outcome_text = if player_won {
                format!("切磋获胜！{npc_name}：「{npc_reply}」（友好度 +{aff_delta}，灵石 +{silver_gain}）")
            } else {
                format!("切磋惜败！{npc_name}：「{npc_reply}」（虽败犹荣，友好度 +{aff_delta}，灵石 +{silver_gain}）")
            };
            let rewards = vec![
                outcome_text.clone(),
                format!("友好度 +{aff_delta}（当前 {} · {}）", updated_bond.affinity, xianbond::stage_for_affinity(updated_bond.affinity).zh_label()),
                format!("灵石 +{silver_gain}"),
            ];
            broadcast_msgs.push((
                meta.char_id,
                ServerMsg::BattleEnd {
                    battle_id,
                    winner: Some(if player_won { BattleSide::TeamA } else { BattleSide::TeamB }),
                    rewards_summary: rewards.clone(),
                },
            ));
            broadcast_msgs.push((
                meta.char_id,
                ServerMsg::NpcBond(shared_proto::NpcBondServerMsg::EventResolved {
                    event_id: meta.event_id,
                    npc_id: meta.npc_id.clone(),
                    outcome_text,
                    affinity_delta: aff_delta,
                    new_affinity: updated_bond.affinity,
                    stage_label: xianbond::stage_for_affinity(updated_bond.affinity).zh_label().to_string(),
                    rewards_summary: rewards,
                    battle_started: false,
                }),
            ));
            let _ = crate::guide_adapter::emit_and_notify(
                db,
                data,
                sessions,
                meta.char_id,
                xianguide::GuideDomainEvent::NpcDialogueEventResolved {
                    npc_id: meta.npc_id.clone(),
                    event_kind: "pk_challenge".into(),
                    pk_duel: true,
                },
            );
            updated_snap_for_sessions.push((meta.char_id, None));
            if let Ok(refreshed) = AuthCharService::build_char_snapshot(db, data, meta.char_id) {
                broadcast_msgs.push((meta.char_id, ServerMsg::CharSnapshot(Box::new(refreshed))));
            }
        }

        // Credit affinity & party_battles to accompanying NPC teammates on PVE victory
        if let Some((leader_cid, companion_ids)) = npc_companion_win {
            let _ = db.record_npc_party_battle_wins(
                leader_cid,
                &companion_ids,
                xianbond::PARTY_BATTLE_WIN_AFFINITY_GAIN as i16,
            );
        }

        // Persist interactive PVE victory rewards atomically outside battle lock for ALL TeamA humans
        if let Some(PveRewardGrant {
            winner_cids,
            encounter: enc,
            challenge_kind,
            challenge_star,
            quota_day,
            turns_played,
            seed,
        }) = pve_reward_grant
        {
            for (idx, winner_cid) in winner_cids.into_iter().enumerate() {
                let mut rewards = grant_interactive_pve_rewards(
                    db,
                    data,
                    winner_cid,
                    &enc,
                    challenge_kind,
                    challenge_star,
                    quota_day,
                    seed ^ (idx as u64).wrapping_mul(0x9E37_79B9),
                )
                .unwrap_or_else(|_| vec!["实战切磋胜利！".into()]);
                let mut milestone_ev = None;
                if let (Some(ck), Some(cs)) = (challenge_kind, challenge_star) {
                    if let Ok(rec) = crate::challenge_dialogue::record_challenge_star_clear(
                        db, data, winner_cid, ck, cs, turns_played,
                    ) {
                        rewards.extend(rec.milestone_summary_lines);
                        milestone_ev = rec.first_clear_milestone;
                    }
                }
                broadcast_msgs.push((
                    winner_cid,
                    ServerMsg::BattleEnd {
                        battle_id,
                        winner: Some(BattleSide::TeamA),
                        rewards_summary: rewards,
                    },
                ));
                if let Some(ev) = milestone_ev {
                    broadcast_msgs.push((winner_cid, ServerMsg::ChallengeTier(ev)));
                }
                updated_snap_for_sessions.push((winner_cid, None));
                if let Ok(refreshed) =
                    AuthCharService::build_char_snapshot_at_day(db, data, winner_cid, quota_day)
                {
                    broadcast_msgs.push((winner_cid, ServerMsg::CharSnapshot(Box::new(refreshed))));
                }
            }
        }

        // Settle unified battle vigor outside battle lock and push VigorChanged to online participants
        if let Some(ref vbatch) = vigor_batch {
            let v_scale = vigor_star_ctx.and_then(|(k, s)| xiantier::compute_reward_scale(data, k, s).ok());
            if let Ok(settled_list) = crate::life_adapter::battle_vigor::apply_battle_vigor_settlement_scaled(db, data, vbatch, v_scale.as_ref()) {
                for entry in settled_list {
                    for (msg_cid, msg) in &mut broadcast_msgs {
                        if *msg_cid == entry.char_id {
                            if let ServerMsg::BattleEnd { rewards_summary, .. } = msg {
                                rewards_summary.push(entry.summary_line.clone());
                            }
                        }
                    }
                    if sessions.is_life_events_enabled(entry.char_id) {
                        broadcast_msgs.push((
                            entry.char_id,
                            crate::life_adapter::battle_vigor::to_vigor_changed_msg(&entry),
                        ));
                    }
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
            if !sessions.send_to_char(cid, msg.clone()) {
                world.send_to_char(cid, msg);
            }
        }

        Ok(())
    }
}

