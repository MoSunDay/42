//! Modular 6-Slot 3D Paper-Doll Assembly Pipeline for 《仙盟斩道》 XianEquip.
//!
//! Pure-functional composition:
//! - Compiles any hero's default plain white under-robe (`素白中衣`) base body (`23` bones, `16` clips).
//! - Applies slot-aware anti-clipping underlayer culling so inner garment hems/collars/slippers
//!   never poke through equipped outer armor, boots, belts, or helmets.
//! - Attaches modular bone-bound 3D geometry for `Armor`, `Helmet`, `Weapon`, `Belt`, `Boots`, `Necklace`
//!   proportionally scaled to each hero's `HeroBodyMetrics` (`scale`, `head_scale`, `torso_width`).
//! - Removing any slot automatically restores the underlying plain white under-robe!

pub mod catalog;
pub mod icon_model;
pub mod slot_armor;
pub mod slot_armor_accents;
pub mod slot_extras;
mod helmet_fit;
pub mod slot_helmet;
pub mod slot_neck_weapon;
pub mod slots_belt_boots;
pub mod style_materials;
pub mod tier_vfx;

pub use catalog::{
    builtin_appearances, builtin_style_set, builtin_style_sets, find_builtin_appearance,
    resolve_builtin_appearance, BuiltinAppearanceDef, BuiltinStyleSetMeta, PaperDollWeaponType,
};
pub use icon_model::{build_equipment_icon_by_id, build_equipment_icon_model};
pub use tier_vfx::{tier_visual_profile, TierVisualProfile};

use std::collections::BTreeMap;

use crate::builders::animations::build_humanoid_animations;
use crate::builders::actors::humanoid::build_humanoid;
use crate::builders::apply_model_edits;
use crate::builders::poses::humanoid_stance_for_weapon;
use crate::core::data::Value;
use crate::core::ir::{AssetModel, MeshPart};
use crate::core::math3d::Mat4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PaperDollSlot {
    Armor = 0,
    Boots = 1,
    Belt = 2,
    Helmet = 3,
    Necklace = 4,
    Weapon = 5,
}

impl PaperDollSlot {
    pub fn from_str_flex(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "armor" | "body" | "robe" => Some(Self::Armor),
            "boots" | "shoes" | "feet" => Some(Self::Boots),
            "belt" | "waist" => Some(Self::Belt),
            "helmet" | "head" | "crown" => Some(Self::Helmet),
            "necklace" | "neck" | "shawl" => Some(Self::Necklace),
            "weapon" | "hand" => Some(Self::Weapon),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Armor => "armor",
            Self::Boots => "boots",
            Self::Belt => "belt",
            Self::Helmet => "helmet",
            Self::Necklace => "necklace",
            Self::Weapon => "weapon",
        }
    }

    pub const fn primary_bone(self) -> &'static str {
        match self {
            Self::Armor => "torso",
            Self::Boots => "shin_l",
            Self::Belt => "pelvis",
            Self::Helmet => "head",
            Self::Necklace => "torso",
            Self::Weapon => "weapon_r",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum PaperDollTier {
    #[default]
    Wu = 1,
    Ding = 2,
    Bing = 3,
    Yi = 4,
    Jia = 5,
}

impl PaperDollTier {
    pub fn from_str_flex(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "jia" | "s" | "甲" | "甲品" => Self::Jia,
            "yi" | "a" | "乙" | "乙品" => Self::Yi,
            "bing" | "b" | "丙" | "丙品" => Self::Bing,
            "ding" | "c" | "丁" | "丁品" => Self::Ding,
            _ => Self::Wu,
        }
    }

    pub const fn tier_index(self) -> u8 {
        self as u8
    }

    pub const fn code(self) -> &'static str {
        match self {
            Self::Wu => "Wu",
            Self::Ding => "Ding",
            Self::Bing => "Bing",
            Self::Yi => "Yi",
            Self::Jia => "Jia",
        }
    }
}

/// Pure immutable descriptor for one equipped 3D paper-doll piece.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PaperDollPieceSpec {
    pub slot: PaperDollSlot,
    pub appearance_id: String,
    pub visual_preset: String,
    pub primary_color: String,
    pub secondary_color: String,
    pub accent_color: String,
    pub grade: PaperDollTier,
    pub burn_active: bool,
}

/// Anatomical proportions extracted from a hero blueprint so attached gear fits all 4 heroes.
#[derive(Debug, Clone)]
pub struct HeroBodyMetrics {
    pub body_scale: f32,
    pub head_scale: f32,
    pub torso_width: f32,
    pub hair_style: String,
}

