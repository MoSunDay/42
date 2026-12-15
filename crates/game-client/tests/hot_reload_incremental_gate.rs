//! Incremental YAML Hot-Reload (< 200ms), Cascade Invalidation & Transactional Error Guard Gate (TODO #24).

use std::path::PathBuf;
use std::time::Instant;

use game_client::assets::catalog::AssetCatalog;
use game_client::assets::hot_reload::{
    apply_yaml_hot_reload_patch, render_hot_reload_error_overlay, ClientHotReloadState,
    HotReloadKind, HotReloadPatch,
};
use game_client::render_core::ProceduralMeshCache;
use game_client::rendering::vfx_choreo::{VfxGraphFrameOutput, VfxGraphPlayer};
use game_client::ui::egui_host::EguiHostState;
use game_client::ui::ui_skin::UiSkinCache;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap().to_path_buf()
}

#[test]
fn hot_reload_all_five_yaml_domains_under_200ms_with_cascade_and_error_recovery() {
    let root = repo_root();
    let mut catalog = AssetCatalog::load_embedded().expect("catalog");
    let mut state = ClientHotReloadState::default();
    let mut skin_cache = UiSkinCache::new();
    let mut mesh_cache = ProceduralMeshCache::new();
    let mut vfx_player = VfxGraphPlayer::new();
    let host = EguiHostState::new();

    // Warm UiSkinCache with lacquer_gilt so we can prove tokens.yaml cascades invalidation!
    let _ = skin_cache.ensure(&host.ctx, Some(&catalog), "ui_skin_lacquer_gilt");
    assert!(skin_cache.loaded_count() >= 1);

    // 1. UI Tokens cascade hot-reload (< 200ms)
    let tokens_yaml = std::fs::read_to_string(root.join("assets/ui/tokens.yaml")).unwrap();
    let t0 = Instant::now();
    let rep = apply_yaml_hot_reload_patch(
        &mut catalog, &mut state,
        &HotReloadPatch { kind: HotReloadKind::UiTokens, id: "ui_tokens".into(), rel_path: "ui/tokens.yaml".into(), yaml: tokens_yaml },
        Some(&mut skin_cache), Some(&mut mesh_cache), Some(&mut vfx_player),
    ).expect("tokens hot reload");
    assert!(t0.elapsed().as_millis() < 200, "tokens reload exceeded 200ms");
    assert!(rep.cascaded_count >= 1 && skin_cache.loaded_count() == 0, "tokens.yaml must cascade UI skin cache eviction");

    // 2. Material Library hot-reload (< 200ms) + circular extends rejection!
    let mat_yaml = std::fs::read_to_string(root.join("assets/materials/guofeng_core_materials.yaml")).unwrap();
    let t1 = Instant::now();
    let rep_m = apply_yaml_hot_reload_patch(
        &mut catalog, &mut state,
        &HotReloadPatch { kind: HotReloadKind::MaterialLibrary, id: "guofeng_core_materials".into(), rel_path: "materials/guofeng_core_materials.yaml".into(), yaml: mat_yaml },
        Some(&mut skin_cache), Some(&mut mesh_cache), Some(&mut vfx_player),
    ).expect("material library hot reload");
    assert!(t1.elapsed().as_millis() < 200 && rep_m.cascaded_count >= 16);

    let cyclic_mat = "materials:\n  a:\n    slot: 1\n    extends: b\n  b:\n    slot: 2\n    extends: a\n";
    let err_cyc = apply_yaml_hot_reload_patch(
        &mut catalog, &mut state,
        &HotReloadPatch { kind: HotReloadKind::MaterialLibrary, id: "cyclic".into(), rel_path: "materials/cyclic.yaml".into(), yaml: cyclic_mat.into() },
        Some(&mut skin_cache), Some(&mut mesh_cache), Some(&mut vfx_player),
    );
    assert!(err_cyc.is_err(), "circular extends must be rejected");
    assert!(state.last_error.is_some());

    // Render corner error overlay cleanly without panic
    let mut out = host.ctx.run_ui(egui::RawInput::default(), |ui| {
        render_hot_reload_error_overlay(ui.ctx(), &state);
    });
    assert!(!out.shapes.is_empty(), "error overlay must paint diagnostic card");
    out.textures_delta.clear();

    // 3. VFX Graph hot-reload (< 200ms) + invalid bloom_weight rejection preserves previous valid VFX!
    let vfx_yaml = std::fs::read_to_string(root.join("assets/vfx/vfx_sword_rain.yaml")).unwrap();
    let tuned_vfx = vfx_yaml.replace("bloom_weight: 0.92", "bloom_weight: 1.35");
    let t2 = Instant::now();
    apply_yaml_hot_reload_patch(
        &mut catalog, &mut state,
        &HotReloadPatch { kind: HotReloadKind::VfxGraph, id: "vfx_sword_rain".into(), rel_path: "vfx/vfx_sword_rain.yaml".into(), yaml: tuned_vfx },
        Some(&mut skin_cache), Some(&mut mesh_cache), Some(&mut vfx_player),
    ).expect("vfx hot reload");
    assert!(t2.elapsed().as_millis() < 200);
    assert!(state.last_error.is_none(), "valid patch must clear error overlay");

    let bad_vfx = vfx_yaml.replace("bloom_weight: 0.92", "bloom_weight: 9.9");
    assert!(apply_yaml_hot_reload_patch(
        &mut catalog, &mut state,
        &HotReloadPatch { kind: HotReloadKind::VfxGraph, id: "vfx_sword_rain".into(), rel_path: "vfx/vfx_sword_rain.yaml".into(), yaml: bad_vfx },
        Some(&mut skin_cache), Some(&mut mesh_cache), Some(&mut vfx_player),
    ).is_err());
    // Previous valid vfx_sword_rain still spawns & runs cleanly!
    assert!(vfx_player.try_spawn_from_catalog(&catalog, "vfx_sword_rain", [0.0; 3], [2.0, 0.0, 0.0], 1.0));
    let mut frame_out = VfxGraphFrameOutput::with_capacity(16, 4);
    vfx_player.step_and_collect(0.45, &mut frame_out);
    assert!(!frame_out.draws.is_empty());

    // 4. Biome Theme hot-reload (< 200ms)
    let biome_yaml = std::fs::read_to_string(root.join("assets/maps/biome_themes/biome_huoshan_pvp.yaml")).unwrap();
    let t3 = Instant::now();
    apply_yaml_hot_reload_patch(
        &mut catalog, &mut state,
        &HotReloadPatch { kind: HotReloadKind::BiomeTheme, id: "biome_huoshan_pvp".into(), rel_path: "maps/biome_themes/biome_huoshan_pvp.yaml".into(), yaml: biome_yaml },
        Some(&mut skin_cache), Some(&mut mesh_cache), Some(&mut vfx_player),
    ).expect("biome hot reload");
    assert!(t3.elapsed().as_millis() < 200);
    assert!(!state.biome_overrides.is_empty());

    // 5. Visual Blueprint hot-reload (< 200ms)
    let prop_yaml = std::fs::read_to_string(root.join("assets/scenes/scene_lantern_post.yaml")).unwrap();
    let t4 = Instant::now();
    apply_yaml_hot_reload_patch(
        &mut catalog, &mut state,
        &HotReloadPatch { kind: HotReloadKind::VisualBlueprint, id: "scene_lantern_post".into(), rel_path: "scenes/scene_lantern_post.yaml".into(), yaml: prop_yaml },
        Some(&mut skin_cache), Some(&mut mesh_cache), Some(&mut vfx_player),
    ).expect("visual blueprint hot reload");
    assert!(t4.elapsed().as_millis() < 200);
}
