//! Persistent 3-tier Volumetric 3D Battle Status Auras (38+ canonical status keys).
//!
//! Eliminates flat-disk clichés and the legacy `stealth -> golden lotus` bug:
//! - `stealth`: NEVER draws a golden floor lotus; pairs with the 38% translucent phantom shader
//!   and emits only a faint misty indigo shadow wisp (`barrier:ring`).
//! - `burn` / `pet_burn`: rising 3D helical flame licks (`beam:fire`) around torso + ember base.
//! - `seal_*`: upright orbiting vermilion talisman seal (`pitch_deg = 78°`) + vertical chains.
//! - Complete coverage for `dazed`, `poison`, `bleed`, `bastion_oath_guard`, `jade_aegis_reflect`,
//!   `wraith_countdown` (renders even on downed corpses!), `perception`, `opening_barrier`, and more.

use shared_proto::BattleUnitSnapshot;

use crate::render_core::SceneDrawRequest;

use super::types::{StatusAuraSpec, StatusAuraTier};

/// Canonical audit list of 36+ distinct battle status keys with volumetric 3D persistent auras.
pub const ALL_36_STATUS_AURA_KEYS: [&str; 36] = [
    "seal_both",
    "seal_magic_artifact_and_shred",
    "seal_magic",
    "seal_magic_and_shred",
    "seal_artifact",
    "seal_medicine",
    "chaos",
    "dazed",
    "rest",
    "perception",
    "phys_immune",
    "magic_immune",
    "magic_dmg_reduce",
    "phys_dmg_reduce",
    "shield",
    "bastion_oath_guard",
    "jade_aegis_reflect",
    "opening_barrier",
    "counter_stance",
    "seal_immune",
    "delayed_strike",
    "matk_crit_up",
    "lifesteal_chase_buff",
    "taunt",
    "wraith_countdown",
    "burn",
    "pet_burn",
    "poison",
    "bleed",
    "anti_heal",
    "def_down_major",
    "mdef_down",
    "spd_down",
    "spd_up",
    "patk_pdef_up",
    "stealth",
];

#[allow(clippy::too_many_arguments)]
const fn aura(
    tier: StatusAuraTier,
    priority: u8,
    synthetic_mesh: &'static str,
    y_offset: f32,
    base_scale: f32,
    spin_deg_per_sec: f32,
    primary_color: [f32; 3],
    secondary_color: [f32; 3],
    intensity: f32,
    vfx_param: f32,
) -> StatusAuraSpec {
    StatusAuraSpec {
        tier,
        priority,
        synthetic_mesh,
        y_offset,
        base_scale,
        spin_deg_per_sec,
        primary_color,
        secondary_color,
        intensity,
        vfx_param,
    }
}

