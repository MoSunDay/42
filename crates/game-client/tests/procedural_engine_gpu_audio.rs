use std::sync::Arc;

use game_client::{
    run_egui_diagnostics_frame, AssetCatalog, AudioSynthWorker, Camera25D, EngineDiagnostics,
    ProceduralAtlas, ProceduralAudioEngine, ProceduralMeshCache, SceneDrawRequest, WgpuRenderer,
    AUDIO_SAMPLE_RATE,
};
use game_data::Grade;
use xianforge_core::core::math3d::Vec3;

#[test]
fn wgpu_renders_4_heroes_5_pets_pavilion_and_vfx_strictly_from_text_blueprints() {
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    let mut mesh_cache = ProceduralMeshCache::new();
    let mut renderer = WgpuRenderer::new_headless().expect("initialize wgpu 2.5D GPU renderer");

    // Full showcase scene: 4 class heroes + 5 summon pets + Tianjing Pavilion + Fire Lotus VFX
    let mut draws = vec![
        // Background landmark: Tianjing Pavilion
        {
            let mut r = SceneDrawRequest::new("scene_changan_pavilion", [0.0, 0.0, -3.2]);
            r.scale = 1.35;
            r
        },
        // 4 Playable Class Heroes (Lingxu, Tianjian, Xuanlei, Jishi)
        {
            let mut r = SceneDrawRequest::new("hero_lingxugong", [-2.7, 0.0, 0.2]);
            r.anim_name = Some("cast".into());
            r.time_sec = 0.25;
            r.grade_highlight = Some(Grade::A);
            r
        },
        {
            let mut r = SceneDrawRequest::new("hero_jianxiake", [-0.9, 0.0, 0.5]);
            r.anim_name = Some("attack".into());
            r.time_sec = 0.30;
            r.potential_ignited = true; // Lv7+ ignited potential flame aura in WGSL!
            r.grade_highlight = Some(Grade::S);
            r
        },
        {
            let mut r = SceneDrawRequest::new("hero_longtaizi", [0.9, 0.0, 0.5]);
            r.anim_name = Some("idle".into());
            r.time_sec = 0.40;
            r.dye_tint = [0.75, 0.95, 1.25, 0.55]; // dynamic shader dye tint!
            r
        },
        {
            let mut r = SceneDrawRequest::new("hero_xuancaie", [2.7, 0.0, 0.2]);
            r.anim_name = Some("walk".into());
            r.time_sec = 0.50;
            r
        },
        // 5 Strategic Summon Pets in front row
        SceneDrawRequest::new("pet_paopao", [-3.0, 0.0, 1.8]),
        SceneDrawRequest::new("pet_dahaigui", [-1.5, 0.0, 1.9]),
        SceneDrawRequest::new("pet_linghu", [0.0, 0.0, 2.0]),
        SceneDrawRequest::new("pet_xiaoshenlong", [1.5, 0.0, 1.9]),
        SceneDrawRequest::new("mob_rune_golem", [3.0, 0.0, 1.8]),
        // Translucent Emissive Skill VFX
        {
            let mut r = SceneDrawRequest::new("vfx_fire_lotus", [0.0, 0.25, 0.4]);
            r.anim_name = Some("play".into());
            r.time_sec = 0.35;
            r.cast_shadow = false;
            r
        },
    ];

    let camera = Camera25D {
        target: Vec3::new(0.0, 0.8, 0.0),
        half_height: 3.3,
        yaw_deg: 0.0,
        pitch_deg: 25.0,
        distance: 20.0,
        outline_px: 1.25,
    };
    let clear = [0.06, 0.08, 0.14, 1.0];

    // Frame 1: Cold compile + first GPU buffer upload of all 11 unique blueprints
    let frame1 = renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 384, 256, &camera, 0.25, clear, &draws)
        .expect("render frame 1 on GPU");

    assert_eq!(frame1.width, 384);
    assert_eq!(frame1.height, 256);
    assert_eq!(frame1.rgba.len(), 384 * 256 * 4);
    assert_eq!(frame1.gpu_mesh_count, 11);
    assert_eq!(mesh_cache.cache_misses, 11);
    assert!(
        frame1.non_bg_pixels > 8000,
        "Expected rich 2.5D rendered scene coverage (>8000 px), got {} on {}",
        frame1.non_bg_pixels,
        frame1.adapter_name
    );
    assert!(frame1.triangles_submitted > 5000);

    // Frame 2: Warm cached GPU frame advancing animation time -> zero recompilations!
    for d in &mut draws {
        d.time_sec += 0.15;
    }
    let frame2 = renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 384, 256, &camera, 0.40, clear, &draws)
        .expect("render frame 2 on GPU");

    assert_eq!(mesh_cache.cache_misses, 11, "Warm frame must NOT recompile meshes");
    assert_eq!(mesh_cache.cache_hits, 11, "Warm frame must hit cache for all 11 entities");
    assert_eq!(frame2.gpu_mesh_count, 11);
    assert!(frame2.non_bg_pixels > 8000);
    // Advancing FK animation + flame wave must produce observable pixel delta across frames
    let diff_bytes: usize = frame1
        .rgba
        .iter()
        .zip(frame2.rgba.iter())
        .filter(|(a, b)| a.abs_diff(**b) > 4)
        .count();
    assert!(diff_bytes > 500, "Expected animated FK skeletal / flame shader motion between frames");

    // Verify egui immediate-mode HUD diagnostics cleanly consumes live GPU telemetry
    let egui_ctx = egui::Context::default();
    let diag = EngineDiagnostics {
        adapter_name: frame2.adapter_name.clone(),
        embedded_blueprint_bytes: AssetCatalog::total_embedded_bytes(),
        gpu_mesh_count: frame2.gpu_mesh_count,
        atlas_regions: 24,
        active_bgm: "bgm_changan_city".into(),
        last_frame_ms: frame2.elapsed_ms,
        draw_calls: frame2.draw_calls,
        triangles: frame2.triangles_submitted,
    };
    let shape_count = run_egui_diagnostics_frame(&egui_ctx, &diag);
    assert!(shape_count > 0, "egui HUD diagnostics must emit render shapes");
}

