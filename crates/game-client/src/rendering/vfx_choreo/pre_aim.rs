//! 3D tactical pre-aim ground rings, AOE secondary highlights, and marching parabolic trajectory arc.

use shared_proto::UnitRef;

use crate::render_core::SceneDrawRequest;

/// Visual color & geometry theme for 3D battlefield pre-aim targeting overlays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreAimTheme {
    AttackRed,
    SealPurpleGold,
    HealJade,
    ReviveGold,
    BuffCyanGold,
    SelfWard,
}

impl PreAimTheme {
    pub fn as_str(self) -> &'static str {
        match self {
            PreAimTheme::AttackRed => "attack",
            PreAimTheme::SealPurpleGold => "seal",
            PreAimTheme::HealJade => "heal",
            PreAimTheme::ReviveGold => "revive",
            PreAimTheme::BuffCyanGold => "buff",
            PreAimTheme::SelfWard => "self",
        }
    }

    fn colors_and_circle(self) -> ([f32; 3], [f32; 3], &'static str, &'static str) {
        match self {
            PreAimTheme::AttackRed => (
                [1.0, 0.24, 0.22],
                [1.0, 0.86, 0.40],
                "__vfx_fx__:circle:sword",
                "__vfx_fx__:orb:fire",
            ),
            PreAimTheme::SealPurpleGold => (
                [0.72, 0.34, 1.0],
                [1.0, 0.86, 0.42],
                "__vfx_fx__:circle:bagua",
                "__vfx_fx__:orb:thunder",
            ),
            PreAimTheme::HealJade => (
                [0.20, 0.96, 0.66],
                [0.88, 1.0, 0.82],
                "__vfx_fx__:circle:lotus",
                "__vfx_fx__:orb:thunder",
            ),
            PreAimTheme::ReviveGold => (
                [1.0, 0.88, 0.32],
                [1.0, 0.98, 0.82],
                "__vfx_fx__:circle:lotus",
                "__vfx_fx__:orb:fire",
            ),
            PreAimTheme::BuffCyanGold => (
                [0.28, 0.88, 1.0],
                [1.0, 0.90, 0.48],
                "__vfx_fx__:circle:lotus",
                "__vfx_fx__:orb:thunder",
            ),
            PreAimTheme::SelfWard => (
                [0.36, 0.92, 0.96],
                [1.0, 0.88, 0.44],
                "__vfx_fx__:circle:bagua",
                "__vfx_fx__:orb:thunder",
            ),
        }
    }
}

/// Live 3D tactical target pre-aim plan shown while hovering/previewing a skill card before casting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreAimPreview {
    pub skill_id: String,
    pub actor: UnitRef,
    pub primary_target: Option<UnitRef>,
    pub secondary_targets: Vec<UnitRef>,
    pub max_targets: u8,
    pub theme: PreAimTheme,
}

