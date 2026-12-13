//! Blueprint discovery, inheritance (`extends`), dye application, validation, and scaffolding.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use super::data::{parse_yaml, Value};
use super::palette::dye_presets;

pub const ALL_CATEGORIES: &[&str] = &["character", "npc", "creature", "mount", "item", "scene", "vfx", "external"];

pub fn category_subdir(cat: &str) -> &'static str {
    match cat {
        "character" => "characters",
        "npc" => "npcs",
        "creature" => "creatures",
        "mount" => "mounts",
        "item" => "items",
        "scene" => "scenes",
        "vfx" => "vfx",
        "external" => "custom",
        _ => "custom",
    }
}

pub fn options_catalog() -> Value {
    let mut m = Value::empty_map();
    let list = |arr: &[&str]| Value::Seq(arr.iter().map(|s| Value::Str((*s).into())).collect());
    m.insert("categories", list(ALL_CATEGORIES));
    m.insert("hair_styles", list(&["high_ponytail", "twin_buns", "dragon_crown", "taoist_bun", "merchant_cap", "warrior_knot"]));
    m.insert("eye_styles", list(&["heroic", "cute", "wise"]));
    m.insert("brow_styles", list(&["heroic", "gentle", "stern", "elder"]));
    m.insert("mouth_styles", list(&["smile", "determined", "calm", "hidden"]));
    m.insert("beards", list(&["none", "long_beard", "short_beard", "mustache"]));
    m.insert("outfit_styles", list(&["warrior", "robe", "fairy", "dragon", "elder", "merchant", "apron"]));
    m.insert("back_accessories", list(&["ribbons", "cape", "halo", "sword_sheath", "none"]));
    m.insert("weapons", list(&["sword", "spear", "fan", "staff", "saber", "chakram", "bow", "hammer", "whisk", "ingot_prop", "none"]));
    m.insert("creature_archetypes", list(&["paopao", "linghu", "turtle", "dragon_baby", "golem"]));
    m.insert("mount_archetypes", list(&["flying_sword", "spirit_gourd", "cloud_crane", "jade_qilin"]));
    m.insert("item_types", list(&["sword", "spear", "fan", "staff", "saber", "chakram", "bow", "hammer", "whisk", "gourd", "chest", "ingot", "crystal", "pendant", "donghuang_bell", "scroll", "armor", "peach", "helmet", "necklace", "belt", "boots", "gem", "taixu_jade", "vase", "mirror", "bell_spirit", "chalice", "seal", "drum", "lotus", "lamp", "banner", "shield", "pill_bottle"]));
    m.insert("scene_types", list(&["pavilion", "peach_tree", "pine_tree", "lantern_post", "portal", "stall", "rock_cluster", "tile_ground", "alchemy_furnace", "bamboo_grove", "coral_pillar", "sword_stele", "thunder_pillar", "ice_altar", "lava_altar", "guild_statue", "guild_banner"]));
    m.insert("vfx_types", list(&["fire_lotus", "sword_rain", "heal_aura", "seal_talisman", "lightning_strike", "buff_shield", "buff_burn", "buff_antiheal", "buff_atk_def", "triple_slash", "soul_maze", "ice_freeze", "revive_lotus"]));
    m.insert("rarities", list(&["common", "uncommon", "rare", "epic", "legendary", "grade_c", "grade_b", "grade_a", "grade_s", "potential_ignited"]));
    m
}

pub fn dye_presets_value() -> Value {
    let mut m = Value::empty_map();
    for (name, colors) in dye_presets() {
        let mut cm = Value::empty_map();
        for (k, v) in colors {
            cm.insert(k, Value::Str(v));
        }
        m.insert(name, cm);
    }
    m
}

pub fn discover_blueprints(assets_dir: &Path) -> BTreeMap<String, PathBuf> {
    let mut found = BTreeMap::new();
    collect_blueprints(assets_dir, &mut found);
    found
}

