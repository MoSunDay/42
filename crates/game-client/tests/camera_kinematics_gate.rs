//! Verification gate for XianMotion TODO 3.2:
//! - `Camera25D.roll_deg` (`±4.0°`) exact sub-pixel (`< 0.5px`) projection & picking consistency
//! - Second-order underdamped spring directional recoil stability under heavy bursts & `< 0.5s` settle
//! - Asymmetric 3-phase elastic zoom punch (`-2%` pullback -> `45ms` 10-16% push -> `320ms` release)
//! - Differentiated `CinematicCameraPreset`s & strict `Reduced` / `Static` Roll + recoil blocking

use game_client::{
    BattleCameraRig, Camera25D, CameraMotionPreset, CinematicCameraPreset, MAX_CAMERA_ROLL_DEG,
};
use xianforge_core::core::math3d::Vec3;

#[test]
fn rolled_and_recoiled_camera_roundtrips_projection_and_picking_under_half_pixel() {
    let base = Camera25D::battle_turn_based();
    for &(w, h) in &[(1280u32, 720u32), (1920, 1080)] {
        for &roll in &[-4.0f32, -3.2, -1.5, 0.0, 2.4, 4.0, 9.5] {
            let mut cam = base;
            cam.roll_deg = roll;
            cam.target = Vec3::new(base.target.x + 0.14, base.target.y - 0.06, base.target.z + 0.11);
            cam.half_height = base.half_height * 0.86;

            // Verify view_and_proj clamps extreme roll strictly within ±MAX_CAMERA_ROLL_DEG (4.0°)
            if roll.abs() > MAX_CAMERA_ROLL_DEG {
                let mut clamped = cam;
                clamped.roll_deg = roll.signum() * MAX_CAMERA_ROLL_DEG;
                let (v1, _) = cam.view_and_proj(w, h);
                let (v2, _) = clamped.view_and_proj(w, h);
                for r in 0..4 {
                    for c in 0..4 {
                        assert!((v1.m[r][c] - v2.m[r][c]).abs() < 1e-5);
                    }
                }
            }

            // Roundtrip 25 battlefield coordinates: world -> screen UV -> raycast_ground_y0 -> screen UV
            for ix in -2..=2 {
                for iz in -2..=2 {
                    let world_pt = Vec3::new(ix as f32 * 1.4, 0.0, iz as f32 * 1.1);
                    let uv = cam
                        .project_to_norm(world_pt, w, h)
                        .expect("valid norm projection");
                    let picked = cam.raycast_ground_y0(uv[0], uv[1], w, h);
                    let world_err = (picked - world_pt).len();
                    assert!(
                        world_err < 1e-3,
                        "World raycast error under roll={roll}° must be < 1e-3u, got {world_err:.6}"
                    );
                    let uv2 = cam.project_to_norm(picked, w, h).expect("re-project");
                    let px_err = (((uv2[0] - uv[0]) * w as f32).powi(2)
                        + ((uv2[1] - uv[1]) * h as f32).powi(2))
                    .sqrt();
                    assert!(
                        px_err < 0.5,
                        "2D HUD projection vs picking error must be < 0.5px under roll={roll}° (got {px_err:.5}px)"
                    );
                }
            }
        }
    }
}

#[test]
fn spring_directional_recoil_distinguishes_axes_stays_stable_and_settles_under_half_second() {
    // 1. Horizontal sword slash vs vertical sky-thunder drop recoil axes
    let mut rig_slash = BattleCameraRig::new();
    rig_slash.trigger_directional_kick([1.0, 0.0, 0.0], 2.5);
    rig_slash.tick(0.032);
    let off_slash = rig_slash.current_recoil_offset();
    assert!(
        off_slash[0] > 0.04 && off_slash[0].abs() > off_slash[1].abs() * 5.0,
        "Horizontal slash must kick along +X, got {off_slash:?}"
    );

    let mut rig_thunder = BattleCameraRig::new();
    rig_thunder.trigger_directional_kick([0.0, -1.0, 0.0], 2.5);
    rig_thunder.tick(0.032);
    let off_thunder = rig_thunder.current_recoil_offset();
    assert!(
        off_thunder[1] < -0.04 && off_thunder[1].abs() > off_thunder[0].abs() * 5.0,
        "Sky thunder drop must kick downward along -Y, got {off_thunder:?}"
    );

    // 2. Heavy concurrent multi-hit burst stability & < 0.5s precise rest recovery
    let mut rig = BattleCameraRig::new();
    for i in 0..25 {
        let sign = if i % 2 == 0 { 1.0 } else { -1.0 };
        rig.trigger_directional_kick([sign, -0.4, sign * 0.6], 3.2);
        rig.trigger_roll_tilt(sign * 3.8, 0.08);
        rig.tick(0.008);
        let disp = rig.recoil_spring.displacement_len();
        assert!(disp.is_finite() && disp <= 0.52, "Spring must remain bounded, got {disp}");
        assert!(
            rig.current_roll_deg().is_finite() && rig.current_roll_deg().abs() <= MAX_CAMERA_ROLL_DEG + 1e-4,
            "Roll must stay within ±{MAX_CAMERA_ROLL_DEG}°, got {}",
            rig.current_roll_deg()
        );
    }

    // Advance 0.48s (< 0.50s) with no further kicks -> both recoil & roll must return to rest
    for _ in 0..48 {
        rig.tick(0.010);
    }
    assert!(
        rig.recoil_spring.displacement_len() < 0.005,
        "Directional recoil spring must settle within < 0.5s, rem={}",
        rig.recoil_spring.displacement_len()
    );
    assert!(
        rig.current_roll_deg().abs() < 0.06,
        "Dutch-tilt roll spring must settle within < 0.5s, rem={}°",
        rig.current_roll_deg()
    );
}

