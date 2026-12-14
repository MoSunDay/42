//! End-to-end validation for XianPetRealm 2.5D map (`map_wanling_sanctuary.json`),
//! bespoke 3D capture item models, 4 capture/hourly-halo VFX, and 4 Guofeng SFX blueprints.

use std::path::Path;

use xianforge_core::audio::resolve_vfx_sfx;
use xianforge_core::maps_core::{analyze_map_connectivity, find_walkable_path, MapData};
use xianforge_core::{
    compile_procedural_blueprint, parse_json, parse_yaml, synthesize_audio_blueprint,
};

fn workspace_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
}

#[test]
fn map_wanling_sanctuary_loads_is_single_connected_component_and_anchors_are_reachable() {
    let path = workspace_root().join("assets/maps_ext/map_wanling_sanctuary.json");
    let raw = std::fs::read_to_string(&path).expect("read map_wanling_sanctuary.json");
    let val = parse_json(&raw).expect("parse JSON");
    let map = MapData::from_value(&val).expect("decode MapData v2");

    assert_eq!(map.id, "map_wanling_sanctuary");
    assert_eq!(map.width, 56);
    assert_eq!(map.height, 42);
    assert_eq!(map.zone_type, "pet_realm");

    // 1. Connectivity & stair/detail integrity
    let conn = analyze_map_connectivity(&map);
    assert_eq!(
        conn.islands, 1,
        "walkable tiles must form a single connected component: {conn:?}"
    );
    assert!(conn.walkable_cells > 1_200, "map should have generous walkable area");
    let detail_issues = map.validate_map_details();
    assert!(detail_issues.is_empty(), "map detail issues: {detail_issues:?}");

    // 2. Entry spawn lies in safe plaza region
    let spawn = map.primary_spawn();
    assert_eq!(spawn, (28, 36));
    let spawn_region = map
        .region_at(spawn.0, spawn.1)
        .expect("spawn must belong to safe plaza");
    assert_eq!(spawn_region.kind, "plaza");

    // 3. All 5 pet_realm_spawn anchors are walkable, reachable from spawn, and in shrine/capture regions
    let anchors: Vec<_> = map
        .markers
        .iter()
        .filter(|m| m.kind == "pet_realm_spawn")
        .collect();
    assert_eq!(anchors.len(), 5, "expected 5 hourly spawn anchors");
    for anc in anchors {
        assert!(
            map.is_walkable(anc.x, anc.y),
            "anchor ({},{}) must be walkable",
            anc.x,
            anc.y
        );
        let reg = map
            .region_at(anc.x, anc.y)
            .expect("anchor must lie inside a named region");
        assert!(
            matches!(reg.kind.as_str(), "shrine" | "capture"),
            "anchor ({},{}) region '{}' must be shrine/capture",
            anc.x,
            anc.y,
            reg.kind
        );
        let path = find_walkable_path(&map, spawn, (anc.x, anc.y));
        assert!(
            path.is_some(),
            "spawn must reach anchor ({},{})",
            anc.x,
            anc.y
        );
    }
}

#[test]
fn pet_realm_capture_vfx_and_sfx_blueprints_compile_and_synthesize_cleanly() {
    let root = workspace_root();

    // 1. 4 Capture & Hourly Halo VFX
    let vfx_pairs = [
        ("vfx_capture_rope", "sfx_capture_throw"),
        ("vfx_capture_orb_success", "sfx_capture_success"),
        ("vfx_capture_orb_fail", "sfx_capture_fail"),
        ("vfx_hourly_grade_halo", "sfx_hourly_spawn_gong"),
    ];
    for (vfx_id, expected_sfx) in vfx_pairs {
        assert_eq!(resolve_vfx_sfx(vfx_id), expected_sfx);
        let raw = std::fs::read_to_string(root.join(format!("assets/vfx/{vfx_id}.yaml")))
            .expect("read vfx yaml");
        let bp = parse_yaml(&raw).expect("parse vfx yaml");
        let model = compile_procedural_blueprint(&bp)
            .unwrap_or_else(|e| panic!("compile {vfx_id} failed: {e}"));
        assert!(
            model.triangle_count() >= 100,
            "{vfx_id} too low-poly: {}",
            model.triangle_count()
        );
        let clip = model.animations.get("play").expect("play clip");
        assert!(
            clip.frames >= 14,
            "{vfx_id} needs >= 14 animation frames"
        );
    }

    // 2. 4 Guofeng Capture & Hourly Spawn SFX
    for sfx_id in [
        "sfx_capture_throw",
        "sfx_capture_success",
        "sfx_capture_fail",
        "sfx_hourly_spawn_gong",
    ] {
        let raw = std::fs::read_to_string(root.join(format!("assets/audio/sfx/{sfx_id}.yaml")))
            .expect("read sfx yaml");
        let bp = parse_yaml(&raw).expect("parse sfx yaml");
        let wav = synthesize_audio_blueprint(&bp, 0)
            .unwrap_or_else(|e| panic!("synthesize {sfx_id} failed: {e}"));
        assert!(wav.left.len() > 8_000, "{sfx_id} too short");
        let peak = wav.left.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
        assert!(
            peak.is_finite() && peak > 0.05 && peak <= 1.05,
            "{sfx_id} bad peak={peak}"
        );
    }
}