fn collect_blueprints(dir: &Path, out: &mut BTreeMap<String, PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else { return; };
    let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            if matches!(
                p.file_name().and_then(|s| s.to_str()),
                Some("audio") | Some("maps") | Some("maps_ext") | Some("meshes") | Some("ui")
            ) {
                continue;
            }
            collect_blueprints(&p, out);
            continue;
        }
        let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
        if !matches!(ext.as_str(), "yaml" | "yml" | "json") {
            continue;
        }
        let fname = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if fname.starts_with("batch_") {
            continue;
        }
        if let Ok(text) = fs::read_to_string(&p) {
            if let Ok(val) = parse_yaml(&text) {
                if let (Some(id), Some(cat)) = (val.get("id").and_then(|v| v.as_str()), val.get("category").and_then(|v| v.as_str())) {
                    if cat != "audio" && cat != "map" && cat != "ui" {
                        out.insert(id.to_string(), p);
                    }
                }
            }
        }
    }
}

pub fn resolve_blueprint_path(target: &str, assets_dir: &Path) -> Result<PathBuf, String> {
    let p = PathBuf::from(target);
    if p.is_file() {
        return Ok(p.canonicalize().unwrap_or(p));
    }
    let rel = assets_dir.join(target);
    if rel.is_file() {
        return Ok(rel.canonicalize().unwrap_or(rel));
    }
    let catalog = discover_blueprints(assets_dir);
    if let Some(found) = catalog.get(target) {
        return Ok(found.canonicalize().unwrap_or_else(|_| found.clone()));
    }
    for (aid, path) in catalog {
        if aid == target || path.file_stem().and_then(|s| s.to_str()) == Some(target) {
            return Ok(path.canonicalize().unwrap_or(path));
        }
    }
    Err(format!("Blueprint not found: '{target}' in {}", assets_dir.display()))
}

pub fn resolve_inline_blueprint(raw: &Value, assets_dir: &Path) -> Result<Value, String> {
    let mut seen = BTreeSet::new();
    resolve_value_with_extends(raw, assets_dir, None, &mut seen)
}

pub fn load_blueprint(target: &str, assets_dir: &Path) -> Result<(Value, PathBuf), String> {
    let path = resolve_blueprint_path(target, assets_dir)?;
    let mut seen = BTreeSet::new();
    let val = load_path_recursive(&path, assets_dir, &mut seen)?;
    Ok((val, path))
}

fn load_path_recursive(path: &Path, assets_dir: &Path, seen: &mut BTreeSet<PathBuf>) -> Result<Value, String> {
    let canon = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    if !seen.insert(canon.clone()) {
        return Err(format!("Circular blueprint inheritance detected at {}", canon.display()));
    }
    let text = fs::read_to_string(&canon).map_err(|e| format!("Read {}: {e}", canon.display()))?;
    let raw = parse_yaml(&text)?;
    resolve_value_with_extends(&raw, assets_dir, canon.parent(), seen)
}

fn resolve_value_with_extends(
    raw: &Value,
    assets_dir: &Path,
    base_dir: Option<&Path>,
    seen: &mut BTreeSet<PathBuf>,
) -> Result<Value, String> {
    let mut merged = if let Some(ext) = raw.get("extends").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
        let parent_path = if let Some(bd) = base_dir {
            let cand = bd.join(ext);
            if cand.is_file() { cand } else { resolve_blueprint_path(ext, assets_dir)? }
        } else {
            resolve_blueprint_path(ext, assets_dir)?
        };
        let parent_val = load_path_recursive(&parent_path, assets_dir, seen)?;
        let mut child = raw.clone();
        child.remove("extends");
        parent_val.deep_merge(&child)
    } else {
        raw.clone()
    };

    // Apply dye_preset while preserving explicit child palette overrides
    if let Some(preset_name) = merged.get("dye_preset").and_then(|v| v.as_str()).map(|s| s.to_string()) {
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

    Ok(merged)
}

pub fn validate_blueprint(bp: &Value) -> Vec<String> {
    let mut errs = Vec::new();
    let id = bp.get("id").and_then(|v| v.as_str()).unwrap_or("");
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        errs.push("id: must match ^[a-zA-Z0-9_-]+$".into());
    }
    if bp.get("name").and_then(|v| v.as_str()).unwrap_or("").is_empty() {
        errs.push("name: required non-empty string".into());
    }
    let cat = bp.get("category").and_then(|v| v.as_str()).unwrap_or("");
    if !ALL_CATEGORIES.contains(&cat) {
        errs.push(format!("category: must be one of {:?}", ALL_CATEGORIES));
    }
    if let Some(r) = bp.get("render") {
        if let Some(sz) = r.get("frame_size").and_then(|v| v.as_i64()) {
            if !(32..=1024).contains(&sz) {
                errs.push("render.frame_size: must be between 32 and 1024".into());
            }
        }
        if let Some(dirs) = r.get("directions").and_then(|v| v.as_i64()) {
            if !matches!(dirs, 1 | 4 | 8) {
                errs.push("render.directions: must be 1, 4, or 8".into());
            }
        }
    }
    errs
}

