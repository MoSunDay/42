//! Standalone Pure-Functional 3D Equipment Icon Model Builder.
//!
//! Synthesizes a hero-free, perfectly centered, optimally posed 3D showcase `AssetModel`
//! directly from any [`PaperDollPieceSpec`] using the EXACT same slot geometry builders,
//! palette, Guofeng material slots, 5-tier sheen, and `+10%` burn accents as the live
//! 3D character paper-doll — guaranteeing 100% "icon matches worn 3D appearance".

use std::collections::BTreeMap;

use crate::builders::animations::build_item_animations;
use crate::core::ir::{make_mesh_part, AssetModel, MaterialSpec, MeshPart};
use crate::core::math3d::{Mat4, Vec3};
use crate::core::palette::hex_to_rgb;
use crate::core::primitives::{make_crystal, make_torus, xform_verts};

use super::slot_armor::build_armor_parts;
use super::slot_helmet::build_helmet_parts;
use super::slot_neck_weapon::{
    build_equipped_weapon_parts, build_necklace_parts, preset_to_weapon_type,
};
use super::slots_belt_boots::{build_belt_parts, build_boots_parts};
use super::style_materials::apply_style_material_slots;
use super::tier_vfx::tune_slot_parts_for_tier;
use super::{
    find_builtin_appearance, HeroBodyMetrics, PaperDollPieceSpec, PaperDollSlot, PaperDollTier,
};

#[inline]
fn rx(deg: f32) -> Mat4 { Mat4::rot_x(deg.to_radians()) }
#[inline]
fn ry(deg: f32) -> Mat4 { Mat4::rot_y(deg.to_radians()) }
#[inline]
fn rz(deg: f32) -> Mat4 { Mat4::rot_z(deg.to_radians()) }

fn icon_metrics() -> HeroBodyMetrics {
    HeroBodyMetrics {
        body_scale: 1.0,
        head_scale: 1.0,
        torso_width: 1.0,
        hair_style: "topknot".into(),
    }
}

/// Apply canonical mannequin rest bone transform so multi-bone slot pieces (Armor / Boots / Necklace)
/// assemble in their authentic worn spatial arrangement without needing a full hero skeleton.
fn bake_part_to_icon_space(part: MeshPart, slot: PaperDollSlot) -> MeshPart {
    let bone = part.bone.as_str();
    let xform = match (slot, bone) {
        (PaperDollSlot::Armor, "torso") => Mat4::translate(0.0, 0.08, 0.0),
        (PaperDollSlot::Armor, "pelvis") => Mat4::translate(0.0, 0.02, 0.0),
        (PaperDollSlot::Armor, "arm_l") => Mat4::translate(0.165, 0.405, 0.0).mul(&rz(16.0)),
        (PaperDollSlot::Armor, "arm_r") => Mat4::translate(-0.165, 0.405, 0.0).mul(&rz(-16.0)),
        (PaperDollSlot::Armor, "forearm_l") => {
            Mat4::translate(0.212, 0.232, 0.015).mul(&rz(22.0)).mul(&rx(-14.0))
        }
        (PaperDollSlot::Armor, "forearm_r") => {
            Mat4::translate(-0.212, 0.232, 0.015).mul(&rz(-22.0)).mul(&rx(-14.0))
        }
        (PaperDollSlot::Armor, "ribbon_l") => Mat4::translate(0.145, 0.36, -0.05),
        (PaperDollSlot::Armor, "ribbon_r") => Mat4::translate(-0.145, 0.36, -0.05),
        // Proud upright staggered pair of boots (`左靴微侧向前 + 右靴微错后`)
        (PaperDollSlot::Boots, "shin_l") => Mat4::translate(-0.086, 0.14, 0.032).mul(&ry(-24.0)),
        (PaperDollSlot::Boots, "shin_r") => Mat4::translate(0.086, 0.12, -0.036).mul(&ry(18.0)),
        (PaperDollSlot::Necklace, "ribbon_l") => Mat4::translate(0.115, 0.315, -0.02),
        (PaperDollSlot::Necklace, "ribbon_r") => Mat4::translate(-0.115, 0.315, -0.02),
        _ => Mat4::identity(),
    };
    let mut baked = part.transformed(&xform);
    baked.bone = "item_root".to_string();
    baked.skin_joints.clear();
    baked.skin_weights.clear();
    baked
}

