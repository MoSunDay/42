//! Pure functional client state & reducer for XianBond NPC interactions, daily 10-NPC talks,
//! random dialogue events (incl. PK), and the 63-NPC bond roster.

use std::collections::HashMap;

use game_data::{ChallengeStar, ClassId};
use shared_proto::{
    ClientMsg, NpcBondClientMsg, NpcBondServerMsg, NpcBondSummaryView, NpcDetailView,
    NpcRandomEventView, ServerMsg,
};

#[derive(Debug, Clone)]
pub struct NpcBondUiState {
    pub modal_open: bool,
    pub roster_open: bool,
    pub selected_npc_id: Option<String>,
    pub detail: Option<NpcDetailView>,
    pub bonds: HashMap<String, NpcBondSummaryView>,
    pub ordered_ids: Vec<String>,
    pub talked_today_count: u8,
    pub daily_talk_limit: u8,
    pub talked_npc_ids: Vec<String>,
    pub player_aligned_star: ChallengeStar,
    pub player_rating_label: String,
    pub player_pet_rating_label: String,
    pub active_event: Option<NpcRandomEventView>,
    pub last_dialogue_line: Option<String>,
    pub last_feedback: Option<String>,
    pub roster_map_filter: String,
    pub roster_sect_filter: Option<ClassId>,
    pub roster_keyword: String,
    pub roster_queried: bool,
}

impl Default for NpcBondUiState {
    fn default() -> Self {
        Self::new()
    }
}

impl NpcBondUiState {
    pub fn new() -> Self {
        Self {
            modal_open: false,
            roster_open: false,
            selected_npc_id: None,
            detail: None,
            bonds: HashMap::new(),
            ordered_ids: Vec::new(),
            talked_today_count: 0,
            daily_talk_limit: xianbond::MAX_DAILY_NPC_TALKS,
            talked_npc_ids: Vec::new(),
            player_aligned_star: ChallengeStar::Star2Wu,
            player_rating_label: "戊".to_string(),
            player_pet_rating_label: "戊".to_string(),
            active_event: None,
            last_dialogue_line: None,
            last_feedback: None,
            roster_map_filter: "ALL".to_string(),
            roster_sect_filter: None,
            roster_keyword: String::new(),
            roster_queried: false,
        }
    }

    pub fn open_npc(&mut self, npc_id: &str, outbound: &mut Vec<ClientMsg>) {
        self.selected_npc_id = Some(npc_id.to_string());
        self.modal_open = true;
        self.last_dialogue_line = None;
        self.last_feedback = None;
        self.active_event = None;
        outbound.push(ClientMsg::NpcBond(NpcBondClientMsg::InspectNpc {
            npc_id: npc_id.to_string(),
        }));
    }

    pub fn open_roster(&mut self, outbound: &mut Vec<ClientMsg>) {
        self.roster_open = true;
        self.roster_queried = true;
        outbound.push(ClientMsg::NpcBond(NpcBondClientMsg::QueryRoster));
    }

    pub fn talks_today_pair(&self) -> (u8, u8) {
        (self.talked_today_count, self.daily_talk_limit.max(10))
    }

    pub fn bond_for(&self, npc_id: &str) -> Option<&NpcBondSummaryView> {
        self.bonds.get(npc_id)
    }
}

/// Pure reducer applying `ServerMsg::NpcBond(...)` into `NpcBondUiState`.
pub fn apply_npc_bond_server_msg(state: &mut NpcBondUiState, msg: &ServerMsg) -> bool {
    let ServerMsg::NpcBond(ev) = msg else {
        return false;
    };
    match ev {
        NpcBondServerMsg::RosterSync {
            talked_today_count,
            daily_talk_limit,
            talked_npc_ids,
            player_aligned_star,
            player_rating_label,
            player_pet_rating_label,
            bonds,
            ..
        } => {
            state.talked_today_count = *talked_today_count;
            state.daily_talk_limit = *daily_talk_limit;
            state.talked_npc_ids = talked_npc_ids.clone();
            state.player_aligned_star = *player_aligned_star;
            state.player_rating_label = player_rating_label.clone();
            state.player_pet_rating_label = player_pet_rating_label.clone();
            state.ordered_ids = bonds.iter().map(|b| b.npc_id.clone()).collect();
            state.bonds.clear();
            for b in bonds {
                state.bonds.insert(b.npc_id.clone(), b.clone());
            }
            if let Some(ref mut det) = state.detail {
                if let Some(fresh) = state.bonds.get(&det.summary.npc_id) {
                    det.summary = fresh.clone();
                    det.talked_today_count = *talked_today_count;
                    det.daily_talk_limit = *daily_talk_limit;
                }
            }
        }
        NpcBondServerMsg::NpcDetail(det) => {
            state.selected_npc_id = Some(det.summary.npc_id.clone());
            state.talked_today_count = det.talked_today_count;
            state.daily_talk_limit = det.daily_talk_limit;
            state.active_event = det.pending_event.clone();
            state.bonds.insert(det.summary.npc_id.clone(), det.summary.clone());
            state.detail = Some((**det).clone());
        }
        NpcBondServerMsg::TalkOutcome {
            npc_id,
            dialogue_line,
            affinity_delta,
            new_affinity,
            stage_label,
            talked_today_count,
            daily_talk_limit,
            limit_reached,
            event,
            ..
        } => {
            state.talked_today_count = *talked_today_count;
            state.daily_talk_limit = *daily_talk_limit;
            state.last_dialogue_line = Some(dialogue_line.clone());
            state.active_event = event.clone();
            state.last_feedback = if *limit_reached {
                Some(dialogue_line.clone())
            } else if *affinity_delta > 0 {
                Some(format!(
                    "友好度 +{affinity_delta}（当前 {new_affinity} · {stage_label}）"
                ))
            } else {
                None
            };
            if let Some(b) = state.bonds.get_mut(npc_id) {
                b.affinity = *new_affinity;
                b.stage_label = stage_label.clone();
                if !*limit_reached {
                    b.talked_today = true;
                }
            }
            if let Some(ref mut det) = state.detail {
                if det.summary.npc_id == *npc_id {
                    det.summary.affinity = *new_affinity;
                    det.summary.stage_label = stage_label.clone();
                    det.talked_today_count = *talked_today_count;
                    det.pending_event = event.clone();
                }
            }
        }
        NpcBondServerMsg::EventResolved {
            npc_id,
            outcome_text,
            new_affinity,
            stage_label,
            battle_started,
            ..
        } => {
            state.last_feedback = Some(outcome_text.clone());
            state.active_event = None;
            if *battle_started {
                state.modal_open = false;
            }
            if let Some(b) = state.bonds.get_mut(npc_id) {
                b.affinity = *new_affinity;
                b.stage_label = stage_label.clone();
            }
            if let Some(ref mut det) = state.detail {
                if det.summary.npc_id == *npc_id {
                    det.summary.affinity = *new_affinity;
                    det.summary.stage_label = stage_label.clone();
                    det.pending_event = None;
                }
            }
        }
        NpcBondServerMsg::InviteOutcome {
            npc_id,
            accepted,
            reply_line,
            hint_text,
            ..
        } => {
            state.last_dialogue_line = Some(reply_line.clone());
            state.last_feedback = Some(hint_text.clone());
            if *accepted {
                if let Some(b) = state.bonds.get_mut(npc_id) {
                    b.in_player_party = true;
                }
                if let Some(ref mut det) = state.detail {
                    if det.summary.npc_id == *npc_id {
                        det.summary.in_player_party = true;
                    }
                }
            }
        }
    }
    true
}
