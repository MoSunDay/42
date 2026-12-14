//! Startup static foreign-key, DAG acyclicity, and Craft->Identify redline validator for `loot_tables.toml`.

use std::collections::{HashMap, HashSet};

use crate::{
    ContainerMode, DataValidationError, GameData, Grade, ItemCategory, ItemDomainRef,
    LootEntrySpec, LootTableSpec, MAX_BATCH_OPEN_QTY,
};

fn is_valid_loot_slug(id: &str) -> bool {
    let bytes = id.as_bytes();
    if bytes.len() < 3 || bytes.len() > 64 {
        return false;
    }
    if !bytes[0].is_ascii_lowercase() {
        return false;
    }
    bytes
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_')
}

/// Validates all loot tables, activity `loot_table_id` links, canonical `ItemDefId` foreign keys,
/// map filters, Craft->Identify non-equipment drop redline, and sub-table DAG acyclicity.
pub fn validate_loot_tables(
    data: &GameData,
    all_map_ids: &HashSet<&str>,
    errors: &mut Vec<DataValidationError>,
) {
    let mut table_map: HashMap<&str, &LootTableSpec> = HashMap::new();
    for tbl in &data.loot_tables.tables {
        if !is_valid_loot_slug(&tbl.id) {
            errors.push(DataValidationError::new(
                "loot_tables.toml",
                format!("Invalid loot table id '{}' (must match ^[a-z][a-z0-9_]{{2,63}}$)", tbl.id),
            ));
        }
        if table_map.insert(tbl.id.as_str(), tbl).is_some() {
            errors.push(DataValidationError::new(
                "loot_tables.toml",
                format!("Duplicate loot table id '{}'", tbl.id),
            ));
        }
    }

    // 1. Validate every ActivitySpec points strictly to registered loot tables (zero free-text pools!)
    for act in &data.activities.activities {
        if !table_map.contains_key(act.loot_table_id.as_str()) {
            errors.push(DataValidationError::new(
                "activities.toml",
                format!(
                    "Activity '{}' references unregistered loot_table_id '{}'",
                    act.id, act.loot_table_id
                ),
            ));
        }
        for bonus_id in &act.bonus_loot_table_ids {
            if !table_map.contains_key(bonus_id.as_str()) {
                errors.push(DataValidationError::new(
                    "activities.toml",
                    format!(
                        "Activity '{}' references unregistered bonus_loot_table_id '{}'",
                        act.id, bonus_id
                    ),
                ));
            }
        }
    }

    // 2. Validate every entry inside every table
    for tbl in &data.loot_tables.tables {
        if tbl.rolls > 0 && tbl.weighted.is_empty() {
            errors.push(DataValidationError::new(
                "loot_tables.toml",
                format!("Loot table '{}' has rolls={} but empty weighted pool", tbl.id, tbl.rolls),
            ));
        }
        for (idx, e) in tbl.guaranteed.iter().enumerate() {
            validate_entry(data, &table_map, all_map_ids, &tbl.id, "guaranteed", idx, e, false, errors);
        }
        for (idx, e) in tbl.weighted.iter().enumerate() {
            validate_entry(data, &table_map, all_map_ids, &tbl.id, "weighted", idx, e, true, errors);
        }
        let mut seen_bonus_maps = HashSet::new();
        for mb in &tbl.map_bonuses {
            if !all_map_ids.contains(mb.map_id.as_str()) {
                errors.push(DataValidationError::new(
                    "loot_tables.toml",
                    format!("Loot table '{}' map_bonus references unknown map '{}'", tbl.id, mb.map_id),
                ));
            }
            if !seen_bonus_maps.insert(mb.map_id.as_str()) {
                errors.push(DataValidationError::new(
                    "loot_tables.toml",
                    format!("Loot table '{}' has duplicate map_bonus for '{}'", tbl.id, mb.map_id),
                ));
            }
            for (idx, e) in mb.extra_entries.iter().enumerate() {
                validate_entry(data, &table_map, all_map_ids, &tbl.id, "map_bonuses", idx, e, false, errors);
            }
        }
    }

    // 3. Enforce strict DAG acyclicity on sub_table_id edges (3-color DFS)
    let mut color: HashMap<&str, u8> = HashMap::new(); // 0=unvisited, 1=visiting, 2=done
    for tbl in &data.loot_tables.tables {
        if color.get(tbl.id.as_str()).copied().unwrap_or(0) == 0 {
            dfs_check_cycle(tbl.id.as_str(), &table_map, &mut color, errors);
        }
    }

    // 4. Validate containers.toml bidirectional bijection with ItemCatalog & loot_tables
    validate_containers(data, &table_map, errors);
}

