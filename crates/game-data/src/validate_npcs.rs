//! Startup invariant validators for humanized NPCs (`npcs/*.toml`) and daily guides
//! (`daily_guides.toml`).

use std::collections::{HashMap, HashSet};

use crate::npc_schema::{NpcFunctionalRole, NpcProfileSpec};
use crate::schema::EquipSlot;
use crate::validate::DataValidationError;
use crate::GameData;

pub const MIN_EXPANSION_SAFE_NPCS: usize = 30;
const VALID_HAIR_STYLES: &[&str] = &[
    "high_ponytail",
    "flowing_long",
    "twin_buns",
    "taoist_bun",
    "side_braid",
    "noble_knot",
];
const VALID_FALLBACK_ASSETS: &[&str] = &["npc_elder_taishang", "npc_blacksmith", "npc_merchant"];

pub(crate) fn validate_npcs_and_daily_guides(
    data: &GameData,
    errs: &mut Vec<DataValidationError>,
) {
    validate_npc_catalog(data, errs);
    validate_daily_guides(data, errs);
}

fn validate_npc_catalog(data: &GameData, errs: &mut Vec<DataValidationError>) {
    let mut seen_ids = HashSet::new();
    let mut occupied_coords: HashMap<(&str, u16, u16), &str> = HashMap::new();
    let mut expansion_safe_count = 0usize;
    let mut expansion_maps = HashSet::new();

    if data.npcs.npcs.is_empty() {
        errs.push(err("npcs", "NPC catalog must not be empty"));
        return;
    }

    for npc in &data.npcs.npcs {
        if !seen_ids.insert(npc.id.as_str()) {
            errs.push(err("npcs", format!("duplicate npc id `{}`", npc.id)));
        }
        if !npc.id.starts_with("npc_") {
            errs.push(err("npcs", format!("npc `{}` must start with `npc_`", npc.id)));
        }
        if npc.name.trim().is_empty() || npc.title.trim().is_empty() || npc.bio.trim().is_empty() {
            errs.push(err("npcs", format!("npc `{}` missing name/title/bio", npc.id)));
        }
        if npc.greeting.trim().is_empty() || npc.chat_lines.len() < 2 {
            errs.push(err("npcs", format!("npc `{}` needs greeting and >=2 chat_lines", npc.id)));
        }
        if npc.pk_taunt.trim().is_empty()
            || npc.invite_accept_line.trim().is_empty()
            || npc.invite_decline_line.trim().is_empty()
        {
            errs.push(err("npcs", format!("npc `{}` missing PK/invite dialogue lines", npc.id)));
        }
        if npc.event_weights.total() == 0 || npc.event_weights.pk_duel == 0 {
            errs.push(err("npcs", format!("npc `{}` must have positive pk_duel weight", npc.id)));
        }

        validate_npc_map_and_coord(data, npc, &mut occupied_coords, &mut expansion_safe_count, &mut expansion_maps, errs);
        validate_npc_fixed_appearance(data, npc, errs);
        validate_npc_fixed_pet(data, npc, errs);
        validate_npc_functional_role(data, npc, errs);
    }

    if expansion_safe_count < MIN_EXPANSION_SAFE_NPCS {
        errs.push(err(
            "npcs",
            format!(
                "safe-zone expansion NPC count must be >= {MIN_EXPANSION_SAFE_NPCS}, found {expansion_safe_count}"
            ),
        ));
    }
    if expansion_maps.len() < 5 {
        errs.push(err(
            "npcs",
            format!(
                "expansion NPCs must span >= 5 distinct safe zones, found {}",
                expansion_maps.len()
            ),
        ));
    }
}

fn validate_npc_map_and_coord<'a>(
    data: &GameData,
    npc: &'a NpcProfileSpec,
    occupied: &mut HashMap<(&'a str, u16, u16), &'a str>,
    expansion_safe_count: &mut usize,
    expansion_maps: &mut HashSet<&'a str>,
    errs: &mut Vec<DataValidationError>,
) {
    let map_is_pvp = data
        .map(&npc.map_id)
        .map(|m| m.is_pvp)
        .or_else(|| data.expansion_map(&npc.map_id).map(|m| m.is_pvp));
    match map_is_pvp {
        None => errs.push(err("npcs", format!("npc `{}` references unknown map `{}`", npc.id, npc.map_id))),
        Some(is_pvp) => {
            if npc.is_expansion_npc {
                if is_pvp {
                    errs.push(err(
                        "npcs",
                        format!("expansion npc `{}` must be placed in a safe zone, not PVP map `{}`", npc.id, npc.map_id),
                    ));
                } else {
                    *expansion_safe_count += 1;
                    expansion_maps.insert(npc.map_id.as_str());
                }
            }
        }
    }
    if let Some(prev) = occupied.insert((npc.map_id.as_str(), npc.pos_x, npc.pos_y), npc.id.as_str()) {
        errs.push(err(
            "npcs",
            format!(
                "npc `{}` overlaps `{prev}` at {} ({},{})",
                npc.id, npc.map_id, npc.pos_x, npc.pos_y
            ),
        ));
    }
}

