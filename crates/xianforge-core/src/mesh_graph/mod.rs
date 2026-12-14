//! Pure-Rust Declarative 3D Modeling Graph Engine (`mesh_graph` DSL).
//!
//! Compiles pure YAML node trees (`loft`/`sweep`/`ribbon`/`sdf_blend` + classic primitives,
//! stacked modifiers, named `sockets`, `mixins`, `variants`, and `$param`/`$palette` expressions)
//! directly into UV/tangent-complete `AssetModel` IR with zero Rust builder hardcoding.

pub mod modifiers;
pub mod organic_prims;
mod prim_dispatch;
pub mod sdf;
pub mod sockets;

use std::collections::BTreeMap;

use crate::core::data::{parse_yaml, Value};
use crate::core::ir::{make_mesh_part, AssetModel};
use crate::core::math3d::{Mat4, Vec3};
use crate::core::palette::hex_to_rgb;

use self::modifiers::apply_modifier;
use self::prim_dispatch::{build_primitive, parse_material_spec};
use self::sockets::{
    parse_transform_mat, read_vec3_or_default, resolve_params_and_palette, substitute_graph_value,
    SocketFrame, SocketTable,
};

/// Parse a YAML blueprint string containing a `mesh_graph` and compile it into an `AssetModel`.
pub fn compile_mesh_graph_yaml(yaml_str: &str) -> Result<AssetModel, String> {
    let bp = parse_yaml(yaml_str)?;
    compile_mesh_graph_blueprint(&bp)
}

/// Compile a parsed blueprint `Value` with a `mesh_graph` section into an `AssetModel`.
pub fn compile_mesh_graph_blueprint(bp: &Value) -> Result<AssetModel, String> {
    let default_var = bp
        .get("variant")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty());
    compile_mesh_graph_with_variant(bp, default_var)
}

/// Compile a `mesh_graph` blueprint applying an optional named `variant` parameter/palette overlay.
pub fn compile_mesh_graph_with_variant(
    bp: &Value,
    variant: Option<&str>,
) -> Result<AssetModel, String> {
    let mg = bp
        .get("mesh_graph")
        .ok_or_else(|| "Blueprint is missing 'mesh_graph' section".to_string())?;
    let (params, palette) = resolve_params_and_palette(bp, variant)?;
    let resolved_mg = substitute_graph_value(mg, &params, &palette);

    let aid = bp.get_str("id", "mesh_graph_asset");
    let name = bp.get_str("name", &aid);
    let cat = bp.get_str("category", "scene");
    let mut model = AssetModel::new(aid, name, cat);
    model.description = bp.get_str("description", "");
    model.palette = palette.clone();
    model.add_bone("root", None, [0.0; 3], [0.0; 3]);

    if let Some(bones) = resolved_mg.get("bones").and_then(Value::as_seq) {
        for b in bones {
            let bname = b.get_str("name", "");
            if bname.is_empty() || bname == "root" {
                continue;
            }
            let parent = b.get("parent").and_then(Value::as_str).or(Some("root"));
            let pivot = read_vec3_or_default(b, "pivot", [0.0; 3]);
            let rot = read_vec3_or_default(b, "rot", [0.0; 3]);
            model.add_bone(&bname, parent, pivot, rot);
        }
    }

    let mut mixins: BTreeMap<String, Value> = BTreeMap::new();
    if let Some(mm) = resolved_mg.get("mixins").and_then(Value::as_map) {
        for (k, v) in mm {
            mixins.insert(k.clone(), v.clone());
        }
    }

    let nodes = resolved_mg
        .get("nodes")
        .and_then(Value::as_seq)
        .ok_or_else(|| "mesh_graph must contain a 'nodes' list".to_string())?;
    let mut socket_table = SocketTable::new();
    let parent_frame = SocketFrame { mat: Mat4::identity(), bone: "root".to_string() };

    for (idx, node) in nodes.iter().enumerate() {
        compile_node(
            node,
            &format!("n{idx}"),
            &parent_frame,
            &mut socket_table,
            &mixins,
            &params,
            &palette,
            &mut model,
            0,
        )?;
    }

    if model.parts.is_empty() {
        return Err(format!("mesh_graph '{}' produced 0 mesh parts", model.asset_id));
    }
    Ok(model)
}

