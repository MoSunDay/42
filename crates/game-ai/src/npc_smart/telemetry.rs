//! Fair public-event telemetry tracker for high-star (`5★+`) 六十四卦 Sovereign AI.
//! Observes ONLY past `BattleEvent`s — NEVER inspects unrevealed opponent `pending_commands`.

use std::collections::BTreeMap;

use game_core::battle::{opposite_side, unit_key};
use serde::{Deserialize, Serialize};
use shared_proto::{BattleEvent, BattleSide, UnitRef};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PlayerTelemetryTracker {
    pub last_observed_turn: u16,
    /// Player units revived on the most recent turn (prime corpse-camp targets next turn).
    pub recently_revived_opponents: Vec<UnitRef>,
    /// Publicly estimated rage per opponent unit observed from `RageChanged` events.
    pub observed_opponent_rage_delta: BTreeMap<(u8, u8), i32>,
    /// Cumulative damage dealt by opponent to each of my units on the last turn.
    pub last_turn_damage_taken_by_my_units: BTreeMap<(u8, u8), u32>,
    /// My NPC unit that absorbed the heaviest player focus-fire last turn (pre-emptive shield/protect).
    pub predicted_player_focus_on_me: Option<UnitRef>,
    /// Opponent units observed acting fastest in prior turn (threat-tracking).
    pub observed_opponent_speed_order: Vec<UnitRef>,
}

impl PlayerTelemetryTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed ONLY the public `BattleEvent` stream from the just-finished turn.
    pub fn observe_turn(&mut self, my_side: BattleSide, turn: u16, events: &[BattleEvent]) {
        let opp_side = opposite_side(my_side);
        self.last_observed_turn = turn;
        self.recently_revived_opponents.clear();
        self.last_turn_damage_taken_by_my_units.clear();
        self.observed_opponent_speed_order.clear();

        for ev in events {
            match ev {
                BattleEvent::Revived { target, .. } if target.side == opp_side => {
                    if !self.recently_revived_opponents.contains(target) {
                        self.recently_revived_opponents.push(*target);
                    }
                }
                BattleEvent::DamageDealt {
                    actor,
                    target,
                    amount,
                    shield_absorbed,
                    ..
                } => {
                    if actor.side == opp_side
                        && !self.observed_opponent_speed_order.contains(actor)
                    {
                        self.observed_opponent_speed_order.push(*actor);
                    }
                    if target.side == my_side && actor.side == opp_side {
                        let entry = self
                            .last_turn_damage_taken_by_my_units
                            .entry(unit_key(*target))
                            .or_insert(0);
                        *entry = entry
                            .saturating_add(*amount)
                            .saturating_add(*shield_absorbed);
                    }
                }
                BattleEvent::SkillCast { actor, .. } | BattleEvent::ArtifactCast { actor, .. }
                    if actor.side == opp_side =>
                {
                    if !self.observed_opponent_speed_order.contains(actor) {
                        self.observed_opponent_speed_order.push(*actor);
                    }
                }
                BattleEvent::RageChanged { target, delta } if target.side == opp_side => {
                    let entry = self
                        .observed_opponent_rage_delta
                        .entry(unit_key(*target))
                        .or_insert(0);
                    *entry = entry.saturating_add(*delta as i32);
                }
                _ => {}
            }
        }

        self.predicted_player_focus_on_me = self
            .last_turn_damage_taken_by_my_units
            .iter()
            .max_by_key(|(_, &dmg)| dmg)
            .and_then(|(&(side_ord, slot), &dmg)| {
                if dmg > 0 {
                    let side = if side_ord == 0 {
                        BattleSide::TeamA
                    } else {
                        BattleSide::TeamB
                    };
                    Some(UnitRef { side, slot })
                } else {
                    None
                }
            });
    }
}