fn validate_npc_fixed_appearance(
    data: &GameData,
    npc: &NpcProfileSpec,
    errs: &mut Vec<DataValidationError>,
) {
    let app = &npc.fixed_appearance;
    if !matches!(app.gender.as_str(), "male" | "female") {
        errs.push(err("npcs", format!("npc `{}` invalid gender `{}`", npc.id, app.gender)));
    }
    if !VALID_HAIR_STYLES.contains(&app.hair_style.as_str()) {
        errs.push(err("npcs", format!("npc `{}` invalid hair_style `{}`", npc.id, app.hair_style)));
    }
    if !VALID_FALLBACK_ASSETS.contains(&app.fallback_asset_id.as_str()) {
        errs.push(err("npcs", format!("npc `{}` invalid fallback_asset_id `{}`", npc.id, app.fallback_asset_id)));
    }
    let expected_slots = [
        (EquipSlot::Weapon, app.weapon_appearance_id.as_str()),
        (EquipSlot::Armor, app.armor_appearance_id.as_str()),
        (EquipSlot::Helmet, app.helmet_appearance_id.as_str()),
        (EquipSlot::Belt, app.belt_appearance_id.as_str()),
        (EquipSlot::Boots, app.boots_appearance_id.as_str()),
        (EquipSlot::Necklace, app.necklace_appearance_id.as_str()),
    ];
    for (slot, aid) in expected_slots {
        match data.equipment_appearance(aid) {
            None => errs.push(err("npcs", format!("npc `{}` unknown appearance `{aid}`", npc.id))),
            Some(spec) if spec.slot != slot => errs.push(err(
                "npcs",
                format!("npc `{}` appearance `{aid}` slot mismatch (expected {:?}, got {:?})", npc.id, slot, spec.slot),
            )),
            Some(_) => {}
        }
    }
}

fn validate_npc_fixed_pet(data: &GameData, npc: &NpcProfileSpec, errs: &mut Vec<DataValidationError>) {
    if data.pet(&npc.fixed_pet.archetype_id).is_none() {
        errs.push(err(
            "npcs",
            format!("npc `{}` references unknown pet archetype `{}`", npc.id, npc.fixed_pet.archetype_id),
        ));
    }
    if npc.fixed_pet.pet_name.trim().is_empty() {
        errs.push(err("npcs", format!("npc `{}` fixed pet_name must not be empty", npc.id)));
    }
    if npc.fixed_pet.signature_seed == 0 {
        errs.push(err("npcs", format!("npc `{}` fixed pet signature_seed must be non-zero", npc.id)));
    }
}

fn validate_npc_functional_role(data: &GameData, npc: &NpcProfileSpec, errs: &mut Vec<DataValidationError>) {
    if let NpcFunctionalRole::DailyGuide { activity_id } = &npc.functional_role {
        if !data.activities.activities.iter().any(|a| a.id == *activity_id) {
            errs.push(err(
                "npcs",
                format!("npc `{}` DailyGuide references unknown activity `{activity_id}`", npc.id),
            ));
        }
    }
}

fn validate_daily_guides(data: &GameData, errs: &mut Vec<DataValidationError>) {
    let mut covered = HashSet::new();
    for g in &data.daily_guides.guides {
        if !covered.insert(g.activity_id.as_str()) {
            errs.push(err("daily_guides.toml", format!("duplicate guide for `{}`", g.activity_id)));
        }
        if !data.activities.activities.iter().any(|a| a.id == g.activity_id) {
            errs.push(err("daily_guides.toml", format!("guide references unknown activity `{}`", g.activity_id)));
        }
        if data.map(&g.target_map_id).is_none() && data.expansion_map(&g.target_map_id).is_none() {
            errs.push(err("daily_guides.toml", format!("guide `{}` unknown map `{}`", g.activity_id, g.target_map_id)));
        }
        match data.npcs.by_id(&g.guide_npc_id) {
            None => errs.push(err(
                "daily_guides.toml",
                format!("guide `{}` references unknown guide_npc_id `{}`", g.activity_id, g.guide_npc_id),
            )),
            Some(npc) if npc.map_id != g.target_map_id || npc.pos_x != g.target_x || npc.pos_y != g.target_y => {
                errs.push(err(
                    "daily_guides.toml",
                    format!(
                        "guide `{}` target ({} {},{}) must match guide NPC `{}` ({} {},{})",
                        g.activity_id, g.target_map_id, g.target_x, g.target_y, npc.id, npc.map_id, npc.pos_x, npc.pos_y
                    ),
                ));
            }
            Some(_) => {}
        }
        if g.steps.len() < 3 || g.reward_tags.is_empty() || g.nav_label.trim().is_empty() {
            errs.push(err(
                "daily_guides.toml",
                format!("guide `{}` needs >=3 steps, non-empty reward_tags and nav_label", g.activity_id),
            ));
        }
    }
    for act in &data.activities.activities {
        if !covered.contains(act.id.as_str()) {
            errs.push(err(
                "daily_guides.toml",
                format!("missing daily guide entry for activity `{}`", act.id),
            ));
        }
    }
}

fn err(table: &'static str, msg: impl Into<String>) -> DataValidationError {
    DataValidationError {
        table,
        message: msg.into(),
    }
}