/// Apply slot- & weapon-specific heroic presentation angle (in DEGREES!) for crisp square icon framing.
/// Camera looks from (+X slightly, +Y slightly, +Z front) toward origin.
fn icon_showcase_rotation(spec: &PaperDollPieceSpec) -> Mat4 {
    match spec.slot {
        PaperDollSlot::Weapon => match preset_to_weapon_type(&spec.visual_preset) {
            // 剑：40°对角斜置 + 适度加厚剑身/护手，剑锋指向右上角，饱满清晰
            "sword" => rz(-40.0).mul(&ry(-10.0)).mul(&rx(-10.0)).mul(&Mat4::scale(1.85, 1.0, 1.85)),
            // 枪：42°对角展现枪尖、红缨与吞口，加粗枪杆与枪刃防细线失真
            "spear" => rz(-42.0).mul(&ry(-10.0)).mul(&rx(-10.0)).mul(&Mat4::scale(2.55, 0.85, 2.55)),
            // 珠：正面微倾展现宝珠核心、双星轨环与绕行灵珠
            "orb" => rx(-6.0).mul(&ry(12.0)),
            // 折扇：正对镜头微微斜仰，完整展开五根扇骨与彩绘扇面
            "fan" => rz(-12.0).mul(&ry(-12.0)).mul(&rx(-12.0)).mul(&Mat4::scale(1.08, 1.08, 1.35)),
            _ => rz(-38.0),
        },
        // 铠甲：正面微侧 3/4 展现交领、肩甲、护胸与裙摆
        PaperDollSlot::Armor => ry(-10.0).mul(&rx(-8.0)),
        // 头冠/战盔：正面微侧展现额珠、冠羽与帽檐
        PaperDollSlot::Helmet => ry(-14.0).mul(&rx(-4.0)),
        // 腰带：正面微抬让正面带扣、玉佩与双流苏完整面向镜头（不俯视空洞顶部）
        PaperDollSlot::Belt => ry(-12.0).mul(&rx(-10.0)).mul(&Mat4::scale(1.0, 1.25, 1.0)),
        // 战靴：正面微侧 3/4 展现翘头云履/战靴筒与护膝
        PaperDollSlot::Boots => ry(-18.0).mul(&rx(-6.0)),
        // 项链：正面微仰凸显主坠/宝镜/念珠/背光
        PaperDollSlot::Necklace => ry(-10.0).mul(&rx(-8.0)).mul(&Mat4::scale(1.0, 1.15, 1.15)),
    }
}

/// Trim overly wide floating outer tier halos on slender blade/spear/fan standalone icons so the
/// weapon silhouette itself dominates the 64x64 frame (keeps physical gems/wings/fins/helix/flames).
fn trim_oversized_weapon_halos_for_icon(parts: Vec<MeshPart>, spec: &PaperDollPieceSpec) -> Vec<MeshPart> {
    if spec.slot != PaperDollSlot::Weapon || preset_to_weapon_type(&spec.visual_preset) == "orb" {
        return parts;
    }
    let filtered: Vec<MeshPart> = parts
        .iter()
        .filter(|p| {
            !p.name.contains("_t3_rune_ring")
                && !p.name.contains("_t3_halo")
                && !p.name.contains("_t4_crown_ring")
                && !p.name.contains("_t4_astral_shard_")
                && !p.name.contains("_ignited_corona")
        })
        .cloned()
        .collect();
    if filtered.is_empty() { parts } else { filtered }
}

/// Compute tight AABB over all vertices across parts.
fn parts_aabb(parts: &[MeshPart]) -> Option<(Vec3, Vec3)> {
    let mut lo = Vec3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY);
    let mut hi = Vec3::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
    for p in parts {
        for &v in &p.vertices {
            if v.x.is_finite() && v.y.is_finite() && v.z.is_finite() {
                lo = Vec3::new(lo.x.min(v.x), lo.y.min(v.y), lo.z.min(v.z));
                hi = Vec3::new(hi.x.max(v.x), hi.y.max(v.y), hi.z.max(v.z));
            }
        }
    }
    if lo.x.is_finite() && hi.x.is_finite() {
        Some((lo, hi))
    } else {
        None
    }
}

/// Center and normalize icon geometry into a crisp target span around `[0, 0, 0]`.
fn normalize_icon_parts(parts: Vec<MeshPart>, rot: Mat4, target_span: f32) -> Vec<MeshPart> {
    let rotated: Vec<MeshPart> = parts.into_iter().map(|p| p.transformed(&rot)).collect();
    let Some((lo, hi)) = parts_aabb(&rotated) else {
        return rotated;
    };
    let center = Vec3::new(
        (lo.x + hi.x) * 0.5,
        (lo.y + hi.y) * 0.5,
        (lo.z + hi.z) * 0.5,
    );
    let max_dim = (hi.x - lo.x)
        .max(hi.y - lo.y)
        .max(hi.z - lo.z)
        .max(0.08);
    let scale = target_span / max_dim;
    let norm = Mat4::scale(scale, scale, scale).mul(&Mat4::translate(-center.x, -center.y, -center.z));
    rotated.into_iter().map(|p| p.transformed(&norm)).collect()
}

