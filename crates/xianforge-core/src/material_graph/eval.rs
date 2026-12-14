//! Pure-functional DAG evaluator baking a validated `MaterialGraphBlueprint` into 4 RGBA8 maps.

use std::collections::HashMap;

use crate::core::data::Value;
use crate::core::palette::hex_to_rgb;

use super::noise::{
    tileable_domain_warp, tileable_fbm, tileable_ink_wash, tileable_perlin, tileable_value_noise,
    tileable_worley, WorleyMode,
};
use super::ops::{
    constant_color, constant_scalar, field_to_rgba8, op_blend, op_cavity_ao, op_color_ramp,
    op_edge_mask, op_invert, op_levels, op_pack_orm, op_sobel_normal, FieldBuf,
};
use super::patterns::{
    pattern_brocade_silk, pattern_bronze_patina, pattern_cloud_fret, pattern_flagstone,
    pattern_rock_fissure, pattern_roof_tiles, pattern_wood_grain, pattern_xuan_paper,
};
use super::{
    material_content_hash, validate_material_graph, BakedMaterialMaps, MaterialGraphBlueprint,
    MaterialNodeSpec,
};

/// Evaluate a resolved `MaterialGraphBlueprint` into 4 deterministic RGBA8 texture channels.
pub fn bake_material_graph(
    bp: &MaterialGraphBlueprint,
    size: u32,
) -> Result<BakedMaterialMaps, String> {
    let s = size.clamp(16, 1024);
    let order = validate_material_graph(bp)?;
    let mut results: HashMap<String, FieldBuf> = HashMap::with_capacity(bp.nodes.len());

    for idx in order {
        let node = &bp.nodes[idx];
        let buf = eval_node(node, &results, s, &bp.id)?;
        results.insert(node.id.clone(), buf);
    }

    let pix = (s * s) as usize;
    let albedo_rgba = bp
        .outputs
        .albedo
        .as_ref()
        .and_then(|k| results.get(k))
        .map(field_to_rgba8)
        .unwrap_or_else(|| vec![255; pix * 4]);
    let normal_rgba = bp
        .outputs
        .normal
        .as_ref()
        .and_then(|k| results.get(k))
        .map(field_to_rgba8)
        .unwrap_or_else(|| {
            let mut v = Vec::with_capacity(pix * 4);
            for _ in 0..pix {
                v.extend_from_slice(&[128, 128, 255, 255]);
            }
            v
        });
    let orm_rgba = bp
        .outputs
        .orm
        .as_ref()
        .and_then(|k| results.get(k))
        .map(field_to_rgba8)
        .unwrap_or_else(|| {
            let mut v = Vec::with_capacity(pix * 4);
            for _ in 0..pix {
                v.extend_from_slice(&[255, 200, 0, 0]);
            }
            v
        });
    let emissive_rgba = bp
        .outputs
        .emissive
        .as_ref()
        .and_then(|k| results.get(k))
        .map(field_to_rgba8)
        .unwrap_or_else(|| vec![0; pix * 4]);

    Ok(BakedMaterialMaps {
        id: bp.id.clone(),
        slot: bp.slot,
        width: s,
        height: s,
        content_hash: material_content_hash(bp, s),
        albedo_rgba,
        normal_rgba,
        orm_rgba,
        emissive_rgba,
    })
}

fn eval_scalar_uv(s: u32, f: impl Fn(f32, f32) -> f32) -> FieldBuf {
    let fs = s as f32;
    let mut data = Vec::with_capacity((s * s) as usize);
    for y in 0..s {
        let v = y as f32 / fs;
        for x in 0..s {
            data.push(f(x as f32 / fs, v).clamp(0.0, 1.0));
        }
    }
    FieldBuf::Scalar { width: s, height: s, data }
}

fn req_in<'a>(
    node: &MaterialNodeSpec,
    port: &str,
    map: &'a HashMap<String, FieldBuf>,
    mat_id: &str,
) -> Result<&'a FieldBuf, String> {
    let key = node
        .inputs
        .get(port)
        .ok_or_else(|| format!("Material '{mat_id}' node '{}': missing input '{port}'", node.id))?;
    map.get(key)
        .ok_or_else(|| format!("Material '{mat_id}' node '{}': missing evaluated node '{key}'", node.id))
}

