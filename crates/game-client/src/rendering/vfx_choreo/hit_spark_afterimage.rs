//! High-contrast Impact Hit Spark Cross (`120ms` diagonal star flare) and High-Speed Dash / Combo
//! School-Tinted Afterimage Snapshot Pool (`35ms` cadence, up to `4` trailing ghosts per unit).

use std::collections::HashMap;

use crate::render_core::SceneDrawRequest;

/// Standard lifetime of a heavy/crit contact diagonal Hit Spark Cross (120ms).
pub const HIT_SPARK_DURATION_SEC: f32 = 0.120;

/// Snapshot capture cadence during high-speed dash & multi-hit combos (35ms).
pub const AFTERIMAGE_CAPTURE_INTERVAL_SEC: f32 = 0.035;

/// Maximum concurrent fading afterimages retained per unit (3-4 clean trailing silhouettes).
pub const MAX_AFTERIMAGES_PER_UNIT: usize = 4;
/// Persistent battleground impact scar lifetime (scorch / sword gash / frost fracture fades over 2.5s).
pub const GROUND_DECAL_DURATION_SEC: f32 = 2.5;
const MAX_GROUND_DECALS: usize = 24;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroundDecalKind {
    SwordSlash,
    ThunderScorch,
    FrostCrack,
}

#[derive(Debug, Clone)]
pub struct GroundImpactDecal {
    pub world_pos: [f32; 3],
    pub kind: GroundDecalKind,
    pub yaw_deg: f32,
    pub scale: f32,
    pub elapsed_sec: f32,
    pub duration_sec: f32,
}

/// Maximum total afterimages across the entire 10v10 battlefield.
pub const MAX_TOTAL_AFTERIMAGES: usize = 24;

/// High-contrast diagonal screen-aligned impact cross star emitted at contact point.
#[derive(Debug, Clone, Copy)]
pub struct HitSparkCross {
    pub world_pos: [f32; 3],
    pub primary_color: [f32; 3],
    pub secondary_color: [f32; 3],
    pub scale: f32,
    pub roll_deg: f32,
    pub elapsed_sec: f32,
    pub duration_sec: f32,
}

/// Fading school-tinted translucent afterimage captured along a unit's dash or combo trajectory.
#[derive(Debug, Clone)]
pub struct DashAfterimage {
    pub unit_key: String,
    pub asset_id: String,
    pub world_pos: [f32; 3],
    pub yaw_deg: f32,
    pub scale: f32,
    pub anim_name: String,
    pub anim_time: f32,
    pub tint_color: [f32; 3],
    pub elapsed_sec: f32,
    pub duration_sec: f32,
}

/// Unified manager for 120ms Hit Spark Cross flashes & 35ms Dash/Combo Afterimages.
#[derive(Debug, Default, Clone)]
pub struct ImpactSparkAndAfterimageManager {
    sparks: Vec<HitSparkCross>,
    afterimages: Vec<DashAfterimage>,
    ground_decals: Vec<GroundImpactDecal>,
    capture_timers: HashMap<String, f32>,
    spark_seq: u32,
}

impl ImpactSparkAndAfterimageManager {
    pub fn clear(&mut self) {
        self.sparks.clear();
        self.afterimages.clear();
        self.ground_decals.clear();
        self.capture_timers.clear();
    }

    pub fn active_spark_count(&self) -> usize {
        self.sparks.len()
    }

    pub fn active_afterimage_count(&self) -> usize {
        self.afterimages.len()
    }

    pub fn active_ground_decal_count(&self) -> usize {
        self.ground_decals.len()
    }

    /// Spawn a 2.5-second persistent ground scorch / sword slash / frost crack impact decal.
    pub fn spawn_ground_decal(&mut self, world_pos: [f32; 3], kind: GroundDecalKind, yaw_deg: f32, scale: f32) {
        if self.ground_decals.len() >= MAX_GROUND_DECALS {
            self.ground_decals.remove(0);
        }
        self.ground_decals.push(GroundImpactDecal {
            world_pos: [world_pos[0], 0.022, world_pos[2]],
            kind,
            yaw_deg,
            scale: scale.clamp(0.45, 2.2),
            elapsed_sec: 0.0,
            duration_sec: GROUND_DECAL_DURATION_SEC,
        });
    }

