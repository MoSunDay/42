//! 2.5D world-scene 3D rendering, Tiangan-grade halo tinting & screen-space picking
//! for hourly visible guaranteed Bing+ summons (整点明雷) on `L01` (`map_wanling_sanctuary`).

use game_data::Grade;
use shared_proto::{PetRealmSpawnState, PetRealmSpawnView};
use xianforge_core::core::math3d::Vec3;
use xianforge_core::MapData;

use crate::catalog::AssetCatalog;
use crate::render_core::{Camera25D, SceneDrawRequest};

use super::{tile_to_world, TILE_WORLD_SIZE};

/// Heroic scale multiplier emphasizing hourly Bing+ visible summons on `L01`.
pub const HOURLY_SPAWN_MODEL_SCALE: f32 = 1.25;

/// World-space interaction radius (~2.15 tiles, comfortably within server proximity tolerance).
pub const HOURLY_SPAWN_ENGAGE_RADIUS_WORLD: f32 = TILE_WORLD_SIZE * 2.15;

/// Screen-space normalized pick radius when left-clicking a 3D hourly spawn on the canvas.
pub const HOURLY_SPAWN_PICK_RADIUS_NORM: f32 = 0.056;

/// Subtle idle patrol orbit radius in tile coordinates around the spawn anchor.
const HOURLY_SPAWN_PATROL_TILES: f32 = 0.20;

/// Screen-space pick result for an active hourly Bing+ spawn.
#[derive(Debug, Clone, PartialEq)]
pub struct PickedPetRealmSpawn {
    pub spawn_id: u64,
    pub pet_name: String,
    pub grade: Grade,
    pub state: PetRealmSpawnState,
    pub wx: f32,
    pub wz: f32,
    pub screen_dist: f32,
}

/// Returns `true` when an hourly spawn should be rendered and interactable on the 2.5D scene.
#[inline]
pub const fn is_spawn_visible_in_scene(state: PetRealmSpawnState) -> bool {
    matches!(
        state,
        PetRealmSpawnState::Available | PetRealmSpawnState::Engaged
    )
}

/// Canonical Tiangan-grade shader tint `[r, g, b, blend]` for `vfx_hourly_grade_halo`:
/// - 丙 (`Bing`): 青玉天蓝 `#60A5FA`
/// - 乙 (`Yi`):   紫霞霓光 `#C084FC`
/// - 甲 (`Jia`):  流金琥珀 `#FBBF24`
///
/// Active combat (`engaged = true`) shifts slightly warmer toward crimson-amber to signal contestation.
pub fn hourly_grade_halo_tint(grade: Grade, engaged: bool) -> [f32; 4] {
    let base: [f32; 4] = match grade {
        Grade::Bing => [0.376, 0.647, 0.980, 0.84],
        Grade::Yi => [0.753, 0.518, 0.988, 0.88],
        Grade::Jia => [0.984, 0.749, 0.141, 0.94],
        Grade::Ding => [0.320, 0.820, 0.640, 0.78],
        Grade::Wu => [0.720, 0.760, 0.820, 0.70],
    };
    if engaged {
        [
            (base[0] * 0.55 + 0.98 * 0.45).min(1.0),
            (base[1] * 0.55 + 0.36 * 0.45).min(1.0),
            (base[2] * 0.55 + 0.24 * 0.45).min(1.0),
            0.94,
        ]
    } else {
        base
    }
}

/// Compute exact elevation-grounded 3D world position `[wx, wy, wz]` of an hourly spawn at `time_sec`.
pub fn hourly_spawn_world_pos(
    map: &MapData,
    spawn: &PetRealmSpawnView,
    time_sec: f32,
) -> [f32; 3] {
    let phase = (spawn.spawn_id as f32) * 1.37;
    let (ox, oy) = if spawn.state == PetRealmSpawnState::Available {
        let ang = time_sec * 0.85 + phase;
        (
            ang.cos() * HOURLY_SPAWN_PATROL_TILES,
            ang.sin() * (HOURLY_SPAWN_PATROL_TILES * 0.75),
        )
    } else {
        (0.0, 0.0)
    };
    let gx = (spawn.pos_x as f32 + ox).clamp(0.0, map.width.saturating_sub(1) as f32);
    let gy = (spawn.pos_y as f32 + oy).clamp(0.0, map.height.saturating_sub(1) as f32);
    let (wx, wz) = tile_to_world(gx, gy);
    let wy = map.sample_surface_height(gx, gy);
    [wx, wy, wz]
}

