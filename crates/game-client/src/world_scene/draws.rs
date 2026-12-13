//! Pure 2.5D scene draw request builders, overhead tags & class preview cards.

use game_data::{GameData, Grade};
use xianforge_core::core::math3d::Vec3;
use xianforge_core::MapData;

use crate::render_core::{Camera25D, SceneDrawRequest};

use super::{ClassPreviewCard, ClientScreen, OverheadTag, WorldClientState};

impl WorldClientState {
    /// Overhead tags for self + all AOI players (name, `[帮派名]`, conqueror lord crown, potential aura).
    pub fn overhead_tags(&self) -> Vec<OverheadTag> {
        let mut tags = Vec::new();
        if let Some(me) = &self.self_char {
            let self_is_owner =
                self.owner_guild_id.is_some() && me.guild_id == self.owner_guild_id;
            let (self_is_leader, self_follow_idx, self_party_badge) = match &self.self_party {
                Some(p) if p.leader_char_id == me.char_id => {
                    (true, None, Some(format!("🚩 队长 ({}/5)", p.members.len())))
                }
                Some(p) => {
                    let idx = p
                        .members
                        .iter()
                        .filter(|m| {
                            m.char_id != p.leader_char_id
                                && m.status == shared_proto::PartyMemberStatus::Following
                        })
                        .position(|m| m.char_id == me.char_id)
                        .map(|i| (i + 1) as u8);
                    let badge = match idx {
                        Some(n) => Some(format!("跟随·{n}")),
                        None => Some("暂离".to_string()),
                    };
                    (false, idx, badge)
                }
                None => (false, None, None),
            };
            tags.push(OverheadTag {
                char_id: me.char_id,
                world_pos: grid_to_world(me.pos_x as f32, me.pos_y as f32, 1.85),
                name: me.name.clone(),
                guild_badge: me.guild_name.as_ref().map(|g| {
                    if self_is_owner {
                        format!("👑 [{g}·领主]")
                    } else {
                        format!("[{g}]")
                    }
                }),
                party_badge: self_party_badge,
                is_party_leader: self_is_leader,
                party_follow_index: self_follow_idx,
                is_map_owner_lord: self_is_owner,
                has_potential_aura: self.self_has_potential_aura(),
                in_battle: self.self_in_battle,
                is_self: true,
            });
        }
        for ent in self.aoi_entities.values() {
            let is_lord = ent.is_map_owner_guild
                || (self.owner_guild_id.is_some() && ent.guild_id == self.owner_guild_id);
            let party_badge = if ent.is_party_leader {
                Some("🚩 队长".to_string())
            } else if let Some(idx) = ent.party_follow_index {
                Some(format!("跟随·{idx}"))
            } else if ent.party_id.is_some() {
                Some("队员".to_string())
            } else {
                None
            };
            tags.push(OverheadTag {
                char_id: ent.char_id,
                world_pos: grid_to_world(ent.pos_x as f32, ent.pos_y as f32, 1.85),
                name: ent.name.clone(),
                guild_badge: ent.guild_name.as_ref().map(|g| {
                    if is_lord {
                        format!("👑 [{g}·领主]")
                    } else {
                        format!("[{g}]")
                    }
                }),
                party_badge,
                is_party_leader: ent.is_party_leader,
                party_follow_index: ent.party_follow_index,
                is_map_owner_lord: is_lord,
                has_potential_aura: ent.has_potential_aura,
                in_battle: ent.in_battle,
                is_self: false,
            });
        }
        tags
    }

