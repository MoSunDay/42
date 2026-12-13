//! Declarative YAML/JSON `Value` codec for [`CombatMotionSpec`].

use crate::core::data::Value;

use super::{
    default_motion_spec_for_vfx, CombatMotionSpec, EaseCurve, HitReactionTier, MotionStageSpec,
};

/// Parse a [`CombatMotionSpec`] from a blueprint `Value`, overlaying both structured `motion:`
/// fields and top-level `vfx.{duration, scale, glow_intensity, particle_density, shake_amp}` sliders.
pub fn parse_combat_motion_spec(bp: &Value) -> Result<CombatMotionSpec, String> {
    let asset_id = bp.get_str("id", "vfx_unknown");
    let vfx_cfg = bp.get("vfx").cloned().unwrap_or_else(Value::empty_map);
    let vtype = vfx_cfg.get_str("type", "fire_lotus");
    let mut spec = default_motion_spec_for_vfx(&asset_id, &vtype);

    let frames = vfx_cfg.get_i64("frames", 18).clamp(4, 60) as f32;
    let fps = vfx_cfg.get_i64("fps", 16).clamp(1, 60) as f32;
    spec.duration_sec = (frames / fps).clamp(0.20, 3.0);

    if let Some(m) = bp.get("motion").or_else(|| vfx_cfg.get("motion")) {
        apply_motion_block(&mut spec, m);
    }

    // Top-level Studio tuning sliders inside `vfx.*` ALWAYS take effect
    if let Some(dur) = vfx_cfg.get("duration").and_then(|v| v.as_f64()) {
        spec.duration_sec = (dur as f32).clamp(0.25, 2.5);
        spec.explicit_duration = true;
    }
    if let Some(sc) = vfx_cfg.get("scale").and_then(|v| v.as_f64()) {
        spec.scale = (sc as f32).clamp(0.5, 2.2);
    }
    if let Some(glow) = vfx_cfg.get("glow_intensity").and_then(|v| v.as_f64()) {
        spec.glow_intensity = (glow as f32).clamp(0.4, 2.5);
    }
    if let Some(pd) = vfx_cfg.get("particle_density").and_then(|v| v.as_f64()) {
        spec.particle_density = (pd as f32).clamp(0.4, 2.5);
    }
    if let Some(sh) = vfx_cfg.get("shake_amp").and_then(|v| v.as_f64()) {
        spec.feel.shake_amp = (sh as f32).clamp(0.0, 0.25);
    }

    Ok(spec)
}

fn apply_motion_block(spec: &mut CombatMotionSpec, m: &Value) {
    if let Some(hc) = m.get("hit_count").and_then(|v| v.as_i64()) {
        spec.hit_count = hc.clamp(1, 8) as u8;
    }
    if let Some(hs) = m.get("hit_stagger_sec").and_then(|v| v.as_f64()) {
        spec.hit_stagger_sec = (hs as f32).clamp(0.0, 1.0);
    }
    if let Some(aoe) = m.get("aoe_stagger_sec").and_then(|v| v.as_f64()) {
        spec.aoe_stagger_sec = (aoe as f32).clamp(0.0, 0.5);
    }
    if let Some(s) = m.get("anticipation") {
        apply_stage_override(&mut spec.anticipation, s);
    }
    if let Some(s) = m.get("travel") {
        apply_stage_override(&mut spec.travel, s);
    }
    if let Some(s) = m.get("impact") {
        apply_stage_override(&mut spec.impact, s);
    }
    if let Some(s) = m.get("afterglow") {
        apply_stage_override(&mut spec.afterglow, s);
    }
    if let Some(f) = m.get("feel") {
        if let Some(v) = f.get("hitstop_ms").and_then(|x| x.as_i64()) {
            spec.feel.hitstop_ms = v.clamp(0, 250) as u16;
        }
        if let Some(v) = f.get("shake_amp").and_then(|x| x.as_f64()) {
            spec.feel.shake_amp = (v as f32).clamp(0.0, 0.25);
        }
        if let Some(v) = f.get("camera_roll_deg").and_then(|x| x.as_f64()) {
            spec.feel.camera_roll_deg = (v as f32).clamp(-6.0, 6.0);
        }
        if let Some(v) = f.get("zoom_punch_pct").and_then(|x| x.as_f64()) {
            spec.feel.zoom_punch_pct = (v as f32).clamp(0.0, 0.22);
        }
        if let Some(v) = f.get("chromatic_pulse").and_then(|x| x.as_f64()) {
            spec.feel.chromatic_pulse = (v as f32).clamp(0.0, 1.0);
        }
        if let Some(v) = f.get("impact_flash_frames").and_then(|x| x.as_i64()) {
            spec.feel.impact_flash_frames = v.clamp(0, 4) as u8;
        }
        if let Some(v) = f.get("reaction_tier").and_then(|x| x.as_str()) {
            spec.feel.reaction_tier = HitReactionTier::from_str_lossy(v);
        }
    }
    if let Some(a) = m.get("audio") {
        if let Some(s) = a.get("windup_sfx").and_then(|x| x.as_str()) {
            spec.audio.windup_sfx = (!s.is_empty()).then(|| s.to_string());
        }
        if let Some(s) = a.get("impact_sfx").and_then(|x| x.as_str()) {
            spec.audio.impact_sfx = (!s.is_empty()).then(|| s.to_string());
        }
        if let Some(s) = a.get("tail_sfx").and_then(|x| x.as_str()) {
            spec.audio.tail_sfx = (!s.is_empty()).then(|| s.to_string());
        }
    }
}