fn validate_containers(
    data: &GameData,
    table_map: &HashMap<&str, &LootTableSpec>,
    errors: &mut Vec<DataValidationError>,
) {
    let mut seen_ids = HashSet::new();
    let mut declared_container_ids = HashSet::new();
    for item in &data.items.items {
        if let ItemDomainRef::Container { container_id } = &item.domain_ref {
            declared_container_ids.insert(container_id.as_str());
        }
    }

    for rule in &data.containers.containers {
        if !seen_ids.insert(rule.container_id.as_str()) {
            errors.push(DataValidationError::new(
                "containers.toml",
                format!("Duplicate container_id '{}'", rule.container_id),
            ));
        }
        if !declared_container_ids.contains(rule.container_id.as_str()) {
            errors.push(DataValidationError::new(
                "containers.toml",
                format!(
                    "Container rule '{}' has no matching ItemDef with domain_ref Container",
                    rule.container_id
                ),
            ));
        }
        if rule.max_batch_open == 0 || rule.max_batch_open > MAX_BATCH_OPEN_QTY {
            errors.push(DataValidationError::new(
                "containers.toml",
                format!(
                    "Container '{}' max_batch_open {} must be within 1..={}",
                    rule.container_id, rule.max_batch_open, MAX_BATCH_OPEN_QTY
                ),
            ));
        }
        match &rule.mode {
            ContainerMode::RandomPool { loot_table_id } => {
                if !table_map.contains_key(loot_table_id.as_str()) {
                    errors.push(DataValidationError::new(
                        "containers.toml",
                        format!(
                            "Container '{}' references unknown loot_table_id '{}'",
                            rule.container_id, loot_table_id
                        ),
                    ));
                }
            }
            ContainerMode::PlayerChoice { options } => {
                if options.is_empty() {
                    errors.push(DataValidationError::new(
                        "containers.toml",
                        format!("Choice container '{}' must define >= 1 option", rule.container_id),
                    ));
                }
                let mut seen_opts = HashSet::new();
                for opt in options {
                    if !seen_opts.insert(opt.item_def_id.as_str()) {
                        errors.push(DataValidationError::new(
                            "containers.toml",
                            format!(
                                "Choice container '{}' has duplicate option '{}'",
                                rule.container_id, opt.item_def_id
                            ),
                        ));
                    }
                    if opt.qty == 0 {
                        errors.push(DataValidationError::new(
                            "containers.toml",
                            format!(
                                "Choice container '{}' option '{}' qty must be >= 1",
                                rule.container_id, opt.item_def_id
                            ),
                        ));
                    }
                    match data.items.get(&opt.item_def_id) {
                        None => errors.push(DataValidationError::new(
                            "containers.toml",
                            format!(
                                "Choice container '{}' option '{}' is not a canonical ItemDefId",
                                rule.container_id, opt.item_def_id
                            ),
                        )),
                        Some(def) if def.category == ItemCategory::Equipment => {
                            errors.push(DataValidationError::new(
                                "containers.toml",
                                format!(
                                    "Choice container '{}' option '{}' directly grants equipment (Craft->Identify redline)",
                                    rule.container_id, opt.item_def_id
                                ),
                            ));
                        }
                        _ => {}
                    }
                }
            }
            ContainerMode::FixedBundle { grants } => {
                if grants.is_empty() {
                    errors.push(DataValidationError::new(
                        "containers.toml",
                        format!("FixedBundle container '{}' must define >= 1 grant", rule.container_id),
                    ));
                }
                for (idx, opt) in grants.iter().enumerate() {
                    if opt.qty == 0 {
                        errors.push(DataValidationError::new(
                            "containers.toml",
                            format!(
                                "FixedBundle container '{}' grant[{idx}] '{}' qty must be >= 1",
                                rule.container_id, opt.item_def_id
                            ),
                        ));
                    }
                    match data.items.get(&opt.item_def_id) {
                        None => errors.push(DataValidationError::new(
                            "containers.toml",
                            format!(
                                "FixedBundle container '{}' grant[{idx}] '{}' is not a canonical ItemDefId",
                                rule.container_id, opt.item_def_id
                            ),
                        )),
                        Some(def)
                            if def.category == ItemCategory::Equipment
                                && (opt.grade != Some(Grade::Wu)
                                    || opt.bound_override != Some(true)) =>
                        {
                            errors.push(DataValidationError::new(
                                "containers.toml",
                                format!(
                                    "FixedBundle container '{}' grant[{idx}] equipment '{}' must be bound Grade::Wu only (Craft->Identify redline)",
                                    rule.container_id, opt.item_def_id
                                ),
                            ));
                        }
                        _ => {}
                    }
                    if let Some(ch) = opt.initial_charges {
                        if ch == 0 || ch > data.artifacts.max_charges {
                            errors.push(DataValidationError::new(
                                "containers.toml",
                                format!(
                                    "FixedBundle container '{}' grant[{idx}] initial_charges={ch} outside 1..={}",
                                    rule.container_id, data.artifacts.max_charges
                                ),
                            ));
                        }
                    }
                }
            }
        }
    }

    for cid in declared_container_ids {
        if !seen_ids.contains(cid) {
            errors.push(DataValidationError::new(
                "containers.toml",
                format!("ItemDef container '{cid}' is missing an opening rule in containers.toml"),
            ));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn validate_entry(
    data: &GameData,
    table_map: &HashMap<&str, &LootTableSpec>,
    all_map_ids: &HashSet<&str>,
    table_id: &str,
    section: &str,
    idx: usize,
    e: &LootEntrySpec,
    require_weight: bool,
    errors: &mut Vec<DataValidationError>,
) {
    match (&e.item_def_id, &e.sub_table_id) {
        (Some(item_id), None) => match data.items.get(item_id) {
            None => errors.push(DataValidationError::new(
                "loot_tables.toml",
                format!(
                    "Table '{}' {section}[{idx}] references unregistered canonical item_def_id '{item_id}'",
                    table_id
                ),
            )),
            Some(def) => {
                // Core Redline: Activities NEVER directly drop equipment (Craft -> Identify ONLY!)
                if def.category == ItemCategory::Equipment {
                    errors.push(DataValidationError::new(
                        "loot_tables.toml",
                        format!(
                            "Table '{}' {section}[{idx}] drops equipment '{}' directly (violates Craft->Identify redline)",
                            table_id, item_id
                        ),
                    ));
                }
            }
        },
        (None, Some(sub_id)) => {
            if !table_map.contains_key(sub_id.as_str()) {
                errors.push(DataValidationError::new(
                    "loot_tables.toml",
                    format!(
                        "Table '{}' {section}[{idx}] references unknown sub_table_id '{sub_id}'",
                        table_id
                    ),
                ));
            }
        }
        _ => errors.push(DataValidationError::new(
            "loot_tables.toml",
            format!(
                "Table '{}' {section}[{idx}] must specify exactly one of item_def_id or sub_table_id",
                table_id
            ),
        )),
    }

    if e.min_qty == 0 || e.max_qty < e.min_qty {
        errors.push(DataValidationError::new(
            "loot_tables.toml",
            format!(
                "Table '{}' {section}[{idx}] invalid qty range {}..={}",
                table_id, e.min_qty, e.max_qty
            ),
        ));
    }
    if e.chance_bps == 0 || e.chance_bps > 10_000 {
        errors.push(DataValidationError::new(
            "loot_tables.toml",
            format!(
                "Table '{}' {section}[{idx}] chance_bps {} must be within 1..=10000",
                table_id, e.chance_bps
            ),
        ));
    }
    if require_weight && e.weight == 0 {
        errors.push(DataValidationError::new(
            "loot_tables.toml",
            format!("Table '{}' {section}[{idx}] weighted entry must have weight > 0", table_id),
        ));
    }
    for mid in &e.map_filter {
        if !all_map_ids.contains(mid.as_str()) {
            errors.push(DataValidationError::new(
                "loot_tables.toml",
                format!("Table '{}' {section}[{idx}] map_filter references unknown map '{mid}'", table_id),
            ));
        }
    }
}

fn dfs_check_cycle<'a>(
    node: &'a str,
    table_map: &HashMap<&'a str, &'a LootTableSpec>,
    color: &mut HashMap<&'a str, u8>,
    errors: &mut Vec<DataValidationError>,
) {
    color.insert(node, 1);
    if let Some(tbl) = table_map.get(node) {
        let all_entries = tbl
            .guaranteed
            .iter()
            .chain(tbl.weighted.iter())
            .chain(tbl.map_bonuses.iter().flat_map(|mb| mb.extra_entries.iter()));
        for e in all_entries {
            if let Some(sub) = e.sub_table_id.as_deref() {
                if let Some((&sub_key, _)) = table_map.get_key_value(sub) {
                    match color.get(sub_key).copied().unwrap_or(0) {
                        1 => errors.push(DataValidationError::new(
                            "loot_tables.toml",
                            format!("Cyclic sub_table_id reference detected: '{node}' -> '{sub_key}'"),
                        )),
                        0 => dfs_check_cycle(sub_key, table_map, color, errors),
                        _ => {}
                    }
                }
            }
        }
    }
    color.insert(node, 2);
}
