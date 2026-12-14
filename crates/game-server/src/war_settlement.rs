//! Atomic & Idempotent Post-Guild-War Triple-Linkage Settlement Engine:
//! 1. PVP Territory Ownership Handoff (`M06`–`M10` DB + live `WorldManager` -> instant One-Way PVP Privilege!)
//! 2. Global Potential Equipment Destruction vs S-Grade 「太虚定灵玉」 Renewal (zero evasion across
//!    `equipped/bag/warehouse/market_listing`, personalized `ServerMsg::WarSettlement` + `CharSnapshot` push)
//! 3. Winning Guild Internal Loot Auction (A/S Artifacts, Lv5-6 Gems, A/S Gear, 50% S-Grade 太虚定灵玉)
//!    with 8% war auction tax sink & merit-weighted silver dividends to participating guild members!

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use game_core::DeterministicRng;
use game_data::{EquipSlot, GameData, GemKind, Grade};
use crate::db::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use shared_proto::{
    EquipBurnSettlementItem, GameErrorCode, PetBurnSettlementItem, PotentialSettlementItem,
    ServerMsg, WarSettlementReport,
};

use crate::auth::AuthCharService;
use crate::daily::{grant_artifact_in_tx, grant_gems_in_tx, grant_silver_in_tx};
use crate::db::{now_unix_ms, Database, DbError};
use crate::guild::GuildManager;
use crate::guild_war::{GuildWarManager, MapWarWinner, WarMemberMerit};
use crate::net::session::SessionManager;
use crate::world::WorldManager;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AuctionLotAsset {
    Artifact {
        artifact_id: String,
        grade: Grade,
    },
    Gem {
        gem_kind: GemKind,
        level: u8,
        count: u32,
    },
    EquipmentBlank {
        slot: EquipSlot,
        grade: Grade,
    },
    SpiritAnchorJade {
        count: u32,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WarAuctionLot {
    pub lot_id: u64,
    pub war_epoch: u32,
    pub guild_id: u64,
    pub map_id: String,
    pub title: String,
    pub asset: AuctionLotAsset,
    pub min_bid: u64,
    pub current_bid: u64,
    pub highest_bidder_char_id: Option<u64>,
    pub settled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WarAuctionSettlement {
    pub war_epoch: u32,
    pub guild_id: u64,
    pub lots_sold: usize,
    pub gross_silver: u64,
    pub tax_burned: u64,
    pub dividend_pool: u64,
    pub payouts: Vec<(u64, u64)>, // (char_id, silver_dividend)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AtomicWarSettlementOutcome {
    pub war_epoch: u32,
    pub already_settled: bool,
    pub map_winners: Vec<(String, u64, String)>,
    pub destroyed_count: u32,
    pub extended_count: u32,
    pub destroyed_pets_count: u32,
    pub withered_burn_count: u32,
    pub renewed_burn_count: u32,
    pub affected_items: Vec<PotentialSettlementItem>,
    pub affected_pets: Vec<PetBurnSettlementItem>,
    pub affected_burn_items: Vec<EquipBurnSettlementItem>,
    pub spawned_auction_lots: Vec<WarAuctionLot>,
}

/// Thread-safe winning-guild auction manager with escrowed bidding & 8% tax merit dividend payout.
pub struct WarAuctionManager {
    next_lot_id: AtomicU64,
    lots: Mutex<HashMap<u64, WarAuctionLot>>,
    settled_pools: Mutex<HashSet<(u32, u64)>>,
}

impl Default for WarAuctionManager {
    fn default() -> Self {
        Self::new()
    }
}

impl WarAuctionManager {
    pub fn new() -> Self {
        Self {
            next_lot_id: AtomicU64::new(1),
            lots: Mutex::new(HashMap::new()),
            settled_pools: Mutex::new(HashSet::new()),
        }
    }

    pub fn list_guild_lots(&self, war_epoch: u32, guild_id: u64) -> Vec<WarAuctionLot> {
        let guard = self.lots.lock().unwrap();
        let mut out: Vec<WarAuctionLot> = guard
            .values()
            .filter(|l| l.war_epoch == war_epoch && l.guild_id == guild_id)
            .cloned()
            .collect();
        out.sort_by_key(|l| l.lot_id);
        out
    }

    /// Generate victory auction lots for a guild winning `map_id` in `war_epoch`.
    pub fn spawn_victory_pool(
        &self,
        data: &GameData,
        war_epoch: u32,
        guild_id: u64,
        map_id: &str,
        seed: u64,
    ) -> Vec<WarAuctionLot> {
        let mut rng = DeterministicRng::new(
            seed ^ (war_epoch as u64).wrapping_mul(0x9E37_79B9) ^ guild_id.wrapping_mul(131),
        );
        let mut created = Vec::new();

        // 1. Major Tactic Artifact (A/S)
        let arts = [
            "art_taiqing_vase",
            "art_liangyi_mirror",
            "art_xuanhuang_bell",
            "art_suohun_bell",
        ];
        let aid = arts[(rng.next_u64() as usize) % arts.len()];
        let spec = data.artifact(aid).unwrap();
        let rolled = if rng.next_u64() % 100 < 20 {
            Grade::Jia
        } else {
            Grade::Yi
        };
        let art_grade = rolled.max(spec.min_grade).min(spec.max_grade);
        created.push(self.new_lot(
            war_epoch,
            guild_id,
            map_id,
            format!("{}法器「{}」", art_grade.zh_title(), spec.name),
            AuctionLotAsset::Artifact {
                artifact_id: aid.to_string(),
                grade: art_grade,
            },
            30_000,
        ));

        // 2. High-tier Lv5/Lv6 Regional Gem
        let gk = match map_id {
            "M06" => GemKind::Chiyang,
            "M07" => GemKind::Xuanling,
            "M08" => GemKind::Liufeng,
            "M09" => GemKind::Chiyang,
            _ => GemKind::Liufeng,
        };
        let lvl = if rng.next_u64() % 100 < 35 { 6 } else { 5 };
        created.push(self.new_lot(
            war_epoch,
            guild_id,
            map_id,
            format!("{lvl}级高阶宝石"),
            AuctionLotAsset::Gem {
                gem_kind: gk,
                level: lvl,
                count: 1,
            },
            15_000,
        ));

        // 3. Grade A/S Equipment Blank
        let eq_grade = if rng.next_u64() % 100 < 20 {
            Grade::Jia
        } else {
            Grade::Yi
        };
        let slots = EquipSlot::all();
        let slot = slots[(rng.next_u64() as usize) % slots.len()];
        created.push(self.new_lot(
            war_epoch,
            guild_id,
            map_id,
            format!("{}极品装备胚子({:?})", eq_grade.zh_title(), slot),
            AuctionLotAsset::EquipmentBlank {
                slot,
                grade: eq_grade,
            },
            25_000,
        ));

        // 4. Ultra-rare S-grade 「太虚定灵玉」 spawn roll (exact economy_model.toml 50% chance!)
        let chance_bps =
            (data.economy.spirit_anchor_jade_budget.war_auction_spawn_chance_pct * 100.0).round()
                as u64;
        if (rng.next_u64() % 10_000) < chance_bps {
            created.push(self.new_lot(
                war_epoch,
                guild_id,
                map_id,
                "【甲品至宝】太虚定灵玉".into(),
                AuctionLotAsset::SpiritAnchorJade { count: 1 },
                50_000,
            ));
        }

        let mut guard = self.lots.lock().unwrap();
        for l in &created {
            guard.insert(l.lot_id, l.clone());
        }
        created
    }

    fn new_lot(
        &self,
        war_epoch: u32,
        guild_id: u64,
        map_id: &str,
        title: String,
        asset: AuctionLotAsset,
        min_bid: u64,
    ) -> WarAuctionLot {
        WarAuctionLot {
            lot_id: self.next_lot_id.fetch_add(1, Ordering::Relaxed),
            war_epoch,
            guild_id,
            map_id: map_id.to_string(),
            title,
            asset,
            min_bid,
            current_bid: 0,
            highest_bidder_char_id: None,
            settled: false,
        }
    }

    /// Place an escrowed bid on a winning-guild internal auction lot (automatically refunds previous
    /// highest bidder inside SQLite `BEGIN IMMEDIATE`!).
    pub fn place_bid(
        &self,
        db: &Database,
        bidder_char_id: u64,
        lot_id: u64,
        bid_silver: u64,
    ) -> Result<WarAuctionLot, DbError> {
        let (guild_id, min_required, prev_bidder, prev_bid) = {
            let guard = self.lots.lock().unwrap();
            let Some(lot) = guard.get(&lot_id) else {
                return Err(DbError::rejected(
                    GameErrorCode::ListingNotFound,
                    "帮战拍卖品不存在",
                ));
            };
            if lot.settled {
                return Err(DbError::rejected(
                    GameErrorCode::ListingAlreadySold,
                    "该拍卖品已结算",
                ));
            }
            let min_req = if lot.current_bid == 0 {
                lot.min_bid
            } else {
                lot.current_bid + 1_000
            };
            (
                lot.guild_id,
                min_req,
                lot.highest_bidder_char_id,
                lot.current_bid,
            )
        };

        // Must be a member of the winning guild!
        let (bidder_gid, _) = GuildManager::get_member_guild_and_rank(db, bidder_char_id)?;
        if bidder_gid != guild_id {
            return Err(DbError::rejected(
                GameErrorCode::GuildPermissionDenied,
                "仅胜利帮派成员可参与内部拍卖竞价",
            ));
        }
        if bid_silver < min_required {
            return Err(DbError::rejected(
                GameErrorCode::BadRequest,
                format!("竞拍出价须 >= {min_required} 银两"),
            ));
        }

        // Atomic escrow debit + refund previous bidder
        db.with_immediate_tx(|tx| {
            let debited = tx.execute(
                "UPDATE characters SET silver = silver - ?1, version = version + 1
                 WHERE char_id = ?2 AND silver >= ?1",
                params![bid_silver as i64, bidder_char_id as i64],
            )?;
            if debited != 1 {
                return Err(DbError::rejected(
                    GameErrorCode::InsufficientCurrency,
                    "银两不足，无法出价",
                ));
            }
            if let Some(prev_cid) = prev_bidder {
                if prev_bid > 0 {
                    tx.execute(
                        "UPDATE characters SET silver = silver + ?1, version = version + 1 WHERE char_id = ?2",
                        params![prev_bid as i64, prev_cid as i64],
                    )?;
                }
            }
            Ok(())
        })?;

        let mut guard = self.lots.lock().unwrap();
        let lot = guard.get_mut(&lot_id).unwrap();
        lot.current_bid = bid_silver;
        lot.highest_bidder_char_id = Some(bidder_char_id);
        Ok(lot.clone())
    }

    /// Close and settle a winning guild's auction pool: delivers won items to highest bidders,
    /// burns exact 8% `war_auction_tax_pct`, and distributes the remaining 92% as merit-weighted
    /// silver dividends to participating guild members!
    pub fn settle_guild_auction(
        &self,
        db: &Database,
        data: &GameData,
        war_epoch: u32,
        guild_id: u64,
        guild_merits: &[WarMemberMerit],
        seed: u64,
    ) -> Result<WarAuctionSettlement, DbError> {
        {
            let mut settled = self.settled_pools.lock().unwrap();
            if !settled.insert((war_epoch, guild_id)) {
                return Ok(WarAuctionSettlement {
                    war_epoch,
                    guild_id,
                    lots_sold: 0,
                    gross_silver: 0,
                    tax_burned: 0,
                    dividend_pool: 0,
                    payouts: vec![],
                });
            }
        }

        let lots_to_settle: Vec<WarAuctionLot> = {
            let mut guard = self.lots.lock().unwrap();
            let mut out = Vec::new();
            for lot in guard.values_mut() {
                if lot.war_epoch == war_epoch && lot.guild_id == guild_id && !lot.settled {
                    lot.settled = true;
                    out.push(lot.clone());
                }
            }
            out.sort_by_key(|l| l.lot_id);
            out
        };

        let tax_pct = data.economy.war_auction_tax_pct as u64;
        let member_ids = GuildManager::list_member_ids(db, guild_id)?;
        let _rng = DeterministicRng::new(seed ^ (war_epoch as u64 * 997) ^ guild_id);

        db.with_immediate_tx(|tx| {
            let mut lots_sold = 0usize;
            let mut gross_silver = 0u64;

            for lot in &lots_to_settle {
                let Some(winner_cid) = lot.highest_bidder_char_id else {
                    continue;
                };
                lots_sold += 1;
                gross_silver += lot.current_bid;

                match &lot.asset {
                    AuctionLotAsset::Artifact { artifact_id, grade } => {
                        grant_artifact_in_tx(tx, data, winner_cid, artifact_id, *grade, 6)?;
                    }
                    AuctionLotAsset::Gem {
                        gem_kind,
                        level,
                        count,
                    } => {
                        grant_gems_in_tx(tx, data, winner_cid, *gem_kind, *level, *count)?;
                    }
                    AuctionLotAsset::EquipmentBlank { .. } => {
                        // Craft -> Identify ONLY: award rare regional forging materials + 九转续燃灵药!
                        crate::db::tx_grant_crafting_materials_in_tx(
                            tx,
                            winner_cid as i64,
                            &[
                                ("mat_taixu_prime_essence".into(), 3),
                                ("mat_jianzhong_star_steel".into(), 3),
                            ],
                        )?;
                        crate::db::tx_grant_burn_renewal_elixirs_in_tx(tx, winner_cid as i64, 1)?;
                    }
                    AuctionLotAsset::SpiritAnchorJade { count } => {
                        tx.execute(
                            "UPDATE characters SET spirit_anchor_jades = spirit_anchor_jades + ?1, version = version + 1
                             WHERE char_id = ?2",
                            params![*count as i64, winner_cid as i64],
                        )?;
                    }
                }
            }

            let tax_burned = (gross_silver * tax_pct) / 100;
            let dividend_pool = gross_silver - tax_burned;
            let mut payouts = Vec::new();

            if dividend_pool > 0 && !member_ids.is_empty() {
                // Build merit weights (if guild_merits has positive weights, distribute proportionally; else equal split!)
                let merit_map: HashMap<u64, u64> = guild_merits
                    .iter()
                    .filter(|m| m.guild_id == guild_id && m.merit_score > 0)
                    .map(|m| (m.char_id, m.merit_score as u64))
                    .collect();
                let total_weight: u64 = if !merit_map.is_empty() {
                    merit_map.values().sum()
                } else {
                    member_ids.len() as u64
                };

                let recipients: Vec<(u64, u64)> = if !merit_map.is_empty() {
                    let mut v: Vec<(u64, u64)> = merit_map.into_iter().collect();
                    v.sort_by_key(|(cid, _)| *cid);
                    v
                } else {
                    member_ids.iter().map(|&cid| (cid, 1u64)).collect()
                };

                let mut distributed = 0u64;
                for (idx, (cid, w)) in recipients.iter().enumerate() {
                    let share = if idx + 1 == recipients.len() {
                        dividend_pool.saturating_sub(distributed)
                    } else {
                        (dividend_pool * w) / total_weight.max(1)
                    };
                    if share > 0 {
                        grant_silver_in_tx(tx, *cid, share as i64)?;
                        distributed += share;
                        payouts.push((*cid, share));
                    }
                }
            }

            tx.execute(
                "INSERT INTO audit_logs (action_type, actor_char_id, entity_id, detail_json, created_at)
                 VALUES ('war_auction_settled', NULL, ?1, ?2, ?3)",
                params![
                    guild_id as i64,
                    format!(
                        r#"{{"war_epoch":{},"lots_sold":{},"gross":{},"tax":{},"dividend":{}}}"#,
                        war_epoch, lots_sold, gross_silver, tax_burned, dividend_pool
                    ),
                    now_unix_ms()
                ],
            )?;

            Ok(WarAuctionSettlement {
                war_epoch,
                guild_id,
                lots_sold,
                gross_silver,
                tax_burned,
                dividend_pool,
                payouts,
            })
        })
    }
}

/// Execute the **TRIPLE ATOMIC & IDEMPOTENT** Guild War Settlement for `war_epoch`:
/// 1. Territory Ownership Handoff (`map_territories` + live `WorldManager` -> instant One-Way PVP Privilege)
/// 2. Global Potential Equipment Destruction vs S-Grade 「太虚定灵玉」 Renewal (zero evasion across all locations)
/// 3. Winning Guild Internal Loot Auction Pool Generation + Personalized `ServerMsg::WarSettlement` Broadcast!
///
/// Crash-safe & 100% idempotent: calling again for an already-settled `war_epoch` is a clean no-op!
#[allow(clippy::too_many_arguments)]
pub fn settle_war_epoch_atomic(
    db: &Database,
    data: &GameData,
    world: &WorldManager,
    guilds: &GuildManager,
    guild_war: &GuildWarManager,
    auctions: &WarAuctionManager,
    sessions: &SessionManager,
    war_epoch: u32,
    winners: &[MapWarWinner],
    today: i64,
    seed: u64,
) -> Result<AtomicWarSettlementOutcome, DbError> {
    let map_winners_tuples: Vec<(String, u64, String)> = winners
        .iter()
        .map(|w| (w.map_id.clone(), w.winner_guild_id, w.winner_guild_name.clone()))
        .collect();
    let epoch_merits = guild_war.member_merits();

    // 1 + 2. SINGLE ACID `BEGIN IMMEDIATE` TRANSACTION: Idempotency + Territory + Potential Gear + Burned Pets + Burned Gear!
    let (
        already_settled,
        destroyed_count,
        extended_count,
        affected_items,
        destroyed_pets_count,
        affected_pets,
        withered_burn_count,
        renewed_burn_count,
        affected_burn_items,
    ) =
        db.with_immediate_tx(|tx| {
            let existing_stage: Option<String> = tx
                .query_row(
                    "SELECT stage FROM war_epochs WHERE war_epoch = ?1",
                    [war_epoch as i64],
                    |r| r.get(0),
                )
                .optional()?;
            if existing_stage.as_deref() == Some("settled") {
                return Ok((
                    true,
                    0u32,
                    0u32,
                    Vec::new(),
                    0u32,
                    Vec::new(),
                    0u32,
                    0u32,
                    Vec::new(),
                ));
            }

            let now = now_unix_ms();

            // A. Switch territory ownership in `map_territories`
            for w in winners {
                tx.execute(
                    "INSERT INTO map_territories (map_id, owner_guild_id, won_epoch, updated_at)
                     VALUES (?1, ?2, ?3, ?4)
                     ON CONFLICT(map_id) DO UPDATE SET
                        owner_guild_id = excluded.owner_guild_id,
                        won_epoch = excluded.won_epoch,
                        updated_at = excluded.updated_at",
                    params![w.map_id, w.winner_guild_id as i64, war_epoch as i64, now],
                )?;
            }

            // B. Global scan of ALL active potential equipment across equipped/bag/warehouse/market_listing!
            let mut stmt = tx.prepare(
                "SELECT item_id, owner_char_id, name, extension_charges, location, version
                 FROM items_equipment
                 WHERE potential_active = 1
                   AND location != 'destroyed'
                   AND COALESCE(activated_war_epoch, 0) <= ?1
                 ORDER BY item_id ASC",
            )?;
            let candidates: Vec<(i64, i64, String, i64, String, i64)> = stmt
                .query_map([war_epoch as i64], |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            drop(stmt);

            let mut destroyed = 0u32;
            let mut extended = 0u32;
            let mut items = Vec::with_capacity(candidates.len());

            for (item_id, owner_cid, eq_name, ext, location, ver) in candidates {
                if ext > 0 {
                    let rem = (ext - 1) as u32;
                    tx.execute(
                        "UPDATE items_equipment
                         SET extension_charges = extension_charges - 1, version = version + 1, updated_at = ?1
                         WHERE item_id = ?2 AND version = ?3",
                        params![now, item_id, ver],
                    )?;
                    tx.execute(
                        "INSERT INTO audit_logs (action_type, actor_char_id, entity_id, detail_json, created_at)
                         VALUES ('war_potential_extended', ?1, ?2, ?3, ?4)",
                        params![
                            owner_cid,
                            item_id,
                            format!(r#"{{"war_epoch":{},"remaining_extensions":{}}}"#, war_epoch, rem),
                            now
                        ],
                    )?;
                    extended += 1;
                    items.push(PotentialSettlementItem {
                        item_id: item_id as u64,
                        owner_char_id: owner_cid as u64,
                        equip_name: eq_name,
                        destroyed: false,
                        remaining_extensions: rem,
                    });
                } else {
                    tx.execute(
                        "UPDATE items_equipment
                         SET location = 'destroyed', destroyed_epoch = ?1, enlightenment_json = NULL,
                             version = version + 1, updated_at = ?2
                         WHERE item_id = ?3 AND version = ?4",
                        params![war_epoch as i64, now, item_id, ver],
                    )?;
                    if location == "market_listing" {
                        tx.execute(
                            "UPDATE market_listings
                             SET status = 'destroyed', version = version + 1, settled_at = ?1
                             WHERE item_type = 'equipment' AND item_ref_id = ?2 AND status = 'active'",
                            params![now, item_id],
                        )?;
                    }
                    tx.execute(
                        "INSERT INTO audit_logs (action_type, actor_char_id, entity_id, detail_json, created_at)
                         VALUES ('war_potential_destroyed', ?1, ?2, ?3, ?4)",
                        params![
                            owner_cid,
                            item_id,
                            format!(r#"{{"war_epoch":{},"location":"{}"}}"#, war_epoch, location),
                            now
                        ],
                    )?;
                    destroyed += 1;
                    items.push(PotentialSettlementItem {
                        item_id: item_id as u64,
                        owner_char_id: owner_cid as u64,
                        equip_name: eq_name,
                        destroyed: true,
                        remaining_extensions: 0,
                    });
                }
            }

            // B2. Global scan & atomic destruction of ALL burned pets (`burn_war_epoch <= war_epoch`)!
            let (destroyed_pets, pet_items) =
                crate::pet_service::settle_war_epoch_burned_pets_in_tx(tx, war_epoch, now)?;

            // B3. Global scan & atomic withering/renewal of ALL +10% burning equipment (`burn_war_epoch <= war_epoch`)!
            let (withered_burn, renewed_burn, burn_items) =
                crate::equip_forge::settle_war_epoch_burned_equipment_in_tx(tx, war_epoch, now)?;

            // C. Record territory honors & roll over XianLife 4-track seasonal scores (60% retain).
            crate::territory_honor::TerritoryHonorService::record_epoch_honors_in_tx(tx, war_epoch, winners, &epoch_merits)?;
            crate::life_adapter::leaderboard::rollover_all_professions_in_tx(tx, data, war_epoch, now)?;

            // D. Seal war_epochs as 'settled' atomically!
            tx.execute(
                "INSERT INTO war_epochs (war_epoch, stage, started_at, settled_at)
                 VALUES (?1, 'settled', ?2, ?2)
                 ON CONFLICT(war_epoch) DO UPDATE SET stage = 'settled', settled_at = excluded.settled_at",
                params![war_epoch as i64, now],
            )?;

            Ok((
                false,
                destroyed,
                extended,
                items,
                destroyed_pets,
                pet_items,
                withered_burn,
                renewed_burn,
                burn_items,
            ))
        })?;

    if already_settled {
        return Ok(AtomicWarSettlementOutcome {
            war_epoch,
            already_settled: true,
            map_winners: map_winners_tuples,
            destroyed_count: 0,
            extended_count: 0,
            destroyed_pets_count: 0,
            withered_burn_count: 0,
            renewed_burn_count: 0,
            affected_items: vec![],
            affected_pets: vec![],
            affected_burn_items: vec![],
            spawned_auction_lots: vec![],
        });
    }

    // 3. Immediately refresh live `WorldManager` territory ownership -> One-Way PVP Privilege activates NOW!
    for w in winners {
        let _ = world.set_map_owner(
            None,
            &w.map_id,
            Some(w.winner_guild_id),
            Some(w.winner_guild_name.clone()),
            war_epoch,
        );
    }

    // Release guild war membership lock & return stage to Idle
    guild_war.finish_epoch_to_idle(guilds);

    // 4. Spawn winning guild internal auction pools
    let mut spawned_auction_lots = Vec::new();
    for (idx, w) in winners.iter().enumerate() {
        let lots = auctions.spawn_victory_pool(
            data,
            war_epoch,
            w.winner_guild_id,
            &w.map_id,
            seed.wrapping_add(idx as u64 * 7919),
        );
        spawned_auction_lots.extend(lots);
    }

    // 5. Push personalized 《帮战装备与燃魂灵兽战报》 (`ServerMsg::WarSettlement`) + refreshed `CharSnapshot`
    let mut by_owner: HashMap<u64, Vec<PotentialSettlementItem>> = HashMap::new();
    for it in &affected_items {
        by_owner.entry(it.owner_char_id).or_default().push(it.clone());
    }
    let mut pets_by_owner: HashMap<u64, Vec<PetBurnSettlementItem>> = HashMap::new();
    for pt in &affected_pets {
        pets_by_owner.entry(pt.owner_char_id).or_default().push(pt.clone());
    }
    let mut burn_by_owner: HashMap<u64, Vec<EquipBurnSettlementItem>> = HashMap::new();
    for bi in &affected_burn_items {
        burn_by_owner.entry(bi.owner_char_id).or_default().push(bi.clone());
    }
    let mut notify_cids: HashSet<u64> = by_owner.keys().copied().collect();
    notify_cids.extend(pets_by_owner.keys().copied());
    notify_cids.extend(burn_by_owner.keys().copied());
    for w in winners {
        if let Ok(mids) = GuildManager::list_member_ids(db, w.winner_guild_id) {
            notify_cids.extend(mids);
        }
    }

    for cid in notify_cids {
        let personal_items = by_owner.remove(&cid).unwrap_or_default();
        let personal_pets = pets_by_owner.remove(&cid).unwrap_or_default();
        let personal_burn_items = burn_by_owner.remove(&cid).unwrap_or_default();
        // Refresh potential aura & 6-slot equipped appearances (withered burn / destroyed gear) in AOI!
        if let Ok(snap) = AuthCharService::build_char_snapshot_at_day(db, data, cid, today) {
            let has_pot = snap.equipment.iter().any(|e| e.equipped && e.potential_active);
            let apps = shared_proto::extract_equipped_appearances(&snap.equipment);
            world.update_entity_appearance(cid, apps, Some(has_pot));

            let report = WarSettlementReport {
                war_epoch,
                map_winners: map_winners_tuples.clone(),
                destroyed_count,
                extended_count,
                personal_items,
                destroyed_pets_count,
                personal_pets,
                withered_burn_count,
                renewed_burn_count,
                personal_burn_items,
            };
            if sessions.send_to_char(cid, ServerMsg::WarSettlement(report)) {
                let _ = sessions.send_to_char(cid, ServerMsg::CharSnapshot(Box::new(snap)));
            }
        }
    }

    Ok(AtomicWarSettlementOutcome {
        war_epoch,
        already_settled: false,
        map_winners: map_winners_tuples,
        destroyed_count,
        extended_count,
        destroyed_pets_count,
        withered_burn_count,
        renewed_burn_count,
        affected_items,
        affected_pets,
        affected_burn_items,
        spawned_auction_lots,
    })
}
