//! Bidirectional `game-data::ItemCatalog` <-> `assets/items/*.yaml` Workshop Engine.
//!
//! Powers BOTH the Studio REST API (`/api/items/*`) and CUI (`xianforge item check|scaffold|list|sync`):
//! - Builds the 10-category × active-sub-category tree directly from `ItemCatalog`
//! - Detects missing blueprints, orphan blueprints, and `bound_item_def_ids` sync drift
//! - Scaffolds standardized item YAML blueprints directly from any `ItemDefId`

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use game_data::{GameData, Grade, ItemCategory, ItemDef, ItemDomainRef, TradePolicy};
use xianforge_core::find_builtin_appearance;

use crate::core::data::{parse_yaml, Value};

const MAX_SINGLE_BYTES: u64 = 614;
const MAX_SHARED_BYTES: u64 = 768;

/// Disk snapshot of an `assets/items/*.yaml` blueprint.
#[derive(Debug, Clone)]
pub struct DiskItemBlueprint {
    pub id: String,
    pub path: PathBuf,
    pub name: String,
    pub item_category: String,
    pub item_sub_category: String,
    pub bound_item_def_ids: Vec<String>,
    pub has_bound_field: bool,
    pub yaml_bytes: u64,
    pub description: String,
    pub item_type: String,
}

/// Summary metrics for bidirectional ItemCatalog <-> Blueprint consistency.
#[derive(Debug, Clone)]
pub struct ItemCheckReport {
    pub total_items: usize,
    pub total_blueprints: usize,
    pub covered_items: usize,
    pub missing_blueprints: Vec<String>,
    pub orphan_blueprints: Vec<String>,
    pub out_of_sync: Vec<String>,
    pub errors: Vec<String>,
}

impl ItemCheckReport {
    pub fn ok(&self) -> bool {
        self.errors.is_empty()
    }
}