#[allow(clippy::too_many_arguments)]
fn compile_node(
    raw_node: &Value,
    fallback_id: &str,
    inherited: &SocketFrame,
    sockets: &mut SocketTable,
    mixins: &BTreeMap<String, Value>,
    base_params: &BTreeMap<String, Value>,
    palette: &BTreeMap<String, String>,
    model: &mut AssetModel,
    depth: usize,
) -> Result<(), String> {
    if depth > 12 {
        return Err("mesh_graph node/mixin recursion depth exceeded 12".to_string());
    }
    let nid = raw_node.get_str("id", fallback_id);

    // Resolve attach_to socket or inherited parent transform
    let base_frame = if let Some(sname) = raw_node.get("attach_to").and_then(Value::as_str) {
        sockets
            .get(sname)
            .cloned()
            .ok_or_else(|| format!("Node '{nid}' references unknown socket '{sname}'"))?
    } else {
        inherited.clone()
    };

    let local_mat = parse_transform_mat(raw_node);
    let world_mat = base_frame.mat.mul(&local_mat);
    let bone = raw_node
        .get("bone")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| base_frame.bone.clone());
    if !model.bones.contains_key(&bone) {
        model.add_bone(&bone, Some("root"), [0.0; 3], [0.0; 3]);
    }
    let this_frame = SocketFrame { mat: world_mat, bone: bone.clone() };

    // Register any sockets published by this node
    if let Some(smap) = raw_node.get("sockets").and_then(Value::as_map) {
        for (sname, sspec) in smap {
            let smat = world_mat.mul(&parse_transform_mat(sspec));
            sockets.insert(sname.clone(), SocketFrame { mat: smat, bone: bone.clone() });
        }
    }

    // Handle mixin instantiation (`use_mixin`)
    if let Some(mname) = raw_node.get("use_mixin").and_then(Value::as_str) {
        let tmpl = mixins
            .get(mname)
            .ok_or_else(|| format!("Node '{nid}' references unknown mixin '{mname}'"))?;
        let mut merged_params = base_params.clone();
        if let Some(ov) = raw_node.get("params").and_then(Value::as_map) {
            for (k, v) in ov {
                merged_params.insert(k.clone(), v.clone());
            }
        }
        let inst = substitute_graph_value(tmpl, &merged_params, palette);
        if let Some(seq) = inst.as_seq() {
            for (ci, child) in seq.iter().enumerate() {
                compile_node(
                    child,
                    &format!("{nid}_{mname}_{ci}"),
                    &this_frame,
                    sockets,
                    mixins,
                    &merged_params,
                    palette,
                    model,
                    depth + 1,
                )?;
            }
        } else {
            compile_node(
                &inst,
                &format!("{nid}_{mname}"),
                &this_frame,
                sockets,
                mixins,
                &merged_params,
                palette,
                model,
                depth + 1,
            )?;
        }
        return Ok(());
    }

    let op = raw_node.get_str("op", "group").trim().to_ascii_lowercase();
    if op != "group" && op != "socket_only" {
        let mut mesh = build_primitive(&op, raw_node, &nid)?;
        if let Some(mods) = raw_node.get("modifiers").and_then(Value::as_seq) {
            for mspec in mods {
                mesh = apply_modifier(mesh, mspec)?;
            }
        }
        if !mesh.verts.is_empty() && !mesh.faces.is_empty() {
            let xformed: Vec<Vec3> = mesh.verts.iter().map(|&v| world_mat.transform_point(v)).collect();
            let raw_col = raw_node.get_str("color", "primary");
            let hex_c = palette.get(&raw_col).map(String::as_str).unwrap_or(&raw_col);
            let mat = parse_material_spec(raw_node, &nid);
            let ao = raw_node.get_f32("ao_vertical", 0.14);
            let flat = raw_node.get_bool("flat_normals", matches!(op.as_str(), "box" | "crystal"));
            let mut part = make_mesh_part(
                nid.clone(),
                bone.clone(),
                xformed,
                mesh.faces,
                hex_to_rgb(hex_c),
                mat,
                ao,
                None,
                flat,
            );
            if mesh.uvs.len() == part.vertices.len() {
                part = part.with_uvs(mesh.uvs);
            } else {
                part = part.with_triplanar_uvs(1.0);
            }
            model.add_part(part);
        }
    }

    if let Some(children) = raw_node.get("children").and_then(Value::as_seq) {
        for (ci, child) in children.iter().enumerate() {
            compile_node(
                child,
                &format!("{nid}_c{ci}"),
                &this_frame,
                sockets,
                mixins,
                base_params,
                palette,
                model,
                depth + 1,
            )?;
        }
    }
    Ok(())
}

