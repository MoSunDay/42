//! Pure-Rust Item Blueprint Scaffolder & Bidirectional `bound_item_def_ids` Synchronizer.
//!
//! Generates compact (< 0.6 KiB) standardized `assets/items/<id>.yaml` blueprints directly from
//! any canonical `ItemDefId` (existing in `ItemCatalog` or brand-new draft), compiles & validates
//! the resulting 3D mesh, and syncs `bound_item_def_ids` across disk blueprints.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use game_data::GameData;

use crate::builders::compile_blueprint;
use crate::core::blueprint::validate_blueprint;
use crate::core::data::parse_yaml;

use super::item_workshop::scan_disk_item_blueprints;

fn default_item_type_for(cat: &str, sub: &str) -> &'static str {
    match (cat, sub) {
        ("equipment", "weapon") => "sword",
        ("equipment", "helmet") => "helmet",
        ("equipment", "armor") => "armor",
        ("equipment", "necklace") => "necklace",
        ("equipment", "belt") => "belt",
        ("equipment", "boots") => "boots",
        ("artifact", _) => "vase",
        ("gem", _) => "gem",
        ("enlightenment", _) => "enlighten_orb",
        ("medicine", _) => "pill_bottle",
        ("material", "salvage_dust") => "salvage_dust",
        ("material", "apex_essence") => "spirit_essence",
        ("material", _) => "ore_ingot",
        ("treasure", "potential_anchor") => "taixu_jade",
        ("treasure", "burn_renewal") => "burn_renewal_elixir",
        ("treasure", _) => "pet_upgrade_pill",
        ("pet_book", _) => "skill_book",
        ("container", "gem_pouch") => "gem_pouch",
        ("container", _) => "chest",
        ("currency", "silver") => "ingot",
        ("currency", _) => "seal",
        _ => "gourd",
    }
}

/// Scaffold a standardized item YAML blueprint directly from an `ItemDefId` (existing or brand-new).
#[allow(clippy::too_many_arguments)]
pub fn scaffold_item_from_def_id(
    assets_dir: &Path,
    item_def_id: &str,
    asset_id_override: Option<&str>,
    item_type_override: Option<&str>,
    custom_name: Option<&str>,
    custom_category: Option<&str>,
    custom_sub_category: Option<&str>,
    overwrite: bool,
    dry_run: bool,
) -> Result<(String, PathBuf, String, xianforge_core::AssetModel), String> {
    let clean_def = item_def_id.trim();
    if clean_def.is_empty()
        || !clean_def.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    {
        return Err(format!("Invalid item_def_id '{clean_def}': must match ^[a-z0-9_]+$"));
    }
    let data = GameData::load_embedded().map_err(|e| format!("GameData load failed: {e}"))?;
    let def_opt = data.items.resolve(clean_def);

    let asset_id = asset_id_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| def_opt.map(|d| d.icon_asset_id.as_str()))
        .unwrap_or(clean_def)
        .to_string();
    let name = custom_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| def_opt.map(|d| d.name.as_str()))
        .unwrap_or(clean_def);
    let item_cat = custom_category
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| def_opt.map(|d| d.category.code()))
        .unwrap_or("material");
    let item_sub = custom_sub_category
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| def_opt.map(|d| d.sub_category.code()))
        .unwrap_or("regional_forge");
    let item_type = item_type_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| default_item_type_for(item_cat, item_sub));
    let desc = def_opt.map(|d| d.description.as_str()).unwrap_or("国风仙侠标准物品资产蓝图");

    let mut bound_ids: Vec<String> = data
        .items
        .items
        .iter()
        .filter(|d| d.icon_asset_id == asset_id)
        .map(|d| d.id.as_str().to_string())
        .collect();
    if !bound_ids.iter().any(|x| x == clean_def) {
        bound_ids.push(clean_def.to_string());
    }

    let yaml = format!(
        "id: {asset_id}\nname: {name}\ncategory: item\nitem_category: {item_cat}\nitem_sub_category: {item_sub}\nbound_item_def_ids: [{bound}]\ndescription: {desc}\npalette: {{ primary: \"#2B6CB0\", secondary: \"#E2E8F0\", accent: \"#E0B962\", weapon_glow: \"#67E8F9\" }}\nitem: {{ type: {item_type}, rarity: grade_a }}\nanimations: [idle]\nrender: {{ frame_size: 128, directions: 1, ssaa: 2 }}\n",
        bound = bound_ids.join(",")
    );

    let parsed = parse_yaml(&yaml)?;
    let errs = validate_blueprint(&parsed);
    if !errs.is_empty() {
        return Err(errs.join("; "));
    }
    let model = compile_blueprint(&parsed)?;
    let dest = assets_dir.join("items").join(format!("{asset_id}.yaml"));
    if dest.exists() && !overwrite && !dry_run {
        return Err(format!(
            "Blueprint '{}' already exists (pass overwrite=true / --overwrite to replace)",
            dest.display()
        ));
    }
    if !dry_run {
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::write(&dest, &yaml).map_err(|e| format!("Write {}: {e}", dest.display()))?;
    }
    Ok((asset_id, dest, yaml, model))
}

/// Audit & optionally write synchronized `bound_item_def_ids` across `assets/items/*.yaml`.
pub fn sync_item_blueprints(assets_dir: &Path, write: bool) -> Result<(usize, Vec<String>), String> {
    let data = GameData::load_embedded().map_err(|e| format!("GameData load failed: {e}"))?;
    let disk = scan_disk_item_blueprints(assets_dir);
    let mut by_icon: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for d in &data.items.items {
        by_icon.entry(d.icon_asset_id.clone()).or_default().push(d.id.as_str().to_string());
    }
    let mut changed = Vec::new();
    for (stem, bp) in &disk {
        let expected = by_icon.get(stem).cloned().unwrap_or_default();
        let cur_set: BTreeSet<&str> = bp.bound_item_def_ids.iter().map(String::as_str).collect();
        let exp_set: BTreeSet<&str> = expected.iter().map(String::as_str).collect();
        if !bp.has_bound_field || cur_set != exp_set {
            changed.push(stem.clone());
            if write {
                let raw = fs::read_to_string(&bp.path).map_err(|e| e.to_string())?;
                let bound_line = format!("bound_item_def_ids: [{}]", expected.join(","));
                let mut lines: Vec<String> = raw
                    .lines()
                    .filter(|l| !l.starts_with("bound_item_def_ids:"))
                    .map(str::to_string)
                    .collect();
                if let Some(pos) = lines.iter().position(|l| l.starts_with("item_sub_category:")) {
                    lines.insert(pos + 1, bound_line);
                } else {
                    lines.push(bound_line);
                }
                fs::write(&bp.path, lines.join("\n") + "\n").map_err(|e| e.to_string())?;
            }
        }
    }
    Ok((disk.len(), changed))
}
