//! Authoritative server-wide World chat rate-limiting, anti-duplicate spam guard,
//! and TTL-backed live `PartyRecruitCard` recruitment index (zero zombie squads).

use std::collections::HashMap;
use std::sync::Mutex;

use shared_proto::{
    GameErrorCode, PartyGoalTag, PartyRecruitCard, PartySnapshot, DEFAULT_RECRUIT_TTL_MS,
    MAX_CHAT_MESSAGE_CHARS, WORLD_CHAT_COOLDOWN_MS, WORLD_RECRUIT_COOLDOWN_MS,
};

const DUPLICATE_WORLD_TEXT_WINDOW_MS: i64 = 15_000;

/// Pure sanitizer stripping control characters and enforcing non-empty `<= 120` char length.
pub fn sanitize_chat_message(raw: &str) -> Result<String, (GameErrorCode, String)> {
    let clean: String = raw
        .trim()
        .chars()
        .filter(|ch| !ch.is_control() || *ch == ' ')
        .collect();
    if clean.is_empty() {
        return Err((GameErrorCode::BadRequest, "聊天内容不能为空".into()));
    }
    if clean.chars().count() > MAX_CHAT_MESSAGE_CHARS {
        return Err((
            GameErrorCode::BadRequest,
            format!("聊天内容不能超过 {MAX_CHAT_MESSAGE_CHARS} 个字符"),
        ));
    }
    Ok(clean)
}

#[derive(Debug, Default)]
struct ChatRateState {
    last_world_msg_ms: HashMap<u64, (i64, String)>,
    last_recruit_ms: HashMap<u64, i64>,
    recruits: HashMap<u64, PartyRecruitCard>,
}

/// Thread-safe server coordinator for World chat throttling & global party recruitment directory.
#[derive(Debug, Default)]
pub struct WorldChatAndRecruitService {
    inner: Mutex<ChatRateState>,
}

impl WorldChatAndRecruitService {
    pub fn new() -> Self {
        Self::default()
    }

    /// Enforce per-character 5s World chat cooldown + 15s identical-text spam collapse.
    pub fn check_and_record_world_chat(
        &self,
        char_id: u64,
        clean_msg: &str,
        now_ms: i64,
    ) -> Result<(), (GameErrorCode, String)> {
        let mut st = self.inner.lock().unwrap();
        if let Some((prev_ms, prev_txt)) = st.last_world_msg_ms.get(&char_id) {
            let elapsed = now_ms.saturating_sub(*prev_ms);
            if elapsed < WORLD_CHAT_COOLDOWN_MS {
                let wait_s = ((WORLD_CHAT_COOLDOWN_MS - elapsed) + 999) / 1000;
                return Err((
                    GameErrorCode::RateLimited,
                    format!("世界频道发言冷却中，请 {wait_s} 秒后再试"),
                ));
            }
            if prev_txt == clean_msg && elapsed < DUPLICATE_WORLD_TEXT_WINDOW_MS {
                let wait_s = ((DUPLICATE_WORLD_TEXT_WINDOW_MS - elapsed) + 999) / 1000;
                return Err((
                    GameErrorCode::RateLimited,
                    format!("请勿短时间重复刷屏，{wait_s} 秒后再发相同内容"),
                ));
            }
        }
        st.last_world_msg_ms
            .insert(char_id, (now_ms, clean_msg.to_string()));
        Ok(())
    }

    /// Enforce per-character 15s World recruitment shout cooldown.
    pub fn check_and_record_world_recruit(
        &self,
        char_id: u64,
        now_ms: i64,
    ) -> Result<(), (GameErrorCode, String)> {
        let mut st = self.inner.lock().unwrap();
        if let Some(&prev_ms) = st.last_recruit_ms.get(&char_id) {
            let elapsed = now_ms.saturating_sub(prev_ms);
            if elapsed < WORLD_RECRUIT_COOLDOWN_MS {
                let wait_s = ((WORLD_RECRUIT_COOLDOWN_MS - elapsed) + 999) / 1000;
                return Err((
                    GameErrorCode::RateLimited,
                    format!("世界组队招募冷却中，请 {wait_s} 秒后再喊话"),
                ));
            }
        }
        st.last_recruit_ms.insert(char_id, now_ms);
        Ok(())
    }

    /// Insert or refresh an active recruitment card with fresh TTL.
    pub fn upsert_recruit(&self, mut card: PartyRecruitCard, now_ms: i64) -> PartyRecruitCard {
        card.expires_at_ms = now_ms.saturating_add(DEFAULT_RECRUIT_TTL_MS);
        let mut st = self.inner.lock().unwrap();
        st.recruits.insert(card.party_id, card.clone());
        card
    }