impl HeroBodyMetrics {
    pub fn from_blueprint(bp: &Value) -> Self {
        let props = bp.get("proportions").cloned().unwrap_or_else(Value::empty_map);
        let appearance = bp.get("appearance").cloned().unwrap_or_else(Value::empty_map);
        Self {
            body_scale: props.get_f32("scale", 1.0),
            head_scale: props.get_f32("head_scale", 1.0)
                * crate::builders::actors::cloth_ribbons::XIANXIA_HEAD_SCALE_RATIO,
            torso_width: props.get_f32("torso_width", 1.0).clamp(0.86, 1.08),
            hair_style: appearance.get_str("hair_style", "high_ponytail").to_lowercase(),
        }
    }
}

/// Compute canonical deterministic cache key for a hero + equipped loadout (for LRU GPU caching).
pub fn paperdoll_cache_key(hero_id: &str, loadout: &[PaperDollPieceSpec]) -> String {
    if loadout.is_empty() {
        return hero_id.to_string();
    }
    let mut by_slot: BTreeMap<PaperDollSlot, &PaperDollPieceSpec> = BTreeMap::new();
    for piece in loadout {
        by_slot.insert(piece.slot, piece);
    }
    let mut key = String::from(hero_id);
    for (slot, p) in by_slot {
        key.push('|');
        key.push_str(slot.as_str());
        key.push('=');
        key.push_str(&p.appearance_id);
        key.push(':');
        key.push_str(p.grade.code());
        if p.burn_active {
            key.push_str(":B");
        }
    }
    key
}

/// Pure-functional 6-slot 3D paper-doll assembler:
/// takes any plain-robe hero blueprint + 0..=6 equipped pieces and produces a fully rigged,
/// anti-clipping culled, bone-bound `AssetModel` ready for `wgpu` or software rasterization.
pub fn compose_character_with_equipment(
    base_bp: &Value,
    loadout: &[PaperDollPieceSpec],
) -> Result<AssetModel, String> {
    let mut model = build_humanoid(base_bp);
    if loadout.is_empty() {
        apply_model_edits(&mut model, base_bp);
        return Ok(model);
    }

    let metrics = HeroBodyMetrics::from_blueprint(base_bp);
    let mut by_slot: BTreeMap<PaperDollSlot, &PaperDollPieceSpec> = BTreeMap::new();
    for piece in loadout {
        by_slot.insert(piece.slot, piece);
    }

    // 1. Anti-clipping underlayer culling strictly scoped to equipped slots!
    cull_underlayer_parts(&mut model, &by_slot, &metrics);

    // 2. Build modular slot geometry, tune surface luster by grade, and overlay tier + burn VFX
    let mut attached: Vec<MeshPart> = Vec::new();
    let has_armor = by_slot.contains_key(&PaperDollSlot::Armor);

    let push_slot = |dst: &mut Vec<MeshPart>, raw: Vec<MeshPart>, spec: &PaperDollPieceSpec| {
        dst.extend(tier_vfx::tune_slot_parts_for_tier(raw, spec));
        dst.extend(style_materials::build_tier_silhouette_accents(spec, &metrics));
        dst.extend(tier_vfx::build_tier_aura_parts(spec, &metrics));
        dst.extend(tier_vfx::build_burn_vfx_parts(spec, &metrics));
    };

    if let Some(armor) = by_slot.get(&PaperDollSlot::Armor) {
        push_slot(&mut attached, slot_armor::build_armor_parts(armor, &metrics), armor);
    }
    if let Some(boots) = by_slot.get(&PaperDollSlot::Boots) {
        push_slot(&mut attached, slots_belt_boots::build_boots_parts(boots, &metrics), boots);
    }
    if let Some(belt) = by_slot.get(&PaperDollSlot::Belt) {
        push_slot(&mut attached, slots_belt_boots::build_belt_parts(belt, &metrics, has_armor), belt);
    }
    if let Some(helmet) = by_slot.get(&PaperDollSlot::Helmet) {
        push_slot(&mut attached, slot_helmet::build_helmet_parts(helmet, &metrics), helmet);
    }
    if let Some(neck) = by_slot.get(&PaperDollSlot::Necklace) {
        push_slot(&mut attached, slot_neck_weapon::build_necklace_parts(neck, &metrics), neck);
    }
    if let Some(weapon) = by_slot.get(&PaperDollSlot::Weapon) {
        push_slot(
            &mut attached,
            slot_neck_weapon::build_equipped_weapon_parts(weapon, &model.palette),
            weapon,
        );
    }

    // Apply identical body_scale transform as humanoid.rs so every attached bone-local mesh aligns 100%!
    if (metrics.body_scale - 1.0).abs() > 1e-4 {
        let smat = Mat4::scale(metrics.body_scale, metrics.body_scale, metrics.body_scale);
        attached = attached.into_iter().map(|p| p.transformed(&smat)).collect();
    }

    for part in attached {
        debug_assert!(
            model.bones.contains_key(&part.bone),
            "paperdoll part '{}' targets unknown bone '{}'",
            part.name,
            part.bone
        );
        model.add_part(part);
    }

    // 3. Synchronize weapon grip stance & animation clips when Weapon or long-skirt Armor is equipped
    if let Some(weapon) = by_slot.get(&PaperDollSlot::Weapon) {
        let wtype = slot_neck_weapon::preset_to_weapon_type(&weapon.visual_preset);
        let stance = humanoid_stance_for_weapon(wtype);
        for (bname, rot) in [
            ("pelvis", stance.pelvis_rot),
            ("torso", stance.torso_rot),
            ("leg_l", stance.leg_l_rot),
            ("shin_l", stance.shin_l_rot),
            ("leg_r", stance.leg_r_rot),
            ("shin_r", stance.shin_r_rot),
            ("arm_l", stance.arm_l_rot),
            ("forearm_l", stance.forearm_l_rot),
            ("arm_r", stance.arm_r_rot),
            ("forearm_r", stance.forearm_r_rot),
        ] {
            if let Some(b) = model.bones.get_mut(bname) {
                b.rest_rot = rot;
            }
        }
        if let Some(wb) = model.bones.get_mut("weapon_r") {
            wb.pivot = [
                stance.weapon_pivot[0] * metrics.body_scale,
                stance.weapon_pivot[1] * metrics.body_scale,
                stance.weapon_pivot[2] * metrics.body_scale,
            ];
            wb.rest_rot = stance.weapon_rot;
        }
        let has_long_skirt = by_slot.get(&PaperDollSlot::Armor).is_some_and(|a| {
            matches!(
                a.visual_preset.as_str(),
                "robe_flowing" | "vestment_wide_sleeve" | "gown_celestial" | "robe_lotus"
            )
        });
        let anim_names: Vec<String> = model.animations.keys().cloned().collect();
        let enable_expr = model.bones.contains_key("face_ko");
        model.animations = build_humanoid_animations(&anim_names, wtype, has_long_skirt, enable_expr);
    }

    crate::builders::actors::cloth_ribbons::assign_humanoid_smooth_skin_weights(&mut model);
    apply_model_edits(&mut model, base_bp);
    Ok(model)
}

