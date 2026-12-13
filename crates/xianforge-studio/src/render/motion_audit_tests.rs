//! Unit & negative-injection tests for XianMotion cross-repo & skeletal health quality gates (TODO 6.3).

use std::path::PathBuf;

use crate::builders::compile_blueprint;
use crate::core::blueprint::load_blueprint;
use crate::core::data::Value;
use crate::core::ir::BonePose;
use crate::render::physics_audit::audit_model_3d_physics;

use super::{
    check_vfx_dead_parameters, check_vfx_geometry_uniqueness, run_xianmotion_cross_repo_gate,
};

fn assets_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("assets")
}

#[test]
fn xianmotion_cross_repo_audit_gate_passes_clean_workspace_and_all_12_pet_families() {
    let adir = assets_dir();
    let rep = run_xianmotion_cross_repo_gate(&adir);
    assert!(rep.ok, "Cross-repo XianMotion gate failed: {:?} ({})", rep.errors, rep.metrics);

    let pet_families = [
        "pet_paopao",
        "pet_linghu",
        "pet_dahaigui",
        "pet_xiaoshenlong",
        "mob_rune_golem",
        "pet_qingluan_finch",
        "pet_chizong_lion",
        "pet_youming_serpent",
        "pet_jianzhong_spirit",
        "pet_zhuying_boy",
        "pet_qinglian_fairy",
        "pet_tongbi_ape",
    ];
    for pid in pet_families {
        let (bp, _) = load_blueprint(pid, &adir).unwrap_or_else(|e| panic!("load {pid}: {e}"));
        let model = compile_blueprint(&bp).unwrap_or_else(|e| panic!("compile {pid}: {e}"));
        let phys = audit_model_3d_physics(&model, "creature");
        assert!(phys.ok_or_errors_empty(), "Physics gate failed for {pid}: {:?}", phys.errors);
    }
}

trait PhysicsOkHelper {
    fn ok_or_errors_empty(&self) -> bool;
}
impl PhysicsOkHelper for crate::render::physics_audit::PhysicsAuditOutcome {
    fn ok_or_errors_empty(&self) -> bool {
        self.checked && self.errors.is_empty()
    }
}

#[test]
fn negative_injection_frozen_bone_helicopter_tail_and_ground_clip_are_rejected() {
    let adir = assets_dir();
    let (bp, _) = load_blueprint("pet_qingluan_finch", &adir).expect("load avian");

    // 1. Deliberately freeze 'head' bone across all clips -> MUST be rejected
    let mut frozen = compile_blueprint(&bp).expect("compile");
    for clip in frozen.animations.values_mut() {
        for fp in &mut clip.frame_poses {
            fp.insert("head".into(), BonePose::default());
        }
    }
    let out_frozen = audit_model_3d_physics(&frozen, "creature");
    assert!(
        out_frozen.errors.iter().any(|e| e.contains("frozen creature bone 'head'")),
        "Frozen bone injection must be caught, got: {:?}",
        out_frozen.errors
    );

    // 2. Deliberately inject 360-degree helicopter spin on 'tail' -> MUST be rejected
    let mut heli = compile_blueprint(&bp).expect("compile");
    if let Some(atk) = heli.animations.get_mut("attack") {
        for (i, fp) in atk.frame_poses.iter_mut().enumerate() {
            fp.insert("tail".into(), BonePose::rot(0.0, i as f32 * 65.0, 0.0));
        }
    }
    let out_heli = audit_model_3d_physics(&heli, "creature");
    assert!(
        out_heli.errors.iter().any(|e| e.contains("helicopter tail spin")),
        "Helicopter tail injection must be caught, got: {:?}",
        out_heli.errors
    );

    // 3. Deliberately push hero underground during idle -> MUST be rejected
    let (hbp, _) = load_blueprint("hero_jianxiake", &adir).expect("load hero");
    let mut clipped = compile_blueprint(&hbp).expect("compile");
    if let Some(idle) = clipped.animations.get_mut("idle") {
        idle.frame_poses[0].insert("root".into(), BonePose::pos(0.0, -0.45, 0.0));
    }
    let out_clip = audit_model_3d_physics(&clipped, "character");
    assert!(
        out_clip.errors.iter().any(|e| e.contains("ground-clip in 'idle'")),
        "Underground clip injection must be caught, got: {:?}",
        out_clip.errors
    );
}

#[test]
fn negative_injection_color_clone_vfx_and_dead_parameter_are_rejected() {
    let adir = assets_dir();
    let (bp_a, _) = load_blueprint("vfx_fire_lotus", &adir).expect("load vfx_fire_lotus");
    let model_a = compile_blueprint(&bp_a).expect("compile A");

    // 1. Clone blueprint with ONLY palette colors altered (fake recolor clone!) -> MUST be rejected
    let mut bp_clone = bp_a.clone();
    bp_clone.insert("id", Value::Str("vfx_fake_blue_lotus".into()));
    let _ = bp_clone.set_path("palette.primary", Value::Str("#38BDF8".into()));
    let _ = bp_clone.set_path("palette.secondary", Value::Str("#818CF8".into()));
    let model_clone = compile_blueprint(&bp_clone).expect("compile clone");

    let clone_errs = check_vfx_geometry_uniqueness(&[
        ("vfx_fire_lotus", &model_a),
        ("vfx_fake_blue_lotus", &model_clone),
    ]);
    assert!(
        clone_errs.iter().any(|e| e.contains("Color-clone geometry reuse detected")),
        "Color-clone VFX must be caught, got: {:?}",
        clone_errs
    );

    // 2. Inject dead/unconsumed YAML parameter -> MUST be rejected
    let mut bp_dead = bp_a.clone();
    let _ = bp_dead.set_path("vfx.unconsumed_ghost_radius", Value::Float(9.5));
    let dead_errs = check_vfx_dead_parameters("vfx_fire_lotus", &bp_dead);
    assert!(
        dead_errs.iter().any(|e| e.contains("Dead/unconsumed parameter 'vfx.unconsumed_ghost_radius'")),
        "Dead parameter injection must be caught, got: {:?}",
        dead_errs
    );
}
