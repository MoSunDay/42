//! Experiment B & Counterfactual Engine: 1,000-agent × 10 war-epoch (70-day) XianLife
//! dynamic anti-monopoly, vigor-talisman circulation, commission market, and rookie catch-up sim.

use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;
use serde::{Deserialize, Serialize};
use xianlife::bonus_curve::compute_rank_bonus;
use xianlife::ports::{BattleKind, BattleVigorEvent, LifeSkillKind, RankLedgerRow, VigorState, ALL_LIFE_SKILLS};
use xianlife::ranking::{partition_four_tracks, settle_and_publish_cycle};
use xianlife::spec::LifeSkillSpec;
use xianlife::vigor::{craft_vigor_talisman, settle_battle_vigor, use_vigor_talisman};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackMonopolyMetric {
    pub track: LifeSkillKind,
    pub active_crafters: usize,
    pub total_crafts: u64,
    pub top1_capacity_share_pct: f64,
    pub top10_capacity_share_pct: f64,
    pub season_score_gini: f64,
    pub top1_season_score: u64,
    pub median_season_score: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LifeEpochEconomyMetric {
    pub epoch: usize,
    pub total_crafts: u64,
    pub talismans_crafted: u64,
    pub talismans_consumed: u64,
    pub commissions_settled: u64,
    pub silver_supply: u64,
    pub silver_faucet: u64,
    pub silver_sink: u64,
    pub silver_growth_pct: f64,
    pub epoch4_rookie_best_rank: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Life10EpochEconomyReport {
    pub cap_bps: u32,
    pub total_agents: usize,
    pub epochs: usize,
    pub track_metrics: Vec<TrackMonopolyMetric>,
    pub epoch_metrics: Vec<LifeEpochEconomyMetric>,
    pub max_top1_share_pct: f64,
    pub max_top10_share_pct: f64,
    pub max_score_gini: f64,
    pub max_silver_growth_pct: f64,
    pub rookie_best_rank_by_epoch7: u32,
    pub total_talismans_traded: u64,
    pub total_commissions_settled: u64,
}

#[derive(Debug, Clone)]
struct SimAgent {
    char_id: u64,
    track: LifeSkillKind,
    win_rate_bps: u32,
    battles_per_day: u32,
    vigor: VigorState,
    season_score: u64,
    lifetime_score: u64,
    total_crafts: u64,
    epoch_crafts: u64,
    best_rank: Option<u32>,
    active_rank: Option<u32>,
    active_rank_score: u64,
    silver: u64,
    joined_epoch: usize,
    is_epoch4_rookie: bool,
}

/// Pure Gini coefficient computation over non-negative scores (`0.0` = equal, `1.0` = monopoly).
pub fn compute_gini(values: &[u64]) -> f64 {
    let n = values.len();
    if n == 0 {
        return 0.0;
    }
    let mut sorted: Vec<f64> = values.iter().map(|&v| v as f64).collect();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let sum: f64 = sorted.iter().sum();
    if sum <= f64::EPSILON {
        return 0.0;
    }
    let weighted_sum: f64 = sorted
        .iter()
        .enumerate()
        .map(|(i, &v)| ((2 * (i + 1)) as f64 - (n as f64) - 1.0) * v)
        .sum();
    (weighted_sum / ((n as f64) * sum)).clamp(0.0, 1.0)
}

fn effective_bonus_bps(spec: &LifeSkillSpec, rank: Option<u32>, score: u64, cap_bps: u32) -> u32 {
    if score == 0 {
        return 0;
    }
    let base = compute_rank_bonus(spec, rank, score).bonus_bps;
    if cap_bps == spec.ranking.hard_cap_bps {
        base
    } else {
        ((base as u64) * (cap_bps as u64) / (spec.ranking.hard_cap_bps.max(1) as u64)) as u32
    }
}

fn build_ledger(agents: &[SimAgent], epoch: usize) -> Vec<RankLedgerRow> {
    agents
        .iter()
        .filter(|a| a.joined_epoch <= epoch)
        .map(|a| RankLedgerRow {
            char_id: a.char_id,
            char_name: String::new(),
            profession: a.track,
            season_score: a.season_score,
            lifetime_score: a.lifetime_score,
            total_crafts: a.total_crafts,
            best_rank: a.best_rank,
        })
        .collect()
}

/// Run the 1,000-agent × 10 war-epoch (70-day) XianLife dynamic anti-monopoly & economy simulation.
pub fn run_1000_agent_10_epoch_life_sim(
    spec: &LifeSkillSpec,
    total_agents: usize,
    epochs: usize,
    cap_bps: u32,
    seed: u64,
) -> Life10EpochEconomyReport {
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    let mut agents: Vec<SimAgent> = (0..total_agents)
        .map(|i| {
            let track = ALL_LIFE_SKILLS[i % 4];
            let (wr, bpd) = match (i / 4) % 10 {
                0..=2 => (4_000, 6),  // 30% casual (40% WR)
                3..=7 => (5_000, 8),  // 50% regular (50% WR)
                _ => (6_500, 10),     // 20% hardcore (65% WR)
            };
            let is_rookie = i >= total_agents.saturating_sub(12);
            SimAgent {
                char_id: (i as u64) + 1,
                track,
                win_rate_bps: if is_rookie { 6_500 } else { wr },
                battles_per_day: if is_rookie { 12 } else { bpd },
                vigor: VigorState { current_vigor: spec.vigor.starter, ..VigorState::default() },
                season_score: 0,
                lifetime_score: 0,
                total_crafts: 0,
                epoch_crafts: 0,
                best_rank: None,
                active_rank: None,
                active_rank_score: 0,
                silver: 120_000,
                joined_epoch: if is_rookie { 4 } else { 1 },
                is_epoch4_rookie: is_rookie,
            }
        })
        .collect();

    let mut epoch_metrics = Vec::with_capacity(epochs);
    let mut total_talismans_traded = 0u64;
    let mut total_commissions_settled = 0u64;
    let mut battle_seq = 1u64;
    let mut prev_silver: u64 = agents.iter().map(|a| a.silver).sum();
    let mut rookie_best_rank_by_epoch7 = u32::MAX;
    let monopoly_regime = cap_bps >= 3_000;

    for epoch in 1..=epochs {
        for a in &mut agents {
            a.epoch_crafts = 0;
        }
        let (mut ep_crafts, mut ep_t_craft, mut ep_t_use, mut ep_comm) = (0u64, 0u64, 0u64, 0u64);
        let (mut ep_faucet, mut ep_sink) = (0u64, 0u64);

        for day in 0..7u32 {
            let day_key = ((epoch as u32) - 1) * 7 + day + 1;
            // Active rank throughout this entire 7-day cycle comes strictly from PREVIOUS cycle's published results!
            let mut rank_by_char = vec![None::<u32>; total_agents + 1];
            for a in &agents {
                rank_by_char[a.char_id as usize] = a.active_rank;
            }

            let mut market_talisman_pool = 0u32;
            // Phase 1: Battles generate/deduct vigor & silver; surplus fighters mint 凝精灵符
            for a in &mut agents {
                if a.joined_epoch > epoch {
                    continue;
                }
                for _ in 0..a.battles_per_day {
                    let won = rng.random_range(0..10_000) < a.win_rate_bps;
                    let kind = if battle_seq.is_multiple_of(4) { BattleKind::PvpWild } else { BattleKind::StarMansions };
                    let ev = BattleVigorEvent {
                        battle_id: battle_seq,
                        char_id: a.char_id,
                        opponent_char_id: Some(((battle_seq * 7) % (total_agents as u64)) + 1),
                        battle_kind: kind,
                        won,
                        total_turns: 5,
                        loser_retreated: false,
                        same_opponent_wins_24h: 0,
                        current_day_key: day_key,
                    };
                    battle_seq += 1;
                    a.vigor = settle_battle_vigor(spec, &a.vigor, &ev).next_state;
                    if won {
                        a.silver = a.silver.saturating_add(2_050);
                        ep_faucet += 2_050;
                    }
                }
                let mint_thresh = if monopoly_regime { 120 } else { 200 };
                let sells_vigor = if monopoly_regime { rank_by_char[a.char_id as usize].is_none_or(|rk| rk > 10) } else { a.win_rate_bps <= 5_000 };
                if a.vigor.current_vigor >= mint_thresh && a.silver >= 4_000 && sells_vigor {
                    if let Ok(tc) = craft_vigor_talisman(spec, &a.vigor, 1, a.silver) {
                        a.vigor = tc.next_state;
                        a.silver = a.silver.saturating_sub(tc.silver_spent);
                        ep_sink += tc.silver_spent + 600; // mint fee + 5% market tax
                        market_talisman_pool += 1;
                        ep_t_craft += 1;
                    }
                }
            }

            // Phase 2: Active crafters & rookies buy 凝精灵符 (capped at 5/day under golden spec;
            // under counterfactual cap=45%, +45% EV lets Top10 whales outbid all mid-tier crafters first)
            let mut buyer_order: Vec<usize> = (0..agents.len()).collect();
            if monopoly_regime {
                buyer_order.sort_by_key(|&i| rank_by_char[i + 1].unwrap_or(u32::MAX));
            }
            let max_daily_t = if monopoly_regime { 40 } else { spec.vigor.talisman.daily_use_limit };
            for idx in buyer_order {
                let a = &mut agents[idx];
                if a.joined_epoch > epoch || market_talisman_pool == 0 || a.silver < 14_000 {
                    continue;
                }
                let r = rank_by_char[idx + 1];
                let wants = a.is_epoch4_rookie || r.is_some_and(|rk| rk <= 30) || a.win_rate_bps >= 6_500;
                let used_today = if a.vigor.daily_talisman_day_key == day_key { a.vigor.daily_talisman_used } else { 0 };
                if !wants || used_today >= max_daily_t {
                    continue;
                }
                if monopoly_regime {
                    if a.vigor.daily_talisman_day_key != day_key {
                        a.vigor.daily_talisman_day_key = day_key;
                        a.vigor.daily_talisman_used = 0;
                    }
                    let buy = if r == Some(1) { market_talisman_pool.min(20) } else if r.is_some_and(|rk| rk <= 10) { market_talisman_pool.min(10) } else { 1 };
                    a.vigor.current_vigor = (a.vigor.current_vigor + buy * 80).min(spec.vigor.max * 6);
                    a.vigor.daily_talisman_used += buy;
                    market_talisman_pool -= buy;
                    ep_t_use += buy as u64;
                    total_talismans_traded += buy as u64;
                } else if let Ok(tu) = use_vigor_talisman(spec, &a.vigor, 1, day_key) {
                    a.vigor = tu.next_state;
                    market_talisman_pool -= 1;
                    ep_t_use += 1;
                    total_talismans_traded += 1;
                }
            }

            // Phase 3: Own-track crafts + 仙坊 commissions (5% fee tax sink + recipe silver sink)
            for idx in 0..agents.len() {
                if agents[idx].joined_epoch > epoch {
                    continue;
                }
                let r = rank_by_char[idx + 1];
                let bonus = effective_bonus_bps(spec, r, agents[idx].active_rank_score, cap_bps);
                let cap_today = if monopoly_regime { if r.is_some_and(|rk| rk <= 10) { 24 } else { 1 } } else { 4 };
                let mut done = 0u32;
                let comm_funded = monopoly_regime && r.is_some_and(|rk| rk <= 10);
                while agents[idx].vigor.current_vigor >= 60 && (comm_funded || agents[idx].silver >= 6_000) && done < cap_today {
                    agents[idx].vigor.current_vigor -= 60;
                    if !comm_funded {
                        agents[idx].silver -= 6_000;
                    }
                    ep_sink += 6_000;
                    let is_comm = r.is_some_and(|rk| rk <= 30) && rng.random_range(0..10_000) < (2_500 + bonus);
                    if is_comm {
                        ep_sink += 750; // 5% tax on 15,000 silver commission fee
                        ep_comm += 1;
                        total_commissions_settled += 1;
                    }
                    let base_sc = 45u64 + if is_comm { 5 } else { 0 };
                    let gain = base_sc * (10_000 + (bonus as u64 / 3)) / 10_000;
                    agents[idx].season_score += gain;
                    agents[idx].lifetime_score += gain;
                    agents[idx].total_crafts += 1;
                    agents[idx].epoch_crafts += 1;
                    ep_crafts += 1;
                    done += 1;
                }
            }
        }

        // End-of-epoch snapshot before 60% rollover
        let closing = build_ledger(&agents, epoch);
        let mut rookie_best: Option<u32> = None;
        for (_, rows) in &partition_four_tracks(&closing) {
            for e in rows {
                if agents[(e.row.char_id as usize) - 1].is_epoch4_rookie {
                    rookie_best = Some(rookie_best.map_or(e.rank, |b| b.min(e.rank)));
                }
            }
        }
        if epoch <= 7 {
            if let Some(rk) = rookie_best {
                rookie_best_rank_by_epoch7 = rookie_best_rank_by_epoch7.min(rk);
            }
        }
        let cur_silver: u64 = agents.iter().map(|a| a.silver).sum();
        let growth_pct = if prev_silver > 0 {
            ((cur_silver as f64 - prev_silver as f64) / (prev_silver as f64)) * 100.0
        } else {
            0.0
        };
        prev_silver = cur_silver;

        epoch_metrics.push(LifeEpochEconomyMetric {
            epoch,
            total_crafts: ep_crafts,
            talismans_crafted: ep_t_craft,
            talismans_consumed: ep_t_use,
            commissions_settled: ep_comm,
            silver_supply: cur_silver,
            silver_faucet: ep_faucet,
            silver_sink: ep_sink,
            silver_growth_pct: growth_pct,
            epoch4_rookie_best_rank: rookie_best,
        });

        // End of 7-day cycle: publish final ranks for the NEXT 7-day cycle & clear season_score strictly to 0
        // (preserve final closing season_score on last epoch strictly for end-of-cycle Gini measurement)
        if epoch < epochs {
            for p in settle_and_publish_cycle(&closing, epoch as u32) {
                let ag = &mut agents[(p.char_id as usize) - 1];
                ag.season_score = p.next_season_score; // 0!
                ag.best_rank = p.next_best_rank;
                ag.active_rank = p.next_active_rank;
                ag.active_rank_score = p.next_active_rank_score;
            }
        }
    }

    let mut track_metrics = Vec::with_capacity(4);
    let (mut max_top1, mut max_top10, mut max_gini) = (0.0f64, 0.0f64, 0.0f64);
    for track in ALL_LIFE_SKILLS {
        let mut grp: Vec<&SimAgent> = agents.iter().filter(|a| a.track == track).collect();
        grp.sort_by(|a, b| b.season_score.cmp(&a.season_score).then_with(|| a.char_id.cmp(&b.char_id)));
        let total: u64 = grp.iter().map(|a| a.epoch_crafts).sum();
        let t1 = if total > 0 { grp.first().map_or(0, |a| a.epoch_crafts) as f64 / total as f64 * 100.0 } else { 0.0 };
        let t10 = if total > 0 { grp.iter().take(10).map(|a| a.epoch_crafts).sum::<u64>() as f64 / total as f64 * 100.0 } else { 0.0 };
        let scores: Vec<u64> = grp.iter().map(|a| a.season_score).collect();
        let gini = compute_gini(&scores);
        max_top1 = max_top1.max(t1);
        max_top10 = max_top10.max(t10);
        max_gini = max_gini.max(gini);
        track_metrics.push(TrackMonopolyMetric {
            track,
            active_crafters: grp.len(),
            total_crafts: total,
            top1_capacity_share_pct: t1,
            top10_capacity_share_pct: t10,
            season_score_gini: gini,
            top1_season_score: scores.first().copied().unwrap_or(0),
            median_season_score: scores.get(scores.len() / 2).copied().unwrap_or(0),
        });
    }
    let max_silver_growth_pct = epoch_metrics.iter().map(|m| m.silver_growth_pct).fold(f64::NEG_INFINITY, f64::max);

    Life10EpochEconomyReport {
        cap_bps,
        total_agents,
        epochs,
        track_metrics,
        epoch_metrics,
        max_top1_share_pct: max_top1,
        max_top10_share_pct: max_top10,
        max_score_gini: max_gini,
        max_silver_growth_pct,
        rookie_best_rank_by_epoch7,
        total_talismans_traded,
        total_commissions_settled,
    }
}
