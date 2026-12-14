//! Declarative Pure-Rust Procedural Material & Texture Node Graph Engine (`material_graph` DSL).
//!
//! Zero external dependencies, WASM-compatible, deterministic & strictly periodic on `[0, 1)^2`.
//! Compiles YAML node graphs into 4-channel PBR/Guofeng maps (`Albedo`, `Normal`, `ORM`, `Emissive`).

mod eval;
pub mod noise;
pub mod ops;
pub mod patterns;

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

use crate::core::data::{parse_yaml, Value};

pub use self::eval::bake_material_graph;

pub(crate) const SUPPORTED_OPS: &[&str] = &[
    "constant", "constant_color", "value_noise", "perlin", "worley", "fbm", "ridged_fbm",
    "domain_warp", "ink_wash", "roof_tiles", "flagstone", "cloud_fret", "brocade_silk",
    "xuan_paper", "wood_grain", "rock_fissure", "bronze_patina", "levels", "invert", "blend",
    "color_ramp", "sobel_normal", "cavity_ao", "edge_mask", "pack_orm",
];

#[derive(Debug, Clone)]
pub struct MaterialNodeSpec {
    pub id: String,
    pub op: String,
    pub inputs: BTreeMap<String, String>,
    pub params: Value,
}

#[derive(Debug, Clone, Default)]
pub struct MaterialOutputsSpec {
    pub albedo: Option<String>,
    pub normal: Option<String>,
    pub orm: Option<String>,
    pub emissive: Option<String>,
}

#[derive(Debug, Clone)]
pub struct MaterialGraphBlueprint {
    pub id: String,
    pub name: String,
    pub slot: u16,
    pub extends: Option<String>,
    pub params: BTreeMap<String, Value>,
    pub nodes: Vec<MaterialNodeSpec>,
    pub outputs: MaterialOutputsSpec,
}

/// Deterministic 4-channel RGBA8 maps produced by evaluating a `MaterialGraphBlueprint`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BakedMaterialMaps {
    pub id: String,
    pub slot: u16,
    pub width: u32,
    pub height: u32,
    pub content_hash: u64,
    pub albedo_rgba: Vec<u8>,
    pub normal_rgba: Vec<u8>,
    pub orm_rgba: Vec<u8>,
    pub emissive_rgba: Vec<u8>,
}

/// Content-hash deduplicated pure bake cache so identical material graphs never bake twice.
#[derive(Debug, Default, Clone)]
pub struct MaterialBakeCache {
    entries: HashMap<u64, BakedMaterialMaps>,
}

impl MaterialBakeCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn bake_or_get(
        &mut self,
        bp: &MaterialGraphBlueprint,
        size: u32,
    ) -> Result<BakedMaterialMaps, String> {
        let hash = material_content_hash(bp, size);
        if let Some(hit) = self.entries.get(&hash) {
            return Ok(hit.clone());
        }
        let baked = bake_material_graph(bp, size)?;
        self.entries.insert(hash, baked.clone());
        Ok(baked)
    }
}

/// Parse a YAML material library (`materials: { <id>: { ... } }`) into blueprints.
pub fn parse_material_library_yaml(
    yaml_str: &str,
) -> Result<BTreeMap<String, MaterialGraphBlueprint>, String> {
    let root = parse_yaml(yaml_str)?;
    let mats = root
        .get("materials")
        .and_then(Value::as_map)
        .ok_or_else(|| "Material library YAML must contain top-level 'materials' map".to_string())?;

    let mut out = BTreeMap::new();
    for (id, entry) in mats {
        out.insert(id.clone(), parse_single_material(id, entry)?);
    }
    Ok(out)
}

