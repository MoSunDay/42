//! Named socket hierarchy, parameter/palette substitution, and mixin/variant expansion for `mesh_graph`.

use std::collections::BTreeMap;

use crate::core::data::Value;
use crate::core::math3d::Mat4;

/// World/model-space frame & inherited bone registered for a named attachment socket.
#[derive(Debug, Clone)]
pub struct SocketFrame {
    pub mat: Mat4,
    pub bone: String,
}

/// Registry of named attachment sockets populated during deterministic `mesh_graph` traversal.
#[derive(Debug, Clone, Default)]
pub struct SocketTable {
    sockets: BTreeMap<String, SocketFrame>,
}

impl SocketTable {
    pub fn new() -> Self {
        let mut s = Self::default();
        s.insert(
            "root".to_string(),
            SocketFrame { mat: Mat4::identity(), bone: "root".to_string() },
        );
        s
    }

    pub fn insert(&mut self, name: String, frame: SocketFrame) {
        self.sockets.insert(name, frame);
    }

    pub fn get(&self, name: &str) -> Option<&SocketFrame> {
        self.sockets.get(name)
    }

    pub fn names(&self) -> Vec<String> {
        self.sockets.keys().cloned().collect()
    }
}

/// Resolve `$params.x`, `$proportions.x`, `$palette.x`, or `$key` references recursively in a `Value`.
pub fn substitute_graph_value(
    val: &Value,
    params: &BTreeMap<String, Value>,
    palette: &BTreeMap<String, String>,
) -> Value {
    match val {
        Value::Str(s) => {
            if let Some(rest) = s.strip_prefix("$palette.") {
                return palette
                    .get(rest)
                    .map(|h| Value::Str(h.clone()))
                    .unwrap_or_else(|| val.clone());
            }
            if let Some(rest) = s.strip_prefix("$params.") {
                return params.get(rest).cloned().unwrap_or_else(|| val.clone());
            }
            if let Some(rest) = s.strip_prefix("$proportions.") {
                return params.get(rest).cloned().unwrap_or_else(|| val.clone());
            }
            if let Some(rest) = s.strip_prefix('$') {
                if let Some(pv) = params.get(rest) {
                    return pv.clone();
                }
                if let Some(hex) = palette.get(rest) {
                    return Value::Str(hex.clone());
                }
            }
            val.clone()
        }
        Value::Seq(items) => Value::Seq(
            items
                .iter()
                .map(|i| substitute_graph_value(i, params, palette))
                .collect(),
        ),
        Value::Map(entries) => Value::Map(
            entries
                .iter()
                .map(|(k, v)| (k.clone(), substitute_graph_value(v, params, palette)))
                .collect(),
        ),
        _ => val.clone(),
    }
}

/// Extract merged params & palette from root blueprint plus an optional `variants.<name>` overlay.
pub fn resolve_params_and_palette(
    bp: &Value,
    variant: Option<&str>,
) -> Result<(BTreeMap<String, Value>, BTreeMap<String, String>), String> {
    let mut params = BTreeMap::new();
    let mut palette = BTreeMap::new();

    for section in ["proportions", "params"] {
        if let Some(m) = bp.get(section).and_then(Value::as_map) {
            for (k, v) in m {
                params.insert(k.clone(), v.clone());
            }
        }
    }
    if let Some(mg) = bp.get("mesh_graph") {
        if let Some(m) = mg.get("params").and_then(Value::as_map) {
            for (k, v) in m {
                params.insert(k.clone(), v.clone());
            }
        }
    }
    if let Some(pm) = bp.get("palette").and_then(Value::as_map) {
        for (k, v) in pm {
            if let Some(s) = v.as_str() {
                palette.insert(k.clone(), s.to_string());
            }
        }
    }

    if let Some(vname) = variant.filter(|s| !s.trim().is_empty()) {
        let vspec = bp
            .get("mesh_graph")
            .and_then(|mg| mg.get("variants"))
            .and_then(|vs| vs.get(vname))
            .or_else(|| bp.get("variants").and_then(|vs| vs.get(vname)))
            .ok_or_else(|| format!("Unknown mesh_graph variant '{vname}'"))?;
        if let Some(pm) = vspec.get("params").and_then(Value::as_map) {
            for (k, v) in pm {
                params.insert(k.clone(), v.clone());
            }
        }
        if let Some(pal) = vspec.get("palette").and_then(Value::as_map) {
            for (k, v) in pal {
                if let Some(s) = v.as_str() {
                    palette.insert(k.clone(), s.to_string());
                }
            }
        }
    }
    Ok((params, palette))
}

/// Read a `[f32; 3]` (or broadcast scalar) from a `Value` map.
pub fn read_vec3_or_default(v: &Value, key: &str, def: [f32; 3]) -> [f32; 3] {
    let Some(entry) = v.get(key) else { return def; };
    if let Some(f) = entry.as_f64() {
        let s = f as f32;
        return [s, s, s];
    }
    if let Some(seq) = entry.as_seq() {
        if seq.len() >= 3 {
            return [
                seq[0].as_f64().unwrap_or(def[0] as f64) as f32,
                seq[1].as_f64().unwrap_or(def[1] as f64) as f32,
                seq[2].as_f64().unwrap_or(def[2] as f64) as f32,
            ];
        }
    }
    def
}

/// Build a local `Mat4::trs` from optional `pos`, `rot`, `scale` keys inside a node or socket spec.
pub fn parse_transform_mat(spec: &Value) -> Mat4 {
    let pos = read_vec3_or_default(spec, "pos", [0.0; 3]);
    let rot = read_vec3_or_default(spec, "rot", [0.0; 3]);
    let scl = read_vec3_or_default(spec, "scale", [1.0; 3]);
    Mat4::trs(pos, rot, scl)
}
