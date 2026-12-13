//! Pure-functional Additive Skeletal Pose Layer (`AdditivePoseOverlay` + `AdditiveBoneMask`).
//!
//! Layers transient combat reactions (upper-body hit flinch, guard brace impact recoil,
//! channeling tremor) on top of any base animation (`idle`, `guard`, `weak_idle`, `cast`)
//! without disturbing lower-body grounded leg/pelvis poses or facial expression bones.

use std::collections::BTreeMap;

use xianforge_core::builders::face::is_face_expression_bone;
use xianforge_core::core::ir::BonePose;
use xianforge_core::{eval_ease, EaseCurve, Quat};

/// Bone subset mask controlling which skeleton joints receive an additive pose overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdditiveBoneMask {
    /// Spine/chest/head/arms/weapon/hair/ribbons (+ creature upper body/wings/ears); keeps legs & pelvis grounded.
    UpperBody,
    /// Only spine/torso/chest/head/body core.
    TorsoAndHead,
    /// All non-expression bones.
    All,
}

impl AdditiveBoneMask {
    /// Pure predicate testing whether `bone_name` belongs to this additive mask.
    pub fn matches_bone(self, bone_name: &str) -> bool {
        if is_face_expression_bone(bone_name) {
            return false;
        }
        match self {
            Self::All => true,
            Self::TorsoAndHead => matches!(
                bone_name,
                "torso" | "spine" | "chest" | "head" | "body"
            ),
            Self::UpperBody => matches!(
                bone_name,
                "torso"
                    | "spine"
                    | "chest"
                    | "head"
                    | "arm_l"
                    | "forearm_l"
                    | "arm_r"
                    | "forearm_r"
                    | "weapon_r"
                    | "weapon_l"
                    | "hair_tail"
                    | "hair_tail_2"
                    | "ribbon_l"
                    | "ribbon_l_2"
                    | "ribbon_r"
                    | "ribbon_r_2"
                    | "body"
                    | "wing_l"
                    | "wing_r"
                    | "ear_l"
                    | "ear_r"
                    | "crown"
            ),
        }
    }
}

/// Weighted additive pose delta applied atop the evaluated base/cross-fade skeletal pose.
#[derive(Debug, Clone, PartialEq)]
pub struct AdditivePoseOverlay {
    pub mask: AdditiveBoneMask,
    pub deltas: BTreeMap<String, BonePose>,
    /// Blend weight in `[0.0, 1.0]`.
    pub weight: f32,
}

impl AdditivePoseOverlay {
    /// Crisp upper-body hit-flinch impulse (snaps back fast, decays smoothly; legs stay planted).
    pub fn hit_flinch(intensity: f32, yaw_bias_deg: f32, norm_progress: f32) -> Self {
        let p = norm_progress.clamp(0.0, 1.0);
        let env = if p < 0.22 {
            eval_ease(EaseCurve::EaseOutExpo, p / 0.22)
        } else {
            1.0 - eval_ease(EaseCurve::EaseOutCubic, (p - 0.22) / 0.78)
        };
        let k = (intensity.clamp(0.0, 1.5) * env).clamp(0.0, 1.25);
        let mut deltas = BTreeMap::new();
        deltas.insert("torso".into(), BonePose::rot(-16.0 * k, yaw_bias_deg * k, 4.0 * k));
        deltas.insert("head".into(), BonePose::rot(-12.0 * k, -yaw_bias_deg * 0.6 * k, -3.0 * k));
        deltas.insert("arm_l".into(), BonePose::rot(-14.0 * k, 6.0 * k, 10.0 * k));
        deltas.insert("arm_r".into(), BonePose::rot(10.0 * k, -6.0 * k, -12.0 * k));
        deltas.insert("hair_tail".into(), BonePose::rot(-14.0 * k, yaw_bias_deg * 0.5 * k, 0.0));
        deltas.insert("body".into(), BonePose::rot(-14.0 * k, yaw_bias_deg * 0.5 * k, 0.0));
        Self {
            mask: AdditiveBoneMask::UpperBody,
            deltas,
            weight: k.clamp(0.0, 1.0),
        }
    }

