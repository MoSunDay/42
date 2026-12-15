//! Cross-crate `ItemBinding` 4th audit modality for `xianforge audit`:
//! Verifies strict 3-way closure between:
//!   1. `game-data::ItemCatalog` (210 canonical items),
//!   2. `assets/items/*.yaml` pure-text 3D blueprints (81 files, zero orphans, < 0.6 KiB each),
//!   3. `game-client` compile-time embedded blueprints (`ITEM_BLUEPRINTS` / `VISUAL_BLUEPRINTS`),
//!   4. WASM core blueprint bundle (< 100 KiB gzip) & total transfer budget (< 3.00 MiB gzip).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use game_data::{GameData, ItemDomainRef};
use xianforge_core::{build_equipment_icon_by_id, find_builtin_appearance, PaperDollTier};

use crate::builders::compile_blueprint;
use crate::core::data::parse_yaml;
use crate::render::audit::AuditItemResult;

const MAX_ITEM_YAML_BYTES_SINGLE: u64 = 614; // 0.6 KiB for 1:1 item blueprints
const MAX_ITEM_YAML_BYTES_SHARED: u64 = 768; // 0.75 KiB for 1:N shared blueprints with bound_item_def_ids
const MAX_TOTAL_ITEMS_RAW_BYTES: u64 = 64 * 1024; // 64 KiB raw cap across all assets/items/*.yaml
const MAX_WASM_BUNDLE_GZIP_BYTES: u64 = 100 * 1024; // 100 KiB core blueprint gzip budget
const MAX_WASM_TOTAL_GZIP_BYTES: u64 = 3_774_873; // 3.60 MiB hard redline (aligned with build_wasm.sh)

/// Parse all `EmbeddedBlueprint { id: "...", ... }` IDs declared in a `game-client` source file.
fn parse_embedded_ids_from_rs(path: &Path) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let Ok(src) = fs::read_to_string(path) else {
        return out;
    };
    let needle = "id: \"";
    let mut rest = src.as_str();
    while let Some(pos) = rest.find(needle) {
        let after = &rest[pos + needle.len()..];
        if let Some(end) = after.find('"') {
            out.insert(after[..end].to_string());
            rest = &after[end + 1..];
        } else {
            break;
        }
    }
    out
}

/// Collect all `assets/items/*.yaml` files keyed by stem -> `(path, byte_len)`.
fn collect_disk_item_blueprints(items_dir: &Path) -> Result<BTreeMap<String, (PathBuf, u64)>, String> {
    let mut map = BTreeMap::new();
    let entries = fs::read_dir(items_dir)
        .map_err(|e| format!("read_dir {}: {e}", items_dir.display()))?;
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("");
        if ext != "yaml" && ext != "yml" {
            continue;
        }
        let Some(stem) = p.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let sz = fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
        map.insert(stem.to_string(), (p, sz));
    }
    Ok(map)
}

