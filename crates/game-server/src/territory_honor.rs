//! Map Conqueror Daily Yield Bonus (+15% on owned PVP maps, 0% on safe maps),
//! 天京仙城 (`M01`) 5 Territory Overlord Statues (`M06`–`M10`), and Historical Guild War
//! Hall of Fame & Per-Epoch MVP Merit Leaderboard (`GET /honors`).

use std::collections::HashMap;

use game_data::{ClassId, GameData};
use crate::db::{params, OptionalExtension, TursoTx as Transaction};
use serde::{Deserialize, Serialize};

use crate::auth::parse_class_id;
use crate::db::{now_unix_ms, Database, DbError};
use crate::guild_war::{MapWarWinner, WarMemberMerit};
use crate::world::WorldManager;

/// One of the 5 Overlord Statues standing in 天京仙城 (`M01`) honoring the current conqueror
/// of each PVP map (`M06`–`M10`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MainCityStatueView {
    pub statue_index: u8, // 0..5 -> M06..M10
    pub map_id: String,
    pub map_name: String,
    pub city_pos_x: u16,
    pub city_pos_y: u16,
    pub statue_asset_id: String,
    pub owner_guild_id: Option<u64>,
    pub owner_guild_name: Option<String>,
    pub leader_char_id: Option<u64>,
    pub leader_name: Option<String>,
    pub leader_class_id: Option<ClassId>,
    pub leader_hero_asset_id: Option<String>,
    pub won_epoch: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuildHonorRanking {
    pub guild_id: u64,
    pub guild_name: String,
    pub current_owned_maps: Vec<String>,
    pub cumulative_territory_epochs: u32,
    pub total_war_points: u64,
    pub total_war_wins: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EpochMvpRecord {
    pub war_epoch: u32,
    pub char_id: u64,
    pub char_name: String,
    pub class_id: ClassId,
    pub guild_id: u64,
    pub guild_name: String,
    pub merit_score: u32,
    pub kills: u32,
    pub damage_dealt: u64,
    pub healing_done: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HonorBoardSnapshot {
    pub main_city_statues: Vec<MainCityStatueView>,
    pub guild_rankings: Vec<GuildHonorRanking>,
    pub epoch_mvps: Vec<EpochMvpRecord>,
}

pub struct TerritoryHonorService;

impl TerritoryHonorService {
    /// Compute the authoritative daily bonus percentage (`0` or `15`) for `char_guild_id` on `map_id`:
    /// - Safe maps (`M01`–`M05`): ALWAYS `0%` (strict safe-zone fairness!)
    /// - PVP maps (`M06`–`M10`): `+15%` (`guild_owner_daily_bonus_pct`) strictly when `char_guild_id`
    ///   matches the live conquering guild of `map_id`; `0%` immediately once territory changes hands!
    pub fn owner_daily_bonus_pct(
        data: &GameData,
        world: &WorldManager,
        char_guild_id: Option<u64>,
        map_id: &str,
    ) -> u8 {
        let Some(meta) = world.get_map_metadata(map_id) else {
            return 0;
        };
        if !meta.is_pvp || !meta.conquerable {
            return 0;
        }
        match (meta.owner_guild_id, char_guild_id) {
            (Some(owner), Some(cgid)) if owner == cgid => data.economy.guild_owner_daily_bonus_pct,
            _ => 0,
        }
    }

    /// Apply territory owner bonus % cleanly to daily silver yield.
    pub fn apply_silver_bonus(base_silver: u64, bonus_pct: u8) -> u64 {
        base_silver.saturating_mul(100 + bonus_pct as u64) / 100
    }

    /// Apply territory owner bonus % cleanly to daily material/gem stack count (guarantees +1 bonus
    /// when `bonus_pct >= 15` and `base_count >= 4`, without breaking ultra-rare drop caps!).
    pub fn apply_material_bonus(base_count: u32, bonus_pct: u8) -> u32 {
        if bonus_pct == 0 || base_count == 0 {
            return base_count;
        }
        let boosted = ((base_count as f64) * (1.0 + bonus_pct as f64 / 100.0)).round() as u32;
        boosted.max(base_count)
    }

    /// Persist historical territory-epoch credits & per-epoch MVP record atomically inside the
    /// Guild War settlement transaction (`war_settlement.rs`).
    pub fn record_epoch_honors_in_tx(
        tx: &Transaction<'_>,
        war_epoch: u32,
        winners: &[MapWarWinner],
        merits: &[WarMemberMerit],
    ) -> Result<(), DbError> {
        let now = now_unix_ms();
        for w in winners {
            tx.execute(
                "INSERT INTO audit_logs (action_type, actor_char_id, entity_id, detail_json, created_at)
                 VALUES ('war_epoch_territory_won', NULL, ?1, ?2, ?3)",
                params![
                    w.winner_guild_id as i64,
                    format!(
                        r#"{{"war_epoch":{},"map_id":"{}","points":{}}}"#,
                        war_epoch, w.map_id, w.points
                    ),
                    now
                ],
            )?;
        }

        // Persist top MVP of this war epoch (highest merit_score)
        if let Some(mvp) = merits
            .iter()
            .max_by(|a, b| a.merit_score.cmp(&b.merit_score).then_with(|| b.char_id.cmp(&a.char_id)))
        {
            if mvp.merit_score > 0 {
                tx.execute(
                    "INSERT INTO audit_logs (action_type, actor_char_id, entity_id, detail_json, created_at)
                     VALUES ('war_epoch_mvp', ?1, ?2, ?3, ?4)",
                    params![
                        mvp.char_id as i64,
                        mvp.guild_id as i64,
                        format!(
                            r#"{{"war_epoch":{},"merit_score":{},"kills":{},"damage":{},"healing":{}}}"#,
                            war_epoch, mvp.merit_score, mvp.kills, mvp.damage_dealt, mvp.healing_done
                        ),
                        now
                    ],
                )?;
            }
        }
        Ok(())
    }

    /// Query the live 5 Overlord Statues in 天京仙城 (`M01`), historical Guild Honor Leaderboard,
    /// and per-epoch MVP Board!
    pub fn collect_honor_board(
        db: &Database,
        data: &GameData,
        world: &WorldManager,
    ) -> Result<HonorBoardSnapshot, DbError> {
        let pvp_maps: Vec<_> = world
            .list_maps()
            .into_iter()
            .filter(|m| m.is_pvp)
            .collect();

        db.with_conn(|conn| {
            // 1. Build the 5 Main City Statues (pedestals lined along 天京仙城 central plaza)
            let mut statues = Vec::with_capacity(pvp_maps.len());
            for (idx, m) in pvp_maps.iter().enumerate() {
                let terr_row: Option<(Option<i64>, i64)> = conn
                    .query_row(
                        "SELECT owner_guild_id, won_epoch FROM map_territories WHERE map_id = ?1",
                        [&m.map_id],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional()?;
                let (owner_gid_opt, won_epoch) = match terr_row {
                    Some((Some(gid), ep)) => (Some(gid as u64), ep as u32),
                    _ => (m.owner_guild_id, 0),
                };

                let (owner_gname, leader_cid, leader_name, leader_cls, leader_asset) =
                    if let Some(gid) = owner_gid_opt {
                        let g_row: Option<(String, i64)> = conn
                            .query_row(
                                "SELECT name, leader_char_id FROM guilds WHERE guild_id = ?1",
                                [gid as i64],
                                |r| Ok((r.get(0)?, r.get(1)?)),
                            )
                            .optional()?;
                        if let Some((gname, lcid)) = g_row {
                            let c_row: Option<(String, String)> = conn
                                .query_row(
                                    "SELECT name, class_id FROM characters WHERE char_id = ?1",
                                    [lcid],
                                    |r| Ok((r.get(0)?, r.get(1)?)),
                                )
                                .optional()?;
                            let (lname, lcls, lasset) = match c_row {
                                Some((n, cls_s)) => {
                                    let cid = parse_class_id(&cls_s).ok();
                                    let asset = cid
                                        .and_then(|c| data.class(c))
                                        .map(|spec| spec.hero_asset_id.clone());
                                    (Some(n), cid, asset)
                                }
                                None => (None, None, None),
                            };
                            (Some(gname), Some(lcid as u64), lname, lcls, lasset)
                        } else {
                            (m.owner_guild_name.clone(), None, None, None, None)
                        }
                    } else {
                        (None, None, None, None, None)
                    };

                statues.push(MainCityStatueView {
                    statue_index: idx as u8,
                    map_id: m.map_id.clone(),
                    map_name: m.name.clone(),
                    city_pos_x: 36 + (idx as u16) * 12,
                    city_pos_y: 20,
                    statue_asset_id: "scene_guild_statue".into(),
                    owner_guild_id: owner_gid_opt,
                    owner_guild_name: owner_gname,
                    leader_char_id: leader_cid,
                    leader_name,
                    leader_class_id: leader_cls,
                    leader_hero_asset_id: leader_asset,
                    won_epoch,
                });
            }

            // 2. Historical Guild Rankings (cumulative territory-epochs + total war points + live maps)
            let mut epochs_held_by_guild: HashMap<u64, u32> = HashMap::new();
            {
                let mut stmt = conn.prepare(
                    "SELECT entity_id FROM audit_logs WHERE action_type = 'war_epoch_territory_won' AND entity_id IS NOT NULL",
                )?;
                let rows = stmt
                    .query_map([], |r| Ok(r.get::<_, i64>(0)? as u64))?
                    .collect::<Result<Vec<_>, _>>()?;
                for gid in rows {
                    *epochs_held_by_guild.entry(gid).or_insert(0) += 1;
                }
            }

            let mut current_maps_by_guild: HashMap<u64, Vec<String>> = HashMap::new();
            for st in &statues {
                if let Some(gid) = st.owner_guild_id {
                    current_maps_by_guild
                        .entry(gid)
                        .or_default()
                        .push(st.map_id.clone());
                }
            }

            let mut guild_rankings = Vec::new();
            {
                let mut stmt = conn.prepare(
                    "SELECT guild_id, name, war_points FROM guilds ORDER BY war_points DESC, guild_id ASC",
                )?;
                let rows = stmt
                    .query_map([], |r| {
                        Ok((
                            r.get::<_, i64>(0)? as u64,
                            r.get::<_, String>(1)?,
                            r.get::<_, i64>(2)? as u64,
                        ))
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
                for (gid, gname, war_points) in rows {
                    let epochs = epochs_held_by_guild.get(&gid).copied().unwrap_or(0);
                    let wins = (war_points / 100) as u32;
                    guild_rankings.push(GuildHonorRanking {
                        guild_id: gid,
                        guild_name: gname,
                        current_owned_maps: current_maps_by_guild
                            .remove(&gid)
                            .unwrap_or_default(),
                        cumulative_territory_epochs: epochs,
                        total_war_points: war_points,
                        total_war_wins: wins,
                    });
                }
            }
            guild_rankings.sort_by(|a, b| {
                b.cumulative_territory_epochs
                    .cmp(&a.cumulative_territory_epochs)
                    .then_with(|| b.total_war_points.cmp(&a.total_war_points))
                    .then_with(|| a.guild_id.cmp(&b.guild_id))
            });

            // 3. Per-Epoch MVP History Board
            let mut epoch_mvps = Vec::new();
            {
                let mut stmt = conn.prepare(
                    "SELECT a.actor_char_id, a.entity_id, a.detail_json,
                            c.name, c.class_id, COALESCE(g.name, '散修')
                     FROM audit_logs a
                     JOIN characters c ON c.char_id = a.actor_char_id
                     LEFT JOIN guilds g ON g.guild_id = a.entity_id
                     WHERE a.action_type = 'war_epoch_mvp'
                     ORDER BY a.log_id DESC
                     LIMIT 20",
                )?;
                let rows = stmt
                    .query_map([], |r| {
                        Ok((
                            r.get::<_, i64>(0)? as u64,
                            r.get::<_, i64>(1)? as u64,
                            r.get::<_, String>(2)?,
                            r.get::<_, String>(3)?,
                            r.get::<_, String>(4)?,
                            r.get::<_, String>(5)?,
                        ))
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
                for (cid, gid, detail, cname, cls_s, gname) in rows {
                    if let (Ok(v), Ok(class_id)) = (
                        serde_json::from_str::<serde_json::Value>(&detail),
                        parse_class_id(&cls_s),
                    ) {
                        epoch_mvps.push(EpochMvpRecord {
                            war_epoch: v["war_epoch"].as_u64().unwrap_or(0) as u32,
                            char_id: cid,
                            char_name: cname,
                            class_id,
                            guild_id: gid,
                            guild_name: gname,
                            merit_score: v["merit_score"].as_u64().unwrap_or(0) as u32,
                            kills: v["kills"].as_u64().unwrap_or(0) as u32,
                            damage_dealt: v["damage"].as_u64().unwrap_or(0),
                            healing_done: v["healing"].as_u64().unwrap_or(0),
                        });
                    }
                }
            }
            epoch_mvps.sort_by_key(|m| std::cmp::Reverse(m.war_epoch));

            Ok(HonorBoardSnapshot {
                main_city_statues: statues,
                guild_rankings,
                epoch_mvps,
            })
        })
    }
}