fn apply_stage_override(stage: &mut MotionStageSpec, v: &Value) {
    if let Some(x) = v.get("duration_sec").and_then(|x| x.as_f64()) {
        stage.duration_sec = (x as f32).clamp(0.02, 2.5);
    }
    if let Some(x) = v.get("scale_start").and_then(|x| x.as_f64()) {
        stage.scale_start = (x as f32).clamp(0.05, 4.0);
    }
    if let Some(x) = v.get("scale_end").and_then(|x| x.as_f64()) {
        stage.scale_end = (x as f32).clamp(0.05, 4.0);
    }
    if let Some(x) = v.get("ease").and_then(|x| x.as_str()) {
        stage.ease = EaseCurve::from_str_lossy(x);
    }
    if let Some(x) = v.get("glow_intensity").and_then(|x| x.as_f64()) {
        stage.glow_intensity = (x as f32).clamp(0.2, 4.0);
    }
    if let Some(x) = v.get("particle_density").and_then(|x| x.as_f64()) {
        stage.particle_density = (x as f32).clamp(0.1, 4.0);
    }
    if let Some(x) = v.get("pattern_tag").and_then(|x| x.as_str()) {
        stage.pattern_tag = x.to_string();
    }
}

fn stage_to_value(s: &MotionStageSpec) -> Value {
    let mut m = Value::empty_map();
    m.insert("duration_sec", Value::Float(round4(s.duration_sec)));
    m.insert("scale_start", Value::Float(round4(s.scale_start)));
    m.insert("scale_end", Value::Float(round4(s.scale_end)));
    m.insert("ease", Value::Str(s.ease.as_str().into()));
    m.insert("glow_intensity", Value::Float(round4(s.glow_intensity)));
    m.insert("particle_density", Value::Float(round4(s.particle_density)));
    m.insert("pattern_tag", Value::Str(s.pattern_tag.clone()));
    m
}

/// Serialize a [`CombatMotionSpec`] into a lossless `Value` map for IR export and Studio sync.
pub fn combat_motion_spec_to_value(spec: &CombatMotionSpec) -> Value {
    let mut m = Value::empty_map();
    m.insert("spec_id", Value::Str(spec.spec_id.clone()));
    m.insert("duration_sec", Value::Float(round4(spec.duration_sec)));
    m.insert("explicit_duration", Value::Bool(spec.explicit_duration));
    m.insert("scale", Value::Float(round4(spec.scale)));
    m.insert("glow_intensity", Value::Float(round4(spec.glow_intensity)));
    m.insert("particle_density", Value::Float(round4(spec.particle_density)));
    m.insert("hit_count", Value::Int(spec.hit_count as i64));
    m.insert("hit_stagger_sec", Value::Float(round4(spec.hit_stagger_sec)));
    m.insert("aoe_stagger_sec", Value::Float(round4(spec.aoe_stagger_sec)));
    m.insert("anticipation", stage_to_value(&spec.anticipation));
    m.insert("travel", stage_to_value(&spec.travel));
    m.insert("impact", stage_to_value(&spec.impact));
    m.insert("afterglow", stage_to_value(&spec.afterglow));

    let mut feel = Value::empty_map();
    feel.insert("hitstop_ms", Value::Int(spec.feel.hitstop_ms as i64));
    feel.insert("shake_amp", Value::Float(round4(spec.feel.shake_amp)));
    feel.insert("camera_roll_deg", Value::Float(round4(spec.feel.camera_roll_deg)));
    feel.insert("zoom_punch_pct", Value::Float(round4(spec.feel.zoom_punch_pct)));
    feel.insert("chromatic_pulse", Value::Float(round4(spec.feel.chromatic_pulse)));
    feel.insert("impact_flash_frames", Value::Int(spec.feel.impact_flash_frames as i64));
    feel.insert("reaction_tier", Value::Str(spec.feel.reaction_tier.as_str().into()));
    m.insert("feel", feel);

    let mut audio = Value::empty_map();
    audio.insert(
        "windup_sfx",
        spec.audio.windup_sfx.as_ref().map(|s| Value::Str(s.clone())).unwrap_or(Value::Null),
    );
    audio.insert(
        "impact_sfx",
        spec.audio.impact_sfx.as_ref().map(|s| Value::Str(s.clone())).unwrap_or(Value::Null),
    );
    audio.insert(
        "tail_sfx",
        spec.audio.tail_sfx.as_ref().map(|s| Value::Str(s.clone())).unwrap_or(Value::Null),
    );
    m.insert("audio", audio);
    m
}

#[inline]
fn round4(x: f32) -> f64 {
    ((x as f64) * 10000.0).round() / 10000.0
}
