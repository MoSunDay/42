//! Cross-map & in-map automatic navigation bridge for the Right-Side Character Guide,
//! Daily Activity Guidance Hub, and 63-NPC Bond Roster.

use shared_proto::{ActivityCommand, ClientMsg};

use crate::scene_layout::{nearest_walkable_tile, tile_to_world, TILE_WORLD_SIZE};
use crate::ui::challenge_tier_state::build_open_dialogue_msg;
use crate::ui::guide::{AutoNavArrivalKind, AutoNavigateTarget};

use super::transport::PendingWorldInteraction;
use super::WasmBrowserClient;

/// Begin automatic navigation to `target`.
/// - If already on `target.map_id`: computes A* path and walks immediately (or triggers arrival if close).
/// - If on another map: stores `pending_cross_map_nav` and sends `ClientMsg::EnterMap`.
pub(super) fn start_auto_navigate(
    client: &mut WasmBrowserClient,
    target: AutoNavigateTarget,
    outbound: &mut Vec<ClientMsg>,
) {
    client.guide_ui.daily_tracker.active_auto_nav = Some(target.clone());
    if client.active_map_id == target.map_id {
        client.pending_cross_map_nav = None;
        begin_same_map_walk_to_target(client, &target);
    } else {
        let map_id = target.map_id.clone();
        client.pending_cross_map_nav = Some(target);
        client.walk_path.clear();
        client.walk_dest_marker = None;
        client.pending_interaction = None;
        outbound.push(ClientMsg::EnterMap { map_id });
    }
}

/// Called immediately after `MapEntered` loads the destination map to seamlessly resume A* walking.
pub(super) fn resume_cross_map_nav_if_arrived(client: &mut WasmBrowserClient) {
    let Some(target) = client.pending_cross_map_nav.clone() else {
        return;
    };
    if client.active_map_id == target.map_id {
        client.pending_cross_map_nav = None;
        begin_same_map_walk_to_target(client, &target);
    }
}

fn begin_same_map_walk_to_target(client: &mut WasmBrowserClient, target: &AutoNavigateTarget) {
    let (tx, ty) = client
        .active_map
        .as_ref()
        .and_then(|m| nearest_walkable_tile(m, target.tile_x as usize, target.tile_y as usize))
        .unwrap_or((target.tile_x as usize, target.tile_y as usize));
    let (wx, wz) = tile_to_world(tx as f32, ty as f32);
    let dist = ((wx - client.player_wx).powi(2) + (wz - client.player_wz).powi(2)).sqrt();
    let asset_id = target
        .npc_id
        .as_deref()
        .and_then(|id| client.game_data.npc(id))
        .map(|n| n.fixed_appearance.fallback_asset_id.clone())
        .unwrap_or_else(|| "npc_elder_taishang".to_string());
    let interaction = PendingWorldInteraction::Npc {
        label: target.npc_label.clone(),
        asset_id,
        wx,
        wz,
    };
    if dist <= TILE_WORLD_SIZE * 1.9 {
        client.walk_path.clear();
        client.walk_dest_marker = None;
        client.pending_interaction = None;
        client.arrived_interaction = Some(interaction);
    } else {
        client.pending_interaction = Some(interaction);
        let _ = client.start_world_path((wx, wz));
    }
}

/// Dispatch arrival interaction when auto-nav or manual click arrives at an NPC.
/// Returns `true` if handled via humanized NPC bond modal or active daily arrival intent.
pub(super) fn try_handle_npc_arrival(
    client: &mut WasmBrowserClient,
    label: &str,
    outbound: &mut Vec<ClientMsg>,
) -> bool {
    // 1. If an active auto-nav target matches this arrival, execute its explicit arrival intent!
    if let Some(nav) = client.guide_ui.daily_tracker.active_auto_nav.clone() {
        let matches_nav = nav.map_id == client.active_map_id
            && (nav.npc_label == label || label.contains(&nav.npc_label) || nav.npc_label.contains(label));
        if matches_nav {
            client.guide_ui.daily_tracker.active_auto_nav = None;
            match nav.arrival {
                AutoNavArrivalKind::OpenNpcBondModal { npc_id } => {
                    client.npc_bond_ui.open_npc(&npc_id, outbound);
                    return true;
                }
                AutoNavArrivalKind::OpenDailyChallenge { kind, npc_id } => {
                    if let Some(nid) = npc_id {
                        client.npc_bond_ui.open_npc(&nid, outbound);
                    }
                    outbound.push(build_open_dialogue_msg(kind, &client.active_map_id, None, None));
                    return true;
                }
                AutoNavArrivalKind::StartSpiritConvoy { npc_id } => {
                    if let Some(nid) = npc_id {
                        client.npc_bond_ui.open_npc(&nid, outbound);
                        return true;
                    }
                    if matches!(client.active_map_id.as_str(), "M06" | "M07" | "M08" | "M09" | "M10") {
                        outbound.push(ClientMsg::Activity(ActivityCommand::StartSpiritConvoy {
                            map_id: client.active_map_id.clone(),
                        }));
                        return true;
                    }
                }
                AutoNavArrivalKind::OpenPanel(_) => {}
            }
        }
    }

    // 2. Match ANY humanized NPC on the current map -> open the rich Humanized NPC Bond Modal
    // (which includes 1-click legacy shortcuts for Forge/Market/Sect/Daily/PetRealm + Talk/PK/Party!)
    if let Some(npc_id) = client
        .game_data
        .npc_by_map_label(&client.active_map_id, label)
        .map(|n| n.id.clone())
    {
        client.npc_bond_ui.open_npc(&npc_id, outbound);
        return true;
    }
    false
}
