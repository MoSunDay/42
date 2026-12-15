//! Thread-safe in-memory store for unresolved NPC dialogue random events (`event_id` idempotency).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use shared_proto::{NpcEventChoiceView, NpcRandomEventView};
use xianbond::{NpcEventKind, RolledDialogueEvent};

#[derive(Debug, Clone)]
pub struct PendingNpcEvent {
    pub event_id: u64,
    pub char_id: u64,
    pub npc_id: String,
    pub reset_day: i64,
    pub rolled: RolledDialogueEvent,
    pub resolved: bool,
}

impl PendingNpcEvent {
    pub fn to_wire_view(&self) -> NpcRandomEventView {
        let kind_str = match self.rolled.kind {
            NpcEventKind::PkChallenge => "pk_challenge",
            NpcEventKind::DaoRiddle => "dao_riddle",
            NpcEventKind::GiftExchange => "gift_exchange",
            NpcEventKind::SecretRumor => "secret_rumor",
            NpcEventKind::QuietChat => "quiet_chat",
        };
        NpcRandomEventView {
            event_id: self.event_id,
            npc_id: self.npc_id.clone(),
            event_kind: kind_str.to_string(),
            title: self.rolled.title.clone(),
            prompt: self.rolled.prompt.clone(),
            choices: self
                .rolled
                .choices
                .iter()
                .map(|c| NpcEventChoiceView {
                    choice_idx: c.choice_idx,
                    label: c.label.clone(),
                })
                .collect(),
            resolved: self.resolved,
        }
    }
}

#[derive(Default)]
pub struct PendingNpcEventStore {
    next_id: AtomicU64,
    by_id: Mutex<HashMap<u64, PendingNpcEvent>>,
}

impl PendingNpcEventStore {
    pub fn new() -> Self {
        Self {
            next_id: AtomicU64::new(100),
            by_id: Mutex::new(HashMap::new()),
        }
    }

    pub fn insert(
        &self,
        char_id: u64,
        npc_id: String,
        reset_day: i64,
        rolled: RolledDialogueEvent,
    ) -> PendingNpcEvent {
        let event_id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let rec = PendingNpcEvent {
            event_id,
            char_id,
            npc_id,
            reset_day,
            rolled,
            resolved: false,
        };
        self.by_id.lock().unwrap().insert(event_id, rec.clone());
        rec
    }

    pub fn find_active_for(&self, char_id: u64, npc_id: &str, reset_day: i64) -> Option<PendingNpcEvent> {
        let map = self.by_id.lock().unwrap();
        map.values()
            .find(|e| e.char_id == char_id && e.npc_id == npc_id && e.reset_day == reset_day && !e.resolved)
            .cloned()
    }

    pub fn take_for_resolution(&self, event_id: u64, char_id: u64) -> Option<PendingNpcEvent> {
        let mut map = self.by_id.lock().unwrap();
        let entry = map.get_mut(&event_id)?;
        if entry.char_id != char_id || entry.resolved {
            return None;
        }
        entry.resolved = true;
        Some(entry.clone())
    }
}