fn parse_single_material(id: &str, v: &Value) -> Result<MaterialGraphBlueprint, String> {
    let name = v.get_str("name", id);
    let slot = v.get("slot").and_then(Value::as_i64).unwrap_or(0).clamp(0, 65535) as u16;
    let extends = v
        .get("extends")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let mut params = BTreeMap::new();
    if let Some(pm) = v.get("params").and_then(Value::as_map) {
        for (k, pv) in pm {
            params.insert(k.clone(), pv.clone());
        }
    }

    let mut nodes = Vec::new();
    if let Some(seq) = v.get("graph").and_then(Value::as_seq) {
        for (idx, item) in seq.iter().enumerate() {
            let nid = item.get_str("id", "");
            let op = item.get_str("op", "");
            if nid.trim().is_empty() || op.trim().is_empty() {
                return Err(format!("Material '{id}' graph[{idx}] missing 'id' or 'op'"));
            }
            let mut inputs = BTreeMap::new();
            if let Some(imap) = item.get("inputs").and_then(Value::as_map) {
                for (k, iv) in imap {
                    if let Some(target) = iv.as_str() {
                        inputs.insert(k.clone(), target.trim().to_string());
                    }
                }
            }
            let nparams = item.get("params").cloned().unwrap_or_else(Value::empty_map);
            nodes.push(MaterialNodeSpec { id: nid, op, inputs, params: nparams });
        }
    }

    let out_v = v.get("outputs").cloned().unwrap_or_else(Value::empty_map);
    let outputs = MaterialOutputsSpec {
        albedo: out_v.get("albedo").and_then(Value::as_str).map(str::to_string),
        normal: out_v.get("normal").and_then(Value::as_str).map(str::to_string),
        orm: out_v.get("orm").and_then(Value::as_str).map(str::to_string),
        emissive: out_v.get("emissive").and_then(Value::as_str).map(str::to_string),
    };

    Ok(MaterialGraphBlueprint { id: id.to_string(), name, slot, extends, params, nodes, outputs })
}

/// Resolve `extends` inheritance chain & `$param` references purely without mutating `lib`.
pub fn resolve_material_blueprint(
    lib: &BTreeMap<String, MaterialGraphBlueprint>,
    id: &str,
) -> Result<MaterialGraphBlueprint, String> {
    let mut visited = BTreeSet::new();
    let merged = resolve_inner(lib, id, &mut visited)?;
    Ok(substitute_params(&merged))
}

fn resolve_inner(
    lib: &BTreeMap<String, MaterialGraphBlueprint>,
    id: &str,
    visited: &mut BTreeSet<String>,
) -> Result<MaterialGraphBlueprint, String> {
    if !visited.insert(id.to_string()) {
        return Err(format!("Circular material 'extends' detected at '{id}'"));
    }
    let child = lib
        .get(id)
        .ok_or_else(|| format!("Unknown material id '{id}'"))?
        .clone();
    let merged = if let Some(ref parent_id) = child.extends {
        let mut base = resolve_inner(lib, parent_id, visited)?;
        base.id = child.id.clone();
        base.name = child.name.clone();
        if child.slot != 0 {
            base.slot = child.slot;
        }
        base.extends = None;
        for (k, v) in &child.params {
            base.params.insert(k.clone(), v.clone());
        }
        if !child.nodes.is_empty() {
            base.nodes = child.nodes.clone();
        }
        if child.outputs.albedo.is_some() { base.outputs.albedo = child.outputs.albedo.clone(); }
        if child.outputs.normal.is_some() { base.outputs.normal = child.outputs.normal.clone(); }
        if child.outputs.orm.is_some() { base.outputs.orm = child.outputs.orm.clone(); }
        if child.outputs.emissive.is_some() { base.outputs.emissive = child.outputs.emissive.clone(); }
        base
    } else {
        child
    };
    visited.remove(id);
    Ok(merged)
}

fn subst_val(v: &Value, params: &BTreeMap<String, Value>) -> Value {
    match v {
        Value::Str(s) if s.starts_with('$') => params.get(&s[1..]).cloned().unwrap_or_else(|| v.clone()),
        Value::Seq(items) => Value::Seq(items.iter().map(|i| subst_val(i, params)).collect()),
        Value::Map(entries) => Value::Map(
            entries.iter().map(|(k, ev)| (k.clone(), subst_val(ev, params))).collect(),
        ),
        _ => v.clone(),
    }
}