/// Emit 3D pre-aim targeting ground circles (primary + AOE secondary highlights), golden revive beam
/// (for revive skills), and an animated parabolic aiming arc of energy beads from caster to target!
pub fn append_pre_aim_3d_draws(
    preview: &PreAimPreview,
    actor_pos: [f32; 3],
    primary_pos: Option<[f32; 3]>,
    secondary_positions: &[[f32; 3]],
    time_sec: f32,
    out: &mut Vec<SceneDrawRequest>,
) -> usize {
    let (primary_col, secondary_col, circle_mesh, bead_mesh) = preview.theme.colors_and_circle();
    let mut emitted = 0usize;
    let pulse = 1.0 + 0.08 * (time_sec * 5.2).sin();

    // 1. Subtle readiness ring under the acting caster
    {
        let mut caster_ring = SceneDrawRequest::new(circle_mesh, [actor_pos[0], 0.028, actor_pos[2]]);
        caster_ring.yaw_deg = (time_sec * 42.0) % 360.0;
        caster_ring.scale = 0.88 * (1.0 + 0.03 * (time_sec * 3.6).sin());
        caster_ring.anim_name = None;
        caster_ring.time_sec = time_sec;
        caster_ring.cast_shadow = false;
        caster_ring.vfx_progress = 0.0;
        caster_ring.vfx_intensity = 0.72;
        caster_ring.dye_tint = [primary_col[0], primary_col[1], primary_col[2], 0.78];
        caster_ring.vfx_secondary_color = [secondary_col[0], secondary_col[1], secondary_col[2], 1.0];
        out.push(caster_ring);
        emitted += 1;
    }

    // 2. Primary target pulsing 3D ground reticle (+ vertical golden pillar on Revive!)
    if let Some(ppos) = primary_pos {
        let mut ring = SceneDrawRequest::new(circle_mesh, [ppos[0], 0.036, ppos[2]]);
        ring.yaw_deg = (-time_sec * 72.0) % 360.0;
        ring.scale = 1.24 * pulse;
        ring.anim_name = None;
        ring.time_sec = time_sec;
        ring.cast_shadow = false;
        ring.vfx_progress = 0.0;
        ring.vfx_intensity = 1.38;
        ring.dye_tint = [primary_col[0], primary_col[1], primary_col[2], 0.95];
        ring.vfx_secondary_color = [secondary_col[0], secondary_col[1], secondary_col[2], 1.0];
        out.push(ring);
        emitted += 1;

        if preview.theme == PreAimTheme::ReviveGold {
            let mut beam = SceneDrawRequest::new("__vfx_fx__:beam:holy", [ppos[0], 0.15, ppos[2]]);
            beam.scale = 0.82 * pulse;
            beam.anim_name = None;
            beam.time_sec = time_sec;
            beam.cast_shadow = false;
            beam.vfx_progress = 0.0;
            beam.vfx_intensity = 1.15;
            beam.dye_tint = [1.0, 0.90, 0.38, 0.82];
            beam.vfx_secondary_color = [1.0, 1.0, 0.92, 1.0];
            out.push(beam);
            emitted += 1;
        }

        // 3. Animated marching parabolic 3D aiming trajectory arc from caster -> primary target
        let dx = ppos[0] - actor_pos[0];
        let dz = ppos[2] - actor_pos[2];
        let dist = (dx * dx + dz * dz).sqrt();
        if dist > 0.65 {
            let bead_count = 7usize;
            let arc_h = (0.75 + dist * 0.16).clamp(0.85, 1.65);
            let march = (time_sec * 1.15).fract();
            for i in 0..bead_count {
                let u = ((i as f32 + march) / (bead_count as f32)).clamp(0.05, 0.96);
                let bx = actor_pos[0] + dx * u;
                let bz = actor_pos[2] + dz * u;
                let by = 0.92 + arc_h * (4.0 * u * (1.0 - u));
                let edge_fade = (u * 5.0).min((1.0 - u) * 5.0).clamp(0.25, 1.0);
                let mut bead = SceneDrawRequest::new(bead_mesh, [bx, by, bz]);
                bead.scale = (0.14 + 0.06 * (4.0 * u * (1.0 - u))) * edge_fade;
                bead.anim_name = None;
                bead.time_sec = time_sec + u;
                bead.cast_shadow = false;
                bead.vfx_progress = 0.0;
                bead.vfx_intensity = 1.18 * edge_fade;
                bead.dye_tint = [primary_col[0], primary_col[1], primary_col[2], 0.90 * edge_fade];
                bead.vfx_secondary_color = [secondary_col[0], secondary_col[1], secondary_col[2], 1.0];
                out.push(bead);
                emitted += 1;
            }
        }
    }

    // 4. Secondary AOE target ground reticles (clearly visualizes 3/4/5-target coverage!)
    for (idx, &spos) in secondary_positions.iter().enumerate() {
        let phase = idx as f32 * 0.55;
        let spulse = 1.0 + 0.06 * (time_sec * 4.4 + phase).sin();
        let mut sring = SceneDrawRequest::new(circle_mesh, [spos[0], 0.032, spos[2]]);
        sring.yaw_deg = ((time_sec * 54.0) + phase * 40.0) % 360.0;
        sring.scale = 0.96 * spulse;
        sring.anim_name = None;
        sring.time_sec = time_sec + phase;
        sring.cast_shadow = false;
        sring.vfx_progress = 0.0;
        sring.vfx_intensity = 0.88;
        sring.dye_tint = [primary_col[0], primary_col[1], primary_col[2], 0.78];
        sring.vfx_secondary_color = [secondary_col[0], secondary_col[1], secondary_col[2], 1.0];
        out.push(sring);
        emitted += 1;
    }

    emitted
}
