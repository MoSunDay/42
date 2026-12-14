//! Platform-neutral (Native + WASM) 5-Member Party, Trail Follow & Free `5×3` Formation Panel State.
//!
//! Pure functional helpers + immutable preview structs for:
//! - Party creation, nearby recruitment list, invite/application approvals, Away/Return ("暂离/归队")
//! - Free `5×3` drag/click hero placement with real-time "宠跟人走" front-pet preview
//! - Independent per-member 5-effect selection (all 5 may pick identical effects; default Balanced)
//! - Real-time character stat preview explicitly noting that pets never receive party effect modifiers

use game_core::{
    apply_party_effect_to_stats, resolve_party_effect_modifiers, FORMATION_GRID_COLS,
    FORMATION_GRID_ROWS,
};
use game_data::{FormationPos, GameData, PartyEffectKind};
use shared_proto::{
    ClientMsg, CombatStats, PartyCommand, PartyGoalTag, PartyInviteView, PartyMemberStatus,
    PartyMemberView, PartyRecruitCard, PartySnapshot, PartySummaryView, ServerMsg,
    WORLD_RECRUIT_COOLDOWN_MS,
};

/// Live preview of how a `PartyEffectKind` modifies a hero's combat stats (strictly hero-only).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartyEffectStatPreview {
    pub effect: PartyEffectKind,
    pub display_name: &'static str,
    pub short_tag: &'static str,
    pub base_hp: u32,
    pub final_hp: u32,
    pub base_spd: u32,
    pub final_spd: u32,
    pub dmg_dealt_pct: i16,
    pub dmg_taken_pct: i16,
    pub applies_to_pets: bool,
}

/// Pure function computing exact stat preview for one hero under `effect`.
pub fn preview_party_effect_stats(
    data: &GameData,
    base_stats: CombatStats,
    effect: PartyEffectKind,
) -> PartyEffectStatPreview {
    let mods = resolve_party_effect_modifiers(data, effect, false);
    let final_stats = apply_party_effect_to_stats(base_stats, mods);
    PartyEffectStatPreview {
        effect,
        display_name: effect.display_name(),
        short_tag: effect.short_tag(),
        base_hp: base_stats.hp,
        final_hp: final_stats.hp,
        base_spd: base_stats.spd,
        final_spd: final_stats.spd,
        dmg_dealt_pct: mods.dmg_dealt_pct,
        dmg_taken_pct: mods.dmg_taken_pct,
        applies_to_pets: false,
    }
}

/// One cell on the `5×3` interactive free-formation drag-and-drop board.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormationGridCellView {
    pub pos: FormationPos,
    pub occupant: Option<PartyMemberView>,
    /// True whenever a hero stands here -> their summon pet visually anchors directly in front ("宠跟人走").
    pub has_front_pet_anchor: bool,
}

/// Pure function building all 15 cells (`row 0..3`, `col 0..5`) for the free-formation editor.
pub fn build_formation_grid_view(party: Option<&PartySnapshot>) -> Vec<FormationGridCellView> {
    let mut cells = Vec::with_capacity((FORMATION_GRID_COLS * FORMATION_GRID_ROWS) as usize);
    for row in 0..FORMATION_GRID_ROWS {
        for col in 0..FORMATION_GRID_COLS {
            let pos = FormationPos::new(col, row);
            let occupant = party.and_then(|p| {
                p.members
                    .iter()
                    .find(|m| m.formation_pos == pos)
                    .cloned()
            });
            let has_front_pet_anchor = occupant.is_some();
            cells.push(FormationGridCellView {
                pos,
                occupant,
                has_front_pet_anchor,
            });
        }
    }
    cells
}

/// Platform-neutral state controller for the Party & Free Formation UI panel.
#[derive(Debug, Clone, Default)]
pub struct PartyPanelState {
    pub party: Option<PartySnapshot>,
    pub nearby_parties: Vec<PartySummaryView>,
    pub global_recruits: Vec<PartyRecruitCard>,
    pub last_world_recruit_ms: i64,
    pub pending_invite: Option<PartyInviteView>,
    pub selected_member_id: Option<u64>,
    pub status_notice: Option<String>,
}

