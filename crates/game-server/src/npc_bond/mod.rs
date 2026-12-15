//! Authoritative XianBond service: 63 humanized NPC roster sync, daily 10-NPC social dialogue,
//! random dialogue events (incl. live interactive PK duels), gifts & affinity-based party invites.

pub mod actions;
pub mod pending_events;

use game_data::{GameData, NpcProfileSpec};
use shared_proto::{GameErrorCode, NpcBondServerMsg, NpcBondSummaryView, NpcDetailView};
use xianbond::{
    align_npc_rating_to_player, invite_accept_probability_pct, npc_fixed_equipped_appearances,
    npc_hero_appearance, stage_for_affinity, AlignedNpcRating, MAX_DAILY_NPC_TALKS,
};

use crate::auth::AuthCharService;
use crate::db::{npc_bonds::NpcBondRow, Database};
use crate::party::PartyManager;

use pending_events::PendingNpcEventStore;

pub const NPC_TEA_GIFT_SILVER_COST: u64 = 100;

/// Thread-safe XianBond coordinator attached to `GatewayState`.
#[derive(Default)]
pub struct NpcBondManager {
    pub pending_events: PendingNpcEventStore,
}

impl NpcBondManager {
    pub fn new() -> Self {
        Self {
            pending_events: PendingNpcEventStore::new(),
        }
    }

    /// Build `NpcBondServerMsg::RosterSync` for `char_id` on `reset_day`.
    pub fn build_roster_sync(
        &self,
        db: &Database,
        data: &GameData,
        parties: &PartyManager,
        char_id: u64,
        reset_day: i64,
    ) -> Result<NpcBondServerMsg, GameErrorCode> {
        let char_snap = AuthCharService::build_char_snapshot_at_day(db, data, char_id, reset_day)
            .map_err(|e| e.error_code())?;
        let aligned = align_npc_rating_to_player(data, &char_snap);
        let bond_map = db
            .load_npc_bonds(char_id)
            .map_err(|_| GameErrorCode::InternalError)?;
        let talked_ids = db
            .list_daily_talked_npcs(char_id, reset_day)
            .map_err(|_| GameErrorCode::InternalError)?;
        let recruited = parties.recruited_npc_ids_for(char_id);

        let bonds = data
            .npcs
            .npcs
            .iter()
            .map(|npc| {
                let row = bond_map.get(&npc.id).cloned().unwrap_or_default();
                let talked_today = talked_ids.iter().any(|id| id == &npc.id);
                let in_party = recruited.iter().any(|id| id == &npc.id);
                build_summary_view(npc, &row, &aligned, reset_day, talked_today, in_party)
            })
            .collect();

        Ok(NpcBondServerMsg::RosterSync {
            day_key: reset_day.max(0) as u32,
            talked_today_count: talked_ids.len().min(u8::MAX as usize) as u8,
            daily_talk_limit: MAX_DAILY_NPC_TALKS,
            talked_npc_ids: talked_ids,
            player_aligned_star: aligned.star,
            player_rating_label: aligned.rating_label,
            player_pet_rating_label: aligned.pet_rating_label,
            bonds,
        })
    }

    /// Build detailed view for one humanized NPC modal.
    pub fn inspect_npc(
        &self,
        db: &Database,
        data: &GameData,
        parties: &PartyManager,
        char_id: u64,
        npc_id: &str,
        reset_day: i64,
    ) -> Result<NpcDetailView, GameErrorCode> {
        let npc = data.npc(npc_id).ok_or(GameErrorCode::InvalidTarget)?;
        let char_snap = AuthCharService::build_char_snapshot_at_day(db, data, char_id, reset_day)
            .map_err(|e| e.error_code())?;
        let aligned = align_npc_rating_to_player(data, &char_snap);
        let row = db
            .get_npc_bond(char_id, npc_id)
            .map_err(|_| GameErrorCode::InternalError)?;
        let talked_ids = db
            .list_daily_talked_npcs(char_id, reset_day)
            .map_err(|_| GameErrorCode::InternalError)?;
        let talked_today = talked_ids.iter().any(|id| id == npc_id);
        let in_party = parties
            .recruited_npc_ids_for(char_id)
            .iter()
            .any(|id| id == npc_id);

        let pending_event = self
            .pending_events
            .find_active_for(char_id, npc_id, reset_day)
            .map(|e| e.to_wire_view());

        Ok(NpcDetailView {
            summary: build_summary_view(npc, &row, &aligned, reset_day, talked_today, in_party),
            bio: npc.bio.clone(),
            greeting: npc.greeting.clone(),
            appearance: npc_hero_appearance(&npc.fixed_appearance),
            equipped_appearances: npc_fixed_equipped_appearances(
                &npc.fixed_appearance,
                aligned.grade,
                aligned.burn_active,
            ),
            aligned_star: aligned.star,
            talked_today_count: talked_ids.len().min(u8::MAX as usize) as u8,
            daily_talk_limit: MAX_DAILY_NPC_TALKS,
            pending_event,
        })
    }
}

pub(crate) fn build_summary_view(
    npc: &NpcProfileSpec,
    row: &NpcBondRow,
    aligned: &AlignedNpcRating,
    reset_day: i64,
    talked_today: bool,
    in_player_party: bool,
) -> NpcBondSummaryView {
    NpcBondSummaryView {
        npc_id: npc.id.clone(),
        name: npc.name.clone(),
        title: npc.title.clone(),
        map_id: npc.map_id.clone(),
        pos_x: npc.pos_x,
        pos_y: npc.pos_y,
        class_id: npc.class_id,
        personality: npc.personality,
        affinity: row.affinity,
        stage_label: stage_for_affinity(row.affinity).zh_label().to_string(),
        invite_probability_pct: invite_accept_probability_pct(row.affinity, npc.personality),
        talked_today,
        gifted_today: row.last_gift_day == reset_day,
        in_player_party,
        rating_label: aligned.rating_label.clone(),
        pet_archetype_id: npc.fixed_pet.archetype_id.clone(),
        pet_name: npc.fixed_pet.pet_name.clone(),
        pet_rating_label: aligned.pet_rating_label.clone(),
        pk_wins: row.pk_wins,
        pk_losses: row.pk_losses,
        party_battles: row.party_battles,
    }
}