fn eval_node(
    node: &MaterialNodeSpec,
    map: &HashMap<String, FieldBuf>,
    s: u32,
    mat_id: &str,
) -> Result<FieldBuf, String> {
    let p = &node.params;
    let px = p.get_f32("period_x", 4.0).max(1.0) as u32;
    let py = p.get_f32("period_y", px as f32).max(1.0) as u32;
    let seed = p.get_f32("seed", 1.0).max(0.0) as u32;
    let op = node.op.trim().to_ascii_lowercase();

    Ok(match op.as_str() {
        "constant" => constant_scalar(s, s, p.get_f32("value", 0.5)),
        "constant_color" => {
            constant_color(s, s, &p.get_str("color", "#FFFFFF"), p.get_f32("alpha", 1.0))
        }
        "value_noise" => eval_scalar_uv(s, |u, v| tileable_value_noise(u, v, px, py, seed)),
        "perlin" => eval_scalar_uv(s, |u, v| tileable_perlin(u, v, px, py, seed)),
        "worley" => {
            let mode = WorleyMode::from_str_id(&p.get_str("mode", "f1"));
            let jit = p.get_f32("jitter", 0.85);
            eval_scalar_uv(s, |u, v| tileable_worley(u, v, px, py, seed, jit, mode))
        }
        "fbm" | "ridged_fbm" => {
            let oct = p.get_f32("octaves", 4.0).clamp(1.0, 6.0) as u32;
            let pers = p.get_f32("persistence", 0.52);
            let ridged = op == "ridged_fbm" || p.get_bool("ridged", false);
            eval_scalar_uv(s, |u, v| tileable_fbm(u, v, px, py, oct, pers, seed, ridged))
        }
        "domain_warp" => {
            let oct = p.get_f32("octaves", 3.0).clamp(1.0, 5.0) as u32;
            let st = p.get_f32("strength", 0.22);
            eval_scalar_uv(s, |u, v| tileable_domain_warp(u, v, px, py, oct, st, seed))
        }
        "ink_wash" => {
            let bleed = p.get_f32("bleed", 0.55);
            eval_scalar_uv(s, |u, v| tileable_ink_wash(u, v, px, py, bleed, seed))
        }
        "roof_tiles" => FieldBuf::Scalar {
            width: s,
            height: s,
            data: pattern_roof_tiles(s, s, p.get_f32("cols", 6.0) as u32, p.get_f32("rows", 6.0) as u32, seed),
        },
        "flagstone" => FieldBuf::Scalar {
            width: s,
            height: s,
            data: pattern_flagstone(s, s, p.get_f32("cols", 4.0) as u32, p.get_f32("rows", 4.0) as u32, p.get_f32("mortar", 0.05), seed),
        },
        "cloud_fret" => FieldBuf::Scalar {
            width: s,
            height: s,
            data: pattern_cloud_fret(s, s, p.get_f32("repeat_x", 4.0) as u32, p.get_f32("repeat_y", 4.0) as u32, p.get_f32("line_w", 0.08)),
        },
        "brocade_silk" => FieldBuf::Scalar {
            width: s,
            height: s,
            data: pattern_brocade_silk(s, s, p.get_f32("repeat", 4.0) as u32, p.get_f32("weave_freq", 24.0) as u32, seed),
        },
        "xuan_paper" => FieldBuf::Scalar {
            width: s,
            height: s,
            data: pattern_xuan_paper(s, s, p.get_f32("density", 6.0) as u32, seed),
        },
        "wood_grain" => FieldBuf::Scalar {
            width: s,
            height: s,
            data: pattern_wood_grain(s, s, p.get_f32("planks", 4.0) as u32, p.get_f32("rings", 8.0), seed),
        },
        "rock_fissure" => FieldBuf::Scalar {
            width: s,
            height: s,
            data: pattern_rock_fissure(s, s, p.get_f32("scale_x", 5.0) as u32, p.get_f32("scale_y", 5.0) as u32, p.get_f32("crack_w", 0.08), seed),
        },
        "bronze_patina" => FieldBuf::Scalar {
            width: s,
            height: s,
            data: pattern_bronze_patina(s, s, p.get_f32("brush_freq", 18.0) as u32, p.get_f32("patina_scale", 4.0) as u32, seed),
        },
        "invert" => op_invert(req_in(node, "src", map, mat_id)?),
        "levels" => op_levels(
            req_in(node, "src", map, mat_id)?,
            p.get_f32("in_min", 0.0),
            p.get_f32("in_max", 1.0),
            p.get_f32("gamma", 1.0),
            p.get_f32("out_min", 0.0),
            p.get_f32("out_max", 1.0),
        ),
        "blend" => {
            let a = req_in(node, "a", map, mat_id)?;
            let b = req_in(node, "b", map, mat_id)?;
            let mask = node.inputs.get("mask").and_then(|k| map.get(k));
            op_blend(a, b, &p.get_str("mode", "mix"), p.get_f32("factor", 0.5), mask)
        }
        "color_ramp" => {
            let src = req_in(node, "src", map, mat_id)?;
            let mut stops = Vec::new();
            if let Some(seq) = p.get("stops").and_then(Value::as_seq) {
                for st in seq {
                    if let Some(pair) = st.as_seq() {
                        if pair.len() >= 2 {
                            let pos = pair[0].as_f64().unwrap_or(0.0) as f32;
                            let rgb = hex_to_rgb(pair[1].as_str().unwrap_or("#FFFFFF"));
                            let a = pair.get(2).and_then(Value::as_f64).unwrap_or(1.0) as f32;
                            stops.push((pos, [rgb.x, rgb.y, rgb.z, a]));
                        }
                    }
                }
            }
            op_color_ramp(src, &stops)
        }
        "sobel_normal" => op_sobel_normal(req_in(node, "src", map, mat_id)?, p.get_f32("strength", 2.0)),
        "cavity_ao" => op_cavity_ao(req_in(node, "src", map, mat_id)?, p.get_f32("strength", 0.7)),
        "edge_mask" => op_edge_mask(
            req_in(node, "src", map, mat_id)?,
            p.get_f32("threshold", 0.08),
            p.get_f32("sharpness", 5.0),
        ),
        "pack_orm" => op_pack_orm(
            s,
            s,
            node.inputs.get("ao").and_then(|k| map.get(k)),
            node.inputs.get("roughness").and_then(|k| map.get(k)),
            node.inputs.get("metallic").and_then(|k| map.get(k)),
            node.inputs.get("mask").and_then(|k| map.get(k)),
            p.get_f32("ao", 1.0),
            p.get_f32("roughness", 0.65),
            p.get_f32("metallic", 0.0),
            p.get_f32("mask", 0.0),
        ),
        _ => return Err(format!("Material '{mat_id}' node '{}': unsupported op '{}'", node.id, node.op)),
    })
}
