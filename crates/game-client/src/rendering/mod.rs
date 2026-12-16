//! Platform-neutral 2.5D Guofeng rendering core, WGSL shaders, terrain/map compiler,
//! skeletal cross-fade blending, procedural UI/icon atlas, battle camera rig, and 4-stage VFX choreography.

pub mod anim_additive;
pub mod anim_blend;
pub mod atlas;
pub mod battle_camera;
pub mod camera_kinematics;
pub mod facial_expr;
pub mod pet_portrait_framing;
pub mod portrait_raster;
pub mod portrait_studio;
pub mod hit_flash_sfx;
pub mod item_icon_overlay;
pub mod lighting;
pub mod map_renderer;
pub mod paperdoll_cache;
pub mod render_core;
pub mod screen_fx;
pub mod shaders;
pub mod spring_bone;
pub mod vfx_choreo;