    /// Spawn a crisp 120ms diagonal impact star cross (`__vfx_fx__:spark:cross`) at hit contact point.
    pub fn spawn_hit_spark(
        &mut self,
        world_pos: [f32; 3],
        primary_color: [f32; 3],
        secondary_color: [f32; 3],
        scale: f32,
        is_crit: bool,
    ) {
        if self.sparks.len() >= 16 {
            self.sparks.remove(0);
        }
        self.spark_seq = self.spark_seq.wrapping_add(1);
        let roll_deg = if self.spark_seq.is_multiple_of(2) {
            28.0
        } else {
            -32.0
        };
        self.sparks.push(HitSparkCross {
            world_pos: [world_pos[0], world_pos[1] + 0.62, world_pos[2]],
            primary_color,
            secondary_color,
            scale: (scale * if is_crit { 1.38 } else { 1.0 }).clamp(0.45, 2.2),
            roll_deg,
            elapsed_sec: 0.0,
            duration_sec: if is_crit {
                HIT_SPARK_DURATION_SEC * 1.18
            } else {
                HIT_SPARK_DURATION_SEC
            },
        });
    }

    /// Advance 35ms afterimage cadence for a dashing/comboing unit and capture up to 4 fading ghosts.
    #[allow(clippy::too_many_arguments)]
    pub fn sample_dash_afterimage(
        &mut self,
        unit_key: &str,
        asset_id: &str,
        world_pos: [f32; 3],
        yaw_deg: f32,
        scale: f32,
        anim_name: &str,
        anim_time: f32,
        tint_color: [f32; 3],
        dt_sec: f32,
    ) -> bool {
        let timer = self
            .capture_timers
            .entry(unit_key.to_string())
            .or_insert(AFTERIMAGE_CAPTURE_INTERVAL_SEC);
        *timer += dt_sec.max(0.0);
        if *timer < AFTERIMAGE_CAPTURE_INTERVAL_SEC {
            return false;
        }
        *timer -= AFTERIMAGE_CAPTURE_INTERVAL_SEC;

        // Enforce per-unit cap of 4 snapshots (evict oldest ghost of this unit)
        let per_unit = self
            .afterimages
            .iter()
            .filter(|a| a.unit_key == unit_key)
            .count();
        if per_unit >= MAX_AFTERIMAGES_PER_UNIT {
            if let Some(pos) = self.afterimages.iter().position(|a| a.unit_key == unit_key) {
                self.afterimages.remove(pos);
            }
        }
        if self.afterimages.len() >= MAX_TOTAL_AFTERIMAGES {
            self.afterimages.remove(0);
        }

        self.afterimages.push(DashAfterimage {
            unit_key: unit_key.to_string(),
            asset_id: asset_id.to_string(),
            world_pos,
            yaw_deg,
            scale: scale * 0.98,
            anim_name: anim_name.to_string(),
            anim_time,
            tint_color,
            elapsed_sec: 0.0,
            duration_sec: 0.21,
        });
        true
    }

    /// Immediately capture a fading afterimage ghost (used for crisp sidestep `UnitDodged` twins).
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_immediate_afterimage(
        &mut self,
        unit_key: &str,
        asset_id: &str,
        world_pos: [f32; 3],
        yaw_deg: f32,
        scale: f32,
        anim_name: &str,
        anim_time: f32,
        tint_color: [f32; 3],
        duration_sec: f32,
    ) {
        if self.afterimages.len() >= MAX_TOTAL_AFTERIMAGES {
            self.afterimages.remove(0);
        }
        self.afterimages.push(DashAfterimage {
            unit_key: unit_key.to_string(),
            asset_id: asset_id.to_string(),
            world_pos,
            yaw_deg,
            scale: scale * 0.98,
            anim_name: anim_name.to_string(),
            anim_time,
            tint_color,
            elapsed_sec: 0.0,
            duration_sec: duration_sec.clamp(0.14, 0.36),
        });
    }

    pub fn reset_unit_cadence(&mut self, unit_key: &str) {
        self.capture_timers.remove(unit_key);
    }