/// Resolve volumetric 3D status aura parameters for all 36+ canonical battle status keys.
pub fn status_aura_spec(status_key: &str) -> Option<StatusAuraSpec> {
    use StatusAuraTier::*;
    let spec = match status_key {
        // ---- Tier 1: Overhead Control / Seal / Perception ----
        "seal_both" => aura(OverheadControl, 1, "__vfx_fx__:barrier:prism", 0.62, 1.06, 22.0, [0.34, 0.88, 1.0], [0.88, 0.98, 1.0], 1.18, 0.35),
        "seal_magic_artifact_and_shred" => aura(OverheadControl, 2, "__vfx_fx__:barrier:ring", 0.96, 0.82, 115.0, [0.96, 0.36, 0.22], [1.0, 0.86, 0.32], 1.26, 0.45),
        "seal_magic" | "seal_magic_and_shred" => aura(OverheadControl, 3, "__vfx_fx__:barrier:ring", 0.94, 0.78, 95.0, [0.76, 0.28, 1.0], [1.0, 0.82, 0.30], 1.22, 0.40),
        "seal_artifact" => aura(OverheadControl, 4, "__vfx_fx__:barrier:ring", 0.94, 0.74, -95.0, [1.0, 0.56, 0.16], [1.0, 0.90, 0.46], 1.20, 0.36),
        "seal_medicine" => aura(OverheadControl, 5, "__vfx_fx__:barrier:ring", 0.94, 0.74, 90.0, [0.96, 0.24, 0.42], [1.0, 0.76, 0.80], 1.20, 0.36),
        "chaos" => aura(OverheadControl, 6, "__vfx_fx__:circle:lotus", 1.56, 0.68, -150.0, [0.84, 0.26, 1.0], [1.0, 0.46, 0.86], 1.22, 0.0),
        "dazed" => aura(OverheadControl, 7, "__vfx_fx__:circle:thunder", 1.58, 0.72, 195.0, [1.0, 0.88, 0.24], [1.0, 0.98, 0.82], 1.32, 0.0),
        "perception" => aura(OverheadControl, 8, "__vfx_fx__:circle:sword", 1.54, 0.64, 72.0, [1.0, 0.86, 0.30], [0.46, 0.94, 1.0], 1.18, 0.0),
        "rest" => aura(OverheadControl, 10, "__vfx_fx__:barrier:ring", 1.38, 0.56, 38.0, [0.70, 0.78, 0.92], [0.92, 0.96, 1.0], 0.85, 0.0),

        // ---- Tier 2: Body Protection / Reflective Crystal / Flame / Ghost ----
        "phys_immune" => aura(BodyProtection, 1, "__vfx_fx__:barrier:dome", 0.58, 1.08, 42.0, [1.0, 0.82, 0.24], [1.0, 0.98, 0.82], 1.32, 0.55),
        "magic_immune" => aura(BodyProtection, 2, "__vfx_fx__:barrier:dome", 0.58, 1.06, -48.0, [0.62, 0.46, 1.0], [0.76, 0.94, 1.0], 1.28, 0.50),
        "bastion_oath_guard" => aura(BodyProtection, 3, "__vfx_fx__:barrier:prism", 0.60, 1.08, 38.0, [1.0, 0.82, 0.24], [0.46, 0.96, 0.80], 1.32, 0.52),
        "jade_aegis_reflect" => aura(BodyProtection, 4, "__vfx_fx__:barrier:prism", 0.60, 1.06, -44.0, [0.18, 0.92, 0.74], [0.74, 0.98, 1.0], 1.28, 0.50),
        "magic_dmg_reduce" => aura(BodyProtection, 5, "__vfx_fx__:barrier:dome", 0.56, 1.02, 36.0, [0.36, 0.84, 1.0], [0.88, 0.98, 1.0], 1.05, 0.25),
        "phys_dmg_reduce" => aura(BodyProtection, 6, "__vfx_fx__:barrier:dome", 0.56, 1.02, -36.0, [1.0, 0.72, 0.26], [1.0, 0.94, 0.72], 1.05, 0.25),
        "shield" | "opening_barrier" => aura(BodyProtection, 7, "__vfx_fx__:barrier:dome", 0.56, 0.98, 30.0, [0.22, 0.92, 0.74], [0.82, 1.0, 0.92], 1.04, 0.20),
        "counter_stance" => aura(BodyProtection, 8, "__vfx_fx__:barrier:ring", 0.62, 1.04, 165.0, [0.32, 0.88, 1.0], [1.0, 0.88, 0.44], 1.18, 0.30),
        "seal_immune" => aura(BodyProtection, 9, "__vfx_fx__:barrier:ring", 0.54, 0.96, 64.0, [0.74, 1.0, 0.94], [1.0, 1.0, 1.0], 0.98, 0.12),
        "burn" | "pet_burn" => aura(BodyProtection, 10, "__vfx_fx__:beam:fire", 0.62, 0.92, 130.0, [1.0, 0.38, 0.12], [1.0, 0.86, 0.30], 1.28, 0.40),
        "wraith_countdown" => aura(BodyProtection, 11, "__vfx_fx__:orb:seal", 0.84, 0.72, 110.0, [0.56, 0.30, 1.0], [0.36, 0.92, 1.0], 1.34, 0.35),
        "delayed_strike" | "matk_crit_up" | "lifesteal_chase_buff" | "taunt" => aura(
            BodyProtection, 12, "__vfx_fx__:barrier:ring", 0.54, 0.94, 120.0,
            if status_key == "matk_crit_up" { [0.68, 0.42, 1.0] }
            else if status_key == "lifesteal_chase_buff" || status_key == "taunt" { [0.98, 0.26, 0.34] }
            else { [1.0, 0.80, 0.26] },
            [1.0, 0.94, 0.72], 1.14, 0.22,
        ),
        // Stealth phantom: ONLY a subtle dark-indigo shadowy wisp around waist (ZERO bright golden lotus!)
        "stealth" => aura(BodyProtection, 15, "__vfx_fx__:barrier:ring", 0.44, 0.82, -26.0, [0.22, 0.44, 0.78], [0.34, 0.72, 0.98], 0.42, 0.08),

        // ---- Tier 3: Ground / Rising Toxic / Crimson / Stat Aura ----
        "poison" => aura(GroundFoot, 1, "__vfx_fx__:burst:heal", 0.42, 0.88, 68.0, [0.32, 0.86, 0.24], [0.62, 0.24, 0.88], 1.18, 0.25),
        "bleed" => aura(GroundFoot, 2, "__vfx_fx__:burst:shards", 0.44, 0.86, -74.0, [0.84, 0.12, 0.18], [0.46, 0.06, 0.12], 1.16, 0.25),
        "anti_heal" => aura(GroundFoot, 3, "__vfx_fx__:circle:sword", 0.026, 0.84, -64.0, [0.96, 0.18, 0.34], [0.68, 0.20, 0.92], 1.14, 0.0),
        "def_down_major" | "pdef_down" | "enemy_pdef_down" | "mdef_down"
        | "patk_down" | "enemy_all_patk_down" | "dmg_down" | "enemy_dmg_down" => {
            aura(GroundFoot, 4, "__vfx_fx__:circle:afterglow", 0.026, 0.82, -52.0, [0.80, 0.24, 0.82], [1.0, 0.46, 0.56], 1.04, 0.0)
        }
        "spd_down" | "enemy_spd_down" => aura(GroundFoot, 5, "__vfx_fx__:circle:thunder", 0.026, 0.80, -28.0, [0.34, 0.74, 1.0], [0.80, 0.94, 1.0], 0.96, 0.0),
        "spd_up" | "ally_spd_up" | "ally_all_spd_up" | "cleanse_and_spd_up" => aura(GroundFoot, 6, "__vfx_fx__:circle:sword", 0.026, 0.82, 120.0, [0.26, 0.94, 0.86], [0.90, 1.0, 0.96], 1.02, 0.0),
        "patk_up" | "ally_patk_up" | "patk_pdef_up" | "pdef_up" | "ally_pdef_up"
        | "ally_all_pdef_up" | "matk_up" | "matk_mdef_up" => aura(
            GroundFoot, 7, "__vfx_fx__:circle:lotus", 0.026, 0.80, 58.0,
            if status_key.contains("matk") { [0.36, 0.86, 1.0] } else { [0.98, 0.78, 0.28] },
            [1.0, 0.96, 0.78], 0.95, 0.0,
        ),
        _ => return None,
    };
    Some(spec)
}

