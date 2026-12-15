//! CI & startup bidirectional referential integrity validator for `GameData::items` (`ItemCatalog`).
//!
//! Guarantees zero duplicate IDs/aliases, strict storage/stack & Tiangan Bing+ trade coherence,
//! valid map/activity source references, and 1:1 closure across all 7 specialized domain tables.

use std::collections::{HashMap, HashSet};

use crate::item_schema::{
    is_valid_category_pair, validate_item_categories, BindPolicy, ItemDef, ItemDomainRef,
    StorageMode, TradePolicy,
};
use crate::schema::{EnlightenmentSchool, GemKind, Grade};
use crate::validate::DataValidationError;
use crate::GameData;

const TABLE: &str = "items/*.toml";
const ALIAS_TABLE: &str = "items/legacy_aliases.toml";

fn err(errors: &mut Vec<DataValidationError>, table: &'static str, msg: impl Into<String>) {
    errors.push(DataValidationError::new(table, msg));
}

fn check_item_scalars(
    item: &ItemDef,
    data: &GameData,
    all_map_ids: &HashSet<&str>,
    activity_ids: &HashSet<&str>,
    errors: &mut Vec<DataValidationError>,
) {
    let id = item.id.as_str();
    if item.name.trim().is_empty()
        || item.description.trim().is_empty()
        || item.icon_asset_id.trim().is_empty()
    {
        err(errors, TABLE, format!("Item '{id}' has blank name, description, or icon_asset_id"));
    }
    if !is_valid_category_pair(item.category, item.sub_category) {
        err(
            errors,
            TABLE,
            format!("Item '{id}' has mismatched category pair ({:?}, {:?})", item.category, item.sub_category),
        );
    }
    match item.storage_mode {
        StorageMode::UniqueInstance if item.max_stack != 1 => {
            err(errors, TABLE, format!("UniqueInstance item '{id}' must have max_stack == 1 (got {})", item.max_stack));
        }
        StorageMode::Stackable if item.max_stack < 2 => {
            err(errors, TABLE, format!("Stackable item '{id}' must have max_stack >= 2 (got {})", item.max_stack));
        }
        StorageMode::CurrencyLedger if item.max_stack != 1 => {
            err(errors, TABLE, format!("CurrencyLedger item '{id}' must have max_stack == 1 (got {})", item.max_stack));
        }
        _ => {}
    }
    match item.trade_policy {
        TradePolicy::AlwaysTradable => {
            if let Some(g) = item.fixed_grade {
                if !g.is_tradable() {
                    err(errors, TABLE, format!("Item '{id}' violates Bing+ trade redline: fixed_grade {:?} cannot be AlwaysTradable", g));
                }
            }
        }
        TradePolicy::AlwaysBound if item.bind_policy == BindPolicy::Unbound => {
            err(errors, TABLE, format!("AlwaysBound item '{id}' cannot use BindPolicy::Unbound"));
        }
        TradePolicy::ByGemLevelMin { min_level } if min_level != data.gems.tradable_min_level => {
            err(
                errors,
                TABLE,
                format!("Gem item '{id}' min_level {min_level} != gems.toml tradable_min_level {}", data.gems.tradable_min_level),
            );
        }
        _ => {}
    }
    for mid in &item.source_maps {
        if !all_map_ids.contains(mid.as_str()) {
            err(errors, TABLE, format!("Item '{id}' references unknown source map '{mid}'"));
        }
    }
    for aid in &item.source_activities {
        if !activity_ids.contains(aid.as_str()) {
            err(errors, TABLE, format!("Item '{id}' references unknown source activity '{aid}'"));
        }
    }
}

