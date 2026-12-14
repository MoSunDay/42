//! Single 5v5/10v10 Guild War deterministic match execution, replay archival & PVP charge sync.

use std::collections::HashMap;
use std::sync::atomic::Ordering;

use game_ai::{CombatProfile, StrategyConfig, TeamDecisionPlanner};
use game_core::{BattleInitState, BattleRecorder};
use game_data::{FormationPos, GameData, PartyEffectKind};
use crate::db::params;
use shared_proto::{BattleContext, BattleEvent, BattleSide, UnitRef};

use crate::auth::AuthCharService;
use crate::db::{now_unix_ms, Database, DbError};

use super::squads::{build_war_hero_init, UnitRefExt};
use super::{
    GuildWarManager, WarMatchRecord, WarMemberMerit, WarSquad, WAR_FAST_CAPTURE_BONUS,
    WAR_LOSS_POINTS, WAR_WIN_POINTS,
};

impl GuildWarManager {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn execute_single_5v5_war_battle(
        &self,
        db: &Database,
        data: &GameData,
        war_epoch: u32,
        round_index: u32,
        pair_index: u32,
        sq_a: &WarSquad,
        sq_b: &WarSquad,
        today: i64,
    ) -> Result<WarMatchRecord, DbError> {
        let battle_id = self.next_battle_id.fetch_add(1, Ordering::Relaxed);
        let seed = battle_id
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ ((war_epoch as u64) << 32)
            ^ ((round_index as u64) << 16)
            ^ (pair_index as u64);

        let mut units = Vec::with_capacity(sq_a.member_char_ids.len() + sq_b.member_char_ids.len());
        let mut unit_to_char: HashMap<UnitRef, (u64, u64)> = HashMap::new(); // UnitRef -> (char_id, guild_id)
        let mut artifact_db_ids: HashMap<(UnitRef, u8), u64> = HashMap::new();

        for (slot, &cid) in sq_a.member_char_ids.iter().enumerate() {
            let snap = AuthCharService::build_char_snapshot_at_day(db, data, cid, today)?;
            let uref = UnitRef {
                side: BattleSide::TeamA,
                slot: slot as u8,
            };
            let (fpos, peff) = sq_a.member_formations.get(slot).copied().unwrap_or((FormationPos::default_for_slot(slot as u8), PartyEffectKind::Balanced));
            units.push(build_war_hero_init(data, uref, &snap, &mut artifact_db_ids, fpos, peff));
            unit_to_char.insert(uref, (cid, sq_a.guild_id));
        }
        for (slot, &cid) in sq_b.member_char_ids.iter().enumerate() {
            let snap = AuthCharService::build_char_snapshot_at_day(db, data, cid, today)?;
            let uref = UnitRef {
                side: BattleSide::TeamB,
                slot: slot as u8,
            };
            let (fpos, peff) = sq_b.member_formations.get(slot).copied().unwrap_or((FormationPos::default_for_slot(slot as u8), PartyEffectKind::Balanced));
            units.push(build_war_hero_init(data, uref, &snap, &mut artifact_db_ids, fpos, peff));
            unit_to_char.insert(uref, (cid, sq_b.guild_id));
        }

        let init = BattleInitState::new(
            battle_id,
            BattleContext::GuildWar {
                war_epoch,
                map_id: sq_a.target_map_id.clone(),
            },
            seed,
            units,
        );
        let mut recorder = BattleRecorder::new(init, data)
            .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;

        // All-in Guild War strategy (pours PVP artifact charges aggressively!)
        let war_strat = StrategyConfig::from_profile(CombatProfile::GuildWarAllIn);

        let mut turns = 0u16;
        let mut winner_side: Option<BattleSide> = None;
        let mut artifact_charges_consumed = 0u32;
        let mut total_kills = 0u32;
        let mut match_merits: HashMap<u64, WarMemberMerit> = HashMap::new();
        for &(cid, gid) in unit_to_char.values() {
            match_merits.entry(cid).or_insert_with(|| WarMemberMerit {
                char_id: cid,
                guild_id: gid,
                ..Default::default()
            });
        }

        while !recorder.engine().is_finished() && turns < 35 {
            for side in [BattleSide::TeamA, BattleSide::TeamB] {
                let plan = TeamDecisionPlanner::decide_team_turn_with_strategy(
                    recorder.engine(),
                    data,
                    side,
                    &war_strat,
                );
                for (u, act) in plan.decisions {
                    let _ = recorder.submit_command(u, act.command);
                }
            }
            let res = recorder
                .resolve_turn(data)
                .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;
            turns = res.turn;

            // Tally personal merits & PVP artifact charge consumption directly from BattleEvents!
            for ev in &res.events {
                match ev {
                    BattleEvent::DamageDealt {
                        actor, amount, ..
                    } => {
                        let owner_ref = UnitRef {
                            side: actor.side,
                            slot: actor.slot % 5,
                        };
                        if let Some(&(cid, _)) = unit_to_char.get(&owner_ref) {
                            if let Some(m) = match_merits.get_mut(&cid) {
                                m.damage_dealt += *amount as u64;
                            }
                        }
                    }
                    BattleEvent::Healed { actor, amount, .. } => {
                        let owner_ref = UnitRef {
                            side: actor.side,
                            slot: actor.slot % 5,
                        };
                        if let Some(&(cid, _)) = unit_to_char.get(&owner_ref) {
                            if let Some(m) = match_merits.get_mut(&cid) {
                                m.healing_done += *amount as u64;
                            }
                        }
                    }
                    BattleEvent::UnitDefeated { unit, .. } => {
                        if !unit.is_pet_slot() {
                            total_kills += 1;
                        }
                        let win_side = match unit.side {
                            BattleSide::TeamA => BattleSide::TeamB,
                            BattleSide::TeamB => BattleSide::TeamA,
                        };
                        for (&uref, &(cid, _)) in &unit_to_char {
                            if uref.side == win_side && !unit.is_pet_slot() {
                                if let Some(m) = match_merits.get_mut(&cid) {
                                    m.kills += 1;
                                }
                            }
                        }
                    }
                    BattleEvent::ArtifactCast {
                        actor,
                        pvp_charge_consumed,
                        ..
                    } => {
                        if *pvp_charge_consumed {
                            artifact_charges_consumed += 1;
                        }
                        if let Some(&(cid, _)) = unit_to_char.get(actor) {
                            if let Some(m) = match_merits.get_mut(&cid) {
                                m.artifact_casts += 1;
                            }
                        }
                    }
                    _ => {}
                }
            }

            if res.finished {
                winner_side = res.winner;
                break;
            }
        }

        // Tie-breaker if hit 35-turn soft cap: side with more surviving HP wins!
        if winner_side.is_none() {
            let hp_a: u64 = recorder
                .engine()
                .alive_units_on_side(BattleSide::TeamA)
                .into_iter()
                .filter_map(|u| recorder.engine().unit(u))
                .map(|u| u.hp as u64)
                .sum();
            let hp_b: u64 = recorder
                .engine()
                .alive_units_on_side(BattleSide::TeamB)
                .into_iter()
                .filter_map(|u| recorder.engine().unit(u))
                .map(|u| u.hp as u64)
                .sum();
            winner_side = Some(if hp_a >= hp_b {
                BattleSide::TeamA
            } else {
                BattleSide::TeamB
            });
        }

        let replay = recorder.finalize();
        let replay_digest_hex = replay.digest_hex();
        let replay_blob = replay.to_bytes().unwrap_or_default();
        let excitement_score =
            (turns as i64) * 10 + (artifact_charges_consumed as i64) * 40 + (total_kills as i64) * 25;

        let (winner_gid, loser_gid, pts_win, pts_loss) = match winner_side {
            Some(BattleSide::TeamA) => {
                let bonus = if turns <= 15 {
                    WAR_FAST_CAPTURE_BONUS
                } else {
                    0
                };
                (sq_a.guild_id, sq_b.guild_id, WAR_WIN_POINTS + bonus, WAR_LOSS_POINTS)
            }
            Some(BattleSide::TeamB) => {
                let bonus = if turns <= 15 {
                    WAR_FAST_CAPTURE_BONUS
                } else {
                    0
                };
                (sq_b.guild_id, sq_a.guild_id, WAR_WIN_POINTS + bonus, WAR_LOSS_POINTS)
            }
            None => (sq_a.guild_id, sq_b.guild_id, WAR_LOSS_POINTS, WAR_LOSS_POINTS),
        };

        // Persist PVP artifact charge reductions, guild war points, and battle replay atomically!
        let mut charge_updates = Vec::new();
        for (&(uref, slot_idx), &item_id) in &artifact_db_ids {
            if let Some(u) = recorder.engine().unit(uref) {
                if let Some(art) = u.artifacts.get(slot_idx as usize) {
                    charge_updates.push((item_id, art.charges));
                }
            }
        }
        let winner_str = match winner_side {
            Some(BattleSide::TeamA) => "team_a",
            Some(BattleSide::TeamB) => "team_b",
            None => "draw",
        };
        db.with_immediate_tx(|tx| {
            let now = now_unix_ms();
            for (item_id, new_charges) in &charge_updates {
                tx.execute(
                    "UPDATE character_artifacts SET charges = ?1, updated_at = ?2 WHERE item_id = ?3",
                    params![*new_charges as i64, now, *item_id as i64],
                )?;
            }
            tx.execute(
                "UPDATE guilds SET war_points = war_points + ?1, version = version + 1 WHERE guild_id = ?2",
                params![pts_win as i64, winner_gid as i64],
            )?;
            tx.execute(
                "UPDATE guilds SET war_points = war_points + ?1, version = version + 1 WHERE guild_id = ?2",
                params![pts_loss as i64, loser_gid as i64],
            )?;
            tx.execute(
                "INSERT OR REPLACE INTO battle_replays (
                    battle_id, war_epoch, map_id, winner_side, total_turns, excitement_score,
                    final_digest_hex, replay_blob, created_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    battle_id as i64,
                    war_epoch as i64,
                    sq_a.target_map_id,
                    winner_str,
                    turns as i64,
                    excitement_score,
                    replay_digest_hex,
                    replay_blob,
                    now
                ],
            )?;
            let (gw_winners, gw_losers) = match winner_side {
                Some(BattleSide::TeamA) => (sq_a.member_char_ids.clone(), sq_b.member_char_ids.clone()),
                Some(BattleSide::TeamB) => (sq_b.member_char_ids.clone(), sq_a.member_char_ids.clone()),
                None => (Vec::new(), [sq_a.member_char_ids.as_slice(), sq_b.member_char_ids.as_slice()].concat()),
            };
            let _ = crate::life_adapter::battle_vigor::apply_battle_vigor_settlement_in_tx(
                tx,
                data,
                &crate::life_adapter::battle_vigor::BattleVigorBatch {
                    battle_id,
                    battle_kind: xianlife::ports::BattleKind::GuildWar,
                    total_turns: turns,
                    loser_retreated: false,
                    winners: gw_winners,
                    losers: gw_losers,
                },
            )?;
            Ok(())
        })?;

