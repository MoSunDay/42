//! Unified authoritative battle vigor settlement bus (`win => gain`, `loss => penalty`).

mod types;
pub use types::{
    allocate_activity_battle_id, battle_kind_key, battle_kind_label,
    drain_suspicious_vigor_signals, to_vigor_changed_msg, BattleVigorBatch,
    SettledCharVigor, SuspiciousVigorSignal,
};

use std::collections::HashSet;

use game_data::{ChallengeStar, DialogueChallengeKind, GameData};
use xianlife::ports::{is_pvp_battle_kind, BattleKind, BattleVigorEvent};
use xianlife::vigor::settle_battle_vigor;
use xiantier::{compute_reward_scale, scale_vigor_gain, RewardScaleSpec};

use crate::db::{now_unix_ms, params, Database, DbError, TursoTx};
use crate::life_adapter::{
    cached_life_spec, ensure_life_profile_in_tx, load_vigor_state_in_tx, unix_ms_to_day_key,
};

use types::{format_summary_line, push_suspicious_signal};

const TWENTY_FOUR_HOURS_MS: i64 = 86_400_000;

/// Settle battle vigor for all winners & losers inside an existing immediate transaction.
/// Strictly idempotent per `(battle_id, char_id)` via `life_vigor_logs` uniqueness.
pub fn apply_battle_vigor_settlement_in_tx(
    tx: &TursoTx<'_>,
    data: &GameData,
    batch: &BattleVigorBatch,
) -> Result<Vec<SettledCharVigor>, DbError> {
    apply_battle_vigor_settlement_in_tx_scaled(tx, data, batch, None)
}

/// Apply battle vigor settlement with an optional `crates/xiantier` star reward scale
/// (scales victory vigor gain smoothly while leaving defeat deductions untouched).
pub fn apply_battle_vigor_settlement_in_tx_scaled(
    tx: &TursoTx<'_>,
    data: &GameData,
    batch: &BattleVigorBatch,
    star_scale: Option<&RewardScaleSpec>,
) -> Result<Vec<SettledCharVigor>, DbError> {
    let spec = cached_life_spec(data);
    let now_ms = now_unix_ms();
    let day_key = unix_ms_to_day_key(now_ms);
    let cutoff_24h = now_ms.saturating_sub(TWENTY_FOUR_HOURS_MS);
    let kind_str = battle_kind_key(batch.battle_kind);
    let is_pvp = is_pvp_battle_kind(batch.battle_kind);

    let mut settled = Vec::with_capacity(batch.winners.len() + batch.losers.len());
    let mut visited = HashSet::new();

    let primary_loser = batch.losers.first().copied();
    let primary_winner = batch.winners.first().copied();

    let participants = batch
        .winners
        .iter()
        .map(|&cid| (cid, true, primary_loser))
        .chain(batch.losers.iter().map(|&cid| (cid, false, primary_winner)));

    for (char_id, won, opponent_opt) in participants {
        if char_id == 0 || !visited.insert(char_id) {
            continue;
        }
        // Idempotency guard: never double-apply for the same (battle_id, char_id)
        let already: i64 = tx.query_row(
            "SELECT COUNT(1) FROM life_vigor_logs WHERE battle_id = ?1 AND char_id = ?2",
            params![batch.battle_id as i64, char_id as i64],
            |r| r.get(0),
        )?;
        if already > 0 {
            continue;
        }
        if !ensure_life_profile_in_tx(tx, spec, char_id, day_key, now_ms)? {
            continue;
        }
        let Some(state) = load_vigor_state_in_tx(tx, char_id)? else {
            continue;
        };

        let same_opp_wins_24h = if won && is_pvp {
            if let Some(opp_id) = opponent_opt {
                let cnt: i64 = tx.query_row(
                    "SELECT COUNT(1) FROM life_vigor_logs
                     WHERE char_id = ?1 AND opponent_char_id = ?2 AND won = 1 AND created_at >= ?3",
                    params![char_id as i64, opp_id as i64, cutoff_24h],
                    |r| r.get(0),
                )?;
                cnt.max(0) as u32
            } else {
                0
            }
        } else {
            0
        };

        let event = BattleVigorEvent {
            battle_id: batch.battle_id,
            char_id,
            opponent_char_id: opponent_opt,
            battle_kind: batch.battle_kind,
            won,
            total_turns: batch.total_turns,
            loser_retreated: batch.loser_retreated,
            same_opponent_wins_24h: same_opp_wins_24h,
            current_day_key: day_key,
        };
        let mut outcome = settle_battle_vigor(spec, &state, &event);
        if won && outcome.actual_delta > 0 {
            if let Some(sc) = star_scale {
                let base_gain = outcome.actual_delta as u32;
                let before_vigor = outcome.next_state.current_vigor.saturating_sub(base_gain);
                let before_daily = outcome.next_state.daily_vigor_gained.saturating_sub(base_gain);
                let desired = scale_vigor_gain(base_gain, sc);
                let next_vigor = before_vigor.saturating_add(desired).min(spec.vigor.max);
                let actual = next_vigor.saturating_sub(before_vigor);
                outcome.next_state.current_vigor = next_vigor;
                outcome.next_state.daily_vigor_gained = before_daily.saturating_add(actual);
                outcome.actual_delta = actual as i32;
            }
        }

        tx.execute(
            "UPDATE character_life_profiles
             SET vigor = ?1, daily_vigor_gained = ?2, daily_vigor_day_key = ?3,
                 version = version + 1, updated_at = ?4
             WHERE char_id = ?5",
            params![
                outcome.next_state.current_vigor as i64,
                outcome.next_state.daily_vigor_gained as i64,
                outcome.next_state.daily_vigor_day_key as i64,
                now_ms,
                char_id as i64
            ],
        )?;

        tx.execute(
            "INSERT INTO life_vigor_logs (
                battle_id, char_id, opponent_char_id, battle_kind, won, delta,
                vigor_after, suspicious_flag, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                batch.battle_id as i64,
                char_id as i64,
                opponent_opt.map(|id| id as i64),
                kind_str,
                if won { 1i64 } else { 0i64 },
                outcome.actual_delta as i64,
                outcome.next_state.current_vigor as i64,
                if outcome.suspicious_win_trade { 1i64 } else { 0i64 },
                now_ms
            ],
        )?;

        if outcome.suspicious_win_trade {
            push_suspicious_signal(SuspiciousVigorSignal {
                battle_id: batch.battle_id,
                char_id,
                opponent_char_id: opponent_opt,
                same_opp_wins_24h,
                quick_retreat: batch.total_turns < spec.vigor.pvp_quick_retreat_min_turns && batch.loser_retreated,
                battle_kind: kind_str.to_string(),
            });
            tx.execute(
                "INSERT INTO audit_logs (action_type, actor_char_id, entity_id, detail_json, created_at)
                 VALUES ('life_vigor_win_trade_suspect', ?1, ?2, ?3, ?4)",
                params![
                    char_id as i64,
                    batch.battle_id as i64,
                    format!(
                        r#"{{"battle_kind":"{}","opponent":{:?},"same_opp_24h":{},"turns":{},"retreat":{}}}"#,
                        kind_str, opponent_opt, same_opp_wins_24h, batch.total_turns, batch.loser_retreated
                    ),
                    now_ms
                ],
            )?;
        }

        let (reason, summary_line) = format_summary_line(batch.battle_kind, won, &outcome, spec.vigor.max);
        settled.push(SettledCharVigor {
            char_id,
            won,
            outcome,
            reason,
            summary_line,
            max_vigor: spec.vigor.max,
        });
    }

    Ok(settled)
}