    /// Explicitly remove a party from the global recruitment index (disband/full/in-battle).
    pub fn remove_recruit(&self, party_id: u64) {
        let mut st = self.inner.lock().unwrap();
        st.recruits.remove(&party_id);
    }

    /// Synchronize a party's live state into the recruitment index: auto-evicts full, disbanded,
    /// or in-battle squads immediately so players/agents never hit zombie recruitment cards.
    pub fn sync_party_snapshot(&self, party_id: u64, snap: Option<&PartySnapshot>) {
        let mut st = self.inner.lock().unwrap();
        let Some(snap) = snap else {
            st.recruits.remove(&party_id);
            return;
        };
        let Some(card) = st.recruits.get_mut(&party_id) else {
            return;
        };
        let size = snap.members.len() as u8;
        if size == 0 || size >= card.max_size || snap.in_battle {
            st.recruits.remove(&party_id);
            return;
        }
        card.current_size = size;
        card.leader_char_id = snap.leader_char_id;
        card.goal_tag = snap.goal_tag;
        card.auto_approve = snap.auto_approve;
        if let Some(leader) = snap
            .members
            .iter()
            .find(|m| m.char_id == snap.leader_char_id)
        {
            card.leader_name = leader.name.clone();
            card.leader_class = leader.class_id;
            card.map_id = leader.map_id.clone();
        }
    }

    /// Query active, unexpired recruitment cards optionally filtered by `activity_id` & `goal_tag`.
    /// Ordered with nearly-full & freshest squads first to minimize fill latency.
    pub fn list_active_recruits(
        &self,
        activity_id: Option<&str>,
        goal_tag: Option<PartyGoalTag>,
        now_ms: i64,
    ) -> Vec<PartyRecruitCard> {
        let mut st = self.inner.lock().unwrap();
        st.recruits
            .retain(|_, c| c.expires_at_ms > now_ms && c.current_size < c.max_size);
        let mut out: Vec<PartyRecruitCard> = st
            .recruits
            .values()
            .filter(|c| {
                activity_id.is_none_or(|aid| c.activity_ids.iter().any(|x| x == aid))
                    && goal_tag.is_none_or(|gt| c.goal_tag == gt)
            })
            .cloned()
            .collect();
        out.sort_by(|a, b| {
            b.current_size
                .cmp(&a.current_size)
                .then_with(|| b.expires_at_ms.cmp(&a.expires_at_ms))
                .then_with(|| a.party_id.cmp(&b.party_id))
        });
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_data::ClassId;

    #[test]
    fn sanitize_and_rate_limits_work_deterministically() {
        assert!(sanitize_chat_message("   ").is_err());
        assert!(sanitize_chat_message(&"仙".repeat(MAX_CHAT_MESSAGE_CHARS + 1)).is_err());
        assert_eq!(sanitize_chat_message("  五岳 3=2
 ").unwrap(), "五岳 3=2");

        let svc = WorldChatAndRecruitService::new();
        assert!(svc.check_and_record_world_chat(1, "hello", 10_000).is_ok());
        assert!(svc.check_and_record_world_chat(1, "hello2", 12_000).is_err());
        assert!(svc.check_and_record_world_chat(1, "hello", 16_000).is_err());
        assert!(svc.check_and_record_world_chat(1, "hello2", 16_000).is_ok());
        assert!(svc.check_and_record_world_recruit(1, 10_000).is_ok());
        assert!(svc.check_and_record_world_recruit(1, 20_000).is_err());
        assert!(svc.check_and_record_world_recruit(1, 26_000).is_ok());

        let card = PartyRecruitCard {
            party_id: 7,
            leader_char_id: 1,
            leader_name: "青云".into(),
            leader_class: ClassId::Tianjian,
            map_id: "M01".into(),
            goal_tag: PartyGoalTag::DailyActivities,
            activity_ids: vec!["five_peaks_purge".into()],
            needed_classes: vec![],
            min_members: 3,
            current_size: 3,
            max_size: 5,
            auto_approve: true,
            expires_at_ms: 0,
        };
        svc.upsert_recruit(card, 10_000);
        assert_eq!(
            svc.list_active_recruits(Some("five_peaks_purge"), None, 15_000)
                .len(),
            1
        );
        svc.sync_party_snapshot(7, None);
        assert!(svc.list_active_recruits(None, None, 15_000).is_empty());
    }
}
