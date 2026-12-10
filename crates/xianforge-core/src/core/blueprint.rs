//! Zero-filesystem, WASM-compatible declarative blueprint `extends` inheritance & `dye_preset` resolver.

use std::collections::{BTreeMap, BTreeSet};

use super::data::Value;
use super::palette::dye_presets;

/// Resolve a blueprint by `id` from an in-memory map of parsed raw blueprints,
/// expanding recursive `extends` inheritance chains and applying `dye_preset` palettes
/// while preserving explicit child overrides.
pub fn resolve_blueprint_in_memory(
    id: &str,
    raw_map: &BTreeMap<String, Value>,
) -> Result<Value, String> {
    let mut seen = BTreeSet::new();
    resolve_recursive(id, raw_map, &mut seen)
}

fn resolve_recursive(
    id: &str,
    raw_map: &BTreeMap<String, Value>,
    seen: &mut BTreeSet<String>,
) -> Result<Value, String> {
    if !seen.insert(id.to_string()) {
        return Err(format!("Circular blueprint inheritance detected at '{id}'"));
    }
    let raw = raw_map
        .get(id)
        .ok_or_else(|| format!("Blueprint not found in memory catalog: '{id}'"))?;

    let mut merged = if let Some(parent_id) = raw
        .get("extends")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
    {
        let parent_val = resolve_recursive(parent_id, raw_map, seen)?;
        let mut child = raw.clone();
        child.remove("extends");
        parent_val.deep_merge(&child)
    } else {
        raw.clone()
    };

    if let Some(preset_name) = merged
        .get("dye_preset")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
    {
        let presets = dye_presets();
        if let Some(preset_colors) = presets.get(&preset_name) {
            let mut combined = merged.get_string_map("palette");
            for (k, v) in preset_colors {
                combined.insert(k.clone(), v.clone());
            }
            if let Some(Value::Map(explicit)) = raw.get("palette") {
                for (k, v) in explicit {
                    if let Some(s) = v.as_str() {
                        combined.insert(k.clone(), s.to_string());
                    }
                }
            }
            let mut pal_val = Value::empty_map();
            for (k, v) in combined {
                pal_val.insert(k, Value::Str(v));
            }
            merged.insert("palette", pal_val);
        }
    }

    seen.remove(id);
    Ok(merged)
}
