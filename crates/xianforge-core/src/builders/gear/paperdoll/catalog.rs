//! Single-Source-of-Truth Guofeng 3D Equipment Appearance Catalog.
//!
//! Directly embeds and parses `crates/game-data/data/equipment_appearances.toml` via zero-dependency
//! pure-Rust slicing (`&'static str` views into the embedded TOML, cached in `OnceLock`),
//! guaranteeing 100% zero-drift parity across 52+ equipment sets (312+ pieces) and canonical
//! four-archetype weapons (剑/枪/珠/折扇).

use std::collections::HashMap;
use std::sync::OnceLock;

use super::{PaperDollPieceSpec, PaperDollSlot, PaperDollTier};

const EMBEDDED_APPEARANCES_TOML: &str =
    include_str!("../../../../../game-data/data/equipment_appearances.toml");

/// Canonical four-archetype player weapon classification in `xianforge-core`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PaperDollWeaponType {
    Sword,
    Spear,
    Orb,
    Fan,
}

impl PaperDollWeaponType {
    pub const fn all() -> [Self; 4] {
        [Self::Sword, Self::Spear, Self::Orb, Self::Fan]
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Sword => "sword",
            Self::Spear => "spear",
            Self::Orb => "orb",
            Self::Fan => "fan",
        }
    }

    pub const fn zh_name(self) -> &'static str {
        match self {
            Self::Sword => "剑",
            Self::Spear => "枪",
            Self::Orb => "珠",
            Self::Fan => "折扇",
        }
    }

    pub fn from_str_flex(s: &str) -> Option<Self> {
        let low = s.trim().to_ascii_lowercase();
        if low == "sword" || low.starts_with("sword_") || low == "剑" {
            Some(Self::Sword)
        } else if low == "spear" || low.starts_with("spear_") || low == "枪" {
            Some(Self::Spear)
        } else if low == "orb" || low.starts_with("orb_") || low == "珠" {
            Some(Self::Orb)
        } else if low == "fan" || low.starts_with("fan_") || low == "折扇" {
            Some(Self::Fan)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuiltinAppearanceDef {
    pub id: &'static str,
    pub slot: PaperDollSlot,
    pub name: &'static str,
    pub set_name: &'static str,
    pub style_tag: &'static str,
    pub weapon_type: Option<PaperDollWeaponType>,
    pub visual_preset: &'static str,
    pub primary_color: &'static str,
    pub secondary_color: &'static str,
    pub accent_color: &'static str,
}

impl BuiltinAppearanceDef {
    pub fn to_piece(self, grade: PaperDollTier, burn_active: bool) -> PaperDollPieceSpec {
        PaperDollPieceSpec {
            slot: self.slot,
            appearance_id: self.id.to_string(),
            visual_preset: self.visual_preset.to_string(),
            primary_color: self.primary_color.to_string(),
            secondary_color: self.secondary_color.to_string(),
            accent_color: self.accent_color.to_string(),
            grade,
            burn_active,
        }
    }
}

/// Aggregated metadata for one complete equipment set (`style_tag`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuiltinStyleSetMeta {
    pub style_tag: &'static str,
    pub set_name: &'static str,
    pub weapon_type: PaperDollWeaponType,
    pub weapon_id: &'static str,
    pub primary_color: &'static str,
    pub accent_color: &'static str,
}

struct ParsedCatalog {
    defs: Vec<BuiltinAppearanceDef>,
    by_id: HashMap<&'static str, usize>,
    sets: Vec<BuiltinStyleSetMeta>,
}

fn parse_quoted_str(raw: &'static str) -> &'static str {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix('"') {
        if let Some(end) = rest.find('"') {
            return &rest[..end];
        }
    }
    trimmed.trim_matches('"')
}

fn parse_embedded_appearances() -> ParsedCatalog {
    let mut defs: Vec<BuiltinAppearanceDef> = Vec::new();
    let mut cur_id: &'static str = "";
    let mut cur_slot: Option<PaperDollSlot> = None;
    let mut cur_name: &'static str = "";
    let mut cur_set_name: &'static str = "";
    let mut cur_style: &'static str = "";
    let mut cur_wtype: Option<PaperDollWeaponType> = None;
    let mut cur_preset: &'static str = "";
    let mut cur_pri: &'static str = "#2E6A88";
    let mut cur_sec: &'static str = "#EDF5FA";
    let mut cur_acc: &'static str = "#E0B962";

    let flush = |defs: &mut Vec<BuiltinAppearanceDef>,
                 id: &mut &'static str,
                 slot: &mut Option<PaperDollSlot>,
                 name: &mut &'static str,
                 set_name: &mut &'static str,
                 style: &mut &'static str,
                 wtype: &mut Option<PaperDollWeaponType>,
                 preset: &mut &'static str,
                 pri: &mut &'static str,
                 sec: &mut &'static str,
                 acc: &mut &'static str| {
        if let (false, Some(sl)) = (id.is_empty(), *slot) {
            let inferred_wt = if sl == PaperDollSlot::Weapon {
                wtype.or_else(|| PaperDollWeaponType::from_str_flex(preset))
            } else {
                None
            };
            defs.push(BuiltinAppearanceDef {
                id: *id,
                slot: sl,
                name: *name,
                set_name: if set_name.is_empty() { *style } else { *set_name },
                style_tag: *style,
                weapon_type: inferred_wt,
                visual_preset: *preset,
                primary_color: *pri,
                secondary_color: *sec,
                accent_color: *acc,
            });
        }
        *id = "";
        *slot = None;
        *name = "";
        *set_name = "";
        *style = "";
        *wtype = None;
        *preset = "";
        *pri = "#2E6A88";
        *sec = "#EDF5FA";
        *acc = "#E0B962";
    };

    for raw_line in EMBEDDED_APPEARANCES_TOML.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line == "[[appearances]]" {
            flush(
                &mut defs,
                &mut cur_id,
                &mut cur_slot,
                &mut cur_name,
                &mut cur_set_name,
                &mut cur_style,
                &mut cur_wtype,
                &mut cur_preset,
                &mut cur_pri,
                &mut cur_sec,
                &mut cur_acc,
            );
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let key = k.trim();
            let val = parse_quoted_str(v);
            match key {
                "id" => cur_id = val,
                "slot" => cur_slot = PaperDollSlot::from_str_flex(val),
                "name" => cur_name = val,
                "set_name" => cur_set_name = val,
                "style_tag" => cur_style = val,
                "weapon_type" => cur_wtype = PaperDollWeaponType::from_str_flex(val),
                "visual_preset" => cur_preset = val,
                "primary_color" => cur_pri = val,
                "secondary_color" => cur_sec = val,
                "accent_color" => cur_acc = val,
                _ => {}
            }
        }
    }
    flush(
        &mut defs,
        &mut cur_id,
        &mut cur_slot,
        &mut cur_name,
        &mut cur_set_name,
        &mut cur_style,
        &mut cur_wtype,
        &mut cur_preset,
        &mut cur_pri,
        &mut cur_sec,
        &mut cur_acc,
    );

    let mut by_id = HashMap::with_capacity(defs.len());
    let mut set_order: Vec<&'static str> = Vec::new();
    let mut set_idx: HashMap<&'static str, usize> = HashMap::new();
    let mut sets: Vec<BuiltinStyleSetMeta> = Vec::new();

    for (i, d) in defs.iter().enumerate() {
        by_id.insert(d.id, i);
        let sidx = match set_idx.get(d.style_tag).copied() {
            Some(idx) => idx,
            None => {
                let idx = sets.len();
                set_idx.insert(d.style_tag, idx);
                set_order.push(d.style_tag);
                sets.push(BuiltinStyleSetMeta {
                    style_tag: d.style_tag,
                    set_name: d.set_name,
                    weapon_type: d.weapon_type.unwrap_or(PaperDollWeaponType::Sword),
                    weapon_id: "",
                    primary_color: d.primary_color,
                    accent_color: d.accent_color,
                });
                idx
            }
        };
        if d.slot == PaperDollSlot::Armor {
            sets[sidx].primary_color = d.primary_color;
            sets[sidx].accent_color = d.accent_color;
            if !d.set_name.is_empty() {
                sets[sidx].set_name = d.set_name;
            }
        }
        if d.slot == PaperDollSlot::Weapon {
            sets[sidx].weapon_id = d.id;
            if let Some(wt) = d.weapon_type {
                sets[sidx].weapon_type = wt;
            }
        }
    }
    let _ = set_order;

    ParsedCatalog { defs, by_id, sets }
}