impl PartyPanelState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Consume any party-related `ServerMsg` to keep UI state strictly server-authoritative.
    pub fn apply_server_msg(&mut self, msg: &ServerMsg) {
        match msg {
            ServerMsg::PartySnapshot(snap) => {
                self.party = snap.clone();
                if let Some(p) = snap {
                    if self
                        .selected_member_id
                        .is_none_or(|id| !p.members.iter().any(|m| m.char_id == id))
                    {
                        self.selected_member_id = p.members.first().map(|m| m.char_id);
                    }
                } else {
                    self.selected_member_id = None;
                }
            }
            ServerMsg::PartyInviteReceived(inv) => {
                self.pending_invite = Some(inv.clone());
                self.status_notice = Some(format!(
                    "收到【{}】的组队邀请（{}/{}）",
                    inv.leader_name, inv.member_count, inv.max_size
                ));
            }
            ServerMsg::PartyList { parties } => {
                self.nearby_parties = parties.clone();
            }
            ServerMsg::GlobalRecruitList { recruits } => {
                self.global_recruits = recruits.clone();
            }
            ServerMsg::PartyEventNotice { message } => {
                self.status_notice = Some(message.clone());
            }
            _ => {}
        }
    }

    pub fn is_leader(&self, self_char_id: u64) -> bool {
        self.party
            .as_ref()
            .is_some_and(|p| p.leader_char_id == self_char_id)
    }

    pub fn self_status(&self, self_char_id: u64) -> Option<PartyMemberStatus> {
        self.party.as_ref().and_then(|p| {
            p.members
                .iter()
                .find(|m| m.char_id == self_char_id)
                .map(|m| m.status)
        })
    }

    pub fn is_following_leader(&self, self_char_id: u64) -> bool {
        self.self_status(self_char_id) == Some(PartyMemberStatus::Following)
    }

    pub fn grid_cells(&self) -> Vec<FormationGridCellView> {
        build_formation_grid_view(self.party.as_ref())
    }

    // ---- Command builders ----

    pub fn cmd_create(goal_tag: PartyGoalTag, auto_approve: bool) -> ClientMsg {
        ClientMsg::Party(PartyCommand::Create {
            goal_tag,
            auto_approve,
        })
    }

    pub fn cmd_list_nearby() -> ClientMsg {
        ClientMsg::Party(PartyCommand::ListNearby)
    }

    pub fn cmd_list_global_recruits(
        activity_id: Option<String>,
        goal_tag: Option<PartyGoalTag>,
    ) -> ClientMsg {
        ClientMsg::Party(PartyCommand::ListGlobalRecruits {
            activity_id,
            goal_tag,
        })
    }

    /// Map a high-level `PartyGoalTag` into authoritative `activities.toml` IDs and build
    /// a structured `PartyCommand::PostWorldRecruit` request.
    pub fn cmd_post_world_recruit(goal_tag: PartyGoalTag, custom_message: String) -> ClientMsg {
        let (activity_ids, min_members) = match goal_tag {
            PartyGoalTag::FivePeaks => (vec!["five_peaks_purge".into()], 3),
            PartyGoalTag::StarMansion => (vec!["star_mansions".into()], 3),
            PartyGoalTag::HexagramTrial => (vec!["hexagram_trials".into()], 3),
            PartyGoalTag::DailyActivities => (
                vec![
                    "five_peaks_purge".into(),
                    "star_mansions".into(),
                    "dao_sparring".into(),
                ],
                3,
            ),
            _ => (vec!["dao_sparring".into(), "nine_heavens_tower".into()], 2),
        };
        ClientMsg::Party(PartyCommand::PostWorldRecruit {
            activity_ids,
            needed_classes: Vec::new(),
            min_members,
            message: custom_message,
        })
    }

    /// Remaining local UI cooldown seconds before leader can shout World recruit again.
    pub fn world_recruit_cooldown_secs(&self, now_ms: i64) -> u64 {
        if self.last_world_recruit_ms <= 0 {
            return 0;
        }
        let elapsed = now_ms.saturating_sub(self.last_world_recruit_ms);
        if elapsed >= WORLD_RECRUIT_COOLDOWN_MS {
            0
        } else {
            ((WORLD_RECRUIT_COOLDOWN_MS - elapsed + 999) / 1000) as u64
        }
    }

    pub fn cmd_query() -> ClientMsg {
        ClientMsg::Party(PartyCommand::Query)
    }

    pub fn cmd_invite(target_char_id: u64) -> ClientMsg {
        ClientMsg::Party(PartyCommand::Invite { target_char_id })
    }

    pub fn cmd_respond_invite(party_id: u64, accept: bool) -> ClientMsg {
        ClientMsg::Party(PartyCommand::RespondInvite { party_id, accept })
    }

    pub fn cmd_apply(party_id: u64) -> ClientMsg {
        ClientMsg::Party(PartyCommand::Apply { party_id })
    }

    pub fn cmd_approve(char_id: u64, accept: bool) -> ClientMsg {
        ClientMsg::Party(PartyCommand::ApproveApplication { char_id, accept })
    }

    pub fn cmd_leave() -> ClientMsg {
        ClientMsg::Party(PartyCommand::Leave)
    }

    pub fn cmd_kick(char_id: u64) -> ClientMsg {
        ClientMsg::Party(PartyCommand::Kick { char_id })
    }

    pub fn cmd_transfer_leader(target_char_id: u64) -> ClientMsg {
        ClientMsg::Party(PartyCommand::TransferLeader { target_char_id })
    }

    pub fn cmd_disband() -> ClientMsg {
        ClientMsg::Party(PartyCommand::Disband)
    }

    pub fn cmd_set_away() -> ClientMsg {
        ClientMsg::Party(PartyCommand::SetAway)
    }

    pub fn cmd_return_to_party() -> ClientMsg {
        ClientMsg::Party(PartyCommand::ReturnToParty)
    }

    pub fn cmd_set_member_pos(member_char_id: u64, pos: FormationPos) -> ClientMsg {
        ClientMsg::Party(PartyCommand::SetMemberPosition {
            member_char_id,
            pos,
        })
    }

    pub fn cmd_set_member_effect(member_char_id: u64, effect: PartyEffectKind) -> ClientMsg {
        ClientMsg::Party(PartyCommand::SetMemberEffect {
            member_char_id,
            effect,
        })
    }

    pub fn cmd_apply_effect_to_all(effect: PartyEffectKind) -> ClientMsg {
        ClientMsg::Party(PartyCommand::ApplyEffectToAll { effect })
    }

    pub fn cmd_apply_preset(preset_id: impl Into<String>) -> ClientMsg {
        ClientMsg::Party(PartyCommand::ApplyFormationPreset {
            preset_id: preset_id.into(),
        })
    }
}
