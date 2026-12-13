//! Verification & KPI gate for XianMotion TODO 2.4:
//! - Directed velocity-stretched GPU particle pool (`MAX_PARTICLES = 1024`, 5 emitter shapes, bounce, density)
//! - 120ms diagonal Hit Spark Cross & 35ms cadence Dash Afterimages (3-4 fading silhouettes)
//! - Back-to-front view-space Z translucent depth sorting (submission-order invariant!)
//! - Zero-bone static VFX fast path + GPU `InstanceBuffer` batching:
//!   >= 60% GPU bone upload reduction & >= 40% draw call reduction in 10v10 heavy VFX!

use game_client::{
    sort_translucent_back_to_front, AssetCatalog, Camera25D, DirectedParticlePool,
    ImpactSparkAndAfterimageManager, ParticleEmitParams, ParticleEmitterShape, ProceduralMeshCache,
    SceneDrawRequest, WgpuRenderer, AFTERIMAGE_CAPTURE_INTERVAL_SEC, HIT_SPARK_DURATION_SEC,
    MAX_AFTERIMAGES_PER_UNIT, MAX_PARTICLES,
};
use xianforge_core::core::math3d::Vec3;

fn battle_cam() -> Camera25D {
    Camera25D {
        target: Vec3::new(0.0, 0.55, 0.0),
        half_height: 3.4,
        yaw_deg: 0.0,
        pitch_deg: 34.0, roll_deg: 0.0,
        distance: 22.0,
        outline_px: 1.0,
        vignette_strength: 0.0,
    }
}

#[test]
fn directed_particle_pool_all_five_shapes_bounce_density_cap_and_single_draw_render() {
    let mut pool = DirectedParticlePool::new();

    // 1. ConeDirected along +X blade tangent: verify directional mean velocity & density scaling
    let base_cone = ParticleEmitParams {
        origin: [0.0, 0.45, 0.0],
        shape: ParticleEmitterShape::ConeDirected {
            dir: [1.0, 0.25, 0.0],
            half_angle_rad: 0.35,
            speed_min: 3.0,
            speed_max: 5.0,
        },
        count: 20,
        density: 0.5,
        color_start: [1.0, 0.90, 0.35],
        color_end: [1.0, 0.35, 0.12],
        size: 0.08,
        lifetime_sec: 0.65,
        gravity: 11.0,
        bounce_restitution: 0.45,
        velocity_stretch: 0.09,
    };
    pool.emit(base_cone);
    assert_eq!(pool.active_count(), 10, "density=0.5 must emit 10 particles");
    let mv = pool.mean_velocity();
    assert!(
        mv.x > 2.5 && mv.x > mv.z.abs() * 3.0,
        "ConeDirected sparks must spray along +X blade tangent, got {mv:?}"
    );

    // Emit density=2.0 and tick until sparks strike ground & bounce
    let mut dense = base_cone;
    dense.density = 2.0;
    pool.emit(dense);
    assert_eq!(pool.active_count(), 50);
    for _ in 0..24 {
        pool.tick(0.02);
    }
    assert!(
        pool.total_ground_bounces() > 0,
        "Ballistic sparks with gravity & restitution must bounce cleanly off y=0.03 ground"
    );

    // 2. Test remaining 4 emitter shapes (RingBurst, HelixRise, VortexInward, FallDrift) + MAX_PARTICLES cap
    for shape in [
        ParticleEmitterShape::RingBurst { radius: 0.25, speed_min: 1.5, speed_max: 3.0 },
        ParticleEmitterShape::HelixRise { radius: 0.5, angular_vel: 5.0, rise_speed: 2.0 },
        ParticleEmitterShape::VortexInward { start_radius: 1.4, pull_speed: 2.8, swirl_vel: 3.5 },
        ParticleEmitterShape::FallDrift { spread_radius: 1.2, fall_speed: 1.4, drift_amp: 0.8 },
    ] {
        pool.emit(ParticleEmitParams {
            origin: [0.0, 0.40, 0.0],
            shape,
            count: 350,
            density: 1.0,
            color_start: [0.30, 0.92, 1.0],
            color_end: [0.85, 0.50, 1.0],
            size: 0.08,
            lifetime_sec: 0.80,
            gravity: 4.0,
            bounce_restitution: 0.3,
            velocity_stretch: 0.08,
        });
    }
    assert_eq!(
        pool.active_count(),
        MAX_PARTICLES,
        "Ring pool must strictly cap live particles at MAX_PARTICLES={MAX_PARTICLES}"
    );
    pool.tick(0.03);

    // 3. Render ALL 1024 directed velocity-stretched particles in 1 single GPU draw call with 0 bone bytes!
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let mut mesh_cache = ProceduralMeshCache::new();
    let mut renderer = WgpuRenderer::new_headless().expect("headless wgpu");
    let cam = battle_cam();
    let (view, _) = cam.view_and_proj(320, 224);
    let cam_r = Vec3::new(view.m[0][0], view.m[0][1], view.m[0][2]);
    let cam_u = Vec3::new(view.m[1][0], view.m[1][1], view.m[1][2]);
    let mut draws = Vec::new();
    pool.append_draw(cam_r, cam_u, &mut draws);
    assert_eq!(draws.len(), 1);

    let frame = renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 320, 224, &cam, 0.1, [0.03, 0.04, 0.08, 1.0], &draws)
        .expect("render batched 1024 particles");
    assert_eq!(frame.draw_calls, 1, "All 1024 particles must submit in 1 single draw call");
    assert_eq!(frame.bone_upload_bytes, 0, "Zero-bone particle batch must upload 0 bone bytes");
    assert!(
        frame.non_bg_pixels > 400,
        "Directed particle batch must render visible luminous streaks ({} px)",
        frame.non_bg_pixels
    );
}

