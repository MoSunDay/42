//! Declarative animation keyframe event markers (`AnimationEventTrack`).
//!
//! Binds exact normalized timestamps (`norm_t in 0.0..=1.0`) inside an `AnimationClip`
//! to gameplay/presentation cues (`HitFrame`, weapon trail windows, beat-synced SFX/VFX,
//! camera impulses, and hitstop) so `xianforge-core`, `xianforge-studio`, and `game-client`
//! share a single frame-accurate source of truth.

use crate::core::data::Value;

/// Semantic cue fired when an animation clip crosses `norm_t`.
#[derive(Debug, Clone, PartialEq)]
pub enum AnimEventKind {
    /// Peak physical/spell impact frame (0-based strike index for multi-hit combos).
    HitFrame { strike_index: u8 },
    /// Begin sampling dynamic weapon tip trail ribbon.
    WeaponTrailStart,
    /// Stop sampling dynamic weapon tip trail ribbon.
    WeaponTrailEnd,
    /// Trigger a beat-synced sound effect ID.
    SfxCue { sfx_id: String },
    /// Trigger a sub-effect or choreography stage tag (e.g. `"anticipation"`, `"release"`, `"impact"`).
    VfxCue { vfx_tag: String },
    /// Trigger a directional camera micro-kick / roll impulse.
    CameraImpulse { intensity: f32, roll_deg: f32 },
    /// Trigger an explicit local hitstop duration in milliseconds.
    HitstopCue { duration_ms: u16 },
}

/// Single timed event entry inside an [`crate::core::ir::AnimationClip`].
#[derive(Debug, Clone, PartialEq)]
pub struct AnimEvent {
    /// Normalized clip phase (`0.0` = first frame, `1.0` = final frame).
    pub norm_t: f32,
    pub kind: AnimEventKind,
}

impl AnimEvent {
    pub fn hit_frame(norm_t: f32, strike_index: u8) -> Self {
        Self { norm_t: norm_t.clamp(0.0, 1.0), kind: AnimEventKind::HitFrame { strike_index } }
    }

    pub fn weapon_trail_start(norm_t: f32) -> Self {
        Self { norm_t: norm_t.clamp(0.0, 1.0), kind: AnimEventKind::WeaponTrailStart }
    }

    pub fn weapon_trail_end(norm_t: f32) -> Self {
        Self { norm_t: norm_t.clamp(0.0, 1.0), kind: AnimEventKind::WeaponTrailEnd }
    }

    pub fn sfx_cue(norm_t: f32, sfx_id: impl Into<String>) -> Self {
        Self { norm_t: norm_t.clamp(0.0, 1.0), kind: AnimEventKind::SfxCue { sfx_id: sfx_id.into() } }
    }

    pub fn vfx_cue(norm_t: f32, vfx_tag: impl Into<String>) -> Self {
        Self { norm_t: norm_t.clamp(0.0, 1.0), kind: AnimEventKind::VfxCue { vfx_tag: vfx_tag.into() } }
    }

    pub fn camera_impulse(norm_t: f32, intensity: f32, roll_deg: f32) -> Self {
        Self {
            norm_t: norm_t.clamp(0.0, 1.0),
            kind: AnimEventKind::CameraImpulse { intensity, roll_deg },
        }
    }

    pub fn hitstop_cue(norm_t: f32, duration_ms: u16) -> Self {
        Self { norm_t: norm_t.clamp(0.0, 1.0), kind: AnimEventKind::HitstopCue { duration_ms } }
    }
}

/// Convert frame count and playback FPS to clip duration in seconds (interval-based for non-looping clips).
#[inline]
pub fn clip_duration_secs(frames: usize, fps: u32) -> f32 {
    let f = fps.max(1) as f32;
    if frames <= 1 {
        return 1.0 / f;
    }
    ((frames - 1) as f32) / f
}

/// Compute delay in seconds from clip start to the first `HitFrame` event (if any).
pub fn first_hit_frame_delay_secs(events: &[AnimEvent], frames: usize, fps: u32) -> Option<f32> {
    let norm_t = events.iter().find_map(|ev| match ev.kind {
        AnimEventKind::HitFrame { .. } => Some(ev.norm_t),
        _ => None,
    })?;
    Some(norm_t.clamp(0.0, 1.0) * clip_duration_secs(frames, fps))
}

/// Collect all events crossed while advancing a clip from `prev_norm_t` to `curr_norm_t`.
///
/// When `prev_norm_t < 0.0` (initial tick), events at `norm_t == 0.0` are included.
pub fn events_in_window(events: &[AnimEvent], prev_norm_t: f32, curr_norm_t: f32) -> Vec<&AnimEvent> {
    if curr_norm_t < prev_norm_t {
        return Vec::new();
    }
    events
        .iter()
        .filter(|ev| {
            if prev_norm_t < 0.0 {
                ev.norm_t >= 0.0 && ev.norm_t <= curr_norm_t
            } else {
                ev.norm_t > prev_norm_t && ev.norm_t <= curr_norm_t
            }
        })
        .collect()
}

