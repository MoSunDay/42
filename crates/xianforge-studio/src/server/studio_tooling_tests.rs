//! Integration & structural integrity tests for Studio Tooling Upgrade (TODO 6.2):
//! 1. Skinned & Animated glTF 2.0 `.glb` export structural + mathematical accuracy
//! 2. Visual SFX Layered Mixer API add/edit/delete/save waveform & loudness verification
//! 3. Workbench Animation Keyframe & Event Marker `/api/mutate` AST write-back & IR compilation

use std::fs;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::builders::compile_blueprint;
use crate::core::blueprint::load_blueprint;
use crate::core::data::{parse_json, Value};
use crate::core::math3d::{Mat4, Vec3};
use crate::render::glb::export_glb_bytes;
use crate::render::glb_skin::{euler_zyx_deg_to_quat, mat4_inverse};
use crate::render::glb_validate::validate_glb_bytes;

use super::http::HttpRequest;
use super::router::route_request;
use super::ConsoleState;

fn workspace_root() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn unique_temp_dir(label: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("xianforge_t62_{label}_{}_{nanos}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn rotate_by_quat(q: [f32; 4], v: Vec3) -> Vec3 {
    let (qx, qy, qz, qw) = (q[0], q[1], q[2], q[3]);
    let tx = 2.0 * (qy * v.z - qz * v.y);
    let ty = 2.0 * (qz * v.x - qx * v.z);
    let tz = 2.0 * (qx * v.y - qy * v.x);
    Vec3::new(
        v.x + qw * tx + (qy * tz - qz * ty),
        v.y + qw * ty + (qz * tx - qx * tz),
        v.z + qw * tz + (qx * ty - qy * tx),
    )
}

#[test]
fn test_skinned_animated_glb_2_0_structural_and_math_integrity() {
    // 1. Verify Mat4 inversion & Euler ZYX -> quaternion exactness against Mat4::trs
    let trs = Mat4::trs([0.14, 0.72, -0.09], [23.0, -41.0, 17.0], [1.15, 0.92, 1.05]);
    let inv = mat4_inverse(&trs);
    let prod = trs.mul(&inv);
    for (r, row) in prod.m.iter().enumerate() {
        for (c, &v) in row.iter().enumerate() {
            let expected = if r == c { 1.0 } else { 0.0 };
            assert!(
                (v - expected).abs() < 1e-4,
                "Mat4 * Mat4^-1 mismatch at [{r}][{c}]: {}",
                v
            );
        }
    }
    let test_rot = [31.5, -52.0, 19.25];
    let q = euler_zyx_deg_to_quat(test_rot);
    let v = Vec3::new(0.4, -0.7, 0.55);
    let vr_mat = Mat4::trs([0.0; 3], test_rot, [1.0; 3]).transform_point(v);
    let vr_quat = rotate_by_quat(q, v);
    assert!((vr_mat - vr_quat).len() < 1e-4, "Quaternion rotation diverged from Mat4::trs");

    // 2. Export & validate skinned GLB 2.0 across Hero (32 bones), Pet, and VFX
    let assets_dir = workspace_root().join("assets");
    for (asset_id, min_joints, min_anims) in [
        ("hero_jianxiake", 32usize, 10usize),
        ("pet_chiyu_phoenix", 6usize, 4usize),
        ("vfx_fire_lotus", 1usize, 1usize),
    ] {
        let (bp, _) = load_blueprint(asset_id, &assets_dir).expect("load bp");
        let model = compile_blueprint(&bp).expect("compile model");
        let bytes = export_glb_bytes(&model, None, 0).expect("export skinned glb");
        let info = validate_glb_bytes(&bytes)
            .unwrap_or_else(|e| panic!("GLB validation failed for {asset_id}: {e}"));
        assert_eq!(info.skin_count, 1, "{asset_id} must contain 1 glTF skin");
        assert!(info.joint_count >= min_joints, "{asset_id} joints={} < {min_joints}", info.joint_count);
        assert!(info.has_joints_0 && info.has_weights_0, "{asset_id} missing JOINTS_0/WEIGHTS_0");
        assert!(info.has_inverse_bind_matrices, "{asset_id} missing inverseBindMatrices");
        assert!(
            info.animation_count >= min_anims,
            "{asset_id} animations={} < {min_anims}",
            info.animation_count
        );
        if asset_id == "hero_jianxiake" {
            for clip in ["idle", "attack", "cast", "hit", "dead"] {
                assert!(
                    info.animation_names.iter().any(|n| n == clip),
                    "hero GLB missing clip '{clip}'"
                );
            }
        }
    }
}

#[test]
fn test_sfx_layered_mixer_add_edit_delete_save_changes_wav_loudness_and_waveform() {
    let root = workspace_root();
    let tmp = unique_temp_dir("sfx_mixer");
    fs::create_dir_all(tmp.join("assets/audio/sfx")).unwrap();
    fs::create_dir_all(tmp.join("dist")).unwrap();
    fs::create_dir_all(tmp.join("web")).unwrap();
    let src_sfx = root.join("assets/audio/sfx/sfx_hit_impact.yaml");
    let dst_sfx = tmp.join("assets/audio/sfx/sfx_hit_impact.yaml");
    fs::copy(&src_sfx, &dst_sfx).expect("copy sfx blueprint");

    let state = Arc::new(Mutex::new(ConsoleState::new(&tmp)));
    let post_json = |path: &str, yaml: &str| -> Value {
        let mut body_val = Value::empty_map();
        body_val.insert("yaml", Value::Str(yaml.into()));
        let req = HttpRequest {
            method: "POST".into(),
            path: path.into(),
            query: String::new(),
            range: None,
            body: body_val.to_json_compact().into_bytes(),
        };
        let (st, _, resp) = route_request(&req, &state);
        assert_eq!(st, 200, "POST {path} failed: {}", String::from_utf8_lossy(&resp));
        parse_json(&String::from_utf8(resp).unwrap()).unwrap()
    };

    // 1. Baseline render of original sfx_hit_impact
    let base_yaml = fs::read_to_string(&dst_sfx).unwrap();
    let r_base = post_json("/api/audio/render", &base_yaml);
    let wf_base = r_base.get("waveform").and_then(|v| v.as_seq()).unwrap();
    let rms_base = r_base.get_f32("rms_db", -99.0);
    let pk_base = r_base.get_f32("peak_db", 0.0);
    assert!(pk_base <= -0.5, "baseline peak {pk_base} exceeded safety ceiling");

    // 2. Add heavy sub_boom + filtered bell_modal layers and persist via /api/audio/save
    let added_yaml = r#"id: sfx_hit_impact
name: 剑刃重击(混音测试)
tags: [combat, sfx]
audio:
  kind: sfx
  duration: 0.55
  reverb: 0.22
  stereo_width: 0.35
  seed: 42
  master_gain: 0.96
  layers:
    - type: sub_boom
      delay: 0.0
      duration: 0.28
      gain: 1.15
      pan: 0.0
      start_hz: 110
      end_hz: 38
      drop_sec: 0.07
      drive: 0.65
      punch_click: 0.3
    - type: transient_crack
      delay: 0.0
      duration: 0.08
      gain: 0.95
      pan: 0.0
      snap_ms: 10
      center_hz: 4100
      q: 2.4
      ring_mod: 0.5
    - type: bell_modal
      delay: 0.05
      duration: 0.38
      gain: 0.85
      pan: 0.25
      base_hz: 740
      brightness: 0.82
      filter:
        type: lp
        start_hz: 2400
        end_hz: 480
        q: 1.4
      adsr:
        attack: 0.005
        decay: 0.10
        sustain: 0.45
        release: 0.14
"#;
    let r_add = post_json("/api/audio/render", added_yaml);
    let wf_add = r_add.get("waveform").and_then(|v| v.as_seq()).unwrap();
    let rms_add = r_add.get_f32("rms_db", -99.0);
    let pk_add = r_add.get_f32("peak_db", 0.0);
    assert!(pk_add <= -0.5, "added-layer peak {pk_add} exceeded -0.5 dBFS limiter ceiling");
    assert_ne!(wf_base.len(), 0);
    assert_ne!(
        wf_base.iter().map(|v| v.as_f64().unwrap_or(0.0).to_bits()).collect::<Vec<_>>(),
        wf_add.iter().map(|v| v.as_f64().unwrap_or(0.0).to_bits()).collect::<Vec<_>>(),
        "Waveform must change after adding SFX layers"
    );

    let r_save = post_json("/api/audio/save/sfx_hit_impact", added_yaml);
    assert!(r_save.get_bool("ok", false));
    assert!(tmp.join("dist/audio/sfx_hit_impact/sfx_hit_impact.wav").is_file());
    assert!(fs::read_to_string(&dst_sfx).unwrap().contains("bell_modal"));

    // 3. Delete down to a single gentle wind_whoosh layer -> RMS loudness must drop significantly
    let trimmed_yaml = r#"id: sfx_hit_impact
name: 剑刃轻拂(删层测试)
tags: [combat, sfx]
audio:
  kind: sfx
  duration: 0.35
  reverb: 0.08
  stereo_width: 0.15
  seed: 42
  master_gain: 0.45
  layers:
    - type: wind_whoosh
      delay: 0.02
      duration: 0.24
      gain: 0.35
      pan: 0.0
      cutoff_hz: 1200
"#;
    let r_trim = post_json("/api/audio/render", trimmed_yaml);
    let rms_trim = r_trim.get_f32("rms_db", 0.0);
    assert!(
        rms_add - rms_trim > 2.5,
        "Deleting heavy layers must lower RMS loudness (add={rms_add:.2} dB, trim={rms_trim:.2} dB, base={rms_base:.2} dB)"
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn test_workbench_anim_keyframe_and_event_marker_mutation_roundtrip() {
    let root = workspace_root();
    let state = Arc::new(Mutex::new(ConsoleState::new(&root)));
    let hero_yaml = fs::read_to_string(root.join("assets/characters/hero_jianxiake.yaml")).unwrap();

    let call_mutate = |payload_json: &str| -> Value {
        let req = HttpRequest {
            method: "POST".into(),
            path: "/api/mutate".into(),
            query: String::new(),
            range: None,
            body: payload_json.as_bytes().to_vec(),
        };
        let (st, _, resp) = route_request(&req, &state);
        assert_eq!(st, 200, "POST /api/mutate failed: {}", String::from_utf8_lossy(&resp));
        parse_json(&String::from_utf8(resp).unwrap()).unwrap()
    };

    // Baseline attack frame 3 arm_r rot
    let (base_bp, _) = load_blueprint("hero_jianxiake", &root.join("assets")).unwrap();
    let base_model = compile_blueprint(&base_bp).unwrap();
    let base_r3 = base_model.animations["attack"].frame_poses[3]
        .get("arm_r")
        .copied()
        .unwrap_or_default()
        .rot;
    let base_l3 = base_model.animations["attack"].frame_poses[3]
        .get("arm_l")
        .copied()
        .unwrap_or_default()
        .rot;

    // 1. Set custom animation events on 'attack'
    let mut ev_req = Value::empty_map();
    ev_req.insert("yaml", Value::Str(hero_yaml.clone()));
    ev_req.insert("action", Value::Str("set_anim_events".into()));
    ev_req.insert("clip", Value::Str("attack".into()));
    ev_req.insert(
        "events",
        parse_json(
            r#"[
              {"kind":"weapon_trail_start","norm_t":0.18},
              {"kind":"hit_frame","norm_t":0.38,"strike_index":0},
              {"kind":"sfx_cue","norm_t":0.38,"sfx_id":"sfx_sword_swing"},
              {"kind":"vfx_cue","norm_t":0.40,"vfx_tag":"impact"},
              {"kind":"weapon_trail_end","norm_t":0.66}
            ]"#,
        )
        .unwrap(),
    );
    let res_ev = call_mutate(&ev_req.to_json_compact());
    let yaml_after_ev = res_ev.get_str("yaml", "");
    assert!(yaml_after_ev.contains("anim_overrides:"));
    let ir_events = res_ev
        .get_path("ir.animations.attack.events")
        .and_then(|v| v.as_seq())
        .expect("compiled attack events");
    assert_eq!(ir_events.len(), 5);
    assert_eq!(ir_events[1].get_str("kind", ""), "hit_frame");
    assert!((ir_events[1].get_f32("norm_t", 0.0) - 0.38).abs() < 1e-3);

    // 2. Apply mirrored keyframe override on 'attack' frame 3 arm_r
    let mut kf_req = Value::empty_map();
    kf_req.insert("yaml", Value::Str(yaml_after_ev));
    kf_req.insert("action", Value::Str("set_anim_keyframe".into()));
    kf_req.insert("clip", Value::Str("attack".into()));
    kf_req.insert("frame", Value::Int(3));
    kf_req.insert("bone", Value::Str("arm_r".into()));
    kf_req.insert("mirror", Value::Bool(true));
    kf_req.insert("edit", parse_json(r#"{"pos":[0,0,0],"rot":[12,24,-16],"scale":[1,1,1]}"#).unwrap());
    let res_kf = call_mutate(&kf_req.to_json_compact());
    let rot_r = res_kf
        .get_path("ir.animations.attack.frame_poses")
        .and_then(|v| v.as_seq())
        .and_then(|s| s.get(3))
        .and_then(|f| f.get_path("arm_r.rot"))
        .and_then(|v| v.as_seq())
        .expect("arm_r rot");
    let rot_l = res_kf
        .get_path("ir.animations.attack.frame_poses")
        .and_then(|v| v.as_seq())
        .and_then(|s| s.get(3))
        .and_then(|f| f.get_path("arm_l.rot"))
        .and_then(|v| v.as_seq())
        .expect("arm_l rot");
    assert!((rot_r[0].as_f64().unwrap() as f32 - (base_r3[0] + 12.0)).abs() < 0.02);
    assert!((rot_r[1].as_f64().unwrap() as f32 - (base_r3[1] + 24.0)).abs() < 0.02);
    assert!((rot_r[2].as_f64().unwrap() as f32 - (base_r3[2] - 16.0)).abs() < 0.02);
    assert!((rot_l[0].as_f64().unwrap() as f32 - (base_l3[0] + 12.0)).abs() < 0.02);
    assert!((rot_l[1].as_f64().unwrap() as f32 - (base_l3[1] - 24.0)).abs() < 0.02);
    assert!((rot_l[2].as_f64().unwrap() as f32 - (base_l3[2] + 16.0)).abs() < 0.02);

    // 3. Reset overrides cleans up anim_overrides completely
    let mut rst_req = Value::empty_map();
    rst_req.insert("yaml", Value::Str(res_kf.get_str("yaml", "")));
    rst_req.insert("action", Value::Str("reset_anim_overrides".into()));
    rst_req.insert("clip", Value::Str("attack".into()));
    let res_rst = call_mutate(&rst_req.to_json_compact());
    assert!(!res_rst.get_str("yaml", "").contains("anim_overrides:"));
}
