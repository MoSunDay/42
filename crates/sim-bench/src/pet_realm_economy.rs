//! Pure-functional 10-epoch (70-day) 1,000-player Pet Realm (`L01`) macro-economy simulator.
//! Reads authoritative loot tables (`lt_pet_realm_hidden`, `lt_pet_realm_hourly_boss`) and
//! `pet_realm.toml` fatigue / grade weights directly from `GameData`.

use game_core::FUSION_SILVER_COST;
use game_data::{GameData, LootTableSpec};
use serde::{Deserialize, Serialize};

use crate::pet_realm_bench::{PetRealmHiddenBenchReport, PetRealmHourlyBattleBenchReport};

const DAYS_PER_EPOCH: f64 = 7.0;
const HOURLY_WAVES_PER_DAY: f64 = 24.0;
const ROPE_RESTOCK_SILVER: f64 = 2_800.0;
const JADE_NET_CRAFT_SILVER: f64 = 18_000.0;
const LURE_INCENSE_SILVER: f64 = 8_000.0;
const WASH_SERVICE_SILVER: f64 = 2_500.0;

/// Single 7-day Guild War epoch telemetry for the Pet Progression Realm economy.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PetRealmEconomyEpoch {
    pub epoch: u32,
    pub hidden_encounters_total: u64,
    pub hourly_boss_captures: u64,
    pub silver_inflow_per_player: f64,
    pub silver_sink_per_player: f64,
    pub net_silver_drift_pct: f64,
    pub wash_pill_supply: u64,
    pub wash_pill_demand: u64,
    pub wash_pill_sd_ratio: f64,
    pub upgrade_pill_supply: u64,
    pub upgrade_pill_demand: u64,
    pub upgrade_pill_sd_ratio: f64,
    pub bing_plus_minted: u64,
    pub bing_plus_sunk: u64,
    pub bing_plus_stock_ratio: f64,
    pub bing_price_index: f64,
    pub yi_price_index: f64,
    pub jia_price_index: f64,
}

/// Ten-epoch steady-state macro-economy calibration report for `L01`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PetRealmEconomyReport {
    pub active_players: usize,
    pub epochs: Vec<PetRealmEconomyEpoch>,
    pub avg_net_silver_drift_pct: f64,
    pub avg_wash_pill_sd_ratio: f64,
    pub avg_upgrade_pill_sd_ratio: f64,
    pub final_bing_price_index: f64,
    pub final_yi_price_index: f64,
    pub final_jia_price_index: f64,
    pub max_price_deviation_pct: f64,
    pub economy_guardrails_passed: bool,
}

fn expected_item_qty(table: Option<&LootTableSpec>, item_id: &str) -> f64 {
    let Some(t) = table else { return 0.0 };
    t.guaranteed
        .iter()
        .filter(|e| e.item_def_id.as_deref() == Some(item_id))
        .map(|e| {
            let avg_qty = 0.5 * (f64::from(e.min_qty) + f64::from(e.max_qty));
            avg_qty * (f64::from(e.chance_bps) / 10_000.0)
        })
        .sum()
}

/// Effective fatigue-scaled loot encounter equivalents for a player doing `daily_enc` hidden runs.
fn fatigue_effective_encounters(data: &GameData, daily_enc: usize) -> f64 {
    let cfg = &data.pet_realm.hidden_encounter;
    let full_cap = cfg.full_yield_daily_encounters as usize;
    let red_cap = cfg.reduced_yield_daily_encounters as usize;
    let red_mult = f64::from(cfg.reduced_yield_bps) / 10_000.0;
    let floor_mult = f64::from(cfg.floor_yield_bps) / 10_000.0;

    let full_n = daily_enc.min(full_cap) as f64;
    let red_n = daily_enc.saturating_sub(full_cap).min(red_cap.saturating_sub(full_cap)) as f64;
    let floor_n = daily_enc.saturating_sub(red_cap) as f64;
    full_n + red_n * red_mult + floor_n * floor_mult
}

