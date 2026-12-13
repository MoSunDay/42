//! Pathfinding movement, nearby interactables, zone banner & player PVP interaction menus.

use shared_proto::{ClientMsg, EntitySummary};
use xianforge_core::find_walkable_path;

use super::draws::{clamp_to_walkable, yaw_between};
use super::{
    evaluate_pvp_button_state, NearbyInteractable, PlayerInteractionMenu, PvpBlockReason,
    PvpButtonState, WasdDirection, WorldClientState, ZoneBannerState,
};

impl WorldClientState {
    /// Click-to-pathfind across the current 2.5D map walkability grid (`xianforge_core::find_walkable_path`).
    pub fn click_tile_to_move(&mut self, target_x: usize, target_y: usize) -> Option<ClientMsg> {
        if self.is_following_party_leader() {
            self.active_path.clear();
            self.notice_log.push(
                "当前正在跟随队长行动，如需自由移动请先在组队面板点击「暂离」或「离队」".into(),
            );
            return None;
        }
        let me = self.self_char.as_ref()?;
        let grid = self.current_map_grid.as_ref()?;
        let start = clamp_to_walkable(grid, me.pos_x as usize, me.pos_y as usize);
        let path = find_walkable_path(grid, start, (target_x, target_y))?;
        if path.len() < 2 {
            return None;
        }
        let next_step = path[1];
        self.facing_yaw_deg = yaw_between(start, next_step);
        self.active_path = path[1..].to_vec();
        Some(ClientMsg::MoveTo {
            x: next_step.0 as u16,
            y: next_step.1 as u16,
        })
    }

    /// Advance along the active click-to-move path by 1 tile (called on movement tick).
    pub fn step_active_path(&mut self) -> Option<ClientMsg> {
        if self.active_path.len() <= 1 {
            self.active_path.clear();
            return None;
        }
        let cur = self.active_path.remove(0);
        let next = self.active_path[0];
        self.facing_yaw_deg = yaw_between(cur, next);
        Some(ClientMsg::MoveTo {
            x: next.0 as u16,
            y: next.1 as u16,
        })
    }

    /// WASD directional single-step movement honoring the map's walkability grid.
    pub fn step_wasd(&mut self, dir: WasdDirection) -> Option<ClientMsg> {
        if self.is_following_party_leader() {
            self.active_path.clear();
            self.notice_log.push(
                "当前正在跟随队长行动，如需自由移动请先在组队面板点击「暂离」或「离队」".into(),
            );
            return None;
        }
        let me = self.self_char.as_ref()?;
        let grid = self.current_map_grid.as_ref()?;
        let (dx, dy): (isize, isize) = match dir {
            WasdDirection::Up => (0, -1),
            WasdDirection::Down => (0, 1),
            WasdDirection::Left => (-1, 0),
            WasdDirection::Right => (1, 0),
        };
        let nx = me.pos_x as isize + dx;
        let ny = me.pos_y as isize + dy;
        if nx < 0 || ny < 0 {
            return None;
        }
        let (ux, uy) = (nx as usize, ny as usize);
        if !grid.can_step_between(me.pos_x as usize, me.pos_y as usize, ux, uy) {
            return None;
        }
        self.active_path.clear();
        self.facing_yaw_deg = yaw_between((me.pos_x as usize, me.pos_y as usize), (ux, uy));
        Some(ClientMsg::MoveTo {
            x: ux as u16,
            y: uy as u16,
        })
    }

    /// List portals, NPCs, guild flags, and challenge bosses within `radius` tiles of the player.
    pub fn nearby_interactables(&self, radius: usize) -> Vec<NearbyInteractable> {
        let (Some(me), Some(grid)) = (self.self_char.as_ref(), self.current_map_grid.as_ref()) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for mk in &grid.markers {
            if mk.kind == "spawn" {
                continue;
            }
            let dist = (me.pos_x as isize - mk.x as isize).unsigned_abs()
                + (me.pos_y as isize - mk.y as isize).unsigned_abs();
            if dist <= radius {
                let target_map_id = if mk.kind == "portal" && !mk.target_map.is_empty() {
                    self.data
                        .maps
                        .maps
                        .iter()
                        .find(|m| m.map_grid_id == mk.target_map)
                        .map(|m| m.id.clone())
                } else {
                    None
                };
                out.push(NearbyInteractable {
                    kind: mk.kind.clone(),
                    label: mk.label.clone(),
                    grid_x: mk.x,
                    grid_y: mk.y,
                    target_map_id,
                });
            }
        }
        out
    }