#[test]
fn hit_spark_cross_afterimages_and_translucent_z_sort_order_invariance() {
    // 1. Hit Spark Cross (120ms) + Dash Afterimages (35ms cadence, max 4 ghosts)
    let mut mgr = ImpactSparkAndAfterimageManager::default();
    mgr.spawn_hit_spark([0.0, 0.0, 0.0], [1.0, 0.90, 0.35], [1.0, 0.99, 0.92], 1.1, false);
    assert_eq!(mgr.active_spark_count(), 1);

    let mut captures = 0usize;
    for step in 0..10 {
        if mgr.sample_dash_afterimage(
            "A0",
            "hero_jianxiake",
            [step as f32 * 0.22, 0.0, 0.0],
            45.0,
            1.04,
            "attack",
            step as f32 * 0.02,
            [0.28, 0.90, 1.0],
            0.020,
        ) {
            captures += 1;
        }
        mgr.tick(0.020);
    }
    assert!(
        captures >= 4 && mgr.active_afterimage_count() <= MAX_AFTERIMAGES_PER_UNIT,
        "35ms cadence ({AFTERIMAGE_CAPTURE_INTERVAL_SEC}s) must capture ghosts bounded <= {MAX_AFTERIMAGES_PER_UNIT}"
    );
    assert_eq!(
        mgr.active_spark_count(),
        0,
        "Non-crit Hit Spark Cross must expire cleanly after {HIT_SPARK_DURATION_SEC}s"
    );

    // 2. Unit test pure back-to-front view-space Z sort (most negative Z drawn first)
    let mut z_items = vec![(-14.0f32, "front"), (-28.5, "far"), (-19.2, "mid")];
    sort_translucent_back_to_front(&mut z_items);
    let ordered: Vec<&str> = z_items.iter().map(|(_, tag)| *tag).collect();
    assert_eq!(ordered, vec!["far", "mid", "front"]);

    // 3. GPU pixel verification: two overlapping translucent barriers submitted in opposite orders
    //    must produce IDENTICAL pixels because Pass 4 sorts strictly back-to-front by view-space Z!
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let mut mesh_cache = ProceduralMeshCache::new();
    let mut renderer = WgpuRenderer::new_headless().expect("headless wgpu");
    let cam = battle_cam();
    let clear = [0.04, 0.05, 0.09, 1.0];

    let mut back_barrier = SceneDrawRequest::new("__vfx_fx__:barrier:dome", [0.0, 0.55, -1.2]);
    back_barrier.anim_name = None;
    back_barrier.cast_shadow = false;
    back_barrier.scale = 1.35;
    back_barrier.vfx_progress = 0.40;
    back_barrier.dye_tint = [0.20, 0.55, 1.0, 0.90];

    let mut front_barrier = SceneDrawRequest::new("__vfx_fx__:barrier:prism", [0.0, 0.55, 1.2]);
    front_barrier.anim_name = None;
    front_barrier.cast_shadow = false;
    front_barrier.scale = 1.35;
    front_barrier.vfx_progress = 0.40;
    front_barrier.dye_tint = [1.0, 0.25, 0.22, 0.90];

    let f_bf = renderer
        .render_scene_offscreen(
            &catalog,
            &mut mesh_cache,
            256,
            192,
            &cam,
            0.25,
            clear,
            &[back_barrier.clone(), front_barrier.clone()],
        )
        .expect("back-then-front translucent barriers");
    let f_fb = renderer
        .render_scene_offscreen(
            &catalog,
            &mut mesh_cache,
            256,
            192,
            &cam,
            0.25,
            clear,
            &[front_barrier, back_barrier],
        )
        .expect("front-then-back translucent barriers");
    assert_eq!(
        f_bf.rgba, f_fb.rgba,
        "View-space Z sorting must make layered translucent barriers 100% submission-order invariant"
    );
}