    /// Build live 2.5D GPU draw calls (`WgpuRenderer`) for Login/ClassSelect or WorldRoaming!
    pub fn build_25d_scene_draws(&self, time_sec: f32) -> (Camera25D, Vec<SceneDrawRequest>) {
        match self.screen {
            ClientScreen::Login | ClientScreen::ClassSelect => {
                let mut draws = Vec::with_capacity(5);
                let mut pav = SceneDrawRequest::new("scene_changan_pavilion", [0.0, 0.0, -3.2]);
                pav.scale = 1.4;
                draws.push(pav);

                let positions = [-2.4f32, -0.8, 0.8, 2.4];
                for (idx, preview) in self.login.class_previews.iter().enumerate() {
                    let selected = preview.class_id == self.login.selected_class;
                    let x = positions.get(idx).copied().unwrap_or(0.0);
                    let z = if selected { 0.9 } else { 0.2 };
                    let mut req = SceneDrawRequest::new(&preview.hero_asset_id, [x, 0.0, z]);
                    req.scale = if selected { 1.18 } else { 0.94 };
                    req.yaw_deg = 0.0;
                    req.anim_name = Some(if selected { "cast" } else { "idle" }.into());
                    req.time_sec = time_sec;
                    req.potential_ignited = selected;
                    req.grade_highlight = if selected { Some(Grade::Jia) } else { None };
                    draws.push(req);
                }

                let cam = Camera25D::login_showcase();
                (cam, draws)
            }
            ClientScreen::WorldRoaming | ClientScreen::InBattle => {
                let (self_gx, self_gy) = self
                    .self_char
                    .as_ref()
                    .map(|c| (c.pos_x as f32, c.pos_y as f32))
                    .unwrap_or((10.0, 8.0));
                let self_y = self
                    .current_map_grid
                    .as_ref()
                    .map(|g| g.sample_surface_height(self_gx, self_gy))
                    .unwrap_or(0.0);
                let (self_wx, self_wz) = crate::scene_layout::tile_to_world(self_gx, self_gy);
                let self_world = [self_wx, self_y, self_wz];
                let cam = Camera25D::world_turn_based(
                    Vec3::new(self_wx, self_y + 0.55, self_wz),
                    crate::render_core::DEFAULT_WORLD_HALF_HEIGHT,
                );
                let mut draws = Vec::new();

                // 1. Continuous 3D terraced terrain, animated water/lava, decals, weather & real MapData props!
                if let Some(grid) = &self.current_map_grid {
                    crate::scene_layout::append_real_map_draws(
                        &mut draws,
                        &self.catalog,
                        grid,
                        &self.current_map_id,
                        &cam,
                        16.0 / 9.0,
                        time_sec,
                        self.owner_guild_id.is_some(),
                    );
                }

                // 2. Self hero (real-time 6-slot 3D paper-doll assembly, elevation-grounded!)
                if let Some(me) = &self.self_char {
                    let self_asset = crate::paperdoll_cache::paperdoll_asset_key_for_char(me);
                    let mut r = SceneDrawRequest::new(self_asset, self_world);
                    r.yaw_deg = self.facing_yaw_deg;
                    r.anim_name = Some(
                        if self.active_path.is_empty() { "idle" } else { "walk" }.into(),
                    );
                    r.time_sec = time_sec;
                    r.potential_ignited = self.self_has_potential_aura();
                    if self.owner_guild_id.is_some() && me.guild_id == self.owner_guild_id {
                        r.grade_highlight = Some(Grade::Jia);
                    }
                    draws.push(r);
                }

                // 3. All other AOI players on the same map (elevation-grounded!)
                for ent in self.aoi_entities.values() {
                    let ey = self
                        .current_map_grid
                        .as_ref()
                        .map(|g| g.sample_surface_height(ent.pos_x as f32, ent.pos_y as f32))
                        .unwrap_or(0.0);
                    let (ewx, ewz) = crate::scene_layout::tile_to_world(ent.pos_x as f32, ent.pos_y as f32);
                    let custom_app = if !ent.sect_chosen || ent.hero_asset_id.starts_with("hero_plain_") {
                        Some(&ent.appearance)
                    } else {
                        None
                    };
                    let peer_asset = crate::paperdoll_cache::paperdoll_asset_key_with_appearance(
                        &ent.hero_asset_id,
                        custom_app,
                        &ent.equipped_appearances,
                    );
                    let mut r = SceneDrawRequest::new(peer_asset, [ewx, ey, ewz]);
                    r.anim_name = Some(if ent.in_battle { "attack" } else { "idle" }.into());
                    r.time_sec = time_sec;
                    r.potential_ignited = ent.has_potential_aura;
                    if ent.is_map_owner_guild {
                        r.grade_highlight = Some(Grade::Jia);
                    } else if Some(ent.char_id) == self.selected_target_char_id {
                        r.grade_highlight = Some(Grade::Yi);
                    }
                    draws.push(r);
                }

                (cam, draws)
            }
        }
    }
}


pub(super) fn build_class_previews(data: &GameData) -> Vec<ClassPreviewCard> {
    data.classes
        .classes
        .iter()
        .map(|cls| {
            let core_skills = cls
                .skills
                .iter()
                .filter(|s| s.required_talent.is_none())
                .map(|s| (s.name.clone(), s.description.clone(), s.mp_cost))
                .collect();
            let route_branches = cls
                .talents
                .iter()
                .map(|t| (t.name.clone(), t.description.clone()))
                .collect();
            ClassPreviewCard {
                class_id: cls.id,
                name: cls.name.clone(),
                role_label: cls.role_label.clone(),
                hero_asset_id: cls.hero_asset_id.clone(),
                base_aptitude: data.classes.character_base_aptitude,
                default_skill_rank: data.classes.default_skill_rank,
                bonus_route_points: data.classes.bonus_skill_points,
                passive_name: cls.passive.name.clone(),
                passive_desc: cls.passive.description.clone(),
                core_skills,
                route_branches,
            }
        })
        .collect()
}

fn grid_to_world(gx: f32, gy: f32, y_height: f32) -> [f32; 3] {
    let (wx, wz) = crate::scene_layout::tile_to_world(gx, gy);
    [wx, y_height, wz]
}

pub(super) fn yaw_between(from: (usize, usize), to: (usize, usize)) -> f32 {
    let dx = to.0 as f32 - from.0 as f32;
    let dz = to.1 as f32 - from.1 as f32;
    dx.atan2(dz).to_degrees()
}

pub(super) fn clamp_to_walkable(grid: &MapData, x: usize, y: usize) -> (usize, usize) {
    let cx = x.min(grid.width.saturating_sub(1));
    let cy = y.min(grid.height.saturating_sub(1));
    if grid.is_walkable(cx, cy) {
        return (cx, cy);
    }
    if let Some(sp) = grid.markers.iter().find(|m| m.kind == "spawn" && grid.is_walkable(m.x, m.y)) {
        return (sp.x, sp.y);
    }
    for yy in 0..grid.height {
        for xx in 0..grid.width {
            if grid.is_walkable(xx, yy) {
                return (xx, yy);
            }
        }
    }
    (0, 0)
}