    /// Compact upper-body brace recoil when absorbing a hit while holding `guard` stance.
    pub fn guard_brace(intensity: f32, norm_progress: f32) -> Self {
        let p = norm_progress.clamp(0.0, 1.0);
        let env = (1.0 - eval_ease(EaseCurve::EaseOutQuad, p)).clamp(0.0, 1.0);
        let k = (intensity.clamp(0.0, 1.5) * env).clamp(0.0, 1.0);
        let mut deltas = BTreeMap::new();
        deltas.insert("torso".into(), BonePose::rot(-9.0 * k, 5.0 * k, 0.0));
        deltas.insert("head".into(), BonePose::rot(-6.0 * k, -3.0 * k, 0.0));
        deltas.insert("arm_r".into(), BonePose::rot(-8.0 * k, 4.0 * k, -6.0 * k));
        deltas.insert("weapon_r".into(), BonePose::rot(-10.0 * k, 0.0, 6.0 * k));
        deltas.insert("body".into(), BonePose::rot(-8.0 * k, 0.0, 0.0));
        Self {
            mask: AdditiveBoneMask::UpperBody,
            deltas,
            weight: k,
        }
    }

    /// Subtle high-frequency channeling tremor layered onto upper body during charge-up/cast.
    pub fn charge_tremor(time_sec: f32, intensity: f32) -> Self {
        let s = (time_sec * 38.0).sin();
        let c = (time_sec * 47.0).cos();
        let k = intensity.clamp(0.0, 1.0);
        let mut deltas = BTreeMap::new();
        deltas.insert("torso".into(), BonePose::rot(1.8 * s * k, 1.4 * c * k, 0.9 * s * k));
        deltas.insert("head".into(), BonePose::rot(-1.2 * s * k, 1.0 * c * k, 0.0));
        deltas.insert("arm_r".into(), BonePose::rot(2.2 * c * k, 0.0, -1.5 * s * k));
        Self {
            mask: AdditiveBoneMask::UpperBody,
            deltas,
            weight: k,
        }
    }
}

/// Time-tracked transient additive impulse stored inside `UnitAnimStateMachine`.
#[derive(Debug, Clone, PartialEq)]
pub struct ActiveAdditiveChannel {
    pub is_guard_brace: bool,
    pub intensity: f32,
    pub yaw_bias_deg: f32,
    pub elapsed_sec: f32,
    pub duration_sec: f32,
}

impl ActiveAdditiveChannel {
    pub fn sample_overlay(&self) -> AdditivePoseOverlay {
        let p = (self.elapsed_sec / self.duration_sec.max(0.01)).clamp(0.0, 1.0);
        if self.is_guard_brace {
            AdditivePoseOverlay::guard_brace(self.intensity, p)
        } else {
            AdditivePoseOverlay::hit_flinch(self.intensity, self.yaw_bias_deg, p)
        }
    }
}

/// Pure function composing an [`AdditivePoseOverlay`] onto `base_pose` using quaternion multiplication
/// for rotations and weighted additive offsets for positions, strictly respecting `overlay.mask`.
pub fn apply_additive_overlay(
    base_pose: &mut BTreeMap<String, BonePose>,
    overlay: &AdditivePoseOverlay,
) {
    let w = overlay.weight.clamp(0.0, 1.0);
    if w <= 1e-4 {
        return;
    }
    for (bone_name, delta) in &overlay.deltas {
        if !overlay.mask.matches_bone(bone_name) {
            continue;
        }
        let cur = base_pose.get(bone_name).copied().unwrap_or_default();
        let scaled_rot = [delta.rot[0] * w, delta.rot[1] * w, delta.rot[2] * w];
        let q_base = Quat::from_euler_zyx_deg(cur.rot);
        let q_delta = Quat::from_euler_zyx_deg(scaled_rot);
        let next_rot = q_base.mul(q_delta).to_euler_zyx_deg();
        let next_pos = [
            cur.pos[0] + delta.pos[0] * w,
            cur.pos[1] + delta.pos[1] * w,
            cur.pos[2] + delta.pos[2] * w,
        ];
        base_pose.insert(
            bone_name.clone(),
            BonePose {
                pos: next_pos,
                rot: next_rot,
                scale: cur.scale,
            },
        );
    }
}
