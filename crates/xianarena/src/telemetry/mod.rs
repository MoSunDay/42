//! Rich 10v10 battle telemetry accumulator & multi-match batch aggregator.
//!
//! Captures every tactical dimension of a 10v10 match: hero vs pet damage split,
//! shield absorption, healing, revives, blessed revives, seals landed vs attempted,
//! cleanses, rage drain, artifact casts & PVP charge consumption, medicine usage &
//! same-turn resistance waste, 5-pet turnover, first-kill turn, and comeback swings.

use std::collections::BTreeMap;

use game_core::battle::{BattleEngine, TurnResolutionResult};
use game_data::GameData;
use serde::{Deserialize, Serialize};
use shared_proto::{BattleEvent, BattleSide, UnitRef};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SideTelemetry {
    pub total_damage_dealt: u64,
    pub hero_damage_dealt: u64,
    pub pet_damage_dealt: u64,
    pub shield_absorbed_by_enemy: u64,
    pub total_healing_done: u64,
    pub revives_count: u32,
    pub blessed_revives_triggered: u32,
    pub hero_skills_cast: u32,
    pub pet_skills_cast: u32,
    pub artifacts_cast: u32,
    pub pvp_artifact_charges_spent: u32,
    pub rage_drained_from_enemy: u64,
    pub seals_attempted: u32,
    pub seals_landed: u32,
    pub cleanses_performed: u32,
    pub medicines_used: u32,
    pub medicine_resistance_triggers: u32,
    pub medicine_fully_negated: u32,
    pub pets_summoned_in_battle: u32,
    pub heroes_defeated: u32,
    pub pets_defeated: u32,
    pub first_kill_turn: Option<u16>,
    pub surviving_heroes: usize,
    pub surviving_pets: usize,
    pub surviving_hp_pct_sum: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SingleBattleTelemetry {
    pub battle_id: u64,
    pub seed: u64,
    pub turns: u16,
    pub winner: Option<BattleSide>,
    pub decided_by_turn_cap: bool,
    pub comeback_win: bool,
    pub team_a: SideTelemetry,
    pub team_b: SideTelemetry,
    pub hero_skill_casts: BTreeMap<String, u64>,
    pub pet_skill_casts: BTreeMap<String, u64>,
    pub artifact_casts: BTreeMap<String, u64>,
    pub artifact_casts_by_side: Vec<(BattleSide, String)>,
    pub medicine_uses: BTreeMap<String, u64>,
    pub replay_digest_hex: Option<String>,
}

/// Stateful per-battle accumulator fed after every `BattleEngine::resolve_turn`.
#[derive(Debug, Default)]
pub struct TelemetryAccumulator {
    team_a: SideTelemetry,
    team_b: SideTelemetry,
    hero_skill_casts: BTreeMap<String, u64>,
    pet_skill_casts: BTreeMap<String, u64>,
    artifact_casts: BTreeMap<String, u64>,
    artifact_casts_by_side: Vec<(BattleSide, String)>,
    medicine_uses: BTreeMap<String, u64>,
    max_hero_deficit_a: i32,
    max_hero_deficit_b: i32,
}

impl TelemetryAccumulator {
    pub fn new() -> Self {
        Self::default()
    }

    fn side_mut(&mut self, side: BattleSide) -> &mut SideTelemetry {
        match side {
            BattleSide::TeamA => &mut self.team_a,
            BattleSide::TeamB => &mut self.team_b,
        }
    }

    pub fn observe_turn(&mut self, data: &GameData, res: &TurnResolutionResult) {
        self.observe_events(data, res.turn, &res.events, None);
        let a_heroes = res
            .snapshot
            .units
            .iter()
            .filter(|u| u.unit_ref.side == BattleSide::TeamA && !u.is_pet && u.alive)
            .count() as i32;
        let b_heroes = res
            .snapshot
            .units
            .iter()
            .filter(|u| u.unit_ref.side == BattleSide::TeamB && !u.is_pet && u.alive)
            .count() as i32;
        self.max_hero_deficit_a = self.max_hero_deficit_a.max(b_heroes - a_heroes);
        self.max_hero_deficit_b = self.max_hero_deficit_b.max(a_heroes - b_heroes);
    }

    /// Zero-snapshot event observation for fast/headless turn resolution (100% identical metrics).
    pub fn observe_events(
        &mut self,
        data: &GameData,
        turn: u16,
        events: &[BattleEvent],
        engine_for_alive_counts: Option<&BattleEngine>,
    ) {
        for ev in events {
            match ev {
                BattleEvent::SkillCast {
                    actor, skill_id, ..
                } => {
                    let st = self.side_mut(actor.side);
                    if actor.slot >= 5 || data.pet_skill(skill_id).is_some() {
                        st.pet_skills_cast += 1;
                        *self.pet_skill_casts.entry(skill_id.clone()).or_insert(0) += 1;
                    } else {
                        st.hero_skills_cast += 1;
                        *self.hero_skill_casts.entry(skill_id.clone()).or_insert(0) += 1;
                    }
                }
                BattleEvent::ArtifactCast {
                    actor,
                    artifact_id,
                    pvp_charge_consumed,
                    ..
                } => {
                    let st = self.side_mut(actor.side);
                    st.artifacts_cast += 1;
                    if *pvp_charge_consumed {
                        st.pvp_artifact_charges_spent += 1;
                    }
                    *self.artifact_casts.entry(artifact_id.clone()).or_insert(0) += 1;
                    self.artifact_casts_by_side
                        .push((actor.side, artifact_id.clone()));
                }
                BattleEvent::DamageDealt {
                    actor,
                    target,
                    amount,
                    shield_absorbed,
                    ..
                } => {
                    // Ignore self-inflicted end-of-turn DoTs for attacker credit
                    if actor.side != target.side {
                        let dmg = (*amount as u64).saturating_add(*shield_absorbed as u64);
                        let st = self.side_mut(actor.side);
                        st.total_damage_dealt = st.total_damage_dealt.saturating_add(dmg);
                        st.shield_absorbed_by_enemy = st
                            .shield_absorbed_by_enemy
                            .saturating_add(*shield_absorbed as u64);
                        if actor.slot >= 5 {
                            st.pet_damage_dealt = st.pet_damage_dealt.saturating_add(dmg);
                        } else {
                            st.hero_damage_dealt = st.hero_damage_dealt.saturating_add(dmg);
                        }
                    }
                }
                BattleEvent::Healed { actor, amount, .. } => {
                    let st = self.side_mut(actor.side);
                    st.total_healing_done = st.total_healing_done.saturating_add(*amount as u64);
                }
                BattleEvent::Revived {
                    actor,
                    target,
                    hp_restored,
                } => {
                    let st = self.side_mut(target.side);
                    st.total_healing_done =
                        st.total_healing_done.saturating_add(*hp_restored as u64);
                    if actor == target && target.slot >= 5 {
                        st.blessed_revives_triggered += 1;
                    } else {
                        st.revives_count += 1;
                    }
                }
                BattleEvent::RageChanged { target, delta } => {
                    if *delta < 0 {
                        let opp = match target.side {
                            BattleSide::TeamA => BattleSide::TeamB,
                            BattleSide::TeamB => BattleSide::TeamA,
                        };
                        let st = self.side_mut(opp);
                        st.rage_drained_from_enemy = st
                            .rage_drained_from_enemy
                            .saturating_add(delta.unsigned_abs() as u64);
                    }
                }
                BattleEvent::StatusApplied {
                    actor,
                    status_key,
                    resisted,
                    ..
                } => {
                    // Count primary seal attempts only (skip bonus talent riders `seal_artifact` /
                    // `seal_medicine` emitted on an already-counted successful primary seal).
                    if matches!(
                        status_key.as_str(),
                        "seal_both"
                            | "seal_magic_and_shred"
                            | "seal_magic_artifact_and_shred"
                            | "chaos"
                    ) {
                        let st = self.side_mut(actor.side);
                        st.seals_attempted += 1;
                        if !resisted {
                            st.seals_landed += 1;
                        }
                    }
                }
                BattleEvent::StatusCleansed {
                    actor,
                    removed_keys,
                    ..
                } => {
                    if !removed_keys.is_empty() {
                        self.side_mut(actor.side).cleanses_performed += 1;
                    }
                }
                BattleEvent::MedicineApplied {
                    actor,
                    medicine_id,
                    reduction_pct,
                    ..
                } => {
                    let st = self.side_mut(actor.side);
                    st.medicines_used += 1;
                    if *reduction_pct > 0 {
                        st.medicine_resistance_triggers += 1;
                    }
                    *self.medicine_uses.entry(medicine_id.clone()).or_insert(0) += 1;
                }
                BattleEvent::MedicineResisted {
                    actor,
                    fully_negated,
                    ..
                } => {
                    let st = self.side_mut(actor.side);
                    st.medicine_resistance_triggers += 1;
                    if *fully_negated {
                        st.medicine_fully_negated += 1;
                    }
                }
                BattleEvent::PetSummoned { owner, .. } => {
                    self.side_mut(owner.side).pets_summoned_in_battle += 1;
                }
                BattleEvent::UnitDefeated { unit } => {
                    let victim_side = self.side_mut(unit.side);
                    if unit.slot >= 5 {
                        victim_side.pets_defeated += 1;
                    } else {
                        victim_side.heroes_defeated += 1;
                    }
                    let killer_side = match unit.side {
                        BattleSide::TeamA => BattleSide::TeamB,
                        BattleSide::TeamB => BattleSide::TeamA,
                    };
                    let ks = self.side_mut(killer_side);
                    if ks.first_kill_turn.is_none() {
                        ks.first_kill_turn = Some(turn);
                    }
                }
                _ => {}
            }
        }

        if let Some(eng) = engine_for_alive_counts {
            let mut a_heroes = 0i32;
            let mut b_heroes = 0i32;
            for slot in 0..5u8 {
                if eng
                    .unit(UnitRef {
                        side: BattleSide::TeamA,
                        slot,
                    })
                    .is_some_and(|u| u.alive)
                {
                    a_heroes += 1;
                }
                if eng
                    .unit(UnitRef {
                        side: BattleSide::TeamB,
                        slot,
                    })
                    .is_some_and(|u| u.alive)
                {
                    b_heroes += 1;
                }
            }
            self.max_hero_deficit_a = self.max_hero_deficit_a.max(b_heroes - a_heroes);
            self.max_hero_deficit_b = self.max_hero_deficit_b.max(a_heroes - b_heroes);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn finalize(
        mut self,
        engine: &BattleEngine,
        battle_id: u64,
        seed: u64,
        turns: u16,
        winner: Option<BattleSide>,
        decided_by_turn_cap: bool,
        replay_digest_hex: Option<String>,
    ) -> SingleBattleTelemetry {
        for side in [BattleSide::TeamA, BattleSide::TeamB] {
            let mut surv_h = 0usize;
            let mut surv_p = 0usize;
            let mut hp_sum = 0.0f64;
            for slot in 0..10u8 {
                if let Some(u) = engine.unit(UnitRef { side, slot }) {
                    if u.alive {
                        if u.is_pet {
                            surv_p += 1;
                        } else {
                            surv_h += 1;
                        }
                        hp_sum += u.hp as f64 / u.stats.hp.max(1) as f64;
                    }
                }
            }
            let st = self.side_mut(side);
            st.surviving_heroes = surv_h;
            st.surviving_pets = surv_p;
            st.surviving_hp_pct_sum = (hp_sum * 1000.0).round() / 1000.0;
        }

        let comeback_win = match winner {
            Some(BattleSide::TeamA) => self.max_hero_deficit_a >= 2,
            Some(BattleSide::TeamB) => self.max_hero_deficit_b >= 2,
            None => false,
        };

        SingleBattleTelemetry {
            battle_id,
            seed,
            turns,
            winner,
            decided_by_turn_cap,
            comeback_win,
            team_a: self.team_a,
            team_b: self.team_b,
            hero_skill_casts: self.hero_skill_casts,
            pet_skill_casts: self.pet_skill_casts,
            artifact_casts: self.artifact_casts,
            artifact_casts_by_side: self.artifact_casts_by_side,
            medicine_uses: self.medicine_uses,
            replay_digest_hex,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ArtifactContributionStat {
    pub casts: u64,
    pub wins_when_cast: u64,
    pub winrate_when_cast_pct: f64,
    pub win_delta_pct: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArenaBatchReport {
    pub battles_simulated: usize,
    pub team_a_wins: usize,
    pub team_b_wins: usize,
    pub draws: usize,
    pub team_a_winrate_pct: f64,
    pub avg_turns: f64,
    pub avg_first_kill_turn: f64,
    pub turn_cap_decisions: usize,
    pub comeback_rate_pct: f64,
    pub avg_hero_skills_per_battle: f64,
    pub avg_pet_skills_per_battle: f64,
    pub avg_artifacts_per_battle: f64,
    pub avg_medicines_per_battle: f64,
    pub avg_medicine_resistance_triggers: f64,
    pub avg_in_battle_pet_summons: f64,
    pub avg_blessed_revives_per_battle: f64,
    pub avg_pet_damage_share_pct: f64,
    pub seal_hit_rate_pct: f64,
    pub hero_skill_counts: BTreeMap<String, u64>,
    pub pet_skill_counts: BTreeMap<String, u64>,
    pub medicine_counts: BTreeMap<String, u64>,
    pub artifact_stats: BTreeMap<String, ArtifactContributionStat>,
    pub replays_verified: usize,
}

pub fn aggregate_batch_telemetry(
    results: &[SingleBattleTelemetry],
    replays_verified: usize,
) -> ArenaBatchReport {
    let n = results.len();
    let nf = n.max(1) as f64;

    let mut team_a_wins = 0usize;
    let mut team_b_wins = 0usize;
    let mut draws = 0usize;
    let mut total_turns = 0u64;
    let mut turn_cap_decisions = 0usize;
    let mut comebacks = 0usize;
    let mut first_kill_sum = 0u64;
    let mut first_kill_cnt = 0u64;

    let mut hero_skills_total = 0u64;
    let mut pet_skills_total = 0u64;
    let mut artifacts_total = 0u64;
    let mut medicines_total = 0u64;
    let mut med_res_total = 0u64;
    let mut pet_summons_total = 0u64;
    let mut blessed_total = 0u64;
    let mut total_dmg = 0u64;
    let mut pet_dmg = 0u64;
    let mut seals_att = 0u64;
    let mut seals_hit = 0u64;

    let mut hero_skill_counts: BTreeMap<String, u64> = BTreeMap::new();
    let mut pet_skill_counts: BTreeMap<String, u64> = BTreeMap::new();
    let mut medicine_counts: BTreeMap<String, u64> = BTreeMap::new();
    let mut art_raw: BTreeMap<String, (u64, u64)> = BTreeMap::new();

    for r in results {
        total_turns += r.turns as u64;
        if r.decided_by_turn_cap {
            turn_cap_decisions += 1;
        }
        if r.comeback_win {
            comebacks += 1;
        }
        match r.winner {
            Some(BattleSide::TeamA) => team_a_wins += 1,
            Some(BattleSide::TeamB) => team_b_wins += 1,
            None => draws += 1,
        }
        let fk = match (r.team_a.first_kill_turn, r.team_b.first_kill_turn) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        if let Some(t) = fk {
            first_kill_sum += t as u64;
            first_kill_cnt += 1;
        }

        for s in [&r.team_a, &r.team_b] {
            hero_skills_total += s.hero_skills_cast as u64;
            pet_skills_total += s.pet_skills_cast as u64;
            artifacts_total += s.artifacts_cast as u64;
            medicines_total += s.medicines_used as u64;
            med_res_total += s.medicine_resistance_triggers as u64;
            pet_summons_total += s.pets_summoned_in_battle as u64;
            blessed_total += s.blessed_revives_triggered as u64;
            total_dmg = total_dmg.saturating_add(s.total_damage_dealt);
            pet_dmg = pet_dmg.saturating_add(s.pet_damage_dealt);
            seals_att += s.seals_attempted as u64;
            seals_hit += s.seals_landed as u64;
        }

        for (k, v) in &r.hero_skill_casts {
            *hero_skill_counts.entry(k.clone()).or_insert(0) += *v;
        }
        for (k, v) in &r.pet_skill_casts {
            *pet_skill_counts.entry(k.clone()).or_insert(0) += *v;
        }
        for (k, v) in &r.medicine_uses {
            *medicine_counts.entry(k.clone()).or_insert(0) += *v;
        }
        for (side, aid) in &r.artifact_casts_by_side {
            let entry = art_raw.entry(aid.clone()).or_insert((0, 0));
            entry.0 += 1;
            if r.winner == Some(*side) {
                entry.1 += 1;
            }
        }
    }

    let decided = (team_a_wins + team_b_wins).max(1) as f64;
    let r2 = |v: f64| (v * 100.0).round() / 100.0;

    let mut artifact_stats = BTreeMap::new();
    for (aid, (casts, wins)) in art_raw {
        let wr = if casts > 0 {
            (wins as f64 / casts as f64) * 100.0
        } else {
            0.0
        };
        artifact_stats.insert(
            aid,
            ArtifactContributionStat {
                casts,
                wins_when_cast: wins,
                winrate_when_cast_pct: r2(wr),
                win_delta_pct: r2(if casts > 0 { wr - 50.0 } else { 0.0 }),
            },
        );
    }

    ArenaBatchReport {
        battles_simulated: n,
        team_a_wins,
        team_b_wins,
        draws,
        team_a_winrate_pct: r2((team_a_wins as f64 / decided) * 100.0),
        avg_turns: r2(total_turns as f64 / nf),
        avg_first_kill_turn: r2(if first_kill_cnt > 0 {
            first_kill_sum as f64 / first_kill_cnt as f64
        } else {
            0.0
        }),
        turn_cap_decisions,
        comeback_rate_pct: r2((comebacks as f64 / nf) * 100.0),
        avg_hero_skills_per_battle: r2(hero_skills_total as f64 / nf),
        avg_pet_skills_per_battle: r2(pet_skills_total as f64 / nf),
        avg_artifacts_per_battle: r2(artifacts_total as f64 / nf),
        avg_medicines_per_battle: r2(medicines_total as f64 / nf),
        avg_medicine_resistance_triggers: r2(med_res_total as f64 / nf),
        avg_in_battle_pet_summons: r2(pet_summons_total as f64 / nf),
        avg_blessed_revives_per_battle: r2(blessed_total as f64 / nf),
        avg_pet_damage_share_pct: r2(if total_dmg > 0 {
            (pet_dmg as f64 / total_dmg as f64) * 100.0
        } else {
            0.0
        }),
        seal_hit_rate_pct: r2(if seals_att > 0 {
            (seals_hit as f64 / seals_att as f64) * 100.0
        } else {
            0.0
        }),
        hero_skill_counts,
        pet_skill_counts,
        medicine_counts,
        artifact_stats,
        replays_verified,
    }
}
