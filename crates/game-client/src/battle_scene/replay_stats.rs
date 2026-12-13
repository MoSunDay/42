//! Pure Tactical Match Telemetry & Heuristic Oracle Win-Probability / Turning-Point Evaluator.

use shared_proto::{BattleEvent, BattleSide, BattleSnapshot};

#[derive(Debug, Clone, Default)]
pub struct SideTacticalTotals {
    pub damage_dealt: u64,
    pub heal_done: u64,
    pub seals_attempted: u32,
    pub seals_landed: u32,
    pub artifacts_cast: u32,
    pub med_resisted: u32,
}

#[derive(Debug, Clone, Default)]
pub struct MatchTacticalStats {
    pub ally: SideTacticalTotals,
    pub enemy: SideTacticalTotals,
}

/// Pure heuristic evaluator estimating ally win probability (`5.0 ..= 95.0`) from a battle snapshot.
pub fn evaluate_side_win_prob_pct(snap: &BattleSnapshot, self_side: BattleSide) -> f32 {
    let side_score = |side: BattleSide| -> f32 {
        let mut score = 0.0f32;
        for u in snap.units.iter().filter(|u| u.unit_ref.side == side) {
            if !u.alive {
                continue;
            }
            let base = if u.is_pet { 0.55 } else { 1.0 };
            let hp_ratio = (u.hp as f32 / u.max_hp.max(1) as f32).clamp(0.0, 1.0);
            let shield_ratio = (u.shield as f32 / u.max_hp.max(1) as f32).clamp(0.0, 0.5);
            let sealed_pen = if u.statuses.iter().any(|s| {
                matches!(
                    s.key.as_str(),
                    "seal_magic" | "seal_magic_and_shred" | "seal_both" | "chaos"
                )
            }) {
                0.78
            } else {
                1.0
            };
            score += base * (0.45 + 0.55 * hp_ratio + 0.35 * shield_ratio) * sealed_pen;
        }
        score
    };

    let ally = side_score(self_side);
    let enemy_side = match self_side {
        BattleSide::TeamA => BattleSide::TeamB,
        BattleSide::TeamB => BattleSide::TeamA,
    };
    let enemy = side_score(enemy_side);
    if ally <= 0.0 && enemy <= 0.0 {
        return 50.0;
    }
    let diff = ally - enemy;
    let total = (ally + enemy).max(1.0);
    (50.0 + (diff / total) * 45.0).clamp(5.0, 95.0)
}

/// Pure accumulator updating full-dimensional Ally vs Enemy combat telemetry from a turn's `BattleEvent`s.
pub fn accumulate_turn_tactical_stats(
    stats: &mut MatchTacticalStats,
    events: &[BattleEvent],
    self_side: BattleSide,
) {
    for ev in events {
        match ev {
            BattleEvent::DamageDealt { actor, amount, .. } => {
                let b = if actor.side == self_side {
                    &mut stats.ally
                } else {
                    &mut stats.enemy
                };
                b.damage_dealt += u64::from(*amount);
            }
            BattleEvent::Healed { actor, amount, .. } => {
                let b = if actor.side == self_side {
                    &mut stats.ally
                } else {
                    &mut stats.enemy
                };
                b.heal_done += u64::from(*amount);
            }
            BattleEvent::Revived {
                actor, hp_restored, ..
            } => {
                let b = if actor.side == self_side {
                    &mut stats.ally
                } else {
                    &mut stats.enemy
                };
                b.heal_done += u64::from(*hp_restored);
            }
            BattleEvent::StatusApplied {
                actor,
                status_key,
                resisted,
                ..
            } if status_key.contains("seal") || status_key == "chaos" => {
                let b = if actor.side == self_side {
                    &mut stats.ally
                } else {
                    &mut stats.enemy
                };
                b.seals_attempted += 1;
                if !*resisted {
                    b.seals_landed += 1;
                }
            }
            BattleEvent::ArtifactCast { actor, .. } => {
                let b = if actor.side == self_side {
                    &mut stats.ally
                } else {
                    &mut stats.enemy
                };
                b.artifacts_cast += 1;
            }
            BattleEvent::MedicineResisted { target, .. } => {
                let b = if target.side == self_side {
                    &mut stats.ally
                } else {
                    &mut stats.enemy
                };
                b.med_resisted += 1;
            }
            _ => {}
        }
    }
}

pub fn derive_turning_point_note(delta_v: f32, turn: u16) -> Option<String> {
    if delta_v <= -8.0 {
        Some(format!(
            "第 {turn} 回合关键失误/劣势转折（ΔV {delta_v:.1}%）：我方血线或控场受损较重，建议提前挂保护、配速解封或留怒保命"
        ))
    } else if delta_v >= 10.0 {
        Some(format!(
            "第 {turn} 回合高能优势转折（ΔV +{delta_v:.1}%）：成功打穿敌方防线，建议顺势守尸控怒扩大胜势"
        ))
    } else {
        None
    }
}