        let record = WarMatchRecord {
            battle_id,
            war_epoch,
            map_id: sq_a.target_map_id.clone(),
            squad_a_id: sq_a.squad_id,
            guild_a_id: sq_a.guild_id,
            squad_b_id: sq_b.squad_id,
            guild_b_id: sq_b.guild_id,
            winner_guild_id: Some(winner_gid),
            turns_played: turns,
            artifact_charges_consumed,
            replay_digest_hex,
        };

        // Update in-memory scores, squad win/loss tallies, and personal merits
        {
            let mut st = self.inner.lock().unwrap();
            *st.map_scores
                .entry((sq_a.target_map_id.clone(), winner_gid))
                .or_insert(0) += pts_win;
            *st.map_scores
                .entry((sq_a.target_map_id.clone(), loser_gid))
                .or_insert(0) += pts_loss;

            if let Some(sa) = st.squads.get_mut(&sq_a.squad_id) {
                if winner_gid == sq_a.guild_id {
                    sa.wins += 1;
                } else {
                    sa.losses += 1;
                }
            }
            if let Some(sb) = st.squads.get_mut(&sq_b.squad_id) {
                if winner_gid == sq_b.guild_id {
                    sb.wins += 1;
                } else {
                    sb.losses += 1;
                }
            }

            for (cid, mut mm) in match_merits {
                if mm.guild_id == winner_gid {
                    mm.wins = 1;
                }
                mm.merit_score = mm.wins * 50
                    + mm.kills * 15
                    + (mm.damage_dealt / 1000) as u32
                    + (mm.healing_done / 800) as u32;
                let entry = st.merits.entry(cid).or_insert_with(|| WarMemberMerit {
                    char_id: cid,
                    guild_id: mm.guild_id,
                    ..Default::default()
                });
                entry.wins += mm.wins;
                entry.kills += mm.kills;
                entry.damage_dealt += mm.damage_dealt;
                entry.healing_done += mm.healing_done;
                entry.artifact_casts += mm.artifact_casts;
                entry.merit_score += mm.merit_score;
            }
            st.matches.push(record.clone());
        }

        Ok(record)
    }
}