/// Emit up to 3 spatially separated volumetric 3D persistent status auras (plus 3D companion layers
/// for rising burn tongues, upright orbiting seals, and downed 幽冥魂 wraith countdown flames!).
pub fn append_persistent_status_auras_for_unit(
    unit: &BattleUnitSnapshot,
    world_pos: [f32; 3],
    time_sec: f32,
    out: &mut Vec<SceneDrawRequest>,
) -> usize {
    let unit_scale = if unit.is_pet { 0.84 } else { 1.0 };
    let phase = (unit.unit_ref.slot as f32) * 0.65;

    // Downed `幽冥魂` corpse countdown flame stays visible while `!unit.alive`!
    if !unit.alive {
        let has_wraith = unit.statuses.iter().any(|s| s.key == "wraith_countdown");
        if has_wraith {
            if let Some(spec) = status_aura_spec("wraith_countdown") {
                let mut req = SceneDrawRequest::new(
                    spec.synthetic_mesh,
                    [world_pos[0], world_pos[1] + 0.72 + 0.10 * (time_sec * 3.2 + phase).sin(), world_pos[2]],
                );
                req.yaw_deg = (time_sec * spec.spin_deg_per_sec) % 360.0;
                req.scale = spec.base_scale * unit_scale;
                req.anim_name = None;
                req.time_sec = time_sec + phase;
                req.cast_shadow = false;
                req.vfx_intensity = spec.intensity;
                req.dye_tint = [spec.primary_color[0], spec.primary_color[1], spec.primary_color[2], 0.92];
                req.vfx_secondary_color = [spec.secondary_color[0], spec.secondary_color[1], spec.secondary_color[2], 1.0];
                out.push(req);
                return 1;
            }
        }
        return 0;
    }

    let mut best_overhead: Option<(String, StatusAuraSpec)> = None;
    let mut best_body: Option<(String, StatusAuraSpec)> = None;
    let mut best_ground: Option<(String, StatusAuraSpec)> = None;

    let mut consider = |key: &str, spec: StatusAuraSpec| {
        let slot = match spec.tier {
            StatusAuraTier::OverheadControl => &mut best_overhead,
            StatusAuraTier::BodyProtection => &mut best_body,
            StatusAuraTier::GroundFoot => &mut best_ground,
        };
        if slot.as_ref().is_none_or(|(_, cur)| spec.priority < cur.priority) {
            *slot = Some((key.to_string(), spec));
        }
    };

    for st in &unit.statuses {
        if let Some(spec) = status_aura_spec(&st.key) {
            consider(&st.key, spec);
        }
    }
    if unit.shield > 0 {
        if let Some(mut s) = status_aura_spec("shield") {
            let ratio = (unit.shield as f32 / unit.max_hp.max(1) as f32).clamp(0.08, 1.0);
            s.base_scale = 0.88 + 0.22 * ratio;
            s.intensity = 0.82 + 0.42 * ratio;
            consider("shield", s);
        }
    }

    let mut emitted = 0usize;
    for (key, spec) in [best_overhead, best_body, best_ground].into_iter().flatten() {
        let pulse = 1.0 + 0.05 * ((time_sec * 3.4 + phase).sin());
        let bob_y = if spec.tier == StatusAuraTier::OverheadControl && spec.y_offset > 0.85 {
            0.05 * (time_sec * 2.8 + phase).sin()
        } else {
            0.0
        };
        let is_upright_seal = matches!(
            key.as_str(),
            "seal_magic" | "seal_magic_and_shred" | "seal_artifact" | "seal_medicine" | "seal_magic_artifact_and_shred"
        );
        let mut req = SceneDrawRequest::new(
            spec.synthetic_mesh,
            [world_pos[0], world_pos[1] + spec.y_offset * unit_scale + bob_y, world_pos[2]],
        );
        req.yaw_deg = (time_sec * spec.spin_deg_per_sec) % 360.0;
        req.pitch_deg = if is_upright_seal { 76.0 } else if key == "dazed" { 16.0 } else { 0.0 };
        req.roll_deg = if is_upright_seal { 14.0 * (time_sec * 2.4 + phase).sin() } else { 0.0 };
        req.scale = spec.base_scale * unit_scale * pulse;
        req.anim_name = None;
        req.time_sec = time_sec + phase;
        req.cast_shadow = false;
        req.vfx_progress = 0.0;
        req.vfx_intensity = spec.intensity;
        req.vfx_param = spec.vfx_param;
        req.dye_tint = [spec.primary_color[0], spec.primary_color[1], spec.primary_color[2], if key == "stealth" { 0.36 } else { 0.90 }];
        req.vfx_secondary_color = [spec.secondary_color[0], spec.secondary_color[1], spec.secondary_color[2], 1.0];
        out.push(req);
        emitted += 1;

        // 3D companion layers: counter-orbiting binding chain on seals, ember bed under rising flames!
        if is_upright_seal {
            let mut chain = SceneDrawRequest::new(
                "__vfx_fx__:barrier:ring",
                [world_pos[0], world_pos[1] + 0.56 * unit_scale, world_pos[2]],
            );
            chain.yaw_deg = (-time_sec * 70.0) % 360.0;
            chain.pitch_deg = -68.0;
            chain.scale = 0.76 * unit_scale;
            chain.anim_name = None;
            chain.cast_shadow = false;
            chain.vfx_intensity = 0.92;
            chain.dye_tint = [spec.secondary_color[0], spec.secondary_color[1], spec.secondary_color[2], 0.82];
            chain.vfx_secondary_color = [spec.primary_color[0], spec.primary_color[1], spec.primary_color[2], 1.0];
            out.push(chain);
            emitted += 1;
        } else if key == "burn" || key == "pet_burn" {
            let mut ember = SceneDrawRequest::new(
                "__vfx_fx__:circle:afterglow",
                [world_pos[0], world_pos[1] + 0.026, world_pos[2]],
            );
            ember.yaw_deg = (time_sec * 52.0) % 360.0;
            ember.scale = 0.82 * unit_scale * pulse;
            ember.anim_name = None;
            ember.cast_shadow = false;
            ember.vfx_intensity = 1.05;
            ember.dye_tint = [1.0, 0.34, 0.10, 0.85];
            ember.vfx_secondary_color = [1.0, 0.84, 0.28, 1.0];
            out.push(ember);
            emitted += 1;
        }
    }

    emitted
}