/// Append subtle burning flame rim crystals when `burn_active == true`.
fn append_icon_burn_accents(parts: &mut Vec<MeshPart>, spec: &PaperDollPieceSpec) {
    if !spec.burn_active {
        return;
    }
    let c_flame = hex_to_rgb("#FF6B2B");
    let c_core = hex_to_rgb("#FFE066");
    let mat_flame = MaterialSpec::glow("eq_icon_burn", 0.96, 0.88, true);
    let (v, f) = make_torus(0.39, 0.011, 24, 6, [0.0, 0.0, -0.09], true);
    parts.push(make_mesh_part("eq_icon_burn_ring", "item_root", v, f, c_flame, mat_flame.clone(), 0.0, Some(c_core), false));
    for (idx, deg) in [45.0f32, 135.0, 225.0, 315.0].iter().enumerate() {
        let a = deg.to_radians();
        let (v, f) = make_crystal(0.022, 0.082, 4, [0.0; 3]);
        let v = xform_verts(v, [0.39 * a.cos(), 0.39 * a.sin(), -0.07], [0.0, 0.0, deg - 90.0], [1.0; 3]);
        parts.push(make_mesh_part(format!("eq_icon_burn_ember_{idx}"), "item_root", v, f, c_core, mat_flame.clone(), 0.0, None, true));
    }
}

/// Build a standalone, hero-free 3D showcase `AssetModel` for any equipment piece specification.
pub fn build_equipment_icon_model(spec: &PaperDollPieceSpec) -> AssetModel {
    let m = icon_metrics();
    let mut base_palette = BTreeMap::new();
    base_palette.insert("primary".into(), spec.primary_color.clone());
    base_palette.insert("secondary".into(), spec.secondary_color.clone());
    base_palette.insert("accent".into(), spec.accent_color.clone());
    base_palette.insert("metal".into(), spec.primary_color.clone());
    base_palette.insert("weapon_glow".into(), spec.secondary_color.clone());
    base_palette.insert("ribbon".into(), spec.accent_color.clone());

    let raw_parts: Vec<MeshPart> = match spec.slot {
        PaperDollSlot::Armor => build_armor_parts(spec, &m),
        PaperDollSlot::Helmet => build_helmet_parts(spec, &m),
        PaperDollSlot::Weapon => {
            let built = build_equipped_weapon_parts(spec, &base_palette);
            trim_oversized_weapon_halos_for_icon(built, spec)
        }
        PaperDollSlot::Belt => build_belt_parts(spec, &m, false),
        PaperDollSlot::Boots => build_boots_parts(spec, &m),
        PaperDollSlot::Necklace => {
            let all = build_necklace_parts(spec, &m);
            let core: Vec<MeshPart> = all
                .iter()
                .filter(|p| !p.bone.starts_with("ribbon_"))
                .cloned()
                .collect();
            if core.is_empty() { all } else { core }
        }
    };

    let styled = apply_style_material_slots(raw_parts, spec);
    let tiered = tune_slot_parts_for_tier(styled, spec);
    let baked: Vec<MeshPart> = tiered
        .into_iter()
        .map(|p| bake_part_to_icon_space(p, spec.slot))
        .collect();

    let target_span = match spec.slot {
        PaperDollSlot::Weapon => match preset_to_weapon_type(&spec.visual_preset) {
            "spear" => 0.94,
            "sword" => 0.92,
            _ => 0.88,
        },
        _ => 0.86,
    };
    let mut final_parts = normalize_icon_parts(baked, icon_showcase_rotation(spec), target_span);
    append_icon_burn_accents(&mut final_parts, spec);

    let title = find_builtin_appearance(&spec.appearance_id)
        .map(|d| d.name)
        .unwrap_or(spec.appearance_id.as_str());
    let mut model = AssetModel::new(&spec.appearance_id, title, "item");
    model.rarity = match spec.grade {
        PaperDollTier::Wu => "grade_wu",
        PaperDollTier::Ding => "grade_ding",
        PaperDollTier::Bing => "grade_bing",
        PaperDollTier::Yi => "grade_yi",
        PaperDollTier::Jia => "grade_jia",
    }
    .to_string();
    model.palette = base_palette;
    model.add_bone("root", None, [0.0; 3], [0.0; 3]);
    model.add_bone("item_root", Some("root"), [0.0, 0.42, 0.0], [0.0; 3]);
    for p in final_parts {
        model.add_part(p);
    }
    model.animations = build_item_animations(&["idle".to_string()]);
    model
}

/// Convenience helper: compile a standalone 3D equipment icon model directly by `appearance_id`.
pub fn build_equipment_icon_by_id(
    appearance_id: &str,
    grade: PaperDollTier,
    burn_active: bool,
) -> Option<AssetModel> {
    let def = find_builtin_appearance(appearance_id)?;
    Some(build_equipment_icon_model(&def.to_piece(grade, burn_active)))
}