#[test]
fn asymmetric_zoom_cinematic_presets_and_reduced_static_accessibility_gates() {
    let base = Camera25D::battle_turn_based();

    // 1. 3-phase asymmetric zoom breath: -2% pullback -> 45ms punch-in (10..16%) -> 320ms smooth release
    let mut rig = BattleCameraRig::new();
    rig.trigger_asymmetric_zoom_punch(0.060, 0.14, [1.2, 0.5, 0.8], 0.36);

    rig.tick(0.035);
    let cam_pullback = rig.apply_to_camera(base);
    assert!(
        cam_pullback.half_height > base.half_height * 1.005,
        "Anticipation phase must subtly pull camera back (-2% breath), got {} vs {}",
        cam_pullback.half_height,
        base.half_height
    );

    rig.tick(0.070); // t = 0.105s -> right at peak 45ms punch-in
    let cam_punch = rig.apply_to_camera(base);
    assert!(
        cam_punch.half_height < base.half_height * 0.89,
        "Punch-in peak must zoom tight by ~14%, got {} vs {}",
        cam_punch.half_height,
        base.half_height
    );
    assert!(cam_punch.vignette_strength > 0.25);

    rig.tick(0.42);
    let cam_rest = rig.apply_to_camera(base);
    assert!((cam_rest.half_height - base.half_height).abs() < 1e-4);
    assert_eq!(cam_rest.vignette_strength, 0.0);

    // 2. Differentiated cinematic presets escalate punch depth & roll cleanly
    let mut peak_zooms = Vec::new();
    for preset in [
        CinematicCameraPreset::ComboFinisher,
        CinematicCameraPreset::CritImpact,
        CinematicCameraPreset::MajorArtifact,
        CinematicCameraPreset::KillFinisher,
    ] {
        let mut r = BattleCameraRig::new();
        r.trigger_cinematic_preset(preset, [1.0, 0.4, 0.5], [1.0, -0.2, 0.5]);
        let wait = if preset == CinematicCameraPreset::MajorArtifact { 0.100 } else { 0.045 };
        r.tick(wait);
        let c = r.apply_to_camera(base);
        assert!(c.roll_deg.abs() > 1.0 && c.roll_deg.abs() <= MAX_CAMERA_ROLL_DEG);
        peak_zooms.push(base.half_height - c.half_height);
    }
    assert!(
        peak_zooms[0] < peak_zooms[3],
        "KillFinisher close-up must zoom deeper than ComboFinisher ({peak_zooms:?})"
    );

    // 3. Reduced & Static strictly ban Roll and aggressive directional recoil
    for preset in [CameraMotionPreset::Reduced, CameraMotionPreset::Static] {
        let mut r = BattleCameraRig::new();
        r.preset = preset;
        r.trigger_cinematic_preset(CinematicCameraPreset::KillFinisher, [1.0, 0.5, 0.5], [1.0, 0.0, 0.0]);
        r.tick(0.040);
        let c = r.apply_to_camera(base);
        assert_eq!(c.roll_deg, 0.0, "{preset:?} must strictly disable camera Roll");
        assert_eq!(
            r.current_recoil_offset(),
            [0.0, 0.0, 0.0],
            "{preset:?} must strictly disable directional recoil kick"
        );
        if preset == CameraMotionPreset::Static {
            assert_eq!(c.half_height, base.half_height);
            assert_eq!(c.vignette_strength, 0.0);
        }
    }
}
