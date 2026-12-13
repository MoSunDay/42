//! Guild War multi-squad matchmaking round coordinator.

use std::collections::HashMap;

use game_data::GameData;
use shared_proto::{GameErrorCode, GuildWarMapStanding, GuildWarStage, ServerMsg};

use crate::db::{Database, DbError};
use crate::world::WorldManager;

use super::{GuildWarManager, WarMatchRecord, WarMemberMerit, WarSquad};

impl GuildWarManager {
    pub fn run_matchmaking_round(
        &self,
        db: &Database,
        data: &GameData,
        round_index: u32,
        today: i64,
    ) -> Result<Vec<WarMatchRecord>, DbError> {
        let (war_epoch, pairings): (u32, Vec<(WarSquad, WarSquad)>) = {
            let st = self.inner.lock().unwrap();
            if st.stage != GuildWarStage::ActiveBattle {
                return Err(DbError::rejected(
                    GameErrorCode::GuildWarNotInStage,
                    "当前非帮战正式开战期",
                ));
            }

            // Group squads by target_map_id
            let mut by_map: HashMap<String, Vec<WarSquad>> = HashMap::new();
            for sq in st.squads.values() {
                by_map
                    .entry(sq.target_map_id.clone())
                    .or_default()
                    .push(sq.clone());
            }

            let mut pairs = Vec::new();
            let mut map_keys: Vec<String> = by_map.keys().cloned().collect();
            map_keys.sort();

            for map_id in map_keys {
                let mut sqs = by_map.remove(&map_id).unwrap_or_default();
                sqs.sort_by_key(|s| (s.guild_id, s.squad_id));

                // Group by guild and rotate intra-guild order by round_index for diverse pairings!
                let mut by_guild: HashMap<u64, Vec<WarSquad>> = HashMap::new();
                for s in sqs {
                    by_guild.entry(s.guild_id).or_default().push(s);
                }
                let mut gids: Vec<u64> = by_guild.keys().copied().collect();
                gids.sort_unstable();
                if gids.len() < 2 {
                    continue;
                }
                for list in by_guild.values_mut() {
                    if !list.is_empty() {
                        let shift = (round_index as usize) % list.len();
                        list.rotate_left(shift);
                    }
                }

                // Greedy cross-guild pairing: pick two different guilds with remaining squads
                loop {
                    let mut active_gids: Vec<u64> = gids
                        .iter()
                        .copied()
                        .filter(|g| by_guild.get(g).is_some_and(|v| !v.is_empty()))
                        .collect();
                    active_gids.sort_by(|a, b| {
                        let ca = by_guild[a].len();
                        let cb = by_guild[b].len();
                        cb.cmp(&ca).then_with(|| a.cmp(b))
                    });
                    if active_gids.len() < 2 {
                        break;
                    }
                    let g1 = active_gids[0];
                    let g2 = active_gids[1];
                    let s1 = by_guild.get_mut(&g1).unwrap().remove(0);
                    let s2 = by_guild.get_mut(&g2).unwrap().remove(0);
                    pairs.push((s1, s2));
                }
            }
            (st.war_epoch, pairs)
        };

        let mut records = Vec::with_capacity(pairings.len());
        for (idx, (sq_a, sq_b)) in pairings.into_iter().enumerate() {
            let rec = self.execute_single_5v5_war_battle(
                db,
                data,
                war_epoch,
                round_index,
                idx as u32,
                &sq_a,
                &sq_b,
                today,
            )?;
            records.push(rec);
        }
        Ok(records)
    }

    /// Build live `ServerMsg::GuildWarStatus` across all 5 PVP maps (`M06`–`M10`).
    pub fn build_status_msg(
        &self,
        db: &Database,
        world: &WorldManager,
    ) -> Result<ServerMsg, DbError> {
        let (war_epoch, stage, scores_snapshot) = {
            let st = self.inner.lock().unwrap();
            (st.war_epoch, st.stage, st.map_scores.clone())
        };

        let guild_names: HashMap<u64, String> = db.with_conn(|conn| {
            let mut stmt = conn.prepare("SELECT guild_id, name FROM guilds")?;
            let rows = stmt
                .query_map([], |r| {
                    Ok((r.get::<_, i64>(0)? as u64, r.get::<_, String>(1)?))
                })?
                .collect::<Result<HashMap<_, _>, _>>()?;
            Ok(rows)
        })?;

        let mut maps = Vec::new();
        for m in world.list_maps().into_iter().filter(|m| m.is_pvp) {
            let mut standings: Vec<(u64, String, u32)> = scores_snapshot
                .iter()
                .filter(|((mid, _), _)| mid == &m.map_id)
                .map(|((_, gid), &pts)| {
                    (
                        *gid,
                        guild_names
                            .get(gid)
                            .cloned()
                            .unwrap_or_else(|| format!("帮派#{gid}")),
                        pts,
                    )
                })
                .collect();
            standings.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
            maps.push(GuildWarMapStanding {
                map_id: m.map_id,
                current_owner_guild_id: m.owner_guild_id,
                standings,
            });
        }

        Ok(ServerMsg::GuildWarStatus {
            war_epoch,
            stage,
            maps,
        })
    }

    pub fn member_merits(&self) -> Vec<WarMemberMerit> {
        let st = self.inner.lock().unwrap();
        let mut out: Vec<WarMemberMerit> = st.merits.values().cloned().collect();
        out.sort_by(|a, b| {
            b.merit_score
                .cmp(&a.merit_score)
                .then_with(|| a.char_id.cmp(&b.char_id))
        });
        out
    }

    pub fn completed_matches(&self) -> Vec<WarMatchRecord> {
        self.inner.lock().unwrap().matches.clone()
    }
}
