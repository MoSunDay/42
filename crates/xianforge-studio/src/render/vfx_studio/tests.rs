use std::fs;
use std::path::PathBuf;

use crate::core::data::Value;
use crate::cui::CuiContext;

use super::{list_skill_vfx_catalog, render_icon_png_by_id, tune_vfx_blueprint};

fn workspace_assets_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("assets")
}

#[test]
fn studio_vfx_workbench_catalog_icons_tuning_and_cui_work_end_to_end() {
    let assets = workspace_assets_dir();
    let tmp_dist = std::env::temp_dir().join(format!("xianforge_vfx_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp_dist);

    // 1. Catalog discovers all 34 VFX blueprints
    let cat = list_skill_vfx_catalog(&assets, &tmp_dist);
    assert!(cat.get_bool("ok", false));
    assert!(cat.get_i64("count", 0) >= 34, "must expose all 34 VFX blueprints");
    assert!(cat.get_i64("icon_count", 0) >= 62);

    // 2. On-demand PNG encoding works for skill IDs, VFX IDs, and status IDs
    for id in ["tianjian_triple_slash", "vfx_fire_lotus", "passive_jishi_mercy", "seal_both"] {
        let png = render_icon_png_by_id(id, 64).expect("encode icon png");
        assert!(png.len() > 200);
        assert_eq!(&png[0..8], b"\x89PNG\r\n\x1a\n", "valid PNG signature for '{id}'");
    }

    // 3. Live non-destructive VFX tuning compiles updated IR without modifying disk YAML
    let mut updates = Value::empty_map();
    updates.insert("primary_color", Value::Str("#38bdf8".into()));
    updates.insert("frames", Value::Int(20));
    updates.insert("glow_intensity", Value::Float(1.75));
    let tuned = tune_vfx_blueprint(&assets, "vfx_triple_slash", &updates, false).expect("tune vfx");
    assert!(tuned.get_bool("ok", false));
    assert!(!tuned.get_bool("saved", true));
    assert!(tuned.get_i64("triangles", 0) > 0);
    assert!(tuned.get_str("yaml", "").contains("#38bdf8"));

    // 4. CUI `vfx list-skills`, `vfx preview`, `vfx tune`, `vfx export-icons`
    let mut cui = CuiContext::new(assets, tmp_dist.clone());
    let r_list = cui.execute_line("vfx list-skills");
    assert!(r_list.ok, "vfx list-skills failed: {}", r_list.output);
    assert!(r_list.output.contains("vfx_triple_slash"));

    let r_prev = cui.execute_line("vfx preview xuanlei_chiyang_lotus --frame 4");
    assert!(r_prev.ok, "vfx preview failed: {}", r_prev.output);
    assert!(r_prev.output.contains("vfx_fire_lotus"));

    let r_tune = cui.execute_line("vfx tune vfx_seal_talisman glow_intensity 1.65");
    assert!(r_tune.ok, "vfx tune failed: {}", r_tune.output);

    let r_exp = cui.execute_line("vfx export-icons");
    assert!(r_exp.ok, "vfx export-icons failed: {}", r_exp.output);
    assert!(tmp_dist.join("skill_icons/skill_icons_contact_sheet.png").is_file());
    assert!(tmp_dist.join("skill_icons/tianjian_triple_slash.png").is_file());
    assert!(tmp_dist.join("skill_icons/status_seal_both.png").is_file());

    let _ = fs::remove_dir_all(&tmp_dist);
}

#[test]
fn motion_dojo_dual_actor_timeline_five_sliders_writeback_and_zero_class_web_gate() {
    use std::sync::{Arc, Mutex};
    use crate::server::{route_request, ConsoleState, HttpRequest};

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let assets = root.join("assets");
    let web_dir = root.join("web");
    let tmp_dir = std::env::temp_dir().join(format!("xianforge_dojo_61_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp_dir);
    let tmp_vfx_dir = tmp_dir.join("assets/vfx");
    fs::create_dir_all(&tmp_vfx_dir).expect("mkdir tmp vfx");
    fs::copy(assets.join("vfx/vfx_triple_slash.yaml"), tmp_vfx_dir.join("vfx_triple_slash.yaml"))
        .expect("copy vfx_triple_slash");

    // 1. All 5 sliders + hitstop_ms + hit_frame_offset_sec live compile & persist to CombatMotionSpec YAML
    let mut updates = Value::empty_map();
    updates.insert("duration", Value::Float(0.76));
    updates.insert("scale", Value::Float(1.45));
    updates.insert("glow_intensity", Value::Float(1.95));
    updates.insert("particle_density", Value::Float(1.65));
    updates.insert("shake_amp", Value::Float(0.16));
    updates.insert("hitstop_ms", Value::Int(64));
    updates.insert("hit_frame_offset_sec", Value::Float(0.04));
    let saved = tune_vfx_blueprint(&tmp_dir.join("assets"), "vfx_triple_slash", &updates, true)
        .expect("tune & save CombatMotionSpec");
    assert!(saved.get_bool("ok", false) && saved.get_bool("saved", false));
    let persisted = fs::read_to_string(tmp_vfx_dir.join("vfx_triple_slash.yaml")).expect("read saved");
    for token in ["hitstop_ms: 64", "hit_frame_offset_sec: 0.04", "glow_intensity: 1.95", "shake_amp: 0.16"] {
        assert!(persisted.contains(token), "Persisted YAML missing '{token}':\n{persisted}");
    }
    let ir_ms = saved.get("ir").and_then(|v| v.get("motion_spec")).expect("ir.motion_spec");
    assert!((ir_ms.get_f32("scale", 0.0) - 1.45).abs() < 1e-3);
    assert!((ir_ms.get_f32("glow_intensity", 0.0) - 1.95).abs() < 1e-3);

    // 2. HTTP endpoints: /api/vfx/skills (3-beat SFX), /api/vfx/actors, /api/audio/wav/sfx_triple_combo
    let state = Arc::new(Mutex::new(ConsoleState::new(&root)));
    let mk_get = |p: &str| HttpRequest {
        method: "GET".into(),
        path: p.into(),
        query: String::new(),
        range: None,
        body: Vec::new(),
    };
    let (st_sk, _, b_sk) = route_request(&mk_get("/api/vfx/skills"), &state);
    assert_eq!(st_sk, 200);
    let sk_json = crate::core::data::parse_json(&String::from_utf8(b_sk).unwrap()).unwrap();
    assert!(sk_json.get_i64("count", 0) >= 39);
    let first_sk = sk_json.get("skills").and_then(|v| v.as_seq()).unwrap().first().unwrap();
    assert!(!first_sk.get_str("windup_sfx", "").is_empty());
    assert!(!first_sk.get_str("impact_sfx", "").is_empty());

    let (st_act, _, b_act) = route_request(&mk_get("/api/vfx/actors"), &state);
    assert_eq!(st_act, 200);
    let act_json = crate::core::data::parse_json(&String::from_utf8(b_act).unwrap()).unwrap();
    assert!(act_json.get_i64("count", 0) >= 10, "Must expose heroes + pets/bosses for Dojo stage");

    let (st_wav, mime_wav, wav_bytes) = route_request(&mk_get("/api/audio/wav/sfx_triple_combo"), &state);
    assert_eq!(st_wav, 200);
    assert_eq!(mime_wav, "audio/wav");
    assert!(wav_bytes.len() > 1024 && &wav_bytes[0..4] == b"RIFF" && &wav_bytes[8..12] == b"WAVE");

    // 3. Pure-functional Web Gate: zero JS `class`, new modules <= 400 lines, Additive + Bloom + 4-track
    for (rel, max_lines) in [
        ("webgl/bloom.js", 400usize),
        ("console/tabs/vfx_dojo_stage.js", 400),
        ("console/tabs/vfx_dojo_timeline.js", 400),
        ("dojo_timeline.css", 400),
        ("console/tabs/vfx.js", 800),
        ("webgl/renderer.js", 800),
        ("webgl/engine.js", 800),
    ] {
        let src = fs::read_to_string(web_dir.join(rel)).expect(rel);
        let lines = src.lines().count();
        assert!(lines <= max_lines, "{rel} exceeded {max_lines} lines: {lines}");
        if rel.ends_with(".js") {
            for line in src.lines() {
                let t = line.trim();
                if !t.starts_with("//") && !t.starts_with('*') {
                    assert!(!t.contains("class "), "Forbidden JS class in {rel}: {t}");
                }
            }
        }
    }
    let renderer_js = fs::read_to_string(web_dir.join("webgl/renderer.js")).unwrap();
    assert!(renderer_js.contains("gl.blendFunc(gl.SRC_ALPHA, gl.ONE)"));
    assert!(renderer_js.contains("createKawaseBloomPipeline"));
    let timeline_js = fs::read_to_string(web_dir.join("console/tabs/vfx_dojo_timeline.js")).unwrap();
    let stage_js = fs::read_to_string(web_dir.join("console/tabs/vfx_dojo_stage.js")).unwrap();
    assert!(stage_js.contains("/api/audio/wav/") && timeline_js.contains("dojoHitPin"));

    let _ = fs::remove_dir_all(&tmp_dir);
}
