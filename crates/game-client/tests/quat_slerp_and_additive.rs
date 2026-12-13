//! Verification suite for XianMotion TODO 1.4:
//! - Quaternion SLERP shortest-arc interpolation & `Mat4::trs` equivalence
//! - Non-linear VFX position & scale easing curves
//! - Upper-body `AdditivePoseOverlay` bone masking & grounded-leg preservation

use std::collections::BTreeMap;

use game_client::vfx_choreo::{VfxPhaseKind, VfxStageInstance};
use game_client::{
    apply_additive_overlay, evaluate_blended_bone_palette, AdditiveBoneMask, AdditivePoseOverlay,
    AnimBlendRequest, AssetCatalog, UnitAnimStateMachine,
};
use xianforge_core::core::ir::BonePose;
use xianforge_core::core::math3d::Mat4;
use xianforge_core::{slerp_euler_zyx_deg, Quat};

#[test]
fn quat_matches_mat4_trs_and_slerps_shortest_arc_across_180_boundary() {
    for euler in [
        [0.0, 0.0, 0.0],
        [32.0, -48.0, 19.0],
        [-75.0, 120.0, -40.0],
        [15.0, -170.0, 8.0],
        [45.0, 89.0, -60.0],
    ] {
        let q = Quat::from_euler_zyx_deg(euler);
        let qm = q.to_mat4().m;
        let tm = Mat4::trs([0.0; 3], euler, [1.0; 3]).m;
        for r in 0..3 {
            for c in 0..3 {
                assert!(
                    (qm[r][c] - tm[r][c]).abs() < 1e-4,
                    "Quat vs Mat4::trs mismatch at euler={euler:?} [{r}][{c}]: {} vs {}",
                    qm[r][c],
                    tm[r][c]
                );
            }
        }
    }

    // Shortest-arc SLERP from -170° Y to +170° Y MUST cross ±180° (10° turn, +Z -> -Z),
    // NEVER spin 340° through 0° (+Z -> +Z)!
    let mid = slerp_euler_zyx_deg([0.0, -170.0, 0.0], [0.0, 170.0, 0.0], 0.5);
    let fwd = Mat4::trs([0.0; 3], mid, [1.0; 3])
        .transform_point(xianforge_core::core::math3d::Vec3::new(0.0, 0.0, 1.0));
    assert!(
        fwd.z < -0.99 && fwd.x.abs() < 0.05 && fwd.y.abs() < 0.05,
        "shortest-arc SLERP between -170° and +170° must face -Z (180°), got mid={mid:?}, fwd={fwd:?}"
    );
}

#[test]
fn vfx_stage_position_and_scale_follow_non_linear_ease_curves() {
    let mut bolt = VfxStageInstance {
        phase: VfxPhaseKind::Travel,
        asset_id: "__vfx_fx__:beam:thunder".into(),
        start_pos: [0.0, 2.0, 0.0],
        end_pos: [0.0, 0.0, 0.0],
        arc_height: 0.0,
        yaw_deg: 0.0,
        pitch_deg: 0.0,
        roll_deg: 0.0,
        scale_start: 1.0,
        scale_end: 2.0,
        primary_color: [1.0; 3],
        secondary_color: [1.0; 3],
        intensity: 1.2,
        vfx_param: 0.0,
        delay_sec: 0.0,
        elapsed_sec: 0.5,
        duration_sec: 1.0,
        is_synthetic: true,
    };
    // Travel beam uses EaseInQuint: at u=0.5 it is still poised high (y > 1.85) before diving fast!
    let mid_pos = bolt.current_world_pos();
    assert!(
        mid_pos[1] > 1.85,
        "EaseInQuint sky-drop beam should accelerate late (expected y > 1.85 at u=0.5, got {})",
        mid_pos[1]
    );

    // Impact phase uses SnappyPunch scale overshoot around u=0.22
    bolt.phase = VfxPhaseKind::Impact;
    bolt.elapsed_sec = 0.22;
    let punch_scale = bolt.current_scale();
    assert!(
        punch_scale > 2.02,
        "Impact SnappyPunch scale should overshoot scale_end=2.0 mid-curve, got {punch_scale:.3}"
    );
}

#[test]
fn additive_upper_body_overlay_preserves_grounded_legs_and_decays_cleanly() {
    let mut pose = BTreeMap::new();
    pose.insert("pelvis".into(), BonePose::pos(0.0, -0.04, 0.0));
    pose.insert("leg_l".into(), BonePose::rot(-18.0, 0.0, 0.0));
    pose.insert("shin_l".into(), BonePose::rot(30.0, 0.0, 0.0));
    pose.insert("torso".into(), BonePose::rot(5.0, 0.0, 0.0));
    pose.insert("head".into(), BonePose::rot(0.0, 0.0, 0.0));

    let mut overlay = AdditivePoseOverlay::hit_flinch(1.0, 12.0, 0.22);
    // Inject an illicit lower-body delta to prove the UpperBody mask strictly blocks it
    overlay.deltas.insert("pelvis".into(), BonePose::pos(0.0, 9.0, 0.0));
    overlay.deltas.insert("leg_l".into(), BonePose::rot(90.0, 0.0, 0.0));
    assert_eq!(overlay.mask, AdditiveBoneMask::UpperBody);

    apply_additive_overlay(&mut pose, &overlay);
    // Lower body MUST remain 100% untouched (grounded!)
    assert!((pose["pelvis"].pos[1] - (-0.04)).abs() < 1e-5);
    assert!((pose["leg_l"].rot[0] - (-18.0)).abs() < 1e-5);
    assert!((pose["shin_l"].rot[0] - 30.0).abs() < 1e-5);
    // Upper body torso MUST visibly flinch backward
    assert!(pose["torso"].rot[0] < -5.0, "torso should recoil backward, got {:?}", pose["torso"].rot);

    // End-to-end GPU bone palette evaluation with UnitAnimStateMachine::trigger_guard_brace
    let catalog = AssetCatalog::load_embedded().unwrap();
    let hero = catalog.compile_visual("hero_jianxiake").unwrap();
    let bones = hero.bone_order.clone();

    let mut sm = UnitAnimStateMachine::default();
    sm.update("guard", 0.2, 0.016);
    sm.trigger_guard_brace(1.0, 0.24);
    let blend = sm.active_blend("guard").expect("active additive guard brace");
    assert!(blend.additive.is_some());

    let base_pal = evaluate_blended_bone_palette(&hero, &bones, Some("guard"), 0.2, None);
    let add_pal = evaluate_blended_bone_palette(
        &hero,
        &bones,
        Some("guard"),
        0.2,
        Some(&AnimBlendRequest {
            from_anim: blend.from_anim,
            from_time_sec: blend.from_time_sec,
            weight: blend.weight,
            additive: blend.additive,
        }),
    );

    let leg_idx = bones.iter().position(|b| b == "leg_l").unwrap();
    let torso_idx = bones.iter().position(|b| b == "torso").unwrap();
    assert_eq!(
        base_pal.bones[leg_idx], add_pal.bones[leg_idx],
        "UpperBody additive brace must leave leg_l GPU matrix identical"
    );
    assert_ne!(
        base_pal.bones[torso_idx], add_pal.bones[torso_idx],
        "UpperBody additive brace must deflect torso GPU matrix"
    );

    // After duration elapses, additive channel auto-clears cleanly
    sm.update("guard", 0.5, 0.30);
    assert!(sm.active_additive.is_none());
}