/// Run a deterministic 10-epoch (70-day) 1,000-player Pet Realm economy steady-state simulation.
pub fn run_pet_realm_10_epoch_economy_sim(
    data: &GameData,
    hidden: &PetRealmHiddenBenchReport,
    hourly: &PetRealmHourlyBattleBenchReport,
    active_players: usize,
    epochs: usize,
    seed: u64,
) -> PetRealmEconomyReport {
    let hidden_tbl = data.loot_tables.get(&data.pet_realm.hidden_loot_table_id);
    let hourly_tbl = data.loot_tables.get(&data.pet_realm.hourly_boss_loot_table_id);

    let hid_silver = expected_item_qty(hidden_tbl, "cur_silver");
    let hid_wash = expected_item_qty(hidden_tbl, "elixir_pet_wash");
    let hid_upg = expected_item_qty(hidden_tbl, "elixir_pet_upgrade");
    let hid_rope = expected_item_qty(hidden_tbl, "item_pet_capture_rope");
    let hid_lure = expected_item_qty(hidden_tbl, "item_pet_lure_incense");

    let boss_silver = expected_item_qty(hourly_tbl, "cur_silver");
    let boss_wash = expected_item_qty(hourly_tbl, "elixir_pet_wash");
    let boss_upg = expected_item_qty(hourly_tbl, "elixir_pet_upgrade");
    let boss_jade = expected_item_qty(hourly_tbl, "item_pet_capture_jade_net");

    // Realistic MMO + Agent cohort mix: (population %, daily hidden runs, lured share, fusions/epoch, burn share)
    let cohorts: [(usize, usize, f64, f64, f64); 3] = [
        (50, 14, 0.15, 0.65, 0.25),
        (35, 44, 0.45, 2.20, 0.55),
        (15, 86, 0.70, 4.40, 0.80),
    ];

    let wild_base = hidden.baseline_wild_encounter_rate_pct / 100.0;
    let wild_lure = hidden.lured_wild_encounter_rate_pct / 100.0;
    let nat_bing_plus = (hidden.natural_bing_plus_rate_pct / 100.0).max(0.01);
    let hourly_cap_win = (hourly.geared_captured_and_won_pct / 100.0).clamp(0.05, 1.0);
    let hourly_win = (hourly.geared_winrate_pct / 100.0).clamp(0.05, 1.0);
    let waves_per_epoch = HOURLY_WAVES_PER_DAY * DAYS_PER_EPOCH;

    let hs = &data.pet_realm.hourly_spawn;
    let w_bing = f64::from(hs.grade_weight_bing_bps) / 10_000.0;
    let w_yi = f64::from(hs.grade_weight_yi_bps) / 10_000.0;
    let w_jia = f64::from(hs.grade_weight_jia_bps) / 10_000.0;

    let (mut p_bing, mut p_yi, mut p_jia) = (1.0f64, 1.0f64, 1.0f64);
    let mut rows = Vec::with_capacity(epochs);

    for ep in 1..=(epochs as u32) {
        let jitter =
            0.97 + (((seed.wrapping_mul(29).wrapping_add(u64::from(ep) * 19)) % 61) as f64) * 0.001;
        let (mut total_hidden_enc, mut eff_hidden_loot) = (0.0f64, 0.0f64);
        let (mut total_wild_caught, mut total_fusions, mut lure_used) = (0.0f64, 0.0f64, 0.0f64);
        let (mut wash_demand, mut upg_demand, mut war_burns) = (0.0f64, 0.0f64, 0.0f64);

        for (pct, daily_enc, lure_share, fusions_ep, burn_share) in cohorts {
            let pop = ((active_players * pct) / 100) as f64;
            let raw_ep = pop * (daily_enc as f64) * DAYS_PER_EPOCH * jitter;
            let eff_ep = pop * fatigue_effective_encounters(data, daily_enc) * DAYS_PER_EPOCH * jitter;
            total_hidden_enc += raw_ep;
            eff_hidden_loot += eff_ep;

            let wild_rate = wild_base * (1.0 - lure_share) + wild_lure * lure_share;
            let caught = raw_ep * wild_rate * 0.38;
            total_wild_caught += caught;
            lure_used += pop * lure_share * 1.4 * DAYS_PER_EPOCH;

            let fus = pop * fusions_ep * jitter;
            total_fusions += fus;
            wash_demand += caught * 3.8 + fus * 28.0;
            upg_demand += fus * 6.8 + pop * (1.1 + burn_share * 4.4);
            war_burns += pop * burn_share * 0.65;
        }

        let hourly_clears = waves_per_epoch * hourly_win * jitter;
        let hourly_captures = waves_per_epoch * hourly_cap_win * jitter;
        let hourly_drop_shares = hourly_clears * 3.0;

        let silver_inflow = eff_hidden_loot * hid_silver + hourly_drop_shares * boss_silver;
        let ropes_needed = total_wild_caught * 1.65;
        let ropes_bought = (ropes_needed - eff_hidden_loot * hid_rope).max(0.0);
        let jade_needed = hourly_clears * hourly.avg_tools_spent_per_battle.max(1.5)
            + total_wild_caught * nat_bing_plus * 1.2;
        let jade_bought = (jade_needed - hourly_drop_shares * boss_jade).max(0.0);
        let lure_bought = (lure_used - eff_hidden_loot * hid_lure).max(0.0);

        let silver_sink = total_fusions * (FUSION_SILVER_COST as f64)
            + ropes_bought * ROPE_RESTOCK_SILVER
            + jade_bought * JADE_NET_CRAFT_SILVER
            + lure_bought * LURE_INCENSE_SILVER
            + wash_demand * WASH_SERVICE_SILVER
            + (hourly_captures * 160_000.0 + total_fusions * 90_000.0) * 0.05;

        let p_f = active_players.max(1) as f64;
        let inflow_pp = silver_inflow / p_f;
        let sink_pp = silver_sink / p_f;
        let drift_pct = ((inflow_pp - sink_pp) / inflow_pp.max(1.0)) * 100.0;

        let released_non_tradable = total_wild_caught * (1.0 - nat_bing_plus) * 0.72;
        let wash_supply =
            eff_hidden_loot * hid_wash + hourly_drop_shares * boss_wash + released_non_tradable;
        let upg_supply = eff_hidden_loot * hid_upg + hourly_drop_shares * boss_upg;

        let hid_bing_plus = total_wild_caught * nat_bing_plus;
        let fusion_bing_plus = total_fusions * 0.28;
        let bing_minted = hourly_captures * w_bing + hid_bing_plus * 0.80 + fusion_bing_plus * 0.68;
        let yi_minted = hourly_captures * w_yi + hid_bing_plus * 0.17 + fusion_bing_plus * 0.25;
        let jia_minted = hourly_captures * w_jia + hid_bing_plus * 0.03 + fusion_bing_plus * 0.07;

        let bing_sunk = total_fusions * 0.62 + war_burns * 0.66 + hid_bing_plus * 0.20;
        let yi_sunk = total_fusions * 0.24 + war_burns * 0.26;
        let jia_sunk = total_fusions * 0.065 + war_burns * 0.075;

        let total_minted = bing_minted + yi_minted + jia_minted;
        let total_sunk = bing_sunk + yi_sunk + jia_sunk;

        let update_price = |cur: f64, minted: f64, sunk: f64| -> f64 {
            let ratio = sunk / minted.max(1.0);
            let target = (0.85 + 0.15 * ratio).clamp(0.80, 1.28);
            (cur * 0.65 + target * 0.35).clamp(0.78, 1.32)
        };
        if ep > 1 {
            p_bing = update_price(p_bing, bing_minted, bing_sunk);
            p_yi = update_price(p_yi, yi_minted, yi_sunk);
            p_jia = update_price(p_jia, jia_minted, jia_sunk);
        }

        rows.push(PetRealmEconomyEpoch {
            epoch: ep,
            hidden_encounters_total: total_hidden_enc.round() as u64,
            hourly_boss_captures: hourly_captures.round() as u64,
            silver_inflow_per_player: inflow_pp,
            silver_sink_per_player: sink_pp,
            net_silver_drift_pct: drift_pct,
            wash_pill_supply: wash_supply.round() as u64,
            wash_pill_demand: wash_demand.round() as u64,
            wash_pill_sd_ratio: wash_supply / wash_demand.max(1.0),
            upgrade_pill_supply: upg_supply.round() as u64,
            upgrade_pill_demand: upg_demand.round() as u64,
            upgrade_pill_sd_ratio: upg_supply / upg_demand.max(1.0),
            bing_plus_minted: total_minted.round() as u64,
            bing_plus_sunk: total_sunk.round() as u64,
            bing_plus_stock_ratio: total_minted / total_sunk.max(1.0),
            bing_price_index: p_bing,
            yi_price_index: p_yi,
            jia_price_index: p_jia,
        });
    }

    let n = rows.len().max(1) as f64;
    let avg_drift = rows.iter().map(|r| r.net_silver_drift_pct).sum::<f64>() / n;
    let avg_wash_sd = rows.iter().map(|r| r.wash_pill_sd_ratio).sum::<f64>() / n;
    let avg_upg_sd = rows.iter().map(|r| r.upgrade_pill_sd_ratio).sum::<f64>() / n;
    let max_price_dev = rows
        .iter()
        .flat_map(|r| [r.bing_price_index, r.yi_price_index, r.jia_price_index])
        .map(|p| (p - 1.0).abs() * 100.0)
        .fold(0.0f64, f64::max);
    let (final_bing, final_yi, final_jia) = rows
        .last()
        .map_or((1.0, 1.0, 1.0), |r| (r.bing_price_index, r.yi_price_index, r.jia_price_index));

    let economy_guardrails_passed = (-35.0..=15.0).contains(&avg_drift)
        && (0.65..=1.35).contains(&avg_wash_sd)
        && (0.65..=1.35).contains(&avg_upg_sd)
        && max_price_dev <= 25.0;

    PetRealmEconomyReport {
        active_players,
        epochs: rows,
        avg_net_silver_drift_pct: avg_drift,
        avg_wash_pill_sd_ratio: avg_wash_sd,
        avg_upgrade_pill_sd_ratio: avg_upg_sd,
        final_bing_price_index: final_bing,
        final_yi_price_index: final_yi,
        final_jia_price_index: final_jia,
        max_price_deviation_pct: max_price_dev,
        economy_guardrails_passed,
    }
}
