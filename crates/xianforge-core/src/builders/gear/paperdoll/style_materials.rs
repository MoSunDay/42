//! Pure-functional Guofeng 6-style × 5-tier procedural `material_graph` slot binder
//! and physical craftsmanship tier silhouette accents (`玉扣银边` -> `蜀锦流苏` -> `鎏金雕龙披帛`).

use crate::core::ir::{make_mesh_part, MaterialSpec, MeshPart, ShaderType};
use crate::core::math3d::Vec3;
use crate::core::palette::{adjust_rgb, hex_to_rgb};
use crate::core::primitives::{make_crystal, make_ribbon, make_sphere, make_torus, xform_verts};

use super::{HeroBodyMetrics, PaperDollPieceSpec, PaperDollSlot, PaperDollTier};

/// Infer Guofeng material family from any of the 52+ equipment sets (via catalog `style_tag` or ID).
pub fn infer_style_tag(appearance_id: &str) -> &'static str {
    let raw = super::find_builtin_appearance(appearance_id)
        .map(|d| d.style_tag)
        .unwrap_or(appearance_id);
    let s = raw.to_ascii_lowercase();
    if s.contains("xuantie") || s.contains("jianzhong") || s.contains("bawang") || s.contains("zhenyue") || s.contains("chiyou") || s.contains("longquan") {
        "xuantie"
    } else if s.contains("chiyan") || s.contains("huoshan") || s.contains("fenghuang") || s.contains("taiyang") || s.contains("shura") || s.contains("chaoxia") || s.contains("qiufeng") {
        "chiyan"
    } else if s.contains("zixiao") || s.contains("leize") || s.contains("ziwei") || s.contains("xinghe") || s.contains("beidou") || s.contains("taixu") || s.contains("youming") || s.contains("zhuxian") {
        "zixiao"
    } else if s.contains("bingxue") || s.contains("taiyin") || s.contains("hanmei") || s.contains("xuanwu") || s.contains("tianhe") || s.contains("baihu") || s.contains("cangqiong") || s.contains("baize") {
        "bingxue"
    } else if s.contains("mozhu") || s.contains("baicao") || s.contains("feicui") || s.contains("songhe") || s.contains("qinglian") || s.contains("lanruo") || s.contains("danqing") || s.contains("qingci") {
        "mozhu"
    } else if s.contains("xuanyuan") || s.contains("qilin") || s.contains("yaochi") || s.contains("hunyuan") || s.contains("qiankun") || s.contains("wudao") {
        "imperial"
    } else {
        "qingyun"
    }
}

/// Resolve the procedural `guofeng_core_materials.yaml` atlas slot (`1..=16`) and UV repeat scale
/// for a paperdoll mesh part based on Guofeng style, shader class, tier grade, and part role.
pub fn resolve_gear_texture_slot(
    style_tag: &str,
    shader: ShaderType,
    grade: PaperDollTier,
    part_name: &str,
) -> (u16, [f32; 2]) {
    let lname = part_name.to_ascii_lowercase();
    let is_gold_trim = lname.contains("gold") || lname.contains("trim") || lname.contains("gilt") || lname.contains("crown");
    let is_low_tier = matches!(grade, PaperDollTier::Wu | PaperDollTier::Ding);

    match shader {
        ShaderType::Vfx => (0, [1.0, 1.0]),
        ShaderType::Metal => {
            if is_gold_trim && !matches!(grade, PaperDollTier::Wu) {
                (5, [2.4, 2.4]) // 拉丝鎏金 (brushed_gilt_gold)
            } else if style_tag == "chiyan" && matches!(grade, PaperDollTier::Yi | PaperDollTier::Jia) {
                (11, [2.2, 2.2]) // 焦黑火山玄武流金
            } else if style_tag == "imperial" {
                (5, [2.0, 2.0])
            } else if style_tag == "xuantie" {
                if is_low_tier { (16, [2.6, 2.6]) } else { (6, [2.2, 2.2]) } // 玄铁/青铜古纹
            } else if is_low_tier {
                (16, [2.4, 2.4]) // 暗金锻铁
            } else {
                (5, [2.2, 2.2]) // 拉丝鎏金
            }
        }
        ShaderType::Jade => match style_tag {
            "bingxue" => (12, [2.0, 2.0]), // 玄冰晶岩
            "zixiao" | "imperial" => (15, [2.2, 2.2]),  // 灵纹发光玉
            _ => {
                if matches!(grade, PaperDollTier::Jia) {
                    (15, [2.2, 2.2]) // 甲品灵纹玉
                } else {
                    (7, [2.0, 2.0]) // 羊脂白玉
                }
            }
        },
        ShaderType::Cloth => {
            if is_low_tier {
                (9, [3.2, 3.2]) // 戊/丁品素雅宣纸麻布
            } else if style_tag == "mozhu" && matches!(grade, PaperDollTier::Bing) {
                (9, [3.0, 3.0])
            } else {
                (8, [2.8, 2.8]) // 丙/乙/甲品蜀锦暗花绸
            }
        }
        _ => (0, [1.0, 1.0]),
    }
}