#[test]
fn dynamic_shader_dye_and_potential_flame_mutate_pixels_without_extra_textures() {
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let mut mesh_cache = ProceduralMeshCache::new();
    let mut renderer = WgpuRenderer::new_headless().expect("wgpu renderer");
    let camera = Camera25D {
        target: Vec3::new(0.0, 0.72, 0.0),
        half_height: 1.15,
        yaw_deg: 12.0,
        pitch_deg: 25.0,
        distance: 14.0,
        outline_px: 1.2,
    };
    let clear = [0.05, 0.06, 0.10, 1.0];

    let base_req = SceneDrawRequest::new("hero_jianxiake", [0.0, 0.0, 0.0]);
    let mut ignited_dyed_req = base_req.clone();
    ignited_dyed_req.dye_tint = [1.35, 0.45, 0.35, 0.85];
    ignited_dyed_req.potential_ignited = true;
    ignited_dyed_req.grade_highlight = Some(Grade::S);

    let f_base = renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 192, 192, &camera, 0.0, clear, &[base_req])
        .expect("base hero render");
    let f_ignited = renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 192, 192, &camera, 0.5, clear, &[ignited_dyed_req])
        .expect("ignited dyed hero render");

    // Same single GPU mesh reused -> zero duplicate mesh/image memory!
    assert_eq!(renderer.gpu_mesh_count(), 1);
    assert_eq!(mesh_cache.cache_misses, 1);
    assert_eq!(mesh_cache.cache_hits, 1);

    let mut changed_pixels = 0usize;
    for (p0, p1) in f_base.rgba.chunks_exact(4).zip(f_ignited.rgba.chunks_exact(4)) {
        let delta = (p0[0] as i32 - p1[0] as i32).abs()
            + (p0[1] as i32 - p1[1] as i32).abs()
            + (p0[2] as i32 - p1[2] as i32).abs();
        if delta > 20 {
            changed_pixels += 1;
        }
    }
    assert!(
        changed_pixels > 400,
        "Shader dye + Lv7+ ignited potential rim must visibly transform hero pixels, got {changed_pixels}"
    );
}

