//! Persistent 3-Tier Volumetric 3D Battle Status Auras with Strict Subject-First Luminance Budget.
//!
//! Governs all 36+ canonical battle status keys so 10v10 full-buff 7★甲+ combat stays 100% crisp:
//! - `BodyProtection` barriers (`shield`, `opening_barrier`, `phys/magic_dmg_reduce`, `phys/magic_immune`):
//!   strictly 1 thin hex-jade Fresnel rim (`intensity 0.42..0.64`), center `alpha <= 0.03`.
//! - `GroundFoot` rings: antique bronze-gold / celadon fine linework (`intensity 0.20..0.34`), zero glare.
//! - `OverheadControl` seals/stun/chaos: concise upright/overhead accents (`intensity 0.58..0.78`).
//! - Dynamic focus spotlight: idle background units dim (`0.72x`), active caster/target brighten (`1.18x`).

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
        tier, priority, synthetic_mesh, y_offset, base_scale, spin_deg_per_sec,
        primary_color, secondary_color, intensity, vfx_param,
    }
}

/// Resolve governed volumetric 3D status aura parameters for all 36+ canonical battle status keys.
pub fn status_aura_spec(status_key: &str) -> Option<StatusAuraSpec> {
    use StatusAuraTier::*;
    let spec = match status_key {
        // ---- Tier 1: Overhead Control / Seal / Perception (`intensity 0.55..0.78`) ----
        "seal_both" => aura(OverheadControl, 1, "__vfx_fx__:barrier:prism", 0.58, 0.94, 18.0, [0.34, 0.84, 0.96], [0.80, 0.94, 1.0], 0.68, 0.25),
        "seal_magic_artifact_and_shred" => aura(OverheadControl, 2, "__vfx_fx__:barrier:ring", 0.94, 0.74, 92.0, [0.92, 0.34, 0.22], [0.98, 0.82, 0.32], 0.76, 0.32),
        "seal_magic" | "seal_magic_and_shred" => aura(OverheadControl, 3, "__vfx_fx__:barrier:ring", 0.92, 0.72, 78.0, [0.74, 0.30, 0.96], [0.96, 0.80, 0.32], 0.74, 0.28),
        "seal_artifact" => aura(OverheadControl, 4, "__vfx_fx__:barrier:ring", 0.92, 0.70, -78.0, [0.96, 0.54, 0.18], [0.98, 0.86, 0.44], 0.72, 0.26),
        "seal_medicine" => aura(OverheadControl, 5, "__vfx_fx__:barrier:ring", 0.92, 0.70, 74.0, [0.92, 0.26, 0.40], [0.96, 0.74, 0.78], 0.72, 0.26),
        "chaos" => aura(OverheadControl, 6, "__vfx_fx__:circle:lotus", 1.54, 0.56, -110.0, [0.80, 0.28, 0.94], [0.96, 0.48, 0.82], 0.68, 0.0),
        "dazed" => aura(OverheadControl, 7, "__vfx_fx__:circle:thunder", 1.56, 0.58, 145.0, [0.96, 0.84, 0.26], [0.98, 0.92, 0.68], 0.72, 0.0),
        "perception" => aura(OverheadControl, 8, "__vfx_fx__:circle:sword", 1.52, 0.54, 58.0, [0.94, 0.80, 0.32], [0.44, 0.88, 0.94], 0.62, 0.0),
        "rest" => aura(OverheadControl, 10, "__vfx_fx__:barrier:ring", 1.36, 0.50, 32.0, [0.64, 0.74, 0.88], [0.86, 0.92, 0.98], 0.48, 0.0),

        // ---- Tier 2: Body Protection / Thin Hex-Jade Fresnel Rim (`intensity 0.38..0.64`) ----
        "phys_immune" => aura(BodyProtection, 1, "__vfx_fx__:barrier:dome", 0.56, 0.94, 28.0, [0.92, 0.74, 0.24], [0.98, 0.90, 0.62], 0.62, 0.30),
        "magic_immune" => aura(BodyProtection, 2, "__vfx_fx__:barrier:dome", 0.56, 0.93, -32.0, [0.56, 0.44, 0.94], [0.74, 0.88, 0.98], 0.60, 0.28),
        "bastion_oath_guard" => aura(BodyProtection, 3, "__vfx_fx__:barrier:prism", 0.58, 0.94, 24.0, [0.92, 0.76, 0.26], [0.42, 0.86, 0.72], 0.60, 0.28),
        "jade_aegis_reflect" => aura(BodyProtection, 4, "__vfx_fx__:barrier:prism", 0.58, 0.93, -28.0, [0.18, 0.82, 0.68], [0.68, 0.92, 0.94], 0.58, 0.26),
        "magic_dmg_reduce" => aura(BodyProtection, 5, "__vfx_fx__:barrier:dome", 0.55, 0.91, 24.0, [0.32, 0.76, 0.92], [0.78, 0.92, 0.98], 0.48, 0.16),
        "phys_dmg_reduce" => aura(BodyProtection, 6, "__vfx_fx__:barrier:dome", 0.55, 0.91, -24.0, [0.92, 0.66, 0.26], [0.96, 0.86, 0.60], 0.48, 0.16),
        "shield" | "opening_barrier" => aura(BodyProtection, 7, "__vfx_fx__:barrier:dome", 0.55, 0.90, 22.0, [0.22, 0.82, 0.68], [0.84, 0.92, 0.74], 0.50, 0.14),
        "counter_stance" => aura(BodyProtection, 8, "__vfx_fx__:barrier:ring", 0.58, 0.90, 120.0, [0.30, 0.80, 0.94], [0.94, 0.82, 0.42], 0.56, 0.18),
        "seal_immune" => aura(BodyProtection, 9, "__vfx_fx__:barrier:ring", 0.52, 0.88, 48.0, [0.66, 0.92, 0.86], [0.92, 0.96, 0.96], 0.46, 0.10),
        "burn" | "pet_burn" => aura(BodyProtection, 10, "__vfx_fx__:beam:fire", 0.58, 0.76, 98.0, [0.96, 0.36, 0.12], [0.98, 0.78, 0.26], 0.64, 0.24),
        "wraith_countdown" => aura(BodyProtection, 11, "__vfx_fx__:orb:seal", 0.82, 0.66, 86.0, [0.54, 0.30, 0.94], [0.36, 0.84, 0.96], 0.68, 0.22),
        "delayed_strike" | "matk_crit_up" | "lifesteal_chase_buff" | "taunt" => aura(
            BodyProtection, 12, "__vfx_fx__:barrier:ring", 0.52, 0.86, 86.0,
            if status_key == "matk_crit_up" { [0.64, 0.40, 0.94] }
            else if status_key == "lifesteal_chase_buff" || status_key == "taunt" { [0.92, 0.26, 0.32] }
            else { [0.94, 0.74, 0.26] },
            [0.96, 0.88, 0.64], 0.52, 0.14,
        ),
        // Stealth phantom: whisper-subtle indigo shadow wisp (ZERO golden lotus!)
        "stealth" => aura(BodyProtection, 15, "__vfx_fx__:barrier:ring", 0.44, 0.78, -22.0, [0.22, 0.44, 0.78], [0.34, 0.70, 0.94], 0.34, 0.06),

        // ---- Tier 3: Ground / Subtle Background Filigree (`intensity 0.20..0.34`) ----
        "poison" => aura(GroundFoot, 1, "__vfx_fx__:burst:heal", 0.36, 0.74, 52.0, [0.30, 0.78, 0.24], [0.58, 0.24, 0.82], 0.34, 0.15),
        "bleed" => aura(GroundFoot, 2, "__vfx_fx__:burst:shards", 0.38, 0.72, -56.0, [0.80, 0.14, 0.18], [0.46, 0.08, 0.14], 0.34, 0.15),
        "anti_heal" => aura(GroundFoot, 3, "__vfx_fx__:circle:sword", 0.024, 0.76, -48.0, [0.88, 0.20, 0.32], [0.64, 0.22, 0.84], 0.32, 0.0),
        "def_down_major" | "pdef_down" | "enemy_pdef_down" | "mdef_down"
        | "patk_down" | "enemy_all_patk_down" | "dmg_down" | "enemy_dmg_down" => {
            aura(GroundFoot, 4, "__vfx_fx__:circle:afterglow", 0.024, 0.74, -38.0, [0.74, 0.24, 0.76], [0.92, 0.42, 0.52], 0.28, 0.0)
        }
        "spd_down" | "enemy_spd_down" => aura(GroundFoot, 5, "__vfx_fx__:circle:thunder", 0.024, 0.72, -22.0, [0.32, 0.68, 0.92], [0.72, 0.86, 0.96], 0.26, 0.0),
        "spd_up" | "ally_spd_up" | "ally_all_spd_up" | "cleanse_and_spd_up" => aura(GroundFoot, 6, "__vfx_fx__:circle:sword", 0.024, 0.74, 78.0, [0.24, 0.84, 0.78], [0.82, 0.94, 0.90], 0.26, 0.0),
        "patk_up" | "ally_patk_up" | "patk_pdef_up" | "pdef_up" | "ally_pdef_up"
        | "ally_all_pdef_up" | "matk_up" | "matk_mdef_up" => aura(
            GroundFoot, 7, "__vfx_fx__:circle:lotus", 0.024, 0.74, 42.0,
            if status_key.contains("matk") { [0.34, 0.78, 0.92] } else { [0.86, 0.68, 0.28] },
            [0.92, 0.84, 0.60], 0.24, 0.0,
        ),
        _ => return None,
    };
    Some(spec)
}

