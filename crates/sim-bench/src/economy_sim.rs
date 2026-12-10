//! Multi-Epoch Economy Consumption Monte Carlo Simulator:
//! Simulates 500 active players across 10 guilds over 10 full 7-day epochs
//! (`Daily Accumulation -> A+ Trading -> Guild War Potential Destruction & Taixu Jade Renewal`).

use game_data::GameData;
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EconomySimConfig {
    pub players: usize,
    pub guilds: usize,
    pub epochs: usize,
    pub seed: u64,
}

impl Default for EconomySimConfig {
    fn default() -> Self {
        Self {
            players: 500,
            guilds: 10,
            epochs: 10,
            seed: 2026_49,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EpochEconomySnapshot {
    pub epoch: usize,
    pub avg_lv1_gem_stock_per_player: f64,
    pub potential_active_pieces: usize,
    pub potential_activation_ratio_pct: f64,
    pub gear_destroyed: usize,
    pub gear_extended_by_jade: usize,
    pub destruction_rate_pct: f64,
    pub jade_renewal_rate_pct: f64,
    pub taixu_jade_minted: usize,
    pub taixu_jade_consumed: usize,
    pub taixu_jade_stock_end: usize,
    pub artifact_charges_supplied: u64,
    pub artifact_charges_consumed: u64,
    pub artifact_supply_demand_ratio: f64,
    pub avg_silver_per_player: f64,
    pub silver_tax_sunk: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EconomySimReport {
    pub config: EconomySimConfig,
    pub epochs: Vec<EpochEconomySnapshot>,
    pub overall_destruction_rate_pct: f64,
    pub overall_jade_renewal_rate_pct: f64,
    pub avg_jades_per_guild_per_epoch: f64,
    pub avg_artifact_supply_demand_ratio: f64,
    pub final_epoch_gem_stock_per_player: f64,
    pub healthy_no_runaway_inflation: bool,
}

struct SimPlayer {
    guild_id: usize,
    /// `0` = hardcore war vanguard (30%), `1` = regular active (50%), `2` = casual trader (20%)
    archetype: u8,
    safe_lv6_slots: u8, // 0..=6
    lv1_gem_stock: i64,
    silver: i64,
    /// Equipped potential pieces: each entry is `extension_charges: u32`
    potential_pieces: Vec<u32>,
    taixu_jades: u32,
    artifact_charge_pool: i64,
}

/// Execute the 500-player × 10-epoch consumption-cycle Monte Carlo economy simulation.
pub fn run_economy_sim(data: &GameData, cfg: &EconomySimConfig) -> EconomySimReport {
    let mut rng = ChaCha8Rng::seed_from_u64(cfg.seed);
    let econ = &data.economy;
    let days = econ.war_epoch_days as usize;
    let gem_min = econ.gem_economy.expected_active_weekly_lv1_gems_min as i64;
    let gem_max = econ.gem_economy.expected_active_weekly_lv1_gems_max as i64;
    let lv7_cost = econ.gem_economy.target_lv7_upgrade_extra_lv1_cost as i64;
    let lv8_cost = econ.gem_economy.target_lv8_upgrade_extra_lv1_cost as i64;
    let safe_slot_cost = (econ.gem_economy.target_safe_set_lv1_cost / 6) as i64; // 32 Lv1 gems / slot

    let mut players: Vec<SimPlayer> = (0..cfg.players)
        .map(|i| {
            let roll = i % 10;
            let archetype = if roll < 3 {
                0 // hardcore vanguard
            } else if roll < 8 {
                1 // regular active
            } else {
                2 // casual
            };
            SimPlayer {
                guild_id: i % cfg.guilds.max(1),
                archetype,
                safe_lv6_slots: 0,
                lv1_gem_stock: 0,
                silver: 100_000,
                potential_pieces: Vec::new(),
                taixu_jades: 0,
                artifact_charge_pool: 16,
            }
        })
        .collect();

    let mut snapshots = Vec::with_capacity(cfg.epochs);
    let mut total_destroyed_all = 0usize;
    let mut total_extended_all = 0usize;
    let mut total_potential_all = 0usize;
    let mut total_jades_minted_all = 0usize;
    let mut total_art_sup_all = 0u64;
    let mut total_art_con_all = 0u64;

    // 5 conquerable PVP maps -> 5 winner guilds rotate each epoch
    let mut owned_guilds = [0usize, 1, 2, 3, 4];

    for epoch in 1..=cfg.epochs {
        let mut jade_minted_epoch = 0usize;
        let mut jade_consumed_epoch = 0usize;
        let mut art_sup_epoch = 0u64;
        let mut art_con_epoch = 0u64;
        let mut silver_tax_epoch = 0u64;

        // ==================== Phase 1: 7-Day Daily Accumulation ====================
        for p in &mut players {
            let activity_factor = match p.archetype {
                0 => 1.00,
                1 => 0.80,
                _ => 0.55,
            };
            let is_map_owner = owned_guilds.contains(&p.guild_id);
            let owner_mult = if is_map_owner {
                1.0 + (econ.guild_owner_daily_bonus_pct as f64 / 100.0)
            } else {
                1.0
            };

            // Weekly Lv1-equivalent gems produced from daily capped activities
            let weekly_gems = (rng.random_range(gem_min..=gem_max) as f64 * activity_factor).round() as i64;
            p.lv1_gem_stock += weekly_gems;

            // Weekly silver faucets (bounded by daily caps)
            let daily_silver = (econ.silver_faucets_per_clear.star_mansions * 2
                + econ.silver_faucets_per_clear.five_peaks_purge
                + econ.silver_faucets_per_clear.taixu_labyrinth
                + econ.silver_faucets_per_clear.nine_heavens_tower_per_floor * 8
                + econ.silver_faucets_per_clear.spirit_convoy_pvp * 2
                + econ.silver_faucets_per_clear.dao_sparring) as f64;
            let earned_silver = (daily_silver * days as f64 * activity_factor * owner_mult).round() as i64;
            p.silver += earned_silver;

            // Salvage & craft silver sink + enlightenment sink (keeps silver circulating!)
            let crafts = if p.archetype == 0 { 14 } else if p.archetype == 1 { 10 } else { 6 };
            let craft_spend = crafts * econ.salvage_and_craft.craft_cost_silver as i64;
            p.silver = (p.silver - craft_spend).max(0);
            silver_tax_epoch += (craft_spend / 4) as u64;

            // Weekly artifact recharge supply (Taixu + daily drops)
            let sup = (econ.artifact_charge_budget.weekly_minor_artifact_recharge_supply as f64
                * activity_factor)
                .round() as u64;
            p.artifact_charge_pool = (p.artifact_charge_pool + sup as i64).min(60);
            art_sup_epoch += sup;

            // Ultra-rare S-grade 「太虚定灵玉」 drops from 5-player squad Hexagram Trials (2/day, 1 roll per 5-player clear) & M10 Convoy
            let hex_attempts = if p.archetype == 0 {
                days * 2
            } else if p.archetype == 1 {
                days
            } else {
                2
            };
            let hex_p = (econ.spirit_anchor_jade_budget.hexagram_drop_rate_pct as f64 / 100.0) / 5.0;
            for _ in 0..hex_attempts {
                if rng.random::<f64>() < hex_p {
                    p.taixu_jades += 1;
                    jade_minted_epoch += 1;
                }
            }
            if is_map_owner && rng.random::<f64>() < (econ.spirit_anchor_jade_budget.convoy_m10_drop_rate_pct as f64 / 100.0) * 2.0 {
                p.taixu_jades += 1;
                jade_minted_epoch += 1;
            }
        }

        // ==================== Phase 2: Safe Lv6 Completion, A+ Trade & Pre-War Potential Push ====================
        // Step 2a: Permanent safe Lv6 completion first, then casual/regular players list surplus Lv5+ gems on the A+ Market
        let mut market_gem_pool: i64 = 0;
        for p in &mut players {
            while p.safe_lv6_slots < 6 && p.lv1_gem_stock >= safe_slot_cost {
                p.lv1_gem_stock -= safe_slot_cost;
                p.safe_lv6_slots += 1;
            }
            if p.safe_lv6_slots == 6 {
                let reserve = match p.archetype {
                    0 => 32,
                    1 => 160,
                    _ => 64,
                };
                // Tradable threshold: Lv5 gem = 16 Lv1-equivalent gems (A+ trading redline)
                if p.archetype != 0 && p.lv1_gem_stock >= reserve + 16 {
                    let tradable_batches = (p.lv1_gem_stock - reserve) / 16;
                    let sold_lv1 = tradable_batches * 16;
                    p.lv1_gem_stock -= sold_lv1;
                    market_gem_pool += sold_lv1;
                    let gross = (sold_lv1 as u64) * 2_200;
                    let tax = (gross * econ.market_tax_pct as u64) / 100;
                    p.silver += (gross - tax) as i64;
                    silver_tax_epoch += tax;
                }
            }
        }

        // Step 2b: Hardcore vanguards buy Lv5+ gems from the A+ Market for pre-war Lv8/Lv9 potential push
        let hardcore_count = players.iter().filter(|p| p.archetype == 0 && p.safe_lv6_slots == 6).count();
        if hardcore_count > 0 && market_gem_pool > 0 {
            let share = market_gem_pool / hardcore_count as i64;
            for p in &mut players {
                if p.archetype == 0 && p.safe_lv6_slots == 6 && share > 0 {
                    let buy = share.min(market_gem_pool);
                    let cost = buy * 2_200;
                    if p.silver >= cost {
                        p.silver -= cost;
                        p.lv1_gem_stock += buy;
                        market_gem_pool -= buy;
                    }
                }
            }
        }

        // Step 2c: Active A+ gear/artifact market turnover + pre-war Potential Activation (Lv7/Lv8/Lv9)
        let lv9_cost = lv8_cost + 128; // Lv9 requires +256 extra Lv1 total
        for p in &mut players {
            if p.silver > 250_000 {
                let trade_vol = (p.silver / 3) as u64;
                let tax = (trade_vol * econ.market_tax_pct as u64) / 100;
                p.silver -= tax as i64;
                silver_tax_epoch += tax;
            }

            // Pre-war Potential Activation (Lv7/Lv8/Lv9) -> core guild war consumption driver!
            if p.safe_lv6_slots == 6 {
                let target_potential_slots: usize = match p.archetype {
                    0 => 4, // Hardcore vanguards ignite 3..4 core potential pieces for war!
                    1 => 2, // Regular fighters ignite 2 pieces (and upgrade to Lv8 when surplus exists)
                    _ => 1, // Casuals ignite 1 piece
                };
                while p.potential_pieces.len() < target_potential_slots {
                    let total_cost = if p.archetype == 0 && p.lv1_gem_stock >= (safe_slot_cost + lv9_cost) {
                        safe_slot_cost + lv9_cost
                    } else if p.archetype <= 1 && p.lv1_gem_stock >= (safe_slot_cost + lv8_cost) {
                        safe_slot_cost + lv8_cost
                    } else {
                        safe_slot_cost + lv7_cost
                    };
                    if p.lv1_gem_stock >= total_cost {
                        p.lv1_gem_stock -= total_cost;
                        p.potential_pieces.push(0);
                    } else {
                        break;
                    }
                }
            }

            // Apply owned S-grade 「太虚定灵玉」 to extend highest-priority potential piece!
            if p.taixu_jades > 0 && !p.potential_pieces.is_empty() {
                if let Some(slot) = p.potential_pieces.iter_mut().find(|ext| **ext == 0) {
                    *slot += 1;
                    p.taixu_jades -= 1;
                    jade_consumed_epoch += 1;
                }
            }
        }

        // ==================== Phase 3: Guild War Consumption & Atomic Settlement ====================
        let matches = econ.artifact_charge_budget.expected_war_matches_per_epoch as usize;
        let cast_min = econ.artifact_charge_budget.expected_pvp_casts_per_match_min as u64;
        let cast_max = econ.artifact_charge_budget.expected_pvp_casts_per_match_max as u64;

        let mut potential_active_before = 0usize;
        let mut destroyed_epoch = 0usize;
        let mut extended_epoch = 0usize;

        for p in &mut players {
            // PVP artifact charges consumed across guild war + wild PVP skirmishes
            let player_matches = match p.archetype {
                0 => matches + 1,
                1 => matches,
                _ => matches.saturating_sub(1).max(1),
            };
            let mut casts = 0u64;
            for _ in 0..player_matches {
                casts += rng.random_range(cast_min..=cast_max);
            }
            let actual_cast = casts.min(p.artifact_charge_pool.max(0) as u64);
            p.artifact_charge_pool -= actual_cast as i64;
            art_con_epoch += actual_cast;

            // Post-war Potential Destruction vs S-grade 「太虚定灵玉」 Extension!
            potential_active_before += p.potential_pieces.len();
            let mut survivors = Vec::new();
            for ext in p.potential_pieces.drain(..) {
                if ext > 0 {
                    survivors.push(ext - 1);
                    extended_epoch += 1;
                } else {
                    destroyed_epoch += 1;
                    // Destroyed piece returns slot to rebuild cycle (or player replaces base gear via craft/market)
                }
            }
            p.potential_pieces = survivors;
        }

        // Guild war victory auction (5 maps × 50% spawn chance for 1 S-grade Taixu Jade, 8% tax)
        let auc_p = econ.spirit_anchor_jade_budget.war_auction_spawn_chance_pct as f64 / 100.0;
        for slot_i in 0..5 {
            owned_guilds[slot_i] = (epoch + slot_i) % cfg.guilds.max(1);
            if rng.random::<f64>() < auc_p {
                let win_g = owned_guilds[slot_i];
                if let Some(winner_p) = players
                    .iter_mut()
                    .find(|p| p.guild_id == win_g && p.archetype == 0)
                {
                    winner_p.taixu_jades += 1;
                    jade_minted_epoch += 1;
                    let bid = 180_000i64.min(winner_p.silver);
                    winner_p.silver -= bid;
                    silver_tax_epoch += ((bid as u64) * econ.war_auction_tax_pct as u64) / 100;
                }
            }
        }

        total_destroyed_all += destroyed_epoch;
        total_extended_all += extended_epoch;
        total_potential_all += potential_active_before;
        total_jades_minted_all += jade_minted_epoch;
        total_art_sup_all += art_sup_epoch;
        total_art_con_all += art_con_epoch;

        let total_gem_stock: i64 = players.iter().map(|p| p.lv1_gem_stock).sum();
        let total_silver: i64 = players.iter().map(|p| p.silver).sum();
        let jade_stock_end: usize = players.iter().map(|p| p.taixu_jades as usize).sum();
        let total_equip_slots = cfg.players * 6;
        let dest_rate = if potential_active_before > 0 {
            (destroyed_epoch as f64 / potential_active_before as f64) * 100.0
        } else {
            100.0
        };
        let renew_rate = if potential_active_before > 0 {
            (extended_epoch as f64 / potential_active_before as f64) * 100.0
        } else {
            0.0
        };
        let art_ratio = if art_con_epoch > 0 {
            art_sup_epoch as f64 / art_con_epoch as f64
        } else {
            1.0
        };

        snapshots.push(EpochEconomySnapshot {
            epoch,
            avg_lv1_gem_stock_per_player: ((total_gem_stock as f64 / cfg.players as f64) * 10.0).round() / 10.0,
            potential_active_pieces: potential_active_before,
            potential_activation_ratio_pct: (((potential_active_before as f64 / total_equip_slots as f64) * 100.0) * 100.0).round() / 100.0,
            gear_destroyed: destroyed_epoch,
            gear_extended_by_jade: extended_epoch,
            destruction_rate_pct: (dest_rate * 100.0).round() / 100.0,
            jade_renewal_rate_pct: (renew_rate * 100.0).round() / 100.0,
            taixu_jade_minted: jade_minted_epoch,
            taixu_jade_consumed: jade_consumed_epoch,
            taixu_jade_stock_end: jade_stock_end,
            artifact_charges_supplied: art_sup_epoch,
            artifact_charges_consumed: art_con_epoch,
            artifact_supply_demand_ratio: (art_ratio * 1000.0).round() / 1000.0,
            avg_silver_per_player: (total_silver as f64 / cfg.players as f64).round(),
            silver_tax_sunk: silver_tax_epoch,
        });
    }

    let overall_destruction_rate_pct = if total_potential_all > 0 {
        ((total_destroyed_all as f64 / total_potential_all as f64) * 100.0 * 100.0).round() / 100.0
    } else {
        100.0
    };
    let overall_jade_renewal_rate_pct = if total_potential_all > 0 {
        ((total_extended_all as f64 / total_potential_all as f64) * 100.0 * 100.0).round() / 100.0
    } else {
        0.0
    };
    let avg_jades_per_guild_per_epoch = ((total_jades_minted_all as f64
        / (cfg.guilds.max(1) * cfg.epochs.max(1)) as f64)
        * 1000.0)
        .round()
        / 1000.0;
    let avg_artifact_supply_demand_ratio = if total_art_con_all > 0 {
        ((total_art_sup_all as f64 / total_art_con_all as f64) * 1000.0).round() / 1000.0
    } else {
        1.0
    };
    let final_epoch_gem_stock_per_player = snapshots
        .last()
        .map(|s| s.avg_lv1_gem_stock_per_player)
        .unwrap_or(0.0);

    // Health check: steady-state gem stock plateau (< 220 Lv1 equiv/player by Epoch 10),
    // true guild-war destruction (>= 85%), scarce Taixu Jade (<= 1.0 / guild / epoch),
    // and balanced artifact supply/demand ratio ([0.65, 1.85]).
    let healthy_no_runaway_inflation = final_epoch_gem_stock_per_player < 220.0
        && overall_destruction_rate_pct >= 85.0
        && avg_jades_per_guild_per_epoch <= 1.0
        && avg_artifact_supply_demand_ratio >= 0.65
        && avg_artifact_supply_demand_ratio <= 1.85;

    EconomySimReport {
        config: cfg.clone(),
        epochs: snapshots,
        overall_destruction_rate_pct,
        overall_jade_renewal_rate_pct,
        avg_jades_per_guild_per_epoch,
        avg_artifact_supply_demand_ratio,
        final_epoch_gem_stock_per_player,
        healthy_no_runaway_inflation,
    }
}
