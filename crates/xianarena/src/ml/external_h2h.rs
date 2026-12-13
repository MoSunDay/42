//! Paired Mirror-Swapped 10v10 CRN Head-to-Head Evaluator for External Policies (`external_h2h`).

use std::path::Path;
use std::sync::Arc;

use game_ai::{
    BattlePolicy, DecisionBudget, DifficultyNpcPolicy, DifficultyTier, PartialBattleView,
    UtilityBattlePolicy,
};
use game_core::battle::{BattleEngine, BattleInitState};
use game_data::GameData;
use shared_proto::{BattleContext, BattleSide, UnitRef};

use crate::loadout::{build_hero_loadout, GearTierPreset, TeamCompPreset};
use crate::ml::external_mcts::ExternalNeuralMctsPolicy;
use crate::ml::external_policy::ExternalHttpPolicy;
use crate::ml::inference::{
    NeuralCombatPolicy, NeuralH2hReport, NeuralPolicyMode, XamodelRuntime,
};

/// Evaluate an external HTTP neural policy vs any built-in or XAMODEL1 opponent over paired
/// mirror-swapped 10v10 CRN Guild War matches using the authoritative `BattleEngine`.
pub fn evaluate_external_h2h_crn(
    data: &GameData,
    endpoint: &str,
    label: &str,
    opponent_spec: &str,
    battles: usize,
    seed: u64,
    sims: usize,
) -> Result<NeuralH2hReport, String> {
    let rt_b = match opponent_spec {
        "legacy" | "calibrated" | "grandmaster" => None,
        other => Some(Arc::new(XamodelRuntime::load(Path::new(other))?)),
    };

    let n_pairs = (battles / 2).max(1);
    let comps = [
        TeamCompPreset::FlexLingxu,
        TeamCompPreset::FlexTianjian,
        TeamCompPreset::FlexXuanlei,
        TeamCompPreset::FlexJishi,
    ];

    let mut rows: Vec<(f64, u16, u64)> = Vec::with_capacity(n_pairs * 2);
    for i in 0..n_pairs {
        let comp = comps[i % 4];
        let mseed = seed.wrapping_add(i as u64 * 41);
        for a_side in [BattleSide::TeamA, BattleSide::TeamB] {
            let specs = comp.build_team_specs(GearTierPreset::SafeLv6);
            let mut units = Vec::with_capacity(10);
            for (slot, spec) in specs.iter().enumerate() {
                let s = mseed
                    .wrapping_mul(0x9E37_79B9_7F4A_7C15)
                    .wrapping_add(slot as u64 * 97 + 1);
                units.push(
                    build_hero_loadout(data, BattleSide::TeamA, slot as u8, spec, s)
                        .unwrap()
                        .unit_init,
                );
                units.push(
                    build_hero_loadout(data, BattleSide::TeamB, slot as u8, spec, s)
                        .unwrap()
                        .unit_init,
                );
            }
            let mut init = BattleInitState::new(
                mseed,
                BattleContext::GuildWar {
                    war_epoch: 1,
                    map_id: "M08".into(),
                },
                mseed,
                units,
            );
            init.max_turns = 28;
            let mut engine = BattleEngine::new(init, data).unwrap();
            let mut pol_a: Box<dyn BattlePolicy> = if sims > 0 {
                Box::new(ExternalNeuralMctsPolicy::new(label, endpoint, sims))
            } else {
                Box::new(ExternalHttpPolicy::new(label, endpoint))
            };
            let mut pol_b: Box<dyn BattlePolicy> = match (&rt_b, opponent_spec) {
                (Some(rb), _) => Box::new(NeuralCombatPolicy::new(
                    "xamodel_b",
                    Arc::clone(rb),
                    data,
                    NeuralPolicyMode::DirectAr,
                )),
                (None, "legacy") => Box::new(UtilityBattlePolicy::legacy_guild_war()),
                (None, "grandmaster") => Box::new(DifficultyNpcPolicy::new(DifficultyTier::Grandmaster)),
                _ => Box::new(UtilityBattlePolicy::calibrated_guild_war()),
            };

            let mut scratch = Vec::with_capacity(64);
            let mut winner = None;
            let mut us_a = 0u64;
            let mut turns_a = 0u64;
            while !engine.is_finished() {
                let ba = DecisionBudget::realtime_npc(mseed ^ (engine.turn() as u64 * 13));
                let bb = DecisionBudget::realtime_npc(mseed ^ (engine.turn() as u64 * 29 + 7));
                let out_a = {
                    let v = PartialBattleView::new(&engine, data, BattleSide::TeamA, ba);
                    if a_side == BattleSide::TeamA {
                        let o = pol_a.decide_team_turn(&v);
                        us_a += o.elapsed_us;
                        turns_a += 1;
                        o
                    } else {
                        pol_b.decide_team_turn(&v)
                    }
                };
                let out_b = {
                    let v = PartialBattleView::new(&engine, data, BattleSide::TeamB, bb);
                    if a_side == BattleSide::TeamB {
                        let o = pol_a.decide_team_turn(&v);
                        us_a += o.elapsed_us;
                        turns_a += 1;
                        o
                    } else {
                        pol_b.decide_team_turn(&v)
                    }
                };
                for d in out_a.decisions {
                    let _ = engine.submit_command(d.actor, d.command);
                }
                for d in out_b.decisions {
                    let _ = engine.submit_command(d.actor, d.command);
                }
                let sum = engine.resolve_turn_headless(data, &mut scratch).unwrap();
                if sum.finished {
                    winner = sum.winner;
                    break;
                }
            }
            let final_w = winner.or_else(|| {
                let mut ha = 0u64;
                let mut hb = 0u64;
                for slot in 0..5u8 {
                    if let Some(u) = engine.unit(UnitRef { side: BattleSide::TeamA, slot }) {
                        ha += u.hp as u64;
                    }
                    if let Some(u) = engine.unit(UnitRef { side: BattleSide::TeamB, slot }) {
                        hb += u.hp as u64;
                    }
                }
                if ha > hb {
                    Some(BattleSide::TeamA)
                } else if hb > ha {
                    Some(BattleSide::TeamB)
                } else {
                    None
                }
            });
            let sc = match final_w {
                Some(w) if w == a_side => 1.0,
                Some(_) => 0.0,
                None => 0.5,
            };
            rows.push((sc, engine.turn(), us_a / turns_a.max(1)));
        }
    }

    let n = rows.len().max(1) as f64;
    let wins: f64 = rows.iter().map(|r| r.0).sum();
    let wr = (wins / n).clamp(0.01, 0.99);
    let elo_delta = -400.0 * ((1.0 / wr) - 1.0).log10();
    let avg_turns = rows.iter().map(|r| r.1 as f64).sum::<f64>() / n;
    let avg_us = rows.iter().map(|r| r.2).sum::<u64>() / rows.len().max(1) as u64;

    Ok(NeuralH2hReport {
        model_a: label.to_string(),
        model_b: opponent_spec.to_string(),
        mode: if sims > 0 {
            format!("ExternalNeuralSmMcts({sims}sims)")
        } else {
            "ExternalHttpZeroShot".to_string()
        },
        battles: rows.len(),
        model_a_wins: wins,
        model_a_winrate_pct: (wins / n * 10000.0).round() / 100.0,
        elo_delta: (elo_delta * 10.0).round() / 10.0,
        avg_turns: (avg_turns * 100.0).round() / 100.0,
        avg_turn_us_a: avg_us,
    })
}