pub fn scan_disk_item_blueprints(assets_dir: &Path) -> BTreeMap<String, DiskItemBlueprint> {
    let mut map = BTreeMap::new();
    let dir = assets_dir.join("items");
    let Ok(rd) = fs::read_dir(&dir) else { return map; };
    for entry in rd.flatten() {
        let p = entry.path();
        if !p.is_file() || !matches!(p.extension().and_then(|s| s.to_str()), Some("yaml" | "yml")) {
            continue;
        }
        let Some(stem) = p.file_stem().and_then(|s| s.to_str()).map(str::to_string) else { continue; };
        let Ok(raw) = fs::read_to_string(&p) else { continue; };
        let yaml_bytes = raw.len() as u64;
        let Ok(bp) = parse_yaml(&raw) else { continue; };
        let bound_opt = bp.get("bound_item_def_ids").and_then(|v| v.as_seq());
        let bound_ids = bound_opt
            .map(|seq| seq.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
            .unwrap_or_default();
        let item_type = bp.get_path("item.type").and_then(|v| v.as_str()).unwrap_or("gourd").to_string();
        let name = bp.get_str("name", &stem);
        map.insert(
            stem.clone(),
            DiskItemBlueprint {
                id: stem,
                path: p,
                name,
                item_category: bp.get_str("item_category", ""),
                item_sub_category: bp.get_str("item_sub_category", ""),
                bound_item_def_ids: bound_ids,
                has_bound_field: bound_opt.is_some(),
                yaml_bytes,
                description: bp.get_str("description", ""),
                item_type,
            },
        );
    }
    map
}

fn compat_legacy_assets(data: &GameData) -> BTreeSet<String> {
    let mut s = BTreeSet::new();
    for m in &data.medicines.medicines {
        s.insert(m.asset_id.clone());
    }
    s.insert(data.enlightenment.stone_asset_id.clone());
    for slot in &data.equipment.slots {
        s.insert(slot.asset_id.clone());
    }
    s
}

/// Run full bidirectional consistency check between `ItemCatalog` and `assets/items/*.yaml`.
pub fn check_item_bindings(assets_dir: &Path) -> Result<ItemCheckReport, String> {
    let data = GameData::load_embedded().map_err(|e| format!("GameData load failed: {e}"))?;
    let disk = scan_disk_item_blueprints(assets_dir);
    let compat = compat_legacy_assets(&data);

    let mut expected_by_icon: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut pairs_by_icon: BTreeMap<String, Vec<(&str, &str)>> = BTreeMap::new();
    let mut missing_blueprints = Vec::new();
    let mut covered_items = 0usize;
    let mut errors = Vec::new();

    for def in &data.items.items {
        expected_by_icon.entry(def.icon_asset_id.clone()).or_default().insert(def.id.as_str().to_string());
        pairs_by_icon.entry(def.icon_asset_id.clone()).or_default().push((def.category.code(), def.sub_category.code()));
        if disk.contains_key(&def.icon_asset_id) || find_builtin_appearance(&def.icon_asset_id).is_some() {
            covered_items += 1;
        } else {
            missing_blueprints.push(format!("{} -> {}", def.id, def.icon_asset_id));
            errors.push(format!("ItemDef '{}' references missing blueprint '{}'", def.id, def.icon_asset_id));
        }
    }

    let mut orphan_blueprints = Vec::new();
    let mut out_of_sync = Vec::new();
    for (stem, bp) in &disk {
        let exp_defs = expected_by_icon.get(stem).cloned().unwrap_or_default();
        let is_compat = compat.contains(stem);
        if exp_defs.is_empty() && !is_compat {
            orphan_blueprints.push(stem.clone());
            errors.push(format!("Orphan blueprint 'assets/items/{stem}.yaml' has no ItemDef binding"));
        }
        let mut drift = false;
        if bp.item_category.is_empty() || bp.item_sub_category.is_empty() {
            drift = true;
            errors.push(format!("Blueprint '{stem}.yaml' missing item_category/item_sub_category"));
        } else if let Some(pairs) = pairs_by_icon.get(stem) {
            if !pairs.iter().any(|(c, s)| *c == bp.item_category && *s == bp.item_sub_category) {
                drift = true;
                errors.push(format!("Blueprint '{stem}.yaml' taxonomy ({}/{}) mismatches ItemCatalog", bp.item_category, bp.item_sub_category));
            }
        }
        if !bp.has_bound_field {
            drift = true;
            errors.push(format!("Blueprint '{stem}.yaml' missing bound_item_def_ids field"));
        } else {
            let declared: BTreeSet<String> = bp.bound_item_def_ids.iter().cloned().collect();
            if declared != exp_defs {
                drift = true;
                errors.push(format!("Blueprint '{stem}.yaml' bound_item_def_ids drift: declared={} catalog={}", declared.len(), exp_defs.len()));
            }
        }
        let limit = if exp_defs.len() > 1 { MAX_SHARED_BYTES } else { MAX_SINGLE_BYTES };
        if bp.yaml_bytes > limit {
            errors.push(format!("Blueprint '{stem}.yaml' size {} B > {} B budget", bp.yaml_bytes, limit));
        }
        if drift {
            out_of_sync.push(stem.clone());
        }
    }

    Ok(ItemCheckReport {
        total_items: data.items.items.len(),
        total_blueprints: disk.len(),
        covered_items,
        missing_blueprints,
        orphan_blueprints,
        out_of_sync,
        errors,
    })
}

/// Build the complete JSON payload for `GET /api/items/catalog` and `GET /api/items/manifest`.
pub fn build_item_workshop_catalog(assets_dir: &Path, dist_dir: &Path) -> Result<Value, String> {
    let data = GameData::load_embedded().map_err(|e| format!("GameData load failed: {e}"))?;
    let disk = scan_disk_item_blueprints(assets_dir);
    let compat = compat_legacy_assets(&data);
    let check = check_item_bindings(assets_dir)?;

    let mut cat_zh: BTreeMap<&str, &str> = BTreeMap::new();
    for c in &data.items.categories.categories {
        cat_zh.insert(c.id.code(), c.zh_name.as_str());
    }
    let mut sub_zh: BTreeMap<&str, &str> = BTreeMap::new();
    for s in &data.items.categories.sub_categories {
        sub_zh.insert(s.id.code(), s.zh_name.as_str());
    }

    let mut catalog_by_icon: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for def in &data.items.items {
        catalog_by_icon.entry(def.icon_asset_id.clone()).or_default().push(def.id.as_str().to_string());
    }
    let out_of_sync_set: BTreeSet<&str> = check.out_of_sync.iter().map(String::as_str).collect();

    // 1. Taxonomy tree (10 categories × sub-categories)
    let mut taxonomy_seq = Vec::new();
    for cat in ItemCategory::all() {
        let code = cat.code();
        let cat_items: Vec<&ItemDef> = data.items.items.iter().filter(|d| d.category == cat).collect();
        let cat_bp_count = disk.values().filter(|b| b.item_category == code).count();
        let cat_warn_count = cat_items
            .iter()
            .filter(|d| (!disk.contains_key(&d.icon_asset_id) && find_builtin_appearance(&d.icon_asset_id).is_none()) || out_of_sync_set.contains(d.icon_asset_id.as_str()))
            .count();

        let mut subs_seq = Vec::new();
        for sub in data.items.categories.sub_categories.iter().filter(|s| s.parent == cat) {
            let scode = sub.id.code();
            let sub_items = cat_items.iter().filter(|d| d.sub_category == sub.id).count();
            let sub_bps = disk.values().filter(|b| b.item_category == code && b.item_sub_category == scode).count();
            let mut sm = Value::empty_map();
            sm.insert("code", Value::Str(scode.into()));
            sm.insert("label", Value::Str(sub.zh_name.clone()));
            sm.insert("item_count", Value::Int(sub_items as i64));
            sm.insert("blueprint_count", Value::Int(sub_bps as i64));
            subs_seq.push(sm);
        }
        let mut cm = Value::empty_map();
        cm.insert("code", Value::Str(code.into()));
        cm.insert("label", Value::Str((*cat_zh.get(code).unwrap_or(&code)).into()));
        cm.insert("item_count", Value::Int(cat_items.len() as i64));
        cm.insert("blueprint_count", Value::Int(cat_bp_count as i64));
        cm.insert("warning_count", Value::Int(cat_warn_count as i64));
        cm.insert("sub_categories", Value::Seq(subs_seq));
        taxonomy_seq.push(cm);
    }

    // 2. Canonical 210 items enriched with blueprint binding & sync status
    let mut items_seq = Vec::with_capacity(data.items.items.len());
    for def in &data.items.items {
        let bp_opt = disk.get(&def.icon_asset_id);
        let is_proc_eq = find_builtin_appearance(&def.icon_asset_id).is_some();
        let built = is_proc_eq || dist_dir.join(&def.icon_asset_id).join("atlas.json").is_file();
        let sibling_cnt = catalog_by_icon.get(&def.icon_asset_id).map(|v| v.len()).unwrap_or(0);
        let gem_lv = match def.domain_ref {
            ItemDomainRef::Gem { level, .. } => Some(level),
            _ => None,
        };
        let mut m = Value::empty_map();
        m.insert("id", Value::Str(def.id.as_str().into()));
        m.insert("name", Value::Str(def.name.clone()));
        m.insert("category", Value::Str(def.category.code().into()));
        m.insert("category_zh", Value::Str((*cat_zh.get(def.category.code()).unwrap_or(&"")).into()));
        m.insert("sub_category", Value::Str(def.sub_category.code().into()));
        m.insert("sub_category_zh", Value::Str((*sub_zh.get(def.sub_category.code()).unwrap_or(&"")).into()));
        m.insert("fixed_grade", Value::Str(def.fixed_grade.map(|g| format!("{g:?}")).unwrap_or_else(|| "Dynamic".into())));
        m.insert("fixed_grade_zh", Value::Str(def.fixed_grade.map(|g| g.zh_title().into()).unwrap_or_else(|| "动态品阶".into())));
        m.insert("tradable", Value::Bool(is_def_potentially_tradable(def)));
        m.insert("max_stack", Value::Int(def.max_stack as i64));
        m.insert("gem_level", gem_lv.map(|l| Value::Int(l as i64)).unwrap_or(Value::Null));
        m.insert("icon_asset_id", Value::Str(def.icon_asset_id.clone()));
        m.insert("blueprint_exists", Value::Bool(bp_opt.is_some() || is_proc_eq));
        m.insert("blueprint_synced", Value::Bool(is_proc_eq || (bp_opt.is_some() && !out_of_sync_set.contains(def.icon_asset_id.as_str()))));
        m.insert("procedural_equipment", Value::Bool(is_proc_eq));
        m.insert("blueprint_built", Value::Bool(built));
        m.insert("shared_binding_count", Value::Int(sibling_cnt as i64));
        m.insert("description", Value::Str(def.description.clone()));
        m.insert("source_maps", Value::Seq(def.source_maps.iter().map(|s| Value::Str(s.clone())).collect()));
        m.insert("source_activities", Value::Seq(def.source_activities.iter().map(|s| Value::Str(s.clone())).collect()));
        items_seq.push(m);
    }

    // 3. Disk blueprints
    let mut bps_seq = Vec::with_capacity(disk.len());
    for (stem, bp) in &disk {
        let cat_defs = catalog_by_icon.get(stem).cloned().unwrap_or_default();
        let is_compat = compat.contains(stem);
        let unbound_warn = cat_defs.is_empty() && !is_compat;
        let in_sync = !out_of_sync_set.contains(stem.as_str());
        let mut m = Value::empty_map();
        m.insert("id", Value::Str(stem.clone()));
        m.insert("name", Value::Str(bp.name.clone()));
        m.insert("item_category", Value::Str(bp.item_category.clone()));
        m.insert("item_sub_category", Value::Str(bp.item_sub_category.clone()));
        m.insert("item_type", Value::Str(bp.item_type.clone()));
        m.insert("yaml_bytes", Value::Int(bp.yaml_bytes as i64));
        m.insert("bound_item_def_ids", Value::Seq(bp.bound_item_def_ids.iter().map(|s| Value::Str(s.clone())).collect()));
        m.insert("catalog_item_def_ids", Value::Seq(cat_defs.iter().map(|s| Value::Str(s.clone())).collect()));
        m.insert("in_sync", Value::Bool(in_sync));
        m.insert("unbound_warning", Value::Bool(unbound_warn));
        m.insert("compat_legacy", Value::Bool(is_compat));
        m.insert("built", Value::Bool(dist_dir.join(stem).join("atlas.json").is_file()));
        bps_seq.push(m);
    }

    // 4. Tiangan 5-tier metadata
    let grades_seq: Vec<Value> = [
        (Grade::Wu, "Wu", "#8A94A6", false),
        (Grade::Ding, "Ding", "#22C55E", false),
        (Grade::Bing, "Bing", "#3B82F6", true),
        (Grade::Yi, "Yi", "#A855F7", true),
        (Grade::Jia, "Jia", "#F59E0B", true),
    ]
    .iter()
    .map(|(g, code, hex, tradable)| {
        let mut gm = Value::empty_map();
        gm.insert("code", Value::Str((*code).into()));
        gm.insert("label", Value::Str(g.zh_title().into()));
        gm.insert("color", Value::Str((*hex).into()));
        gm.insert("tradable", Value::Bool(*tradable));
        gm
    })
    .collect();

    let mut summary = Value::empty_map();
    summary.insert("ok", Value::Bool(check.ok()));
    summary.insert("total_items", Value::Int(check.total_items as i64));
    summary.insert("total_blueprints", Value::Int(check.total_blueprints as i64));
    summary.insert("covered_items", Value::Int(check.covered_items as i64));
    summary.insert("missing_count", Value::Int(check.missing_blueprints.len() as i64));
    summary.insert("orphan_count", Value::Int(check.orphan_blueprints.len() as i64));
    summary.insert("out_of_sync_count", Value::Int(check.out_of_sync.len() as i64));
    summary.insert("warning_count", Value::Int(check.errors.len() as i64));
    summary.insert("errors", Value::Seq(check.errors.iter().map(|e| Value::Str(e.clone())).collect()));

    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(true));
    out.insert("summary", summary);
    out.insert("taxonomy", Value::Seq(taxonomy_seq));
    out.insert("grades", Value::Seq(grades_seq));
    out.insert("items", Value::Seq(items_seq));
    out.insert("blueprints", Value::Seq(bps_seq));
    Ok(out)
}

fn is_def_potentially_tradable(def: &ItemDef) -> bool {
    match def.trade_policy {
        TradePolicy::AlwaysBound => false,
        TradePolicy::AlwaysTradable => true,
        TradePolicy::ByGradeBingPlus => def.fixed_grade.map(|g| g.is_tradable()).unwrap_or(true),
        TradePolicy::ByGemLevelMin { min_level } => match def.domain_ref {
            ItemDomainRef::Gem { level, .. } => level >= min_level,
            _ => true,
        },
    }
}