#[test]
fn on_demand_procedural_ui_and_128px_icon_atlas_syncs_lazily_to_gpu() {
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let mut renderer = WgpuRenderer::new_headless().expect("wgpu renderer");
    let mut atlas = ProceduralAtlas::new(2048, 2048);

    // 1. Mount all 20 procedural Guofeng 9-Slice UI components in memory (zero PNGs!)
    let mounted = atlas.mount_ui_kit().expect("mount 20 procedural UI components");
    assert_eq!(mounted, 20);
    assert!(atlas.get("ui:panel_9slice.png").is_some());
    assert!(atlas.get("ui:frame_potential_ignited.png").is_some());
    assert!(atlas.get("ui:artifact_dock_10.png").is_some());

    // 2. Lazily synthesize 128px quality-framed icons across C/B/A/S & ignited states
    let r_sword_s = atlas
        .get_or_render_icon(&catalog, "item_qingfeng_sword", Grade::S, true, 128)
        .expect("render ignited S sword icon");
    let r_jade_s = atlas
        .get_or_render_icon(&catalog, "item_taixu_spirit_anchor_jade", Grade::S, false, 128)
        .expect("render Taixu Spirit Anchor Jade icon");
    let r_med_a = atlas
        .get_or_render_icon(&catalog, "item_med_heal", Grade::A, false, 128)
        .expect("render Grade A heal medicine icon");
    let r_art_s = atlas
        .get_or_render_icon(&catalog, "item_qingxu_vase", Grade::S, false, 128)
        .expect("render artifact icon");

    assert_eq!(r_sword_s.width, 128);
    assert_eq!(r_jade_s.height, 128);
    assert!(r_med_a.u1 > r_med_a.u0 && r_art_s.v1 > r_art_s.v0);
    assert_eq!(atlas.icon_cache_misses, 4);
    assert_eq!(atlas.icon_cache_hits, 0);

    // Repeated lookup hits O(1) cache without re-rasterizing
    let r_again = atlas
        .get_or_render_icon(&catalog, "item_qingfeng_sword", Grade::S, true, 128)
        .expect("cached icon lookup");
    assert_eq!(r_again, r_sword_s);
    assert_eq!(atlas.icon_cache_hits, 1);
    assert_eq!(atlas.region_count(), 24);

    // 3. Upload atlas to real wgpu::Texture; subsequent sync while clean is a zero-cost no-op
    assert!(renderer.sync_atlas(&mut atlas), "first dirty sync must upload texture to GPU");
    assert_eq!(renderer.atlas_upload_count, 1);
    assert!(!renderer.sync_atlas(&mut atlas), "clean atlas must skip redundant GPU upload");
    assert_eq!(renderer.atlas_upload_count, 1);
}

#[test]
fn zero_wav_background_audio_worker_synthesizes_and_mixes_seamless_bgm_and_sfx() {
    let catalog = Arc::new(AssetCatalog::load_embedded().expect("catalog"));
    let worker = AudioSynthWorker::spawn(Arc::clone(&catalog));
    let mut audio = ProceduralAudioEngine::new();

    // Dispatch BGM + combat SFX off-thread purely from KB-sized YAML scores (zero .wav files!)
    worker.request_bgm("bgm_changan_city", 0.5);
    worker.request_sfx("sfx_artifact_cast", 0);
    worker.request_sfx("sfx_potential_ignite", 0);
    worker.request_bgm("bgm_guild_war_battle", 0.4);

    // Receive synthesized BGM 1 + 2 SFX into mixer cache
    assert_eq!(worker.recv_into(&mut audio).unwrap(), "bgm_changan_city");
    assert_eq!(audio.active_bgm_id(), Some("bgm_changan_city"));
    assert_eq!(worker.recv_into(&mut audio).unwrap(), "sfx_artifact_cast");
    assert_eq!(worker.recv_into(&mut audio).unwrap(), "sfx_potential_ignite");

    // Pull stereo PCM frames with active BGM + polyphonic SFX
    audio.trigger_sfx_from_cache("sfx_artifact_cast", 0, 0.9).unwrap();
    audio.trigger_sfx_from_cache("sfx_potential_ignite", 0, 0.85).unwrap();
    assert_eq!(audio.active_sfx_voices(), 2);

    let mut pcm = vec![0.0f32; (AUDIO_SAMPLE_RATE as usize / 2) * 2]; // 0.5s stereo
    audio.mix_interleaved_f32(&mut pcm);
    let peak = pcm.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
    assert!(peak > 0.05 && peak <= 1.0, "Mixed stereo PCM out of range: peak={peak}");
    assert!(pcm.iter().all(|s| s.is_finite()), "PCM must be strictly NaN/Inf-free");

    // Receive second BGM and verify crossfade transition into Guild War battle music
    assert_eq!(worker.recv_into(&mut audio).unwrap(), "bgm_guild_war_battle");
    assert_eq!(audio.active_bgm_id(), Some("bgm_guild_war_battle"));

    let mut crossfade_pcm = vec![0.0f32; (AUDIO_SAMPLE_RATE as usize / 2) * 2];
    audio.mix_interleaved_f32(&mut crossfade_pcm);
    let peak2 = crossfade_pcm.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
    assert!(peak2 > 0.05 && peak2 <= 1.0, "Crossfaded BGM PCM invalid: peak={peak2}");
    assert_eq!(audio.cached_tracks(), 4);
    assert_eq!(audio.total_frames_mixed, AUDIO_SAMPLE_RATE as u64);
}
