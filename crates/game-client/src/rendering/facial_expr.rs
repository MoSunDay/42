//! Pure-functional real-time Facial Micro-Expression State Machine & GPU Face Atlas Bridge.
//!
//! Handles natural 3~5s pseudo-random idle blinking (`120ms` closed lids), combat hit wince,
//! crit fierce brow, spell chanting, joyful victory smile, and unconscious KO eyes — plus
//! direct `MaterialTilePixels` packing for zero-overhead GPU face UV material slots.

use xianforge_core::builders::actors::face_canvas::{
    build_face_canvas_pbr, FaceCanvasSpec, FaceExpressionKind,
};

use crate::gpu::material_atlas::MaterialTilePixels;

/// Pure external-step facial micro-expression state for a single character/NPC/portrait.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FacialExprState {
    pub current: FaceExpressionKind,
    pub blink_elapsed_sec: f32,
    pub next_blink_sec: f32,
    pub blink_active_sec: f32,
    pub override_hold_sec: f32,
    pub override_kind: Option<FaceExpressionKind>,
    pub seed: u32,
}

impl FacialExprState {
    pub fn new(seed: u32) -> Self {
        let interval = pseudo_blink_interval(seed, 0);
        Self {
            current: FaceExpressionKind::Normal,
            blink_elapsed_sec: 0.0,
            next_blink_sec: interval,
            blink_active_sec: 0.0,
            override_hold_sec: 0.0,
            override_kind: None,
            seed,
        }
    }
}

/// Pure frame input driving `step_facial_expression`.
#[derive(Debug, Clone, Copy)]
pub struct FacialExprInput<'a> {
    pub anim_name: &'a str,
    pub hp_ratio: f32,
    pub just_crit: bool,
    pub just_hit: bool,
    pub dt: f32,
}

#[inline]
fn pseudo_blink_interval(seed: u32, cycle: u32) -> f32 {
    let x = seed
        .wrapping_mul(1_664_525)
        .wrapping_add(cycle.wrapping_mul(2_269_547))
        .wrapping_add(1_013_904_223);
    let frac = ((x >> 16) & 0xFF) as f32 / 255.0;
    3.10 + frac * 1.75 // 3.10s .. 4.85s natural human blink rhythm
}

/// Canonical bone name mapped from `FaceExpressionKind` for unified GPU skeleton gating.
#[inline]
pub fn face_bone_for_expression(kind: FaceExpressionKind) -> &'static str {
    match kind {
        FaceExpressionKind::Normal => "face_normal",
        FaceExpressionKind::Blink | FaceExpressionKind::Ko => "face_ko",
        FaceExpressionKind::Smile => "face_happy",
        FaceExpressionKind::Chant => "face_chant",
        FaceExpressionKind::Fierce => "face_fierce",
        FaceExpressionKind::Wince => "face_wince",
    }
}

/// Canonical base expression from animation state (before transient blink / crit / hit overrides).
#[inline]
pub fn base_expression_for_anim(anim_name: &str, hp_ratio: f32) -> FaceExpressionKind {
    if hp_ratio <= 0.0 || anim_name == "dead" {
        return FaceExpressionKind::Ko;
    }
    match anim_name {
        "hit" | "hit_light" | "hit_heavy" | "guard_hit" | "sealed" | "weak_idle" => {
            FaceExpressionKind::Wince
        }
        "victory" => FaceExpressionKind::Smile,
        "cast"
        | "cast_aoe"
        | "cast_seal"
        | "cast_heal"
        | "cast_buff"
        | "cast_magic_aoe"
        | "cast_artifact"
        | "summon_pet"
        | "use_item" => FaceExpressionKind::Chant,
        "attack"
        | "summon_in"
        | "attack_combo_1"
        | "attack_combo_2"
        | "attack_combo_3"
        | "attack_aoe"
        | "attack_pierce"
        | "charge_iaido"
        | "counter_attack"
        | "dash" => FaceExpressionKind::Fierce,
        _ => FaceExpressionKind::Normal,
    }
}

/// Pure function: advance `FacialExprState` by `dt` and output `(next_state, expression, active_bone)`.
pub fn step_facial_expression(
    prev: &FacialExprState,
    input: &FacialExprInput<'_>,
) -> (FacialExprState, FaceExpressionKind, &'static str) {
    let dt = input.dt.clamp(0.0, 0.25);
    let mut next = *prev;

    // 1. High-priority unconscious / KO gate
    if input.hp_ratio <= 0.0 || input.anim_name == "dead" {
        next.current = FaceExpressionKind::Ko;
        next.blink_active_sec = 0.0;
        next.override_hold_sec = 0.0;
        next.override_kind = None;
        return (next, FaceExpressionKind::Ko, face_bone_for_expression(FaceExpressionKind::Ko));
    }

    // 2. Transient combat micro-expression triggers (hit wince / crit fierce glare)
    if input.just_hit {
        next.override_kind = Some(FaceExpressionKind::Wince);
        next.override_hold_sec = 0.42;
    } else if input.just_crit {
        next.override_kind = Some(FaceExpressionKind::Fierce);
        next.override_hold_sec = 0.55;
    } else if next.override_hold_sec > 0.0 {
        next.override_hold_sec = (next.override_hold_sec - dt).max(0.0);
        if next.override_hold_sec <= 0.001 {
            next.override_kind = None;
        }
    }

    let base = next
        .override_kind
        .unwrap_or_else(|| base_expression_for_anim(input.anim_name, input.hp_ratio));

    // 3. Natural 3.1~4.85s pseudo-random idle blinking (exact 120ms closed-lid duration)
    let can_blink = base == FaceExpressionKind::Normal
        && matches!(input.anim_name, "idle" | "ride_idle" | "walk");
    let resolved = if can_blink {
        if next.blink_active_sec > 0.0 {
            next.blink_active_sec = (next.blink_active_sec - dt).max(0.0);
            if next.blink_active_sec > 0.0 {
                FaceExpressionKind::Blink
            } else {
                FaceExpressionKind::Normal
            }
        } else {
            next.blink_elapsed_sec += dt;
            if next.blink_elapsed_sec >= next.next_blink_sec {
                next.blink_elapsed_sec = 0.0;
                next.seed = next.seed.wrapping_add(1);
                next.next_blink_sec = pseudo_blink_interval(next.seed, 1);
                next.blink_active_sec = 0.120;
                FaceExpressionKind::Blink
            } else {
                FaceExpressionKind::Normal
            }
        }
    } else {
        next.blink_active_sec = 0.0;
        base
    };

    next.current = resolved;
    (next, resolved, face_bone_for_expression(resolved))
}

/// Pure bridge: rasterize a 256x256 Gongbi-Anime Face UV canvas into a 4-channel `MaterialTilePixels`
/// ready for `WgpuRenderer::upload_material_tile(slot_id, &tile)`.
pub fn build_face_atlas_tile(spec: &FaceCanvasSpec, size: u32) -> MaterialTilePixels {
    let s = size.max(64);
    let (albedo_rgba, normal_rgba, orm_rgba, emissive_rgba) = build_face_canvas_pbr(spec, s);
    MaterialTilePixels {
        width: s,
        height: s,
        albedo_rgba,
        normal_rgba,
        orm_rgba,
        emissive_rgba,
    }
}
