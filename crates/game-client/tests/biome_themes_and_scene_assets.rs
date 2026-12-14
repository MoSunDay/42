//! Integration tests for TODO #8:
//! 1. All 11 declarative `assets/maps/biome_themes/*.yaml` load with unique palettes & time-of-day variants
//! 2. All 18 upgraded declarative `mesh_graph` + `material_graph` scene assets compile & bake cleanly
//! 3. Headless GPU renders upgraded Guofeng architecture/flora/lanterns + two-layer horizon on HDR & LDR

use std::collections::BTreeSet;

use game_client::gpu::WgpuRenderer;
use game_client::map_renderer::compile_biome_weather_particles_mesh;
use game_client::render_core::{Camera25D, ProceduralMeshCache, SceneDrawRequest};
use game_client::{AssetCatalog, VISUAL_BLUEPRINTS};
use xianforge_core::core::math3d::Vec3;
use xianforge_core::{
    biome_theme_for_map, compile_procedural_blueprint, load_all_biome_themes, parse_yaml, resolve_biome_theme,
};

const UPGRADED_SCENE_IDS: &[&str] = &[
    "scene_changan_pavilion",
    "scene_palace_hall",
    "scene_inn_house",
    "scene_market_stall",
    "scene_celestial_gate",
    "scene_stone_torii",
    "scene_lantern_post",
    "scene_pine_ancient",
    "scene_peach_tree",
    "scene_willow_tree",
    "scene_mozhu_bamboo",
    "scene_rock_mountain",
    "scene_incense_burner",
    "scene_brazier_fire",
    "scene_stone_bridge",
    "scene_wood_bridge",
    "scene_portal",
    "scene_lotus_pond",
    "scene_stone_stairs",
];

#[test]
fn all_eleven_biome_themes_parse_with_distinct_identities_and_time_variants() {
    let themes = load_all_biome_themes().expect("load all 11 embedded biome themes");
    assert_eq!(themes.len(), 11, "Must ship 11 declarative biome themes");

    let luts: BTreeSet<_> = themes.iter().map(|t| t.color_grading.lut_preset.as_str()).collect();
    let fogs: BTreeSet<_> = themes.iter().map(|t| t.lighting.fog_color.as_str()).collect();
    let ridges: BTreeSet<_> = themes.iter().map(|t| t.horizon.ridge_near.as_str()).collect();
    assert_eq!(luts.len(), 11, "Every biome must declare a unique color grading LUT preset");
    assert_eq!(fogs.len(), 11, "Every biome must declare a unique atmospheric fog hue");
    assert_eq!(ridges.len(), 11, "Every biome must declare a unique near-ridge color");

    // Verify Changan day -> dusk -> moonlight variant resolution
    let day = resolve_biome_theme("map_changan_city", None);
    let dusk = resolve_biome_theme("map_changan_city", Some("dusk"));
    let moon = resolve_biome_theme("map_changan_city", Some("moonlight"));
    assert_eq!(day.time_of_day, "day");
    assert_eq!(dusk.time_of_day, "dusk");
    assert_eq!(moon.time_of_day, "moonlight");
    assert_ne!(day.lighting.fog_color, dusk.lighting.fog_color);
    assert_ne!(day.lighting.sun_color, moon.lighting.sun_color);

    // Verify Wanling Sanctuary resolves cleanly & compiles biome weather
    let wl = biome_theme_for_map("map_wanling_sanctuary");
    assert_eq!(wl.id, "biome_wanling_sanctuary");
    let wx = compile_biome_weather_particles_mesh("map_wanling_sanctuary");
    assert!(wx.translucent_indices.len() >= 100);
}

#[test]
fn all_nineteen_upgraded_mesh_graph_scene_blueprints_compile_with_uv_slots_and_ao() {
    for &id in UPGRADED_SCENE_IDS {
        let bp = VISUAL_BLUEPRINTS.iter().find(|b| b.id == id).unwrap_or_else(|| panic!("missing visual blueprint {id}"));
        let doc = parse_yaml(bp.source).unwrap_or_else(|e| panic!("yaml parse {id}: {e}"));
        assert!(doc.get("mesh_graph").is_some(), "{id} must use declarative mesh_graph");
        let model = compile_procedural_blueprint(&doc).unwrap_or_else(|e| panic!("compile {id}: {e}"));
        assert!(model.parts.len() >= 3, "{id} must assemble >= 3 sculptural parts, got {}", model.parts.len());
        let total_tris: usize = model.parts.iter().map(|p| p.faces.len()).sum();
        assert!(total_tris >= 48, "{id} must have rich silhouette geometry (>= 48 tris), got {total_tris}");
        let has_mat_slot = model.parts.iter().any(|p| p.material.texture_slot > 0);
        assert!(has_mat_slot, "{id} must bind >= 1 procedural material_graph texture_slot");
        let has_baked_ao = model.parts.iter().any(|p| !p.baked_ao.is_empty());
        assert!(has_baked_ao, "{id} must run automatic geometry AO/ink baker");
    }
}

#[test]
fn headless_gpu_renders_upgraded_guofeng_town_showcase_on_hdr_and_ldr() {
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    let cam = Camera25D::world_turn_based(Vec3::new(0.0, 0.9, 0.0), 4.6);

    let placements: &[(&str, [f32; 3])] = &[
        ("scene_changan_pavilion", [-2.8, 0.0, -1.0]),
        ("scene_inn_house", [0.4, 0.0, -1.6]),
        ("scene_lantern_post", [-0.9, 0.0, 0.9]),
        ("scene_pine_ancient", [3.0, 0.0, -0.8]),
        ("scene_peach_tree", [-3.2, 0.0, 1.4]),
        ("scene_willow_tree", [2.6, 0.0, 1.5]),
        ("scene_rock_mountain", [0.9, 0.0, 1.6]),
        ("scene_portal", [-1.0, 0.0, -1.8]),
    ];
    let draws: Vec<SceneDrawRequest> = placements
        .iter()
        .map(|(id, pos)| {
            let mut r = SceneDrawRequest::new(*id, *pos);
            r.anim_name = None;
            r.cast_shadow = true;
            r
        })
        .collect();

    for is_ldr in [false, true] {
        let mut renderer = if is_ldr {
            WgpuRenderer::new_headless_ldr_fallback().expect("headless LDR")
        } else {
            WgpuRenderer::new_headless().expect("headless HDR")
        };
        let mut cache = ProceduralMeshCache::new();
        let frame = renderer
            .render_scene_offscreen(&catalog, &mut cache, 320, 224, &cam, 0.35, [0.08, 0.13, 0.22, 1.0], &draws)
            .expect("render Guofeng town showcase");
        assert!(
            frame.non_bg_pixels > 9_000,
            "Showcase must render dense upgraded scene silhouettes (is_ldr={is_ldr}, got {})",
            frame.non_bg_pixels
        );
        // Verify automatic lantern + inn + portal point-light harvesting fired cleanly!
        assert!(
            renderer.active_point_light_count() >= 3,
            "Upgraded town props must auto-register >= 3 warm/cyan point lights, got {}",
            renderer.active_point_light_count()
        );
    }
}
