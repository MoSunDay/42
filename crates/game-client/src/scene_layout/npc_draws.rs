//! 2.5D world-space renderer for humanized NPCs: renders every NPC on the active map with their
//! fixed 3D humanoid paper-doll (fixed face/hair/gender + fixed 6-slot equipment) AND their fixed
//! signature summon spirit beast idling beside them.

use game_data::{GameData, Grade};
use xianforge_core::MapData;

use crate::catalog::AssetCatalog;
use crate::paperdoll_cache::paperdoll_asset_key_with_appearance;
use crate::render_core::{Camera25D, SceneDrawRequest};

use super::tile_to_world;

/// Append 3D paper-doll draws + fixed companion pet draws for all humanized NPCs on `map_id`.
#[allow(clippy::too_many_arguments)]
pub fn append_humanized_npc_draws(
    draws: &mut Vec<SceneDrawRequest>,
    catalog: &AssetCatalog,
    game_data: &GameData,
    map: &MapData,
    map_id: &str,
    camera: &Camera25D,
    viewport_aspect: f32,
    time_sec: f32,
    aligned_grade: Grade,
    burn_active: bool,
) {
    let half_w = camera.half_height * viewport_aspect.max(0.8);
    let pitch_sin = camera.pitch_deg.to_radians().sin().max(0.35);
    let span_x = half_w + 5.5;
    let span_z = (camera.half_height / pitch_sin) + 6.5;

    for npc in game_data.npcs_on_map(map_id) {
        let (wx, wz) = tile_to_world(npc.pos_x as f32, npc.pos_y as f32);
        if (wx - camera.target.x).abs() > span_x || (wz - camera.target.z).abs() > span_z {
            continue;
        }
        let wy = map.sample_surface_height(npc.pos_x as f32, npc.pos_y as f32);
        let hero_app = xianbond::npc_hero_appearance(&npc.fixed_appearance);
        let base_asset = shared_proto::base_hero_asset_for_gender(hero_app.gender);
        let gear_apps = xianbond::npc_fixed_equipped_appearances(
            &npc.fixed_appearance,
            aligned_grade,
            burn_active,
        );
        let paperdoll_key = if catalog.has_visual(base_asset) {
            paperdoll_asset_key_with_appearance(base_asset, Some(&hero_app), &gear_apps)
        } else {
            npc.fixed_appearance.fallback_asset_id.clone()
        };

        let phase = (npc.fixed_pet.signature_seed % 17) as f32 * 0.37;
        let yaw = if npc.pos_x < map.width as u16 / 2 { 18.0 } else { -18.0 };
        let mut req = SceneDrawRequest::new(paperdoll_key, [wx, wy, wz]);
        req.scale = 1.02;
        req.yaw_deg = yaw;
        req.anim_name = Some("idle".to_string());
        req.time_sec = time_sec + phase;
        if burn_active {
            req.potential_ignited = true;
        }
        draws.push(req);

        // Fixed signature summon spirit beast standing beside this NPC!
        if let Some(pet_arch) = game_data.pet(&npc.fixed_pet.archetype_id) {
            if catalog.has_visual(&pet_arch.asset_id) {
                let side_sign = if npc.pos_x < map.width as u16 / 2 { 1.0 } else { -1.0 };
                let pwx = wx + side_sign * 0.88;
                let pwz = wz + 0.44;
                let pwy = map.sample_surface_height(
                    npc.pos_x as f32 + side_sign * 0.45,
                    npc.pos_y as f32 + 0.25,
                );
                let mut preq = SceneDrawRequest::new(&pet_arch.asset_id, [pwx, pwy, pwz]);
                preq.scale = 0.72;
                preq.yaw_deg = yaw * 0.8;
                preq.anim_name = Some("idle".to_string());
                preq.time_sec = time_sec * 1.05 + phase;
                draws.push(preq);
            }
        }
    }
}