fn substitute_params(bp: &MaterialGraphBlueprint) -> MaterialGraphBlueprint {
    let nodes = bp
        .nodes
        .iter()
        .map(|n| MaterialNodeSpec {
            id: n.id.clone(),
            op: n.op.clone(),
            inputs: n.inputs.clone(),
            params: subst_val(&n.params, &bp.params),
        })
        .collect();
    MaterialGraphBlueprint { nodes, ..bp.clone() }
}

/// Validate DAG integrity (no duplicate IDs, no unknown ops, no missing refs, no cycles) and
/// return a deterministic Kahn topological evaluation order.
pub fn validate_material_graph(bp: &MaterialGraphBlueprint) -> Result<Vec<usize>, String> {
    if bp.nodes.is_empty() {
        return Err(format!("Material '{}' has an empty node graph", bp.id));
    }
    let mut id_to_idx: HashMap<&str, usize> = HashMap::new();
    for (i, n) in bp.nodes.iter().enumerate() {
        if id_to_idx.insert(n.id.as_str(), i).is_some() {
            return Err(format!("Material '{}': duplicate node id '{}'", bp.id, n.id));
        }
        let op_lc = n.op.trim().to_ascii_lowercase();
        if !SUPPORTED_OPS.contains(&op_lc.as_str()) {
            return Err(format!("Material '{}' node '{}': unsupported op '{}'", bp.id, n.id, n.op));
        }
    }

    let n_count = bp.nodes.len();
    let mut indeg = vec![0usize; n_count];
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n_count];

    for (i, node) in bp.nodes.iter().enumerate() {
        for (port, src_id) in &node.inputs {
            let Some(&src_idx) = id_to_idx.get(src_id.as_str()) else {
                return Err(format!(
                    "Material '{}' node '{}' input '{}' references unknown node '{}'",
                    bp.id, node.id, port, src_id
                ));
            };
            adj[src_idx].push(i);
            indeg[i] += 1;
        }
    }

    for (ch, opt_id) in [
        ("albedo", &bp.outputs.albedo),
        ("normal", &bp.outputs.normal),
        ("orm", &bp.outputs.orm),
        ("emissive", &bp.outputs.emissive),
    ] {
        if let Some(oid) = opt_id {
            if !id_to_idx.contains_key(oid.as_str()) {
                return Err(format!(
                    "Material '{}' output '{}' references unknown node '{}'",
                    bp.id, ch, oid
                ));
            }
        }
    }

    let mut q: VecDeque<usize> = (0..n_count).filter(|&i| indeg[i] == 0).collect();
    let mut order = Vec::with_capacity(n_count);
    while let Some(u) = q.pop_front() {
        order.push(u);
        for &v in &adj[u] {
            indeg[v] -= 1;
            if indeg[v] == 0 {
                q.push_back(v);
            }
        }
    }
    if order.len() != n_count {
        return Err(format!("Material '{}': cycle detected in material_graph", bp.id));
    }
    Ok(order)
}

/// Compute a deterministic 64-bit FNV-1a content hash for bake deduplication.
pub fn material_content_hash(bp: &MaterialGraphBlueprint, size: u32) -> u64 {
    let mut h: u64 = 0xCBF2_9CE4_8422_2325;
    let mut mix = |bytes: &[u8]| {
        for &b in bytes {
            h ^= b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01B3);
        }
    };
    mix(bp.id.as_bytes());
    mix(&size.to_le_bytes());
    mix(&bp.slot.to_le_bytes());
    for n in &bp.nodes {
        mix(n.id.as_bytes());
        mix(n.op.as_bytes());
        for (k, v) in &n.inputs {
            mix(k.as_bytes());
            mix(v.as_bytes());
        }
        mix(format!("{:?}", n.params).as_bytes());
    }
    for o in [&bp.outputs.albedo, &bp.outputs.normal, &bp.outputs.orm, &bp.outputs.emissive] {
        if let Some(s) = o { mix(s.as_bytes()); } else { mix(b"_"); }
    }
    h
}
