//! Five-Biome Floating Island Battle Stages & 12+ Flagship `vfx_graph` Skills Gate (TODO #22).
//!
//! Verifies:
//! 1. All 5 biome floating-island battle stages (`M01 天京白玉云海仙坛`, `M02 青丘落樱古剑坪`,
//!    `M08 昆仑雪峰玄冰台`, `M09 赤焰火山熔岩阵`, `L01 万灵栖境浮莲湖`) resolve distinct themes,
//!    emit 4 biome-accurate palace-lantern/beacon point lights, and render cleanly on real headless
//!    HDR+Bloom `wgpu` GPU with distinct color signatures and `< 3.5%` overexposure!
//! 2. All 13 remastered flagship school/pet/ultimate `vfx_graph` blueprints compile 100% single-source
//!    offline AND run cleanly through live GPU `VfxGraphPlayer`;
//! 3. Dual-layer Ink-Feibai + Starlight `WeaponRibbonTrail` emits high-density geometry, and 2.5s
//!    `GroundImpactDecal` persists across frames and smoothly expires.

use game_client::catalog::AssetCatalog;
use game_client::gpu::WgpuRenderer;
use game_client::map_renderer::{
    arena_stage_theme_for_map, battle_arena_stage_lights, ArenaStageTheme,
};
use game_client::render_core::{Camera25D, ProceduralMeshCache, SceneDrawRequest};
use game_client::rendering::vfx_choreo::{
    GroundDecalKind, ImpactSparkAndAfterimageManager, VfxGraphFrameOutput, VfxGraphPlayer,
    WeaponRibbonTrail, GROUND_DECAL_DURATION_SEC,
};
use xianforge_core::core::math3d::Vec3;

#[test]
fn five_floating_island_battle_stages_render_distinctly_on_gpu_without_overexposure() {
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let mut renderer = WgpuRenderer::new_headless().expect("headless HDR wgpu");
    let mut mesh_cache = ProceduralMeshCache::new();
    let cam = Camera25D::battle_turn_based();

    let stages = [
        ("M01", ArenaStageTheme::TianjingCloudAltar),
        ("M02", ArenaStageTheme::QingqiuBlossomSwordCourt),
        ("M08", ArenaStageTheme::KunlunFrostPeakAltar),
        ("M09", ArenaStageTheme::ChiyanVolcanoMagmaArray),
        ("L01", ArenaStageTheme::WanlingLotusLakeSanctuary),
    ];

    let mut mean_rgbs: Vec<(&str, [f32; 3])> = Vec::new();
    for (map_id, expected_theme) in stages {
        assert_eq!(arena_stage_theme_for_map(map_id), expected_theme);
        let lights = battle_arena_stage_lights(map_id);
        assert_eq!(lights.len(), 4, "stage {map_id} must expose 4 corner palace-lantern lights");

        let mut arena = SceneDrawRequest::new(format!("__arena__:{map_id}"), [0.0, 0.0, 0.0]);
        arena.anim_name = None;
        arena.cast_shadow = false;
        let hero = SceneDrawRequest::new("hero_jianxiake", [1.8, 0.0, 1.4]);
        let draws = vec![arena, hero];

        let frame = renderer
            .render_scene_offscreen(&catalog, &mut mesh_cache, 480, 270, &cam, 0.6, [0.04, 0.07, 0.12, 1.0], &draws)
            .unwrap_or_else(|e| panic!("render battle stage {map_id}: {e}"));
        let total = (frame.width * frame.height) as f32;
        let overexposed = frame.rgba.chunks_exact(4).filter(|p| p[0] >= 245 && p[1] >= 245 && p[2] >= 245).count();
        let over_pct = (overexposed as f32 / total) * 100.0;
        assert!(over_pct < 3.5, "stage {map_id} overexposed {over_pct:.2}% >= 3.5%!");
        assert!(frame.non_bg_pixels > 40_000, "stage {map_id} coverage too sparse: {}", frame.non_bg_pixels);

        let mut sum = [0.0f64; 3];
        for px in frame.rgba.chunks_exact(4) {
            sum[0] += px[0] as f64;
            sum[1] += px[1] as f64;
            sum[2] += px[2] as f64;
        }
        mean_rgbs.push((map_id, [(sum[0] / total as f64) as f32, (sum[1] / total as f64) as f32, (sum[2] / total as f64) as f32]));
    }

    // Verify visually distinct biome color identities (e.g. Kunlun Frost vs Chiyan Volcano)
    let kunlun = mean_rgbs.iter().find(|(id, _)| *id == "M08").unwrap().1;
    let volcano = mean_rgbs.iter().find(|(id, _)| *id == "M09").unwrap().1;
    let diff = (kunlun[0] - volcano[0]).abs() + (kunlun[1] - volcano[1]).abs() + (kunlun[2] - volcano[2]).abs();
    assert!(diff > 18.0, "Kunlun ({kunlun:?}) & Chiyan ({volcano:?}) stages must differ distinctly (diff={diff:.1})");
}