/// Convenience wrapper opening its own atomic immediate transaction for battle vigor settlement.
pub fn apply_battle_vigor_settlement(
    db: &Database,
    data: &GameData,
    batch: &BattleVigorBatch,
) -> Result<Vec<SettledCharVigor>, DbError> {
    apply_battle_vigor_settlement_scaled(db, data, batch, None)
}

pub fn apply_battle_vigor_settlement_scaled(
    db: &Database,
    data: &GameData,
    batch: &BattleVigorBatch,
    star_scale: Option<&RewardScaleSpec>,
) -> Result<Vec<SettledCharVigor>, DbError> {
    let settled = db.with_immediate_tx(|tx| {
        apply_battle_vigor_settlement_in_tx_scaled(tx, data, batch, star_scale)
    })?;
    let now_ms = crate::db::now_unix_ms();
    for entry in &settled {
        if entry.outcome.actual_delta > 0 {
            let _ = crate::guide_adapter::record_domain_event(
                db,
                data,
                entry.char_id,
                &xianguide::GuideDomainEvent::VigorEarned {
                    delta: entry.outcome.actual_delta as u32,
                    total_vigor: entry.outcome.next_state.current_vigor,
                },
                now_ms,
            );
        }
    }
    Ok(settled)
}

/// Convenience helper for single-player or party PVE outcomes.
pub fn settle_pve_vigor(
    db: &Database,
    data: &GameData,
    kind_tag: u64,
    battle_kind: BattleKind,
    char_ids: &[u64],
    won: bool,
    total_turns: u16,
) -> Result<Vec<SettledCharVigor>, DbError> {
    let anchor = char_ids.first().copied().unwrap_or(0);
    let battle_id = allocate_activity_battle_id(kind_tag, anchor);
    let batch = if won {
        BattleVigorBatch {
            battle_id,
            battle_kind,
            total_turns,
            loser_retreated: false,
            winners: char_ids.to_vec(),
            losers: Vec::new(),
        }
    } else {
        BattleVigorBatch {
            battle_id,
            battle_kind,
            total_turns,
            loser_retreated: false,
            winners: Vec::new(),
            losers: char_ids.to_vec(),
        }
    };
    apply_battle_vigor_settlement(db, data, &batch)
}

/// Star-aware PVE battle vigor settlement helper (applies `vigor_mult_bps` on victories only).
#[allow(clippy::too_many_arguments)]
pub fn settle_pve_vigor_with_star(
    db: &Database,
    data: &GameData,
    kind_tag: u64,
    battle_kind: BattleKind,
    char_ids: &[u64],
    won: bool,
    total_turns: u16,
    star_ctx: Option<(DialogueChallengeKind, ChallengeStar)>,
) -> Result<Vec<SettledCharVigor>, DbError> {
    let anchor = char_ids.first().copied().unwrap_or(0);
    let battle_id = allocate_activity_battle_id(kind_tag, anchor);
    let batch = if won {
        BattleVigorBatch {
            battle_id,
            battle_kind,
            total_turns,
            loser_retreated: false,
            winners: char_ids.to_vec(),
            losers: Vec::new(),
        }
    } else {
        BattleVigorBatch {
            battle_id,
            battle_kind,
            total_turns,
            loser_retreated: false,
            winners: Vec::new(),
            losers: char_ids.to_vec(),
        }
    };
    let scale = star_ctx.and_then(|(k, s)| compute_reward_scale(data, k, s).ok());
    apply_battle_vigor_settlement_scaled(db, data, &batch, scale.as_ref())
}