/// Provide sensible default event markers for built-in combat clips based on clip name & frame count.
pub fn default_events_for_clip(clip_name: &str, frames: usize) -> Vec<AnimEvent> {
    let denom = frames.saturating_sub(1).max(1) as f32;
    match clip_name {
        "attack" => {
            // Humanoid 8f@12fps peaks at frame 3 (3/7 -> 0.250s); creature 6f@10fps peaks at frame 3 (3/5 -> 0.300s).
            let hit_frame = (3usize).min(frames.saturating_sub(1)) as f32 / denom;
            vec![
                AnimEvent::weapon_trail_start(0.22),
                AnimEvent::hit_frame(hit_frame, 0),
                AnimEvent::weapon_trail_end(0.68),
            ]
        }
        "cast" => vec![
            AnimEvent::vfx_cue(0.12, "anticipation"),
            AnimEvent::vfx_cue(0.50, "release"),
        ],
        "use_item" => vec![AnimEvent::vfx_cue(0.50, "consume")],
        "revive" => vec![AnimEvent::vfx_cue(0.20, "revive_rise")],
        "dodge" => vec![AnimEvent::vfx_cue(0.15, "dodge_afterimage")],
        _ => Vec::new(),
    }
}

/// Serialize a single [`AnimEvent`] to a `Value` map.
pub fn anim_event_to_value(ev: &AnimEvent) -> Value {
    let mut m = Value::empty_map();
    m.insert("norm_t", Value::Float(round4(ev.norm_t)));
    match &ev.kind {
        AnimEventKind::HitFrame { strike_index } => {
            m.insert("kind", Value::Str("hit_frame".into()));
            m.insert("strike_index", Value::Int(*strike_index as i64));
        }
        AnimEventKind::WeaponTrailStart => {
            m.insert("kind", Value::Str("weapon_trail_start".into()));
        }
        AnimEventKind::WeaponTrailEnd => {
            m.insert("kind", Value::Str("weapon_trail_end".into()));
        }
        AnimEventKind::SfxCue { sfx_id } => {
            m.insert("kind", Value::Str("sfx_cue".into()));
            m.insert("sfx_id", Value::Str(sfx_id.clone()));
        }
        AnimEventKind::VfxCue { vfx_tag } => {
            m.insert("kind", Value::Str("vfx_cue".into()));
            m.insert("vfx_tag", Value::Str(vfx_tag.clone()));
        }
        AnimEventKind::CameraImpulse { intensity, roll_deg } => {
            m.insert("kind", Value::Str("camera_impulse".into()));
            m.insert("intensity", Value::Float(round4(*intensity)));
            m.insert("roll_deg", Value::Float(round4(*roll_deg)));
        }
        AnimEventKind::HitstopCue { duration_ms } => {
            m.insert("kind", Value::Str("hitstop_cue".into()));
            m.insert("duration_ms", Value::Int(*duration_ms as i64));
        }
    }
    m
}

/// Serialize an event slice into a `Value::Seq`.
pub fn anim_events_to_value(events: &[AnimEvent]) -> Value {
    Value::Seq(events.iter().map(anim_event_to_value).collect())
}

/// Parse a single [`AnimEvent`] from a `Value` map.
pub fn parse_anim_event(val: &Value) -> Result<AnimEvent, String> {
    let norm_t = (val.get("norm_t").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32).clamp(0.0, 1.0);
    let kind_str = val.get_str("kind", "");
    let kind = match kind_str.as_str() {
        "hit_frame" => AnimEventKind::HitFrame {
            strike_index: val.get_i64("strike_index", 0).clamp(0, 255) as u8,
        },
        "weapon_trail_start" => AnimEventKind::WeaponTrailStart,
        "weapon_trail_end" => AnimEventKind::WeaponTrailEnd,
        "sfx_cue" => {
            let sfx_id = val.get_str("sfx_id", "");
            if sfx_id.is_empty() {
                return Err("sfx_cue event requires non-empty sfx_id".into());
            }
            AnimEventKind::SfxCue { sfx_id }
        }
        "vfx_cue" => {
            let vfx_tag = val.get_str("vfx_tag", "");
            if vfx_tag.is_empty() {
                return Err("vfx_cue event requires non-empty vfx_tag".into());
            }
            AnimEventKind::VfxCue { vfx_tag }
        }
        "camera_impulse" => AnimEventKind::CameraImpulse {
            intensity: (val.get("intensity").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32).clamp(0.0, 2.0),
            roll_deg: (val.get("roll_deg").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32).clamp(-15.0, 15.0),
        },
        "hitstop_cue" => AnimEventKind::HitstopCue {
            duration_ms: val.get_i64("duration_ms", 0).clamp(0, 500) as u16,
        },
        other => return Err(format!("Unsupported anim event kind: '{other}'")),
    };
    Ok(AnimEvent { norm_t, kind })
}

/// Parse a `Value::Seq` of animation events, returning sorted events by `norm_t`.
pub fn parse_anim_events(val: &Value) -> Result<Vec<AnimEvent>, String> {
    let Some(seq) = val.as_seq() else {
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(seq.len());
    for item in seq {
        out.push(parse_anim_event(item)?);
    }
    out.sort_by(|a, b| a.norm_t.total_cmp(&b.norm_t));
    Ok(out)
}

#[inline]
fn round4(x: f32) -> f64 {
    ((x as f64) * 10000.0).round() / 10000.0
}
