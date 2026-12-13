//! Unit & integration tests for `CombatMotionSpec` and `AnimationEventTrack` (XianMotion TODO 1.1).

use xianforge_core::{
    anim_events_to_value, combat_motion_spec_to_value, compile_procedural_blueprint, eval_ease,
    events_in_window, first_hit_frame_delay_secs, parse_anim_events, parse_combat_motion_spec,
    parse_yaml, AnimEvent, AnimEventKind, EaseCurve, HitReactionTier, Value,
};

#[test]
fn combat_motion_spec_round_trip_and_studio_five_sliders_live() {
    let base_yaml = r##"
id: vfx_test_slash
name: 测试剑气
category: vfx
palette: { primary: "#38BDF8", secondary: "#FDE047", core: "#FFFFFF", accent: "#0284C7" }
vfx: { type: triple_slash, frames: 20, fps: 20 }
"##;
    let tuned_yaml = r##"
id: vfx_test_slash
name: 测试剑气
category: vfx
palette: { primary: "#38BDF8", secondary: "#FDE047", core: "#FFFFFF", accent: "#0284C7" }
vfx:
  type: triple_slash
  frames: 20
  fps: 20
  duration: 0.50
  scale: 1.65
  glow_intensity: 1.90
  particle_density: 1.85
  shake_amp: 0.19
motion:
  hit_count: 3
  hit_stagger_sec: 0.16
  feel:
    hitstop_ms: 72
    camera_roll_deg: 2.8
    zoom_punch_pct: 0.14
    chromatic_pulse: 0.65
    impact_flash_frames: 2
    reaction_tier: crit
  audio:
    windup_sfx: sfx_sword_slash
    impact_sfx: sfx_crit_burst
    tail_sfx: sfx_triple_combo
"##;

    let base_bp = parse_yaml(base_yaml).expect("parse base");
    let tuned_bp = parse_yaml(tuned_yaml).expect("parse tuned");

    let base_model = compile_procedural_blueprint(&base_bp).expect("compile base");
    let tuned_model = compile_procedural_blueprint(&tuned_bp).expect("compile tuned");

    // 1. Scale slider updates root bone rest_scale
    let base_scale = base_model.bones["root"].rest_scale[0];
    let tuned_scale = tuned_model.bones["root"].rest_scale[0];
    assert!((base_scale - 1.0).abs() < 1e-4);
    assert!((tuned_scale - 1.65).abs() < 1e-4);

    // 2. Glow slider updates compiled emissive materials
    let base_emissive = base_model
        .parts
        .iter()
        .map(|p| p.material.emissive)
        .fold(0.0f32, f32::max);
    let tuned_emissive = tuned_model
        .parts
        .iter()
        .map(|p| p.material.emissive)
        .fold(0.0f32, f32::max);
    assert!(
        tuned_emissive > base_emissive * 1.4,
        "glow_intensity should boost emissive: base={base_emissive}, tuned={tuned_emissive}"
    );

    // 3. Duration slider retimes play clip FPS (20 frames / 0.50s = 40fps)
    assert_eq!(base_model.animations["play"].fps, 20);
    assert_eq!(tuned_model.animations["play"].fps, 40);

    // 4. All 5 sliders + structured motion block preserved in motion_spec & IR export
    let spec = tuned_model.motion_spec.as_ref().expect("motion_spec present");
    assert!(spec.explicit_duration);
    assert!((spec.duration_sec - 0.50).abs() < 1e-4);
    assert!((spec.scale - 1.65).abs() < 1e-4);
    assert!((spec.glow_intensity - 1.90).abs() < 1e-4);
    assert!((spec.particle_density - 1.85).abs() < 1e-4);
    assert!((spec.feel.shake_amp - 0.19).abs() < 1e-4);
    assert_eq!(spec.feel.hitstop_ms, 72);
    assert_eq!(spec.feel.reaction_tier, HitReactionTier::Crit);
    assert_eq!(spec.audio.windup_sfx.as_deref(), Some("sfx_sword_slash"));
    assert_eq!(spec.audio.impact_sfx.as_deref(), Some("sfx_crit_burst"));
    assert_eq!(spec.audio.tail_sfx.as_deref(), Some("sfx_triple_combo"));

    let ir = tuned_model.to_ir_value();
    let ir_ms = ir.get("motion_spec").expect("IR exports motion_spec");
    assert!((ir_ms.get("scale").and_then(|v| v.as_f64()).unwrap_or(0.0) - 1.65).abs() < 1e-3);
    assert!((ir_ms.get("particle_density").and_then(|v| v.as_f64()).unwrap_or(0.0) - 1.85).abs() < 1e-3);

    // 5. Value serialization round-trip back through parse_combat_motion_spec
    let mut rt_bp = Value::empty_map();
    rt_bp.insert("id", Value::Str("vfx_test_slash".into()));
    rt_bp.insert("motion", combat_motion_spec_to_value(spec));
    let mut vfx_map = Value::empty_map();
    vfx_map.insert("type", Value::Str("triple_slash".into()));
    vfx_map.insert("duration", Value::Float(0.50));
    vfx_map.insert("scale", Value::Float(1.65));
    vfx_map.insert("glow_intensity", Value::Float(1.90));
    vfx_map.insert("particle_density", Value::Float(1.85));
    vfx_map.insert("shake_amp", Value::Float(0.19));
    rt_bp.insert("vfx", vfx_map);
    let reparsed = parse_combat_motion_spec(&rt_bp).expect("reparse");
    assert_eq!(reparsed, *spec);
}

