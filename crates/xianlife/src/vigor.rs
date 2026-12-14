//! Pure-functional all-battle vigor engine (`win => gain`, `loss => penalty`),
//! anti-win-trading decay ladder, daily soft cap, and craft vigor consumption.

use crate::error::LifeError;
use crate::ports::{
    is_pvp_battle_kind, BattleVigorEvent, BattleVigorOutcome, VigorState,
    VigorTalismanCraftOutcome, VigorTalismanUseOutcome,
};
use crate::spec::{
    find_battle_vigor_rule, DailyGainSoftCapStep, LifeSkillSpec, PvpOpponentDecayStep,
};
use crate::BPS_SCALE;

/// Pure constructor for a brand-new character starting vigor state (`starter = 120`).
pub const fn starter_vigor_state(spec: &LifeSkillSpec, current_day_key: u32) -> VigorState {
    VigorState {
        current_vigor: spec.vigor.starter,
        daily_vigor_gained: 0,
        daily_vigor_day_key: current_day_key,
        daily_talisman_used: 0,
        daily_talisman_day_key: current_day_key,
    }
}

/// Pure daily battle-vigor gain window rollover without mutating talisman counters.
pub const fn reset_daily_vigor_window_if_needed(
    state: &VigorState,
    current_day_key: u32,
) -> VigorState {
    if state.daily_vigor_day_key == current_day_key {
        *state
    } else {
        VigorState {
            current_vigor: state.current_vigor,
            daily_vigor_gained: 0,
            daily_vigor_day_key: current_day_key,
            daily_talisman_used: state.daily_talisman_used,
            daily_talisman_day_key: state.daily_talisman_day_key,
        }
    }
}

/// Pure daily talisman usage window rollover without mutating battle-vigor counters.
pub const fn reset_daily_talisman_window_if_needed(
    state: &VigorState,
    current_day_key: u32,
) -> VigorState {
    if state.daily_talisman_day_key == current_day_key {
        *state
    } else {
        VigorState {
            current_vigor: state.current_vigor,
            daily_vigor_gained: state.daily_vigor_gained,
            daily_vigor_day_key: state.daily_vigor_day_key,
            daily_talisman_used: 0,
            daily_talisman_day_key: current_day_key,
        }
    }
}

fn scale_with_floor(amount: u32, scale_bps: u32, floor_gain: u32) -> u32 {
    let scaled = ((u64::from(amount) * u64::from(scale_bps)) / u64::from(BPS_SCALE)) as u32;
    let floor = floor_gain.max(1);
    if scale_bps == 0 {
        floor
    } else {
        scaled.max(floor)
    }
}

fn resolve_pvp_opponent_decay(
    steps: &[PvpOpponentDecayStep],
    nth_win_24h: u32,
) -> Option<&PvpOpponentDecayStep> {
    steps
        .iter()
        .find(|s| nth_win_24h <= s.max_wins_inclusive)
        .or_else(|| steps.last())
}

fn resolve_daily_soft_cap(
    steps: &[DailyGainSoftCapStep],
    daily_gained_so_far: u32,
) -> Option<&DailyGainSoftCapStep> {
    steps
        .iter()
        .find(|s| daily_gained_so_far < s.max_daily_gained_exclusive)
        .or_else(|| steps.last())
}

/// Pure all-battle vigor settlement:
/// - Any victory (`event.won == true`) yields positive vigor (`>= 1` unless already at `max`),
///   regulated by PVP quick-retreat detection, 24h same-opponent decay, and daily soft cap.
/// - Any defeat/retreat (`event.won == false`) deducts full `loss_penalty`, floored at `0`.
pub fn settle_battle_vigor(
    spec: &LifeSkillSpec,
    state: &VigorState,
    event: &BattleVigorEvent,
) -> BattleVigorOutcome {
    let base_state = reset_daily_vigor_window_if_needed(state, event.current_day_key);
    let (win_base, loss_penalty) = find_battle_vigor_rule(spec, event.battle_kind)
        .map(|r| (r.win_gain, r.loss_penalty))
        .unwrap_or((15, 10));

    if !event.won {
        let clamped_old = base_state.current_vigor.min(spec.vigor.max);
        let new_vigor = clamped_old.saturating_sub(loss_penalty).max(spec.vigor.min);
        let lost = clamped_old.saturating_sub(new_vigor);
        let next_state = VigorState {
            current_vigor: new_vigor,
            ..base_state
        };
        return BattleVigorOutcome {
            next_state,
            actual_delta: -(lost as i32),
            capped_at_max: false,
            suspicious_win_trade: false,
        };
    }

    let mut gain = win_base;
    let mut suspicious_win_trade = false;

    if is_pvp_battle_kind(event.battle_kind) {
        let is_quick_retreat = event.total_turns < spec.vigor.pvp_quick_retreat_min_turns
            && event.loser_retreated;
        if is_quick_retreat {
            suspicious_win_trade = true;
            gain = spec.vigor.pvp_quick_retreat_floor_gain.max(1);
        } else if event.opponent_char_id.is_some() {
            let nth_win = event.same_opponent_wins_24h.saturating_add(1);
            if nth_win >= 7 {
                suspicious_win_trade = true;
            }
            if let Some(step) =
                resolve_pvp_opponent_decay(&spec.vigor.pvp_same_opponent_decay, nth_win)
            {
                gain = scale_with_floor(gain, step.scale_bps, step.floor_gain);
            }
        }
    }

    if let Some(cap_step) =
        resolve_daily_soft_cap(&spec.vigor.daily_gain_soft_caps, base_state.daily_vigor_gained)
    {
        gain = scale_with_floor(gain, cap_step.scale_bps, cap_step.floor_gain);
    }
    gain = gain.max(1);

    let clamped_old = base_state.current_vigor.min(spec.vigor.max);
    let raw_next = clamped_old.saturating_add(gain);
    let capped_at_max = raw_next > spec.vigor.max || clamped_old >= spec.vigor.max;
    let new_vigor = raw_next.min(spec.vigor.max);
    let actual_gain = new_vigor.saturating_sub(clamped_old);

    let next_state = VigorState {
        current_vigor: new_vigor,
        daily_vigor_gained: base_state.daily_vigor_gained.saturating_add(actual_gain),
        ..base_state
    };

    BattleVigorOutcome {
        next_state,
        actual_delta: actual_gain as i32,
        capped_at_max,
        suspicious_win_trade,
    }
}