/// Backward-compatible wrapper emitting governed persistent status auras at idle baseline luminance.
pub fn append_persistent_status_auras_for_unit(
    unit: &BattleUnitSnapshot,
    world_pos: [f32; 3],
    time_sec: f32,
    out: &mut Vec<SceneDrawRequest>,
) -> usize {
    append_persistent_status_auras_with_focus(unit, world_pos, time_sec, false, out)
}

/// Emit governed persistent 3D status auras with subject-first luminance budgeting:
/// - At most 1 `BodyProtection` shell + 1 primary `OverheadControl` OR `GroundFoot` cue (zero multi-orb clutter);
/// - Non-focus idle units dim (`0.72×`), while active caster / targeted unit gets focus lift (`1.18×`).
pub fn append_persistent_status_auras_with_focus(
    unit: &BattleUnitSnapshot,
    world_pos: [f32; 3],
    time_sec: f32,
    is_focus_unit: bool,
    out: &mut Vec<SceneDrawRequest>,
) -> usize {
    let unit_scale = if unit.is_pet { 0.84 } else { 1.0 };
    let phase = (unit.unit_ref.slot as f32) * 0.65;
    let focus_gain = if is_focus_unit { 1.18 } else { 0.72 };

    // Downed `幽冥魂` corpse countdown flame stays visible while `!unit.alive`!
    if !unit.alive {
        if unit.statuses.iter().any(|s| s.key == "wraith_countdown") {
            if let Some(spec) = status_aura_spec("wraith_countdown") {
                let mut req = SceneDrawRequest::new(
                    spec.synthetic_mesh,
                    [world_pos[0], world_pos[1] + 0.72 + 0.08 * (time_sec * 3.0 + phase).sin(), world_pos[2]],
                );
                req.yaw_deg = (time_sec * spec.spin_deg_per_sec) % 360.0;
                req.scale = spec.base_scale * unit_scale;
                req.anim_name = None;
                req.time_sec = time_sec + phase;
                req.cast_shadow = false;
                req.vfx_intensity = spec.intensity * focus_gain;
                req.dye_tint = [spec.primary_color[0], spec.primary_color[1], spec.primary_color[2], 0.86];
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
            s.base_scale = 0.86 + 0.08 * ratio;
            s.intensity = 0.44 + 0.16 * ratio;
            consider("shield", s);
        }
    }

    // Visual restraint: when BOTH overhead control and body protection are active on an idle unit,
    // defer low-priority ground buff circle to the nameplate icons so hero silhouette stays crisp!
    let selected_ground = if best_overhead.is_some() && best_body.is_some() && !is_focus_unit {
        None
    } else {
        best_ground
    };

    let mut emitted = 0usize;
    for (key, spec) in [best_overhead, best_body, selected_ground].into_iter().flatten() {
        let pulse = 1.0 + 0.035 * ((time_sec * 3.0 + phase).sin());
        let bob_y = if spec.tier == StatusAuraTier::OverheadControl && spec.y_offset > 0.85 {
            0.04 * (time_sec * 2.6 + phase).sin()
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
        req.roll_deg = if is_upright_seal { 12.0 * (time_sec * 2.2 + phase).sin() } else { 0.0 };
        req.scale = spec.base_scale * unit_scale * pulse;
        req.anim_name = None;
        req.time_sec = time_sec + phase;
        req.cast_shadow = false;
        req.vfx_progress = 0.0;
        req.vfx_intensity = (spec.intensity * focus_gain).clamp(0.14, 0.92);
        req.vfx_param = spec.vfx_param;
        req.dye_tint = [spec.primary_color[0], spec.primary_color[1], spec.primary_color[2], if key == "stealth" { 0.34 } else { 0.86 }];
        req.vfx_secondary_color = [spec.secondary_color[0], spec.secondary_color[1], spec.secondary_color[2], 1.0];
        out.push(req);
        emitted += 1;

        // Restrained counter-orbiting binding chain on seals (translucent, never additive glare)
        if is_upright_seal {
            let mut chain = SceneDrawRequest::new(
                "__vfx_fx__:barrier:ring",
                [world_pos[0], world_pos[1] + 0.56 * unit_scale, world_pos[2]],
            );
            chain.yaw_deg = (-time_sec * 64.0) % 360.0;
            chain.pitch_deg = -68.0;
            chain.scale = 0.70 * unit_scale;
            chain.anim_name = None;
            chain.cast_shadow = false;
            chain.vfx_intensity = (0.56 * focus_gain).clamp(0.32, 0.78);
            chain.dye_tint = [spec.secondary_color[0], spec.secondary_color[1], spec.secondary_color[2], 0.74];
            chain.vfx_secondary_color = [spec.primary_color[0], spec.primary_color[1], spec.primary_color[2], 1.0];
            out.push(chain);
            emitted += 1;
        }
    }

    emitted
}