/// Validate the complete unified [`crate::ItemCatalog`] against all specialized game tables.
pub fn validate_item_catalog(
    data: &GameData,
    all_map_ids: &HashSet<&str>,
    activity_ids: &HashSet<&str>,
    errors: &mut Vec<DataValidationError>,
) {
    validate_item_categories(&data.items.categories, errors);

    let app_slots: HashMap<&str, _> = data.equipment_appearances.appearances.iter().map(|a| (a.id.as_str(), a.slot)).collect();
    let art_ids: HashSet<&str> = data.artifacts.artifacts.iter().map(|a| a.id.as_str()).collect();
    let gem_kinds: HashSet<GemKind> = data.gems.gems.iter().map(|g| g.kind).collect();
    let enl_schools: HashSet<EnlightenmentSchool> = data.enlightenment.schools.iter().map(|s| s.school).collect();
    let med_map: HashMap<&str, &crate::MedicineSpec> = data.medicines.medicines.iter().map(|m| (m.id.as_str(), m)).collect();
    let mat_ids: HashSet<&str> = data.equipment.crafting_materials.iter().map(|m| m.id.as_str()).collect();
    let pet_low_skills: HashSet<&str> = data.pet_skills.general_families.iter().map(|f| f.low.id.as_str()).collect();

    let mut seen_ids: HashSet<&str> = HashSet::with_capacity(data.items.items.len());
    let mut seen_apps: HashSet<&str> = HashSet::new();
    let mut seen_arts: HashSet<&str> = HashSet::new();
    let mut seen_gems: HashSet<(GemKind, u8)> = HashSet::new();
    let mut seen_enl: HashSet<(EnlightenmentSchool, Grade)> = HashSet::new();
    let mut seen_meds: HashSet<&str> = HashSet::new();
    let mut seen_mats: HashSet<&str> = HashSet::new();
    let mut seen_books: HashSet<&str> = HashSet::new();
    let mut singletons: HashMap<&'static str, usize> = HashMap::new();

    for item in &data.items.items {
        let id = item.id.as_str();
        if !seen_ids.insert(id) {
            err(errors, TABLE, format!("Duplicate canonical ItemDefId '{id}'"));
        }
        check_item_scalars(item, data, all_map_ids, activity_ids, errors);

        match &item.domain_ref {
            ItemDomainRef::Equipment { appearance_id, slot } => {
                if item.icon_asset_id != *appearance_id {
                    err(
                        errors,
                        TABLE,
                        format!(
                            "Equipment item '{id}' must bind icon_asset_id 1:1 to its appearance_id '{appearance_id}' (got '{}')",
                            item.icon_asset_id
                        ),
                    );
                }
                match app_slots.get(appearance_id.as_str()) {
                    None => err(errors, TABLE, format!("Item '{id}' references unknown appearance_id '{appearance_id}'")),
                    Some(exp) if exp != slot => err(errors, TABLE, format!("Item '{id}' slot {:?} mismatches appearance '{appearance_id}' slot {:?}", slot, exp)),
                    _ => {}
                }
                if !seen_apps.insert(appearance_id.as_str()) {
                    err(errors, TABLE, format!("Duplicate item definition for equipment appearance '{appearance_id}'"));
                }
            }
            ItemDomainRef::Artifact { artifact_id } => {
                if !art_ids.contains(artifact_id.as_str()) {
                    err(errors, TABLE, format!("Item '{id}' references unknown artifact_id '{artifact_id}'"));
                }
                if !seen_arts.insert(artifact_id.as_str()) {
                    err(errors, TABLE, format!("Duplicate item definition for artifact '{artifact_id}'"));
                }
            }
            ItemDomainRef::Gem { gem_kind, level } => {
                if !gem_kinds.contains(gem_kind) || *level == 0 || *level > data.gems.max_potential_level {
                    err(errors, TABLE, format!("Item '{id}' has invalid gem ref ({:?}, lv {})", gem_kind, level));
                }
                if !seen_gems.insert((*gem_kind, *level)) {
                    err(errors, TABLE, format!("Duplicate item definition for gem ({:?}, lv {})", gem_kind, level));
                }
            }
            ItemDomainRef::EnlightenmentStone { school, grade } => {
                if !enl_schools.contains(school) {
                    err(errors, TABLE, format!("Item '{id}' references unknown enlightenment school {:?}", school));
                }
                if item.fixed_grade != Some(*grade) {
                    err(errors, TABLE, format!("Enlightenment item '{id}' fixed_grade {:?} != domain_ref {:?}", item.fixed_grade, grade));
                }
                if !seen_enl.insert((*school, *grade)) {
                    err(errors, TABLE, format!("Duplicate enlightenment stone ({:?}, {:?})", school, grade));
                }
            }
            ItemDomainRef::Medicine { medicine_id, category } => {
                match med_map.get(medicine_id.as_str()) {
                    None => err(errors, TABLE, format!("Item '{id}' references unknown medicine_id '{medicine_id}'")),
                    Some(spec) if spec.category != *category || item.fixed_grade != Some(spec.grade) => {
                        err(errors, TABLE, format!("Medicine item '{id}' mismatches medicines.toml '{medicine_id}' category/grade"));
                    }
                    _ => {}
                }
                if !seen_meds.insert(medicine_id.as_str()) {
                    err(errors, TABLE, format!("Duplicate item definition for medicine '{medicine_id}'"));
                }
            }
            ItemDomainRef::CraftingMaterial { material_id } => {
                if !mat_ids.contains(material_id.as_str()) {
                    err(errors, TABLE, format!("Item '{id}' references unknown crafting material '{material_id}'"));
                }
                if !seen_mats.insert(material_id.as_str()) {
                    err(errors, TABLE, format!("Duplicate item definition for crafting material '{material_id}'"));
                }
            }
            ItemDomainRef::PetSkillBook { skill_id } => {
                if !pet_low_skills.contains(skill_id.as_str()) {
                    err(errors, TABLE, format!("Item '{id}' references unknown low-tier pet skill '{skill_id}'"));
                }
                if !seen_books.insert(skill_id.as_str()) {
                    err(errors, TABLE, format!("Duplicate pet book definition for skill '{skill_id}'"));
                }
            }
            ItemDomainRef::SpiritAnchorJade => {
                *singletons.entry("spirit_anchor_jade").or_insert(0) += 1;
                if item.fixed_grade != Some(Grade::Jia) {
                    err(errors, TABLE, format!("SpiritAnchorJade item '{id}' must have fixed_grade == Grade::Jia"));
                }
            }
            ItemDomainRef::BurnRenewalElixir => *singletons.entry("burn_renewal_elixir").or_insert(0) += 1,
            ItemDomainRef::PetUpgradePill => *singletons.entry("pet_upgrade_pill").or_insert(0) += 1,
            ItemDomainRef::PetWashPill => *singletons.entry("pet_wash_pill").or_insert(0) += 1,
            ItemDomainRef::PetCaptureTool { bonus_bps, bing_plus_bonus_bps } => {
                if *bonus_bps == 0 || u32::from(*bonus_bps) + u32::from(*bing_plus_bonus_bps) > 10_000 {
                    err(errors, TABLE, format!("PetCaptureTool item '{id}' has invalid bonus bps"));
                }
            }
            ItemDomainRef::PetLureIncense { duration_secs, bonus_bps } => {
                if *duration_secs == 0 || *bonus_bps == 0 || *bonus_bps > 10_000 {
                    err(errors, TABLE, format!("PetLureIncense item '{id}' has invalid duration or bonus bps"));
                }
            }
            ItemDomainRef::VigorTalisman { restore_vigor } => {
                if *restore_vigor == 0 || *restore_vigor > 500 {
                    err(errors, TABLE, format!("VigorTalisman item '{id}' has invalid restore_vigor {restore_vigor}"));
                }
                if item.fixed_grade.map(|g| !g.is_tradable()).unwrap_or(true) {
                    err(errors, TABLE, format!("VigorTalisman item '{id}' must have Bing+ tradable fixed_grade"));
                }
            }
            ItemDomainRef::LifeCraftMaterial { material_id } => {
                if material_id.trim().is_empty() {
                    err(errors, TABLE, format!("LifeCraftMaterial item '{id}' has empty material_id"));
                }
            }
            ItemDomainRef::ArtifactEssence { charge_gain, .. } => {
                if *charge_gain == 0 || *charge_gain > data.artifacts.max_charges {
                    err(errors, TABLE, format!("ArtifactEssence item '{id}' has invalid charge_gain {charge_gain}"));
                }
            }
            ItemDomainRef::SalvageDust => *singletons.entry("salvage_dust").or_insert(0) += 1,
            ItemDomainRef::Container { container_id } if container_id.trim().is_empty() => {
                err(errors, TABLE, format!("Container item '{id}' has empty container_id"));
            }
            ItemDomainRef::Currency { ledger_key } if ledger_key.trim().is_empty() => {
                err(errors, TABLE, format!("Currency item '{id}' has empty ledger_key"));
            }
            ItemDomainRef::Container { .. } | ItemDomainRef::Currency { .. } => {}
        }
    }

    // Reverse 1:1 closure checks: every specialized table entity MUST have a master ItemDef
    for app in &data.equipment_appearances.appearances {
        if !seen_apps.contains(app.id.as_str()) {
            err(errors, TABLE, format!("Equipment appearance '{}' missing master ItemDef", app.id));
        }
    }
    for art in &data.artifacts.artifacts {
        if !seen_arts.contains(art.id.as_str()) {
            err(errors, TABLE, format!("Artifact '{}' missing master ItemDef", art.id));
        }
    }
    for gem in &data.gems.gems {
        for lvl in 1..=data.gems.max_potential_level {
            if !seen_gems.contains(&(gem.kind, lvl)) {
                err(errors, TABLE, format!("Gem ({:?}, lv {lvl}) missing master ItemDef", gem.kind));
            }
        }
    }
    for sc in &data.enlightenment.schools {
        for g in Grade::all() {
            if !seen_enl.contains(&(sc.school, g)) {
                err(errors, TABLE, format!("Enlightenment stone ({:?}, {:?}) missing master ItemDef", sc.school, g));
            }
        }
    }
    for med in &data.medicines.medicines {
        if !seen_meds.contains(med.id.as_str()) {
            err(errors, TABLE, format!("Medicine '{}' missing master ItemDef", med.id));
        }
    }
    for mat in &data.equipment.crafting_materials {
        if !seen_mats.contains(mat.id.as_str()) {
            err(errors, TABLE, format!("Crafting material '{}' missing master ItemDef", mat.id));
        }
    }
    for fam in &data.pet_skills.general_families {
        if !seen_books.contains(fam.low.id.as_str()) {
            err(errors, TABLE, format!("Pet skill book for '{}' missing master ItemDef", fam.low.id));
        }
    }
    for key in ["spirit_anchor_jade", "burn_renewal_elixir", "pet_upgrade_pill", "pet_wash_pill", "salvage_dust"] {
        let count = singletons.get(key).copied().unwrap_or(0);
        if count != 1 {
            err(errors, TABLE, format!("Expected exactly 1 singleton master ItemDef for '{key}', got {count}"));
        }
    }

    // Legacy aliases uniqueness, non-collision, and valid target checks
    let mut seen_aliases: HashSet<&str> = HashSet::with_capacity(data.items.aliases.len());
    for al in &data.items.aliases {
        let lid = al.legacy_id.as_str();
        if lid.trim().is_empty() || !seen_aliases.insert(lid) {
            err(errors, ALIAS_TABLE, format!("Blank or duplicate legacy alias '{lid}'"));
        }
        if seen_ids.contains(lid) {
            err(errors, ALIAS_TABLE, format!("Legacy alias '{lid}' collides with canonical ItemDefId"));
        }
        if !seen_ids.contains(al.target_id.as_str()) {
            err(errors, ALIAS_TABLE, format!("Legacy alias '{lid}' targets unknown ItemDefId '{}'", al.target_id));
        }
    }
}
