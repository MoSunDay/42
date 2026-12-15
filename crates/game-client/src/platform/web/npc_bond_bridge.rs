//! Thin WASM platform bridge routing XianBond modals, 63-NPC roster actions, and Daily UI actions.

use shared_proto::ClientMsg;

use crate::ui::daily_checklist::DailyUiAction;
use crate::ui::guide::{resolve_daily_auto_nav_target, RightGuideTab};
use crate::ui::npc_bond::{NpcModalAction, NpcRosterAction};

use super::auto_nav::start_auto_navigate;
use super::WasmBrowserClient;

pub(super) fn apply_daily_ui_actions(
    client: &mut WasmBrowserClient,
    actions: Vec<DailyUiAction>,
    outbound: &mut Vec<ClientMsg>,
) {
    for act in actions {
        match act {
            DailyUiAction::TrackDaily(activity_id) => {
                client.guide_ui.daily_tracker.pinned_activity_id = Some(activity_id);
                client.guide_ui.daily_tracker.active_tab = RightGuideTab::DailyGuide;
                client.guide_ui.daily_tracker.user_chose_tab = true;
                client.guide_ui.daily_tracker.daily_collapsed = false;
            }
            DailyUiAction::AutoNavigateDaily { activity_id, .. } => {
                client.guide_ui.daily_tracker.pinned_activity_id = Some(activity_id.clone());
                client.guide_ui.daily_tracker.active_tab = RightGuideTab::DailyGuide;
                client.guide_ui.daily_tracker.user_chose_tab = true;
                if let Some(target) = resolve_daily_auto_nav_target(&client.game_data, &activity_id) {
                    start_auto_navigate(client, target, outbound);
                }
            }
            DailyUiAction::OpenNpcRoster => {
                client.npc_bond_ui.open_roster(outbound);
            }
        }
    }
}

pub(super) fn apply_npc_modal_actions(
    client: &mut WasmBrowserClient,
    actions: Vec<NpcModalAction>,
    outbound: &mut Vec<ClientMsg>,
) {
    for act in actions {
        match act {
            NpcModalAction::OpenSectHall => client.open_rust_sect_hall(true),
            NpcModalAction::OpenForge => client.open_rust_growth_panel("forge"),
            NpcModalAction::OpenMarket => {
                client.item_ui.open_tab("market");
                outbound.push(ClientMsg::MarketQuery {
                    grade_filter: None,
                    keyword: None,
                });
            }
            NpcModalAction::OpenGuild => client.open_rust_social_panel("guild"),
            NpcModalAction::OpenPetRealm => client.open_rust_pet_panel(true),
            NpcModalAction::OpenNpcRoster => client.npc_bond_ui.open_roster(outbound),
        }
    }
}

pub(super) fn apply_npc_roster_actions(
    client: &mut WasmBrowserClient,
    actions: Vec<NpcRosterAction>,
    outbound: &mut Vec<ClientMsg>,
) {
    for act in actions {
        match act {
            NpcRosterAction::AutoNavigateNpc(target) => {
                start_auto_navigate(client, target, outbound);
            }
        }
    }
}