/// Remove only the plain under-robe polygons that would otherwise clip through equipped outer layers.
fn cull_underlayer_parts(
    model: &mut AssetModel,
    by_slot: &BTreeMap<PaperDollSlot, &PaperDollPieceSpec>,
    metrics: &HeroBodyMetrics,
) {
    let armor_spec = by_slot.get(&PaperDollSlot::Armor).copied();
    let has_armor = armor_spec.is_some();
    let has_boots = by_slot.contains_key(&PaperDollSlot::Boots);
    let has_belt = by_slot.contains_key(&PaperDollSlot::Belt);
    let helmet_spec = by_slot.get(&PaperDollSlot::Helmet).copied();

    let armor_covers_forearms = armor_spec.is_some_and(|a| {
        matches!(
            a.visual_preset.as_str(),
            "robe_flowing" | "vestment_wide_sleeve" | "gown_celestial" | "robe_lotus" | "armor_heavy" | "warrior_flame" | "tunic_martial"
        )
    });

    model.parts.retain(|p| {
        let n = p.name.as_str();
        if has_armor {
            if matches!(
                n,
                "plain_underrobe_torso"
                    | "plain_under_hem"
                    | "plain_collar_l"
                    | "plain_collar_r"
                    | "plain_shoulder_l"
                    | "plain_shoulder_r"
                    | "plain_inner_tie"
                    | "plain_tie_tail_l"
                    | "plain_tie_tail_r"
                    | "arm_l_plain_sleeve_upper"
                    | "arm_r_plain_sleeve_upper"
                    | "arm_l_plain_elbow"
                    | "arm_r_plain_elbow"
            ) {
                return false;
            }
            if armor_covers_forearms
                && matches!(
                    n,
                    "arm_l_plain_sleeve_fore"
                        | "arm_r_plain_sleeve_fore"
                        | "arm_l_plain_cuff"
                        | "arm_r_plain_cuff"
                )
            {
                return false;
            }
        }
        if has_belt && matches!(n, "plain_inner_tie" | "plain_tie_tail_l" | "plain_tie_tail_r") {
            return false;
        }
        if has_boots
            && matches!(
                n,
                "leg_l_plain_knee"
                    | "leg_r_plain_knee"
                    | "leg_l_plain_calf"
                    | "leg_r_plain_calf"
                    | "leg_l_plain_ankle_tie"
                    | "leg_r_plain_ankle_tie"
                    | "leg_l_plain_slipper"
                    | "leg_r_plain_slipper"
                    | "leg_l_plain_sole"
                    | "leg_r_plain_sole"
            )
        {
            return false;
        }
        if helmet_spec.is_some()
            && matches!(n, "hair_orn_gilt_crown" | "hair_orn_crown_jade")
        {
            return false;
        }
        true
    });
    if let Some(helmet) = helmet_spec {
        helmet_fit::fit_hair_for_helmet(model, helmet, metrics);
    }
}