    /// Trigger portal transition if standing near a portal marker, or jump directly to any map ID.
    pub fn request_enter_map(&self, map_id: &str) -> Result<ClientMsg, String> {
        if self.data.map(map_id).is_none() {
            return Err(format!("Unknown map id '{map_id}'"));
        }
        Ok(ClientMsg::EnterMap {
            map_id: map_id.to_string(),
        })
    }

    /// Compute the top Safe/PVP + Territory Conqueror banner state.
    pub fn zone_banner(&self) -> ZoneBannerState {
        let map_name = self
            .data
            .map(&self.current_map_id)
            .map(|m| m.name.clone())
            .unwrap_or_else(|| self.current_map_id.clone());
        let self_guild = self.self_char.as_ref().and_then(|c| c.guild_id);
        let self_is_owner = self.owner_guild_id.is_some() && self_guild == self.owner_guild_id;

        if !self.is_pvp {
            ZoneBannerState {
                map_id: self.current_map_id.clone(),
                map_name: map_name.clone(),
                is_pvp: false,
                owner_guild_id: None,
                owner_guild_name: None,
                self_is_owner: false,
                banner_text: format!("【安全区 · {map_name}】"),
                badge_atlas_key: "ui:badge_safe_zone.png",
            }
        } else {
            let owner_str = self
                .owner_guild_name
                .as_deref()
                .unwrap_or("无主争夺区");
            let badge_atlas_key = if self_is_owner {
                "ui:badge_guild_lord.png"
            } else {
                "ui:badge_pvp_zone.png"
            };
            ZoneBannerState {
                map_id: self.current_map_id.clone(),
                map_name: map_name.clone(),
                is_pvp: true,
                owner_guild_id: self.owner_guild_id,
                owner_guild_name: self.owner_guild_name.clone(),
                self_is_owner,
                banner_text: format!("【开放 PVP · {map_name} · 占领帮派：{owner_str}】"),
                badge_atlas_key,
            }
        }
    }

    /// Click an AOI player to open their interaction popup (with exact One-Way PVP Conqueror feedback).
    pub fn click_player(&mut self, target_char_id: u64) -> Option<PlayerInteractionMenu> {
        let target = self.aoi_entities.get(&target_char_id)?.clone();
        self.selected_target_char_id = Some(target_char_id);
        Some(self.build_interaction_menu(&target))
    }

    pub fn active_interaction_menu(&self) -> Option<PlayerInteractionMenu> {
        let tid = self.selected_target_char_id?;
        let target = self.aoi_entities.get(&tid)?;
        Some(self.build_interaction_menu(target))
    }

    fn build_interaction_menu(&self, target: &EntitySummary) -> PlayerInteractionMenu {
        let self_guild_id = self.self_char.as_ref().and_then(|c| c.guild_id);
        let pvp_button = evaluate_pvp_button_state(
            self.is_pvp,
            self.owner_guild_id,
            self_guild_id,
            self.self_in_battle,
            target,
        );
        let self_id = self.self_char_id();
        let can_invite_party = !self.self_in_battle
            && target.party_id.is_none()
            && match &self.self_party {
                None => true,
                Some(p) => Some(p.leader_char_id) == self_id && p.members.len() < 5,
            };
        let can_apply_party =
            !self.self_in_battle && self.self_party.is_none() && target.party_id.is_some();
        PlayerInteractionMenu {
            target_char_id: target.char_id,
            target_name: target.name.clone(),
            target_class: target.class_id,
            target_guild_id: target.guild_id,
            target_guild_name: target.guild_name.clone(),
            target_party_id: target.party_id,
            is_target_map_owner: target.is_map_owner_guild,
            has_potential_aura: target.has_potential_aura,
            pvp_button,
            can_p2p_trade: !self.self_in_battle && !target.in_battle,
            can_invite_party,
            can_apply_party,
        }
    }

    /// Attempt to press the "发起切磋/PVP" button; blocks locally with exact tooltip if disabled,
    /// or returns `ClientMsg::InitiatePvp` when allowed!
    pub fn try_initiate_pvp(&self, target_char_id: u64) -> Result<ClientMsg, (PvpBlockReason, String)> {
        let target = self.aoi_entities.get(&target_char_id).ok_or_else(|| {
            (
                PvpBlockReason::TargetInBattle,
                "目标玩家已离开视野".to_string(),
            )
        })?;
        let menu = self.build_interaction_menu(target);
        match menu.pvp_button {
            PvpButtonState::Disabled { reason, tooltip, .. } => Err((reason, tooltip)),
            PvpButtonState::EnabledNormal { .. } | PvpButtonState::HighlightedConqueror { .. } => {
                Ok(ClientMsg::InitiatePvp { target_char_id })
            }
        }
    }

}