/// Bind authentic `material_graph` texture slots & UV tiling onto all non-VFX paperdoll parts.
pub fn apply_style_material_slots(parts: Vec<MeshPart>, spec: &PaperDollPieceSpec) -> Vec<MeshPart> {
    let style = infer_style_tag(&spec.appearance_id);
    parts
        .into_iter()
        .map(|mut part| {
            if part.material.texture_slot == 0 && part.material.shader != ShaderType::Vfx {
                let (slot, uv_scale) = resolve_gear_texture_slot(
                    style,
                    part.material.shader,
                    spec.grade,
                    &part.name,
                );
                if slot > 0 {
                    part.material.texture_slot = slot;
                    part.material.uv_scale = uv_scale;
                }
            }
            part
        })
        .collect()
}

/// Build physical Guofeng craftsmanship accents that elevate silhouette complexity by tier:
/// - `Wu / Ding`: clean silhouette (no extra ornaments)
/// - `Bing`: jade chest/waist clasp (`玉扣`) & brushed silver sleeve trims (`银边`)
/// - `Yi`: brocade shoulder tassels (`织锦流苏`) & gilt lapel edging
/// - `Jia`: sculpted gilt dragon-crest pauldrons (`鎏金雕龙肩甲`), SpringBone-rigged celestial
///   silk ribbons (`仙绫披帛`), and luminous spirit-jade weapon edge (`武器寒芒`).
pub fn build_tier_silhouette_accents(spec: &PaperDollPieceSpec, m: &HeroBodyMetrics) -> Vec<MeshPart> {
    let mut parts = Vec::new();
    let tw = m.torso_width;
    let c_pri = hex_to_rgb(&spec.primary_color);
    let c_sec = hex_to_rgb(&spec.secondary_color);
    let c_acc = hex_to_rgb(&spec.accent_color);

    let mat_gold = MaterialSpec::gold("eq_craft_gold").with_texture_slot(5, [2.4, 2.4]);
    let mat_silver = MaterialSpec::metal("eq_craft_silver").with_texture_slot(16, [2.4, 2.4]);
    let mat_jade = MaterialSpec::jade("eq_craft_jade", 0.16).with_texture_slot(7, [2.0, 2.0]);
    let mat_rune_jade = MaterialSpec::jade("eq_craft_rune_jade", 0.28).with_texture_slot(15, [2.2, 2.2]);
    let mat_silk = MaterialSpec::silk("eq_craft_brocade").with_texture_slot(8, [2.6, 2.6]);

    match spec.grade {
        PaperDollTier::Wu | PaperDollTier::Ding => return parts,
        PaperDollTier::Bing => {
            if spec.slot == PaperDollSlot::Armor {
                // Jade chest clasp (青玉领扣) + brushed silver cuff rims
                let (v, f) = make_sphere(0.022, 0.028, 0.014, 10, 12, [0.0, 0.305, 0.118]);
                parts.push(make_mesh_part("eq_craft_bing_jade_clasp", "torso", v, f, c_acc, mat_jade, 0.0, None, false));
                for &(bone, tag) in &[("forearm_l", "l"), ("forearm_r", "r")] {
                    let (v, f) = make_torus(0.044, 0.0055, 16, 6, [0.0, -0.136, 0.0], false);
                    parts.push(make_mesh_part(format!("eq_craft_bing_silver_cuff_{tag}"), bone, v, f, adjust_rgb(c_sec, 1.06), mat_silver.clone(), 0.0, None, false));
                }
            }
        }
        PaperDollTier::Yi => {
            if spec.slot == PaperDollSlot::Armor {
                // Brocade shoulder-knot tassels & sculpted gilt collar guard
                let (v, f) = make_torus(0.072 * tw, 0.0065, 20, 6, [0.0, 0.354, 0.006], false);
                parts.push(make_mesh_part("eq_craft_yi_gilt_collar", "torso", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
                for &(s, bname, tag) in &[(-1.0f32, "ribbon_r", "r"), (1.0f32, "ribbon_l", "l")] {
                    let (v, f) = make_ribbon(
                        &[
                            Vec3::new(s * 0.04, 0.02, -0.02),
                            Vec3::new(s * 0.10, -0.14, -0.06),
                            Vec3::new(s * 0.07, -0.32, -0.04),
                        ],
                        &[0.026, 0.032, 0.012],
                        0.006,
                        5,
                    );
                    parts.push(make_mesh_part(format!("eq_craft_yi_tassel_{tag}"), bname, v, f, c_pri, mat_silk.clone(), 0.0, Some(c_acc), false));
                }
            }
        }
        PaperDollTier::Jia => match spec.slot {
            PaperDollSlot::Armor => {
                // Twin sculpted gilt dragon-crest pauldrons (鎏金雕龙肩甲)
                for &(s, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                    let (v, f) = make_ribbon(
                        &[
                            Vec3::new(s * 0.115 * tw, 0.335, 0.01),
                            Vec3::new(s * 0.185 * tw, 0.355, -0.01),
                            Vec3::new(s * 0.220 * tw, 0.295, -0.02),
                        ],
                        &[0.042, 0.054, 0.026],
                        0.016,
                        5,
                    );
                    parts.push(make_mesh_part(format!("eq_craft_jia_dragon_pauldron_{tag}"), "torso", v, f, c_acc, mat_gold.clone(), 0.0, None, false));

                    let (v, f) = make_crystal(0.016, 0.058, 6, [0.0; 3]);
                    let v = xform_verts(v, [s * 0.185 * tw, 0.375, -0.01], [0.0, 0.0, -s * 28.0], [1.0; 3]);
                    parts.push(make_mesh_part(format!("eq_craft_jia_pauldron_crest_{tag}"), "torso", v, f, c_sec, mat_rune_jade.clone(), 0.0, None, false));
                }

                // SpringBone-driven flowing celestial silk ribbons (甲品仙绫披帛)
                for &(s, bname, tag) in &[(-1.0f32, "ribbon_r", "r"), (1.0f32, "ribbon_l", "l")] {
                    let (v, f) = make_ribbon(
                        &[
                            Vec3::new(s * 0.05, 0.06, -0.01),
                            Vec3::new(s * 0.16, -0.10, -0.07),
                            Vec3::new(s * 0.20, -0.34, -0.09),
                            Vec3::new(s * 0.12, -0.58, -0.04),
                        ],
                        &[0.032, 0.044, 0.036, 0.014],
                        0.006,
                        6,
                    );
                    parts.push(make_mesh_part(format!("eq_craft_jia_pibo_{tag}"), bname, v, f, c_sec, mat_silk.clone(), 0.0, Some(c_acc), false));
                }
            }
            PaperDollSlot::Weapon => {
                // Luminous frost/starlight blade-edge spine (武器寒芒)
                let (v, f) = make_ribbon(
                    &[
                        Vec3::new(0.0, 0.14, 0.012),
                        Vec3::new(0.0, 0.44, 0.014),
                        Vec3::new(0.0, 0.78, 0.008),
                    ],
                    &[0.012, 0.016, 0.004],
                    0.004,
                    5,
                );
                parts.push(make_mesh_part("eq_craft_jia_blade_gleam", "weapon_r", v, f, c_acc, mat_rune_jade, 0.0, Some(c_sec), false));
            }
            PaperDollSlot::Belt => {
                // Sculpted front jade pendant plaque (甲品玉佩吊坠)
                let (v, f) = make_crystal(0.022, 0.068, 6, [0.0, -0.08, 0.125]);
                parts.push(make_mesh_part("eq_craft_jia_belt_jade", "pelvis", v, f, c_acc, mat_rune_jade, 0.0, None, false));
            }
            _ => {}
        },
    }

    parts
}
