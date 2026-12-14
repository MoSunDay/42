//! Full-party cooperative daily activity settlement (`star_mansions`, `hexagram_trials`,
//! `dao_sparring`, `nine_heavens_tower`).
//!
//! Ensures every `Following` teammate receives independent ACID daily-quota deduction,
//! authoritative `loot_tables.toml` rewards, XianGuide progress, `ActivityFeedback`, and fresh
//! `CharSnapshot`; teammates with 0 remaining daily charges seamlessly assist without blocking.

use std::sync::Arc;

use game_data::GameData;
use shared_proto::{GameErrorCode, ServerMsg};

use crate::auth::AuthCharService;
use crate::daily::DailyQuotaService;
use crate::db::{Database, DbError};
use crate::loot::{tx_dispatch_loot_table, LootContext};
use crate::net::gateway::GatewayState;

/// Outcome of settling one following teammate after a squad victory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TeammateDailyOutcome {
    Rewarded {
        rewards_summary: Vec<String>,
        used_today: u16,
        daily_limit: u16,
    },
    AssistedNoQuota,
}

/// Atomically deduct 1 daily charge and grant authoritative loot for a following teammate,
/// or mark `AssistedNoQuota` if their daily quota for `activity_id` is already exhausted.
pub fn settle_teammate_daily_clear(
    db: &Database,
    data: &GameData,
    daily: &DailyQuotaService,
    member_cid: u64,
    activity_id: &str,
    seed: u64,
) -> Result<TeammateDailyOutcome, DbError> {
    let Some(spec) = data.activity(activity_id) else {
        return Ok(TeammateDailyOutcome::AssistedNoQuota);
    };
    let today = daily.current_day();
    let table_id = spec.loot_table_id.clone();

    db.with_immediate_tx(|tx| {
        match DailyQuotaService::consume_quota_in_tx(tx, data, member_cid, activity_id, 1, true, today) {
            Ok(quota) => {
                let lctx = LootContext::new(
                    activity_id,
                    seed ^ member_cid.wrapping_mul(0x9E37_79B9_7F4A_7C15),
                );
                let loot = tx_dispatch_loot_table(tx, data, member_cid, &table_id, lctx)?;
                Ok(TeammateDailyOutcome::Rewarded {
                    rewards_summary: loot.summary_lines,
                    used_today: quota.used_today,
                    daily_limit: quota.daily_limit,
                })
            }
            Err(DbError::Domain {
                code: GameErrorCode::DailyQuotaExhausted,
                ..
            }) => Ok(TeammateDailyOutcome::AssistedNoQuota),
            Err(e) => Err(e),
        }
    })
}

/// Settle & notify every non-leader `Following` teammate after the leader completes a daily clear.
pub async fn settle_and_notify_following_teammates(
    state: &Arc<GatewayState>,
    leader_cid: u64,
    party_member_ids: &[u64],
    activity_id: &str,
    base_summary: &str,
    seed: u64,
) {
    let activity_name = state
        .data
        .activity(activity_id)
        .map(|s| s.name.as_str())
        .unwrap_or(activity_id);

    for &member_cid in party_member_ids {
        if member_cid == leader_cid {
            continue;
        }
        let outcome = settle_teammate_daily_clear(
            &state.db,
            &state.data,
            &state.daily,
            member_cid,
            activity_id,
            seed,
        );
        match outcome {
            Ok(TeammateDailyOutcome::Rewarded {
                rewards_summary,
                used_today,
                daily_limit,
            }) => {
                let _ = crate::guide_adapter::emit_and_notify(
                    &state.db,
                    &state.data,
                    &state.sessions,
                    member_cid,
                    xianguide::GuideDomainEvent::ActivityProgressed {
                        activity_id: activity_id.to_string(),
                        progress_steps: used_today as u32,
                        won: true,
                    },
                );
                let fb = ServerMsg::ActivityFeedback {
                    activity_id: activity_id.to_string(),
                    summary: format!(
                        "队伍协同完成「{activity_name}」（今日 {used_today}/{daily_limit}）· {base_summary}"
                    ),
                    rewards_summary,
                };
                state.world.send_to_char(member_cid, fb);
                if let Ok(snap) = AuthCharService::build_char_snapshot_at_day(
                    &state.db,
                    &state.data,
                    member_cid,
                    state.daily.current_day(),
                ) {
                    state
                        .world
                        .send_to_char(member_cid, ServerMsg::CharSnapshot(Box::new(snap)));
                }
            }
            Ok(TeammateDailyOutcome::AssistedNoQuota) => {
                let fb = ServerMsg::ActivityFeedback {
                    activity_id: activity_id.to_string(),
                    summary: format!(
                        "助战无损完成「{activity_name}」（今日配额已满，未扣次数）· {base_summary}"
                    ),
                    rewards_summary: vec!["助战义气（无损）".into()],
                };
                state.world.send_to_char(member_cid, fb);
            }
            Err(_) => {
                let fb = ServerMsg::ActivityFeedback {
                    activity_id: activity_id.to_string(),
                    summary: base_summary.to_string(),
                    rewards_summary: Vec::new(),
                };
                state.world.send_to_char(member_cid, fb);
            }
        }
    }
}