#[test]
fn ten_v_ten_heavy_vfx_instancing_cuts_bone_uploads_over_60pct_and_draw_calls_over_40pct() {
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let mut mesh_cache = ProceduralMeshCache::new();
    let mut renderer = WgpuRenderer::new_headless().expect("headless wgpu");
    let cam = battle_cam();

    let mut draws: Vec<SceneDrawRequest> = Vec::with_capacity(140);
    // 1. Arena + Guild Banner (static zero-bone meshes)
    let mut arena = SceneDrawRequest::new("__arena__:M06", [0.0, 0.0, 0.0]);
    arena.anim_name = None;
    arena.cast_shadow = false;
    draws.push(arena);
    let mut banner = SceneDrawRequest::new("scene_guild_banner", [0.0, 0.0, -4.4]);
    banner.anim_name = None;
    draws.push(banner);

    // 2. Full 10v10 battlefield: 10 heroes + 10 pets (20 animated skeletal units)
    let hero_assets = ["hero_jianxiake", "hero_longtaizi", "hero_lingxugong", "hero_xuancaie", "hero_jianxiake"];
    let pet_assets = ["pet_paopao", "pet_linghu", "pet_xiaoshenlong", "pet_dahaigui", "pet_mozhu_bear"];
    for side in 0..2 {
        let sign = if side == 0 { 1.0f32 } else { -1.0 };
        for slot in 0..5 {
            let x = sign * (1.2 + slot as f32 * 0.65);
            let z = sign * (0.8 + slot as f32 * 0.45);
            let mut h = SceneDrawRequest::new(hero_assets[slot], [x, 0.0, z]);
            h.anim_name = Some("idle".into());
            h.time_sec = 0.25;
            draws.push(h);

            let mut p = SceneDrawRequest::new(pet_assets[slot], [x - sign * 0.7, 0.0, z - sign * 0.6]);
            p.anim_name = Some("idle".into());
            p.time_sec = 0.25;
            draws.push(p);
        }
    }

    // 3. Heavy 10v10 VFX load: 100 zero-bone synthetic VFX (foot rings, persistent barriers/auras,
    //    5-target AOE bursts, slashes, lightning beams, ground cracks & hit spark crosses!)
    let vfx_specs = [
        "__vfx_fx__:circle:bagua",
        "__vfx_fx__:circle:lotus",
        "__vfx_fx__:circle:thunder",
        "__vfx_fx__:circle:crack_phys",
        "__vfx_fx__:barrier:dome",
        "__vfx_fx__:barrier:ring",
        "__vfx_fx__:burst:sparks",
        "__vfx_fx__:slash:crescent",
        "__vfx_fx__:beam:lightning_s0",
        "__vfx_fx__:spark:cross",
    ];
    for i in 0..100usize {
        let spec = vfx_specs[i % vfx_specs.len()];
        let fx_x = ((i % 10) as f32 - 4.5) * 0.8;
        let fx_z = ((i / 10) as f32 - 4.5) * 0.6;
        let mut r = SceneDrawRequest::new(spec, [fx_x, 0.25, fx_z]);
        r.anim_name = None;
        r.cast_shadow = false;
        r.vfx_progress = 0.42;
        r.vfx_intensity = 1.35;
        r.dye_tint = [0.35, 0.85, 1.0, 0.88];
        draws.push(r);
    }

    // Compute exact legacy unbatched baseline (pre-TODO 2.4: every draw uploaded 2048B bone palette + individual draw calls)
    let legacy_bone_bytes = draws.len() * 2048;
    let mut legacy_draw_calls = 0usize;
    for req in &draws {
        let (_, compiled) = mesh_cache.get_or_compile(&catalog, &req.asset_id).expect("compile");
        if !compiled.opaque_indices.is_empty() {
            legacy_draw_calls += 1; // opaque
            if !req.asset_id.starts_with("__arena__:") && !req.asset_id.starts_with("__vfx_fx__:") {
                legacy_draw_calls += 1; // outline
            }
        }
        if req.cast_shadow {
            legacy_draw_calls += 1;
        }
        if !compiled.translucent_indices.is_empty() {
            legacy_draw_calls += 1;
        }
        if !compiled.additive_indices.is_empty() {
            legacy_draw_calls += 1;
        }
    }

    let frame = renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 640, 360, &cam, 0.35, [0.05, 0.07, 0.13, 1.0], &draws)
        .expect("render 10v10 instanced VFX stress frame");

    let bone_reduction_pct = (1.0 - (frame.bone_upload_bytes as f64 / legacy_bone_bytes as f64)) * 100.0;
    let draw_reduction_pct = (1.0 - (frame.draw_calls as f64 / legacy_draw_calls as f64)) * 100.0;

    assert!(
        bone_reduction_pct >= 60.0,
        "10v10 GPU bone upload reduction must be >= 60%, got {bone_reduction_pct:.1}% ({}B vs legacy {}B)",
        frame.bone_upload_bytes,
        legacy_bone_bytes
    );
    assert!(
        draw_reduction_pct >= 40.0,
        "10v10 Draw Call reduction must be >= 40%, got {draw_reduction_pct:.1}% ({} vs legacy {})",
        frame.draw_calls,
        legacy_draw_calls
    );
    assert!(
        frame.instanced_vfx_instances >= 100 && frame.instanced_vfx_batches < 35,
        "100+ VFX instances must compact into minimal instanced batches (instances={}, batches={})",
        frame.instanced_vfx_instances,
        frame.instanced_vfx_batches
    );
    assert!(frame.non_bg_pixels > 20_000);
}