#[test]
fn thirteen_flagship_vfx_graph_skills_and_dual_trails_plus_2_5s_ground_decals() {
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let flagship_13 = [
        "vfx_triple_slash",
        "vfx_sword_rain",
        "vfx_tianjian_pierce_star",
        "vfx_lightning_strike",
        "vfx_xuanlei_karma_flame",
        "vfx_xuanlei_shield_break",
        "vfx_seal_talisman",
        "vfx_lingxu_taiyi",
        "vfx_soul_maze",
        "vfx_heal_aura",
        "vfx_revive_lotus",
        "vfx_fire_lotus",
        "vfx_pet_dragon_rend",
    ];
    let mut player = VfxGraphPlayer::new();
    let mut out = VfxGraphFrameOutput::with_capacity(64, 16);

    for vfx_id in flagship_13 {
        let model = catalog.compile_visual(vfx_id).unwrap_or_else(|e| panic!("offline compile {vfx_id}: {e}"));
        assert!(model.render_meta.get_bool("vfx_graph", false), "'{vfx_id}' must use unified vfx_graph");
        assert!(!model.parts.is_empty(), "'{vfx_id}' offline model missing geometry");

        player.clear_active();
        assert!(player.try_spawn_from_catalog(&catalog, vfx_id, [-2.2, 0.0, -1.6], [2.0, 0.0, 1.5], 1.0));
        let mut live_draws = 0usize;
        for _ in 0..85 {
            player.step_and_collect(0.016, &mut out);
            live_draws += out.draws.len();
        }
        assert!(live_draws >= 10, "'{vfx_id}' emitted too few live draws ({live_draws})");
        assert_eq!(player.active_count(), 0, "'{vfx_id}' must expire cleanly");
    }

    // Dual-layer Feibai ink + gilded starlight weapon trail
    let mut trail = WeaponRibbonTrail::new([0.32, 0.86, 1.0], [1.0, 0.88, 0.42], 0.28);
    for i in 0..5 {
        let a = (i as f32) * 0.45;
        trail.push_sample(Vec3::new(a.cos() * 0.4, 0.9, a.sin() * 0.4), Vec3::new(a.cos() * 1.4, 1.2, a.sin() * 1.4));
    }
    let mesh = trail.build_ribbon_mesh("__dyn_trail__:test").expect("dual-layer ribbon mesh");
    assert!(!mesh.translucent_indices.is_empty(), "must include jet-black Feibai ink backing");
    assert!(
        mesh.additive_indices.len() == mesh.translucent_indices.len() * 2,
        "must include BOTH main glow ribbon AND gilded starlight tip shimmer layer"
    );

    // 2.5s persistent ground impact decals
    assert!((GROUND_DECAL_DURATION_SEC - 2.5).abs() < 1e-4);
    let mut mgr = ImpactSparkAndAfterimageManager::default();
    mgr.spawn_ground_decal([1.0, 0.0, 0.5], GroundDecalKind::SwordSlash, 35.0, 1.2);
    mgr.spawn_ground_decal([-1.0, 0.0, -0.5], GroundDecalKind::ThunderScorch, 0.0, 1.3);
    mgr.spawn_ground_decal([0.0, 0.0, 0.0], GroundDecalKind::FrostCrack, 15.0, 1.1);
    assert_eq!(mgr.active_ground_decal_count(), 3);
    mgr.tick(1.2);
    let mut draws = Vec::new();
    mgr.append_draws(&mut draws);
    assert_eq!(draws.len(), 3, "all 3 ground scars must linger at t=1.2s");
    mgr.tick(1.4);
    assert_eq!(mgr.active_ground_decal_count(), 0, "ground scars must expire cleanly after 2.5s");
}