pub fn save_blueprint(bp: &Value, path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let text = if path.extension().and_then(|s| s.to_str()) == Some("json") {
        bp.to_json_pretty() + "\n"
    } else {
        bp.to_yaml()
    };
    fs::write(path, text).map_err(|e| e.to_string())
}

pub fn scaffold_blueprint(
    category: &str,
    asset_id: &str,
    name: &str,
    template: Option<&str>,
    dye: Option<&str>,
) -> Result<Value, String> {
    let mut bp = Value::empty_map();
    bp.insert("id", Value::Str(asset_id.into()));
    bp.insert("name", Value::Str(name.into()));
    bp.insert("category", Value::Str(category.into()));

    match category {
        "character" => {
            bp.insert("description", Value::Str(format!("精品国风仙侠主角 — {name}")));
            bp.insert("dye_preset", Value::Str(dye.unwrap_or("qingyun").into()));
            let mut pal = Value::empty_map();
            pal.insert("skin", Value::Str("#FCE0CA".into()));
            pal.insert("hair", Value::Str("#262130".into()));
            pal.insert("eye", Value::Str("#2B568A".into()));
            bp.insert("palette", pal);

            let mut app = Value::empty_map();
            app.insert("hair_style", Value::Str(template.unwrap_or("high_ponytail").into()));
            app.insert("eye_style", Value::Str("heroic".into()));
            app.insert("brow_style", Value::Str("heroic".into()));
            app.insert("mouth_style", Value::Str("smile".into()));
            app.insert("beard", Value::Str("none".into()));
            bp.insert("appearance", app);

            let mut out = Value::empty_map();
            out.insert("style", Value::Str("warrior".into()));
            out.insert("pauldrons", Value::Bool(true));
            out.insert("wide_sleeves", Value::Bool(false));
            out.insert("back_accessory", Value::Str("ribbons".into()));
            bp.insert("outfit", out);

            let mut wpn = Value::empty_map();
            wpn.insert("type", Value::Str("sword".into()));
            wpn.insert("scale", Value::Float(1.05));
            wpn.insert("glow", Value::Float(0.65));
            bp.insert("weapon", wpn);

            bp.insert("animations", Value::Seq(["idle", "walk", "attack", "cast", "hit", "dead"].iter().map(|s| Value::Str((*s).into())).collect()));
            let mut ren = Value::empty_map();
            ren.insert("frame_size", Value::Int(160));
            ren.insert("directions", Value::Int(8));
            ren.insert("pitch_deg", Value::Int(25));
            ren.insert("ssaa", Value::Int(2));
            ren.insert("outline_px", Value::Float(1.1));
            bp.insert("render", ren);
        }
        "npc" => {
            bp.insert("description", Value::Str(format!("城镇功能 NPC — {name}")));
            bp.insert("dye_preset", Value::Str(dye.unwrap_or("liujin").into()));
            let mut app = Value::empty_map();
            app.insert("hair_style", Value::Str(template.unwrap_or("taoist_bun").into()));
            app.insert("eye_style", Value::Str("wise".into()));
            app.insert("brow_style", Value::Str("elder".into()));
            app.insert("mouth_style", Value::Str("calm".into()));
            app.insert("beard", Value::Str("long_beard".into()));
            bp.insert("appearance", app);
            let mut out = Value::empty_map();
            out.insert("style", Value::Str("elder".into()));
            out.insert("wide_sleeves", Value::Bool(true));
            out.insert("back_accessory", Value::Str("halo".into()));
            bp.insert("outfit", out);
            let mut wpn = Value::empty_map();
            wpn.insert("type", Value::Str("whisk".into()));
            bp.insert("weapon", wpn);
            bp.insert("animations", Value::Seq(vec![Value::Str("idle".into()), Value::Str("talk".into())]));
            let mut ren = Value::empty_map();
            ren.insert("frame_size", Value::Int(160));
            ren.insert("directions", Value::Int(4));
            ren.insert("pitch_deg", Value::Int(25));
            ren.insert("ssaa", Value::Int(2));
            ren.insert("outline_px", Value::Float(1.1));
            bp.insert("render", ren);
        }
        "creature" => {
            bp.insert("description", Value::Str(format!("仙侠灵兽 / 召唤兽 — {name}")));
            let mut cr = Value::empty_map();
            cr.insert("archetype", Value::Str(template.unwrap_or("paopao").into()));
            bp.insert("creature", cr);
            bp.insert("animations", Value::Seq(["idle", "walk", "attack", "hit", "dead"].iter().map(|s| Value::Str((*s).into())).collect()));
            let mut ren = Value::empty_map();
            ren.insert("frame_size", Value::Int(160));
            ren.insert("directions", Value::Int(8));
            ren.insert("pitch_deg", Value::Int(25));
            ren.insert("ssaa", Value::Int(2));
            ren.insert("outline_px", Value::Float(1.1));
            bp.insert("render", ren);
        }
        "mount" => {
            bp.insert("description", Value::Str(format!("现代国风仙侠坐骑 — {name}")));
            let mut mt = Value::empty_map();
            mt.insert("archetype", Value::Str(template.unwrap_or("flying_sword").into()));
            bp.insert("mount", mt);
            bp.insert("animations", Value::Seq(["idle", "walk", "sprint"].iter().map(|s| Value::Str((*s).into())).collect()));
            let mut ren = Value::empty_map();
            ren.insert("frame_size", Value::Int(160));
            ren.insert("directions", Value::Int(8));
            ren.insert("pitch_deg", Value::Int(25));
            ren.insert("ssaa", Value::Int(2));
            ren.insert("outline_px", Value::Float(1.1));
            bp.insert("render", ren);
        }
        "item" => {
            bp.insert("description", Value::Str(format!("国风仙侠道具 — {name}")));
            let mut it = Value::empty_map();
            it.insert("type", Value::Str(template.unwrap_or("gourd").into()));
            it.insert("rarity", Value::Str("epic".into()));
            bp.insert("item", it);
            bp.insert("animations", Value::Seq(vec![Value::Str("idle".into())]));
            let mut ren = Value::empty_map();
            ren.insert("frame_size", Value::Int(128));
            ren.insert("directions", Value::Int(1));
            ren.insert("pitch_deg", Value::Int(20));
            ren.insert("ssaa", Value::Int(2));
            ren.insert("outline_px", Value::Float(1.1));
            bp.insert("render", ren);
        }
        "scene" => {
            bp.insert("description", Value::Str(format!("2.5D 国风地图物件 — {name}")));
            let mut sc = Value::empty_map();
            sc.insert("type", Value::Str(template.unwrap_or("pavilion").into()));
            bp.insert("scene", sc);
            bp.insert("animations", Value::Seq(vec![Value::Str("idle".into())]));
            let mut ren = Value::empty_map();
            ren.insert("frame_size", Value::Int(192));
            ren.insert("directions", Value::Int(1));
            ren.insert("pitch_deg", Value::Int(26));
            ren.insert("ssaa", Value::Int(2));
            ren.insert("outline_px", Value::Float(1.15));
            bp.insert("render", ren);
        }
        "vfx" => {
            bp.insert("description", Value::Str(format!("独立回合制技能特效 — {name}")));
            let mut vf = Value::empty_map();
            vf.insert("type", Value::Str(template.unwrap_or("fire_lotus").into()));
            vf.insert("frames", Value::Int(8));
            vf.insert("fps", Value::Int(10));
            bp.insert("vfx", vf);
            let mut ren = Value::empty_map();
            ren.insert("frame_size", Value::Int(160));
            ren.insert("directions", Value::Int(1));
            ren.insert("pitch_deg", Value::Int(28));
            ren.insert("ssaa", Value::Int(2));
            ren.insert("outline_px", Value::Float(0.0));
            ren.insert("shadow", Value::Bool(false));
            bp.insert("render", ren);
        }
        _ => return Err(format!("Unsupported category '{category}'")),
    }
    Ok(bp)
}