    pub fn tick(&mut self, dt_sec: f32) {
        let dt = dt_sec.max(0.0);
        for sp in &mut self.sparks {
            sp.elapsed_sec += dt;
        }
        self.sparks.retain(|sp| sp.elapsed_sec < sp.duration_sec);

        for ai in &mut self.afterimages {
            ai.elapsed_sec += dt;
        }
        self.afterimages
            .retain(|ai| ai.elapsed_sec < ai.duration_sec);
        for d in &mut self.ground_decals {
            d.elapsed_sec += dt;
        }
        self.ground_decals.retain(|d| d.elapsed_sec < d.duration_sec);
    }

    /// Append instanced Hit Spark Crosses (`__vfx_fx__:spark:cross`) and school-tinted Dash Afterimages.
    pub fn append_draws(&self, out: &mut Vec<SceneDrawRequest>) {
        for sp in &self.sparks {
            let u = (sp.elapsed_sec / sp.duration_sec.max(0.01)).clamp(0.0, 1.0);
            // Snappy flash pop-in (first 18%) then sharp razor contraction
            let scale_env = if u < 0.18 {
                0.55 + (u / 0.18) * 0.65
            } else {
                1.20 * (1.0 - (u - 0.18) / 0.82).powf(0.55)
            };
            let mut req = SceneDrawRequest::new("__vfx_fx__:spark:cross", sp.world_pos);
            req.anim_name = None;
            req.cast_shadow = false;
            req.roll_deg = sp.roll_deg;
            req.scale = (sp.scale * scale_env).max(0.08);
            req.vfx_progress = u.max(0.002);
            req.vfx_intensity = 2.25 * (1.0 - u * 0.55);
            req.dye_tint = [sp.primary_color[0], sp.primary_color[1], sp.primary_color[2], 0.92];
            req.vfx_secondary_color = [
                sp.secondary_color[0],
                sp.secondary_color[1],
                sp.secondary_color[2],
                1.0,
            ];
            out.push(req);
        }

        for ai in &self.afterimages {
            let u = (ai.elapsed_sec / ai.duration_sec.max(0.01)).clamp(0.0, 1.0);
            let fade = (1.0 - u) * (1.0 - u);
            let mut req = SceneDrawRequest::new(&ai.asset_id, ai.world_pos);
            req.yaw_deg = ai.yaw_deg;
            req.scale = ai.scale * (0.94 + 0.06 * fade);
            req.anim_name = Some(ai.anim_name.clone());
            req.time_sec = ai.anim_time;
            req.cast_shadow = false;
            req.potential_ignited = false;
            // Full-body luminous school-color ghost pulse (`dye_tint.w > 1.0` incandescent rim)
            req.dye_tint = [
                ai.tint_color[0],
                ai.tint_color[1],
                ai.tint_color[2],
                1.0 + (fade * 0.85).clamp(0.08, 0.85),
            ];
            out.push(req);
        }

        for d in &self.ground_decals {
            let u = (d.elapsed_sec / d.duration_sec.max(0.1)).clamp(0.0, 1.0);
            let fade = (1.0 - ((u - 0.35).max(0.0) / 0.65)).clamp(0.0, 1.0);
            let (asset, pri, sec) = match d.kind {
                GroundDecalKind::SwordSlash => ("__vfx_fx__:circle:crack_phys", [0.42, 0.78, 0.96], [0.96, 0.86, 0.56]),
                GroundDecalKind::ThunderScorch => ("__vfx_fx__:circle:crack_thunder", [0.58, 0.36, 0.94], [0.96, 0.64, 0.24]),
                GroundDecalKind::FrostCrack => ("__vfx_fx__:circle:crack_frost", [0.46, 0.88, 1.0], [0.88, 0.98, 1.0]),
            };
            let mut req = SceneDrawRequest::new(asset, d.world_pos);
            req.anim_name = None;
            req.cast_shadow = false;
            req.yaw_deg = d.yaw_deg;
            req.scale = d.scale;
            req.vfx_progress = (0.20 + u * 0.78).clamp(0.05, 0.99);
            req.vfx_intensity = 0.58 * fade;
            req.dye_tint = [pri[0], pri[1], pri[2], 0.85 * fade];
            req.vfx_secondary_color = [sec[0], sec[1], sec[2], 1.0];
            out.push(req);
        }
    }
}