fn catalog_cache() -> &'static ParsedCatalog {
    static CACHE: OnceLock<ParsedCatalog> = OnceLock::new();
    CACHE.get_or_init(parse_embedded_appearances)
}

pub fn builtin_appearances() -> &'static [BuiltinAppearanceDef] {
    &catalog_cache().defs
}

pub fn builtin_style_sets() -> &'static [BuiltinStyleSetMeta] {
    &catalog_cache().sets
}

pub fn find_builtin_appearance(id: &str) -> Option<BuiltinAppearanceDef> {
    let c = catalog_cache();
    c.by_id.get(id).map(|&idx| c.defs[idx])
}

pub fn resolve_builtin_appearance(
    id: &str,
    grade: PaperDollTier,
    burn_active: bool,
) -> Option<PaperDollPieceSpec> {
    find_builtin_appearance(id).map(|d| d.to_piece(grade, burn_active))
}

/// Convenience helper returning all 6 slots of any matching Guofeng equipment set by `style_tag`.
pub fn builtin_style_set(
    style_tag: &str,
    grade: PaperDollTier,
    burn_active: bool,
) -> Vec<PaperDollPieceSpec> {
    builtin_appearances()
        .iter()
        .filter(|a| a.style_tag == style_tag)
        .map(|a| a.to_piece(grade, burn_active))
        .collect()
}