/// Append 3D draws for every active (`Available` | `Engaged`) hourly Bing+ spawn on `L01`:
/// 1. Ground-hugging rotating `vfx_hourly_grade_halo` tinted by Tiangan grade (`Bing`/`Yi`/`Jia`)
/// 2. Real 3D summon model (`spawn.asset_id`, `scale = 1.25`) with idle/attack animation & grade rim.
///
/// Spawns in `Captured`, `Defeated`, or `Expired` states are skipped immediately so visibility
/// stays strictly synchronized with authoritative server broadcasts with zero flicker.
#[allow(clippy::too_many_arguments)]
pub fn append_pet_realm_hourly_spawn_draws(
    draws: &mut Vec<SceneDrawRequest>,
    catalog: &AssetCatalog,
    map: &MapData,
    spawns: &[PetRealmSpawnView],
    camera: &Camera25D,
    viewport_aspect: f32,
    time_sec: f32,
) {
    let half_w = camera.half_height * viewport_aspect.max(0.8);
    let pitch_sin = camera.pitch_deg.to_radians().sin().max(0.35);
    let span_x = half_w + 5.5;
    let span_z = (camera.half_height / pitch_sin) + 6.5;

    for spawn in spawns {
        if !is_spawn_visible_in_scene(spawn.state) {
            continue;
        }
        let [wx, wy, wz] = hourly_spawn_world_pos(map, spawn, time_sec);
        if (wx - camera.target.x).abs() > span_x || (wz - camera.target.z).abs() > span_z {
            continue;
        }
        let engaged = spawn.state == PetRealmSpawnState::Engaged;
        let phase = (spawn.spawn_id as f32) * 1.13;

        // 1. Rotating Tiangan-grade spirit halo at exact ground surface height
        if catalog.has_visual("vfx_hourly_grade_halo") {
            let pulse = (time_sec * 3.2 + phase).sin();
            let mut halo = SceneDrawRequest::new("vfx_hourly_grade_halo", [wx, wy + 0.05, wz]);
            halo.scale = 1.30 + 0.08 * pulse;
            halo.yaw_deg = (time_sec * (if engaged { 72.0 } else { 38.0 }) + phase * 30.0) % 360.0;
            halo.cast_shadow = false;
            halo.anim_name = None;
            halo.time_sec = time_sec;
            halo.dye_tint = hourly_grade_halo_tint(spawn.grade, engaged);
            halo.vfx_progress = ((time_sec * 0.65 + phase * 0.1).fract()).max(0.01);
            halo.vfx_intensity = if engaged { 1.55 } else { 1.30 };
            draws.push(halo);
        }

        // 2. Heroic-scale 3D summon model with breathing/patrol sway or active-combat stance
        let asset_id = if catalog.has_visual(&spawn.asset_id) {
            spawn.asset_id.as_str()
        } else {
            "pet_paopao"
        };
        let mut pet = SceneDrawRequest::new(asset_id, [wx, wy, wz]);
        pet.scale = HOURLY_SPAWN_MODEL_SCALE;
        pet.yaw_deg = if engaged {
            (time_sec * 95.0 + phase).sin() * 28.0
        } else {
            let patrol_dir = time_sec * 0.85 + phase;
            (-patrol_dir.sin()).atan2(patrol_dir.cos()).to_degrees()
        };
        pet.anim_name = Some(if engaged { "attack" } else { "idle" }.to_string());
        pet.time_sec = if engaged { time_sec * 1.25 } else { time_sec };
        pet.grade_highlight = Some(spawn.grade);
        pet.cast_shadow = true;
        draws.push(pet);
    }
}

/// Screen-space left-click picking for active hourly Bing+ spawns on `L01`.
#[allow(clippy::too_many_arguments)]
pub fn pick_pet_realm_spawn_screen(
    spawns: &[PetRealmSpawnView],
    map: &MapData,
    camera: &Camera25D,
    phys_w: u32,
    phys_h: u32,
    norm_x: f32,
    norm_y: f32,
    time_sec: f32,
) -> Option<PickedPetRealmSpawn> {
    let mut best: Option<PickedPetRealmSpawn> = None;
    for spawn in spawns {
        if !is_spawn_visible_in_scene(spawn.state) {
            continue;
        }
        let [wx, wy, wz] = hourly_spawn_world_pos(map, spawn, time_sec);
        let Some([pu, pv]) = camera.project_to_norm(Vec3::new(wx, wy + 0.95, wz), phys_w, phys_h)
        else {
            continue;
        };
        let d = ((pu - norm_x).powi(2) + (pv - norm_y).powi(2)).sqrt();
        if d <= HOURLY_SPAWN_PICK_RADIUS_NORM
            && best.as_ref().is_none_or(|b| d < b.screen_dist)
        {
            best = Some(PickedPetRealmSpawn {
                spawn_id: spawn.spawn_id,
                pet_name: spawn.pet_name.clone(),
                grade: spawn.grade,
                state: spawn.state,
                wx,
                wz,
                screen_dist: d,
            });
        }
    }
    best
}