#[test]
fn animation_event_track_round_trip_window_and_humanoid_attack_hit_frame() {
    let events = vec![
        AnimEvent::weapon_trail_start(0.22),
        AnimEvent::hit_frame(0.4286, 0),
        AnimEvent::sfx_cue(0.4286, "sfx_hit_impact"),
        AnimEvent::camera_impulse(0.4286, 0.14, 2.2),
        AnimEvent::hitstop_cue(0.4286, 48),
        AnimEvent::weapon_trail_end(0.68),
    ];
    let val = anim_events_to_value(&events);
    let parsed = parse_anim_events(&val).expect("parse anim events");
    assert_eq!(parsed.len(), events.len());
    assert!(matches!(parsed[1].kind, AnimEventKind::HitFrame { strike_index: 0 }));

    // Window stepping catches exact crossings without double-firing
    let w1 = events_in_window(&parsed, -0.01, 0.25);
    assert_eq!(w1.len(), 1);
    let w2 = events_in_window(&parsed, 0.25, 0.45);
    assert_eq!(w2.len(), 4);
    let w3 = events_in_window(&parsed, 0.45, 0.70);
    assert_eq!(w3.len(), 1);

    // Humanoid default attack clip (8 frames @ 12 fps) peaks at Frame 3 -> 0.250s
    let hero_bp = parse_yaml(
        r#"
id: hero_test_events
name: 剑修测试
category: character
body: { gender: male, weapon_type: sword }
animations: [idle, attack, cast]
"#,
    )
    .expect("parse hero");
    let hero = compile_procedural_blueprint(&hero_bp).expect("compile hero");
    let atk = &hero.animations["attack"];
    let hit_delay = first_hit_frame_delay_secs(&atk.events, atk.frames, atk.fps)
        .expect("attack clip must declare HitFrame");
    assert!(
        (hit_delay - 0.250).abs() < 1e-3,
        "expected humanoid attack HitFrame at 0.250s (Frame 3 / 12fps), got {hit_delay:.4}s"
    );
}

#[test]
fn ease_curves_endpoints_and_overshoot_behavior() {
    for curve in [
        EaseCurve::Linear,
        EaseCurve::EaseOutQuad,
        EaseCurve::EaseOutCubic,
        EaseCurve::EaseOutExpo,
        EaseCurve::EaseInQuint,
        EaseCurve::OvershootSpring,
        EaseCurve::SnappyPunch,
    ] {
        assert!(eval_ease(curve, 0.0).abs() < 1e-4, "{curve:?} at 0");
        assert!((eval_ease(curve, 1.0) - 1.0).abs() < 1e-3, "{curve:?} at 1");
    }
    assert!(eval_ease(EaseCurve::EaseOutExpo, 0.25) > 0.80);
    assert!(eval_ease(EaseCurve::EaseInQuint, 0.50) < 0.05);
    assert!(eval_ease(EaseCurve::OvershootSpring, 0.65) > 1.02);
    assert!(eval_ease(EaseCurve::SnappyPunch, 0.22) > 1.02);
}
