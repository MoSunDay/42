//! Pure daily 10-distinct-NPC social dialogue quota evaluator.

use serde::{Deserialize, Serialize};

/// Hard daily cap: every player can engage in social dialogue with at most 10 distinct NPCs per day.
pub const MAX_DAILY_NPC_TALKS: u8 = 10;

/// Result of checking whether a player may start a social dialogue with `npc_id` today.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DailyTalkCheck {
    /// First social dialogue with this NPC today — consumes 1 of 10 daily slots and rolls random event.
    AllowNew {
        next_used_count: u8,
        remaining_after: u8,
    },
    /// Already conversed with this NPC today — allows repeat flavor chat without consuming another slot.
    RepeatSameNpcToday {
        used_count: u8,
        remaining: u8,
    },
    /// Player already conversed with 10 distinct NPCs today — blocks new social dialogue until reset.
    DailyLimitReached {
        used_count: u8,
        limit: u8,
        message_zh: String,
    },
}

/// Pure quota check against today's already-talked distinct `npc_id` list.
pub fn evaluate_daily_npc_talk(talked_today_ids: &[String], npc_id: &str) -> DailyTalkCheck {
    let used = talked_today_ids.len().min(u8::MAX as usize) as u8;
    if talked_today_ids.iter().any(|id| id == npc_id) {
        return DailyTalkCheck::RepeatSameNpcToday {
            used_count: used,
            remaining: MAX_DAILY_NPC_TALKS.saturating_sub(used),
        };
    }
    if used >= MAX_DAILY_NPC_TALKS {
        return DailyTalkCheck::DailyLimitReached {
            used_count: used,
            limit: MAX_DAILY_NPC_TALKS,
            message_zh: format!(
                "今日已与 {used}/{MAX_DAILY_NPC_TALKS} 位道友促膝长谈，明日零点重置后再来结交新友吧！（常规商店/锻造/日常功能与已结交好友组队不受影响）"
            ),
        };
    }
    let next_used_count = used.saturating_add(1);
    DailyTalkCheck::AllowNew {
        next_used_count,
        remaining_after: MAX_DAILY_NPC_TALKS.saturating_sub(next_used_count),
    }
}