/// Pure vigor deduction required before executing any life-skill craft or taming action.
pub fn consume_vigor(state: &VigorState, cost: u32) -> Result<(VigorState, u32), LifeError> {
    if cost == 0 {
        return Err(LifeError::InvalidInput("精力消耗必须大于 0".into()));
    }
    if state.current_vigor < cost {
        return Err(LifeError::InsufficientVigor {
            required: cost,
            available: state.current_vigor,
        });
    }
    let next_state = VigorState {
        current_vigor: state.current_vigor - cost,
        ..*state
    };
    Ok((next_state, cost))
}

const MAX_TALISMAN_BATCH: u32 = 50;

/// Pure conversion of surplus battle vigor into tradable 凝精灵符 (`item_vigor_talisman`).
/// - Open to EVERY character regardless of life-skill profession.
/// - Enforces configured vigor loss (`100 -> 80`), silver ink fee, and zero life-skill score gain.
pub fn craft_vigor_talisman(
    spec: &LifeSkillSpec,
    state: &VigorState,
    count: u32,
    available_silver: u64,
) -> Result<VigorTalismanCraftOutcome, LifeError> {
    if count == 0 || count > MAX_TALISMAN_BATCH {
        return Err(LifeError::InvalidInput(format!(
            "单次凝炼凝精灵符数量必须为 1..={MAX_TALISMAN_BATCH}"
        )));
    }
    let cfg = &spec.vigor.talisman;
    let vigor_needed = cfg
        .craft_vigor_cost
        .checked_mul(count)
        .ok_or_else(|| LifeError::InvalidInput("精力消耗溢出".into()))?;
    let silver_needed = cfg
        .craft_silver_cost
        .checked_mul(u64::from(count))
        .ok_or_else(|| LifeError::InvalidInput("银两消耗溢出".into()))?;

    if state.current_vigor < vigor_needed {
        return Err(LifeError::InsufficientVigor {
            required: vigor_needed,
            available: state.current_vigor,
        });
    }
    if available_silver < silver_needed {
        return Err(LifeError::InsufficientSilver {
            required: silver_needed,
            available: available_silver,
        });
    }

    let next_state = VigorState {
        current_vigor: state.current_vigor - vigor_needed,
        ..*state
    };
    Ok(VigorTalismanCraftOutcome {
        next_state,
        vigor_spent: vigor_needed,
        silver_spent: silver_needed,
        talismans_crafted: count,
    })
}

/// Pure consumption of 凝精灵符 (`item_vigor_talisman`) to restore vigor within daily cap.
/// - Rejects use when vigor is already full (`VigorAlreadyFull`) to prevent wasted talismans.
/// - Enforces strict anti-monopoly daily usage cap (`daily_use_limit = 5`, `+400` vigor/day max).
pub fn use_vigor_talisman(
    spec: &LifeSkillSpec,
    state: &VigorState,
    count: u32,
    current_day_key: u32,
) -> Result<VigorTalismanUseOutcome, LifeError> {
    if count == 0 {
        return Err(LifeError::InvalidInput("使用凝精灵符数量必须大于 0".into()));
    }
    let cfg = &spec.vigor.talisman;
    let base = reset_daily_talisman_window_if_needed(state, current_day_key);

    if base.current_vigor >= spec.vigor.max {
        return Err(LifeError::VigorAlreadyFull {
            max_vigor: spec.vigor.max,
        });
    }
    let next_used = base.daily_talisman_used.saturating_add(count);
    if next_used > cfg.daily_use_limit {
        return Err(LifeError::DailyTalismanLimitReached {
            used: base.daily_talisman_used,
            daily_limit: cfg.daily_use_limit,
        });
    }

    let raw_restore = cfg
        .restore_vigor
        .checked_mul(count)
        .ok_or_else(|| LifeError::InvalidInput("精力恢复量溢出".into()))?;
    let new_vigor = base.current_vigor.saturating_add(raw_restore).min(spec.vigor.max);
    let actual_restored = new_vigor.saturating_sub(base.current_vigor);

    let next_state = VigorState {
        current_vigor: new_vigor,
        daily_talisman_used: next_used,
        daily_talisman_day_key: current_day_key,
        ..base
    };
    Ok(VigorTalismanUseOutcome {
        next_state,
        talismans_consumed: count,
        vigor_restored: actual_restored,
        daily_remaining_uses: cfg.daily_use_limit.saturating_sub(next_used),
    })
}