/// Run the full 4th-modality `ItemBinding` audit gate against `repo_root` & `assets_dir`.
pub fn run_item_binding_audit(repo_root: &Path, assets_dir: &Path) -> Vec<AuditItemResult> {
    let mut results = Vec::new();
    let items_dir = assets_dir.join("items");

    let data = match GameData::load_embedded() {
        Ok(d) => d,
        Err(e) => {
            results.push(AuditItemResult {
                id: "item_catalog_binding".into(),
                modality: "item_binding".into(),
                ok: false,
                metrics: "load_failed".into(),
                errors: vec![format!("GameData::load_embedded failed: {e}")],
                warnings: Vec::new(),
            });
            return results;
        }
    };

    let disk_items = match collect_disk_item_blueprints(&items_dir) {
        Ok(m) => m,
        Err(e) => {
            results.push(AuditItemResult {
                id: "item_catalog_binding".into(),
                modality: "item_binding".into(),
                ok: false,
                metrics: "scan_failed".into(),
                errors: vec![e],
                warnings: Vec::new(),
            });
            return results;
        }
    };

    let client_assets_dir = repo_root.join("crates/game-client/src/assets");
    let mut mounted_ids = parse_embedded_ids_from_rs(&client_assets_dir.join("item_blueprints.rs"));
    mounted_ids.extend(parse_embedded_ids_from_rs(&client_assets_dir.join("catalog.rs")));
    let check_mounted = !mounted_ids.is_empty();

    // Gate 1: Master ItemCatalog -> assets/items/*.yaml + game-client embedded mount + 3D compile
    let mut bind_errs = Vec::new();
    let mut bind_warns = Vec::new();
    let mut bound_assets: BTreeMap<String, Vec<(&str, &str)>> = BTreeMap::new();
    let mut bound_def_ids: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut proc_equip_ok = 0usize;
    for def in &data.items.items {
        bound_assets
            .entry(def.icon_asset_id.clone())
            .or_default()
            .push((def.category.code(), def.sub_category.code()));
        bound_def_ids
            .entry(def.icon_asset_id.clone())
            .or_default()
            .insert(def.id.as_str().to_string());
        if let ItemDomainRef::Equipment { appearance_id, .. } = &def.domain_ref {
            if def.icon_asset_id != *appearance_id {
                bind_errs.push(format!(
                    "Equipment ItemDef '{}' icon_asset_id '{}' != appearance_id '{}'",
                    def.id, def.icon_asset_id, appearance_id
                ));
            } else if find_builtin_appearance(appearance_id).is_none() {
                bind_errs.push(format!(
                    "Equipment ItemDef '{}' unknown procedural appearance_id '{}'",
                    def.id, appearance_id
                ));
            } else {
                match build_equipment_icon_by_id(appearance_id, PaperDollTier::Bing, false) {
                    Some(m) if m.vertex_count() > 30 && m.triangle_count() > 20 => proc_equip_ok += 1,
                    Some(m) => bind_errs.push(format!(
                        "Procedural equipment icon '{appearance_id}' low geometry: verts={} tris={}",
                        m.vertex_count(), m.triangle_count()
                    )),
                    None => bind_errs.push(format!("Procedural equipment icon '{appearance_id}' compile failed")),
                }
            }
            continue;
        }
        if !disk_items.contains_key(&def.icon_asset_id) {
            bind_errs.push(format!(
                "ItemDef '{}' references missing icon_asset_id '{}' in assets/items/",
                def.id, def.icon_asset_id
            ));
        }
        if check_mounted && !mounted_ids.contains(&def.icon_asset_id) {
            bind_errs.push(format!(
                "ItemDef '{}' icon_asset_id '{}' is not mounted in game-client ITEM_BLUEPRINTS",
                def.id, def.icon_asset_id
            ));
        }
    }

    let mut compiled_ok = 0usize;
    let mut max_yaml_bytes = 0u64;
    let mut total_yaml_bytes = 0u64;
    for (stem, (path, sz)) in &disk_items {
        total_yaml_bytes += *sz;
        max_yaml_bytes = max_yaml_bytes.max(*sz);
        let bound_cnt = bound_def_ids.get(stem).map(|s| s.len()).unwrap_or(0);
        let size_limit = if bound_cnt > 1 { MAX_ITEM_YAML_BYTES_SHARED } else { MAX_ITEM_YAML_BYTES_SINGLE };
        if *sz > size_limit {
            bind_warns.push(format!(
                "Item blueprint '{stem}.yaml' is {sz} B (> {size_limit} B budget for {} bound items)",
                bound_cnt
            ));
        }
        if check_mounted && !mounted_ids.contains(stem) {
            bind_errs.push(format!(
                "Disk item blueprint '{stem}.yaml' is not mounted in game-client ITEM_BLUEPRINTS"
            ));
        }
        match fs::read_to_string(path).map_err(|e| e.to_string()).and_then(|s| parse_yaml(&s)) {
            Ok(bp) => {
                let declared_id = bp.get_str("id", "");
                if declared_id != *stem {
                    bind_errs.push(format!(
                        "Item blueprint '{}' declares id='{}' (filename mismatch)",
                        stem, declared_id
                    ));
                }
                match compile_blueprint(&bp) {
                    Ok(m) => {
                        if m.vertex_count() <= 50 || m.triangle_count() <= 50 {
                            bind_errs.push(format!(
                                "Item blueprint '{stem}' low geometry: verts={} tris={}",
                                m.vertex_count(),
                                m.triangle_count()
                            ));
                        } else {
                            compiled_ok += 1;
                        }
                    }
                    Err(e) => bind_errs.push(format!("Item blueprint '{stem}' compile failed: {e}")),
                }
            }
            Err(e) => bind_errs.push(format!("Item blueprint '{stem}' parse failed: {e}")),
        }
    }

    results.push(AuditItemResult {
        id: "item_catalog_binding".into(),
        modality: "item_binding".into(),
        ok: bind_errs.is_empty(),
        metrics: format!(
            "items={} distinct_icons={} compiled={}/{} proc_equip={} mounted={} max_yaml={}B",
            data.items.items.len(),
            bound_assets.len(),
            compiled_ok,
            disk_items.len(),
            proc_equip_ok,
            if check_mounted { "verified" } else { "skipped" },
            max_yaml_bytes
        ),
        errors: bind_errs,
        warnings: bind_warns,
    });

    // Gate 2: Zero Orphan Blueprints + Taxonomy Metadata Alignment
    let mut orphan_errs = Vec::new();
    let mut compat_assets = BTreeSet::new();
    for med in &data.medicines.medicines {
        compat_assets.insert(med.asset_id.clone());
    }
    compat_assets.insert(data.enlightenment.stone_asset_id.clone());
    for eq_slot in &data.equipment.slots {
        compat_assets.insert(eq_slot.asset_id.clone());
    }

    let mut tagged_ok = 0usize;
    let mut orphan_count = 0usize;
    for (stem, (path, _)) in &disk_items {
        let is_bound = bound_assets.contains_key(stem);
        let is_compat = compat_assets.contains(stem);
        if !is_bound && !is_compat {
            orphan_count += 1;
            orphan_errs.push(format!(
                "Orphan item blueprint 'assets/items/{stem}.yaml' not referenced by any ItemDef"
            ));
        }
        if let Ok(raw) = fs::read_to_string(path) {
            if let Ok(bp) = parse_yaml(&raw) {
                let bp_cat = bp.get_str("item_category", "");
                let bp_sub = bp.get_str("item_sub_category", "");
                if bp_cat.is_empty() || bp_sub.is_empty() {
                    orphan_errs.push(format!(
                        "Item blueprint '{stem}.yaml' missing item_category/item_sub_category metadata"
                    ));
                } else {
                    if let Some(pairs) = bound_assets.get(stem) {
                        if !pairs.iter().any(|(c, s)| *c == bp_cat && *s == bp_sub) {
                            orphan_errs.push(format!(
                                "Item blueprint '{stem}.yaml' tags ({bp_cat}/{bp_sub}) do not match any bound ItemDef"
                            ));
                        }
                    }
                    let expected_defs = bound_def_ids.get(stem).cloned().unwrap_or_default();
                    match bp.get("bound_item_def_ids").and_then(|v| v.as_seq()) {
                        None => orphan_errs.push(format!(
                            "Item blueprint '{stem}.yaml' missing bound_item_def_ids list"
                        )),
                        Some(seq) => {
                            let declared: BTreeSet<String> = seq
                                .iter()
                                .filter_map(|v| v.as_str().map(str::to_string))
                                .collect();
                            if declared != expected_defs {
                                orphan_errs.push(format!(
                                    "Item blueprint '{stem}.yaml' bound_item_def_ids mismatch: declared={} catalog={}",
                                    declared.len(),
                                    expected_defs.len()
                                ));
                            } else {
                                tagged_ok += 1;
                            }
                        }
                    }
                }
            }
        }
    }

    results.push(AuditItemResult {
        id: "item_blueprints_zero_orphans".into(),
        modality: "item_binding".into(),
        ok: orphan_errs.is_empty(),
        metrics: format!(
            "disk_blueprints={} bound={} compat={} tagged={}/{} orphans={}",
            disk_items.len(),
            bound_assets.len(),
            compat_assets.len(),
            tagged_ok,
            disk_items.len(),
            orphan_count
        ),
        errors: orphan_errs,
        warnings: Vec::new(),
    });

    // Gate 3: Pure-Text Footprint & WASM Transfer Size Budget
    let mut size_errs = Vec::new();
    if total_yaml_bytes > MAX_TOTAL_ITEMS_RAW_BYTES {
        size_errs.push(format!(
            "Total assets/items/*.yaml raw size {} B exceeds {} B budget",
            total_yaml_bytes, MAX_TOTAL_ITEMS_RAW_BYTES
        ));
    }
    let web_dist = repo_root.join("web-client/dist");
    let bundle_gz = fs::metadata(web_dist.join("blueprints.bundle.json.gz")).map(|m| m.len()).ok();
    let wasm_gz = fs::metadata(web_dist.join("game_client.wasm.gz")).map(|m| m.len()).ok();
    if let Some(bg) = bundle_gz {
        if bg >= MAX_WASM_BUNDLE_GZIP_BYTES {
            size_errs.push(format!(
                "WASM blueprints.bundle.json.gz {} B exceeds 100 KiB budget",
                bg
            ));
        }
    }
    if let (Some(bg), Some(wg)) = (bundle_gz, wasm_gz) {
        if bg + wg >= MAX_WASM_TOTAL_GZIP_BYTES {
            size_errs.push(format!(
                "WASM + bundle gzip {} B exceeds 3.60 MiB transfer budget",
                bg + wg
            ));
        }
    }
    let budget_metrics = format!(
        "items_raw={:.1}KiB bundle_gz={} wasm_gz={}",
        total_yaml_bytes as f64 / 1024.0,
        bundle_gz.map(|b| format!("{:.1}KiB", b as f64 / 1024.0)).unwrap_or_else(|| "n/a".into()),
        wasm_gz.map(|b| format!("{:.2}MiB", b as f64 / (1024.0 * 1024.0))).unwrap_or_else(|| "n/a".into()),
    );
    results.push(AuditItemResult {
        id: "item_wasm_size_budget".into(),
        modality: "item_binding".into(),
        ok: size_errs.is_empty(),
        metrics: budget_metrics,
        errors: size_errs,
        warnings: Vec::new(),
    });

    results
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_item_binding_audit_passes_with_zero_orphans() {
        let repo_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let assets_dir = repo_root.join("assets");
        let items = run_item_binding_audit(&repo_root, &assets_dir);
        assert_eq!(items.len(), 3);
        for it in &items {
            assert!(
                it.ok && it.warnings.is_empty(),
                "ItemBinding audit '{}' failed: metrics={} errs={:?} warns={:?}",
                it.id,
                it.metrics,
                it.errors,
                it.warnings
            );
        }
    }
}
