//! Startup invariant validator for Three-Realms Cartography (`九州凡尘` / `九重天` / `十八层地狱`).

use std::collections::{HashMap, HashSet, VecDeque};

use crate::map_schema::MapCategory;
use crate::realm_atlas_schema::{RealmNodeSpec, RealmPlane, StratumBand};
use crate::validate::DataValidationError;
use crate::GameData;

/// Validate all 37 Three-Realms atlas nodes (`10 Kyushu + 9 Heavens + 18 Hells`),
/// their spirit-vein connectivity, spacing redlines, cross-realm portals, and drop references.
pub fn validate_realm_atlas(
    data: &GameData,
    all_map_ids: &HashSet<&str>,
    errors: &mut Vec<DataValidationError>,
) {
    let atlas = &data.realm_atlas;
    let mut seen_ids = HashSet::new();
    for node in &atlas.nodes {
        if !seen_ids.insert(node.id.as_str()) {
            errors.push(DataValidationError::new(
                "realms/*.toml",
                format!("Duplicate realm atlas node id '{}'", node.id),
            ));
        }
        if !all_map_ids.contains(node.id.as_str()) {
            errors.push(DataValidationError::new(
                "realms/*.toml",
                format!("Realm node '{}' is missing from maps/expansion_maps", node.id),
            ));
        }
        if node.name.trim().is_empty() || node.short_name.trim().is_empty() || node.lore.trim().is_empty() {
            errors.push(DataValidationError::new(
                "realms/*.toml",
                format!("Realm node '{}' has blank name/short_name/lore", node.id),
            ));
        }
        if !(1..=7).contains(&node.recommended_star) {
            errors.push(DataValidationError::new(
                "realms/*.toml",
                format!("Realm node '{}' recommended_star {} out of 1..=7", node.id, node.recommended_star),
            ));
        }
        let [nx, ny] = node.pos;
        if !(0.06..=0.94).contains(&nx) || !(0.06..=0.94).contains(&ny) {
            errors.push(DataValidationError::new(
                "realms/*.toml",
                format!("Realm node '{}' pos [{nx:.3},{ny:.3}] outside [0.06, 0.94]", node.id),
            ));
        }
        if !is_valid_hex_color(&node.accent_hex) {
            errors.push(DataValidationError::new(
                "realms/*.toml",
                format!("Realm node '{}' invalid accent_hex '{}'", node.id, node.accent_hex),
            ));
        }
        for sub in &node.sub_map_ids {
            if !all_map_ids.contains(sub.as_str()) {
                errors.push(DataValidationError::new(
                    "realms/*.toml",
                    format!("Realm node '{}' references unknown sub_map_id '{sub}'", node.id),
                ));
            }
        }
        validate_drop_refs(data, node, errors);
    }

    // 1. Kyushu: exactly 10 nodes matching canonical M01..M10
    let kyushu = atlas.nodes_in(RealmPlane::MortalKyushu);
    if kyushu.len() != data.maps.maps.len() {
        errors.push(DataValidationError::new(
            "realms/kyushu.toml",
            format!("Expected {} Kyushu nodes, got {}", data.maps.maps.len(), kyushu.len()),
        ));
    }
    for m in &data.maps.maps {
        match atlas.node(&m.id) {
            None => errors.push(DataValidationError::new(
                "realms/kyushu.toml",
                format!("Core world map '{}' missing from realm_atlas", m.id),
            )),
            Some(node) => {
                if node.plane != RealmPlane::MortalKyushu || node.is_pvp != m.is_pvp {
                    errors.push(DataValidationError::new(
                        "realms/kyushu.toml",
                        format!("Kyushu node '{}' mismatches maps.toml plane/is_pvp", m.id),
                    ));
                }
            }
        }
    }

    // 2. Nine Heavens: strictly 9 ordered layers H01..H09 with 3/3/3 strata
    validate_layered_plane(
        data,
        RealmPlane::NineHeavens,
        "H",
        9,
        MapCategory::NineHeavens,
        &[
            (1..=3, StratumBand::LowerHeavens),
            (4..=6, StratumBand::MiddleHeavens),
            (7..=9, StratumBand::UpperHeavens),
        ],
        0.11,
        errors,
    );

    // 3. Eighteen Hells: strictly 18 ordered layers N01..N18 with 6/6/6 strata
    validate_layered_plane(
        data,
        RealmPlane::EighteenHells,
        "N",
        18,
        MapCategory::EighteenHells,
        &[
            (1..=6, StratumBand::UpperHells),
            (7..=12, StratumBand::MiddleHells),
            (13..=18, StratumBand::AbyssalHells),
        ],
        0.10,
        errors,
    );

    // 4. Spacing + single-component spirit-vein connectivity per plane
    validate_spacing(&kyushu, 0.11, "realms/kyushu.toml", errors);
    for plane in RealmPlane::ALL {
        validate_plane_connectivity(atlas, plane, errors);
    }

    // 5. Cross-realm portals must bridge distinct planes with valid source & target map IDs
    if atlas.portals.len() < 4 {
        errors.push(DataValidationError::new(
            "realms/*.toml",
            format!("Expected >= 4 bidirectional cross-realm portals, got {}", atlas.portals.len()),
        ));
    }
    for portal in &atlas.portals {
        if portal.source_plane == portal.target_plane {
            errors.push(DataValidationError::new(
                "realms/*.toml",
                format!("CrossRealmPortal '{}' must bridge two distinct planes", portal.label),
            ));
        }
        if atlas.node(&portal.source_map_id).is_none() || atlas.node(&portal.target_map_id).is_none() {
            errors.push(DataValidationError::new(
                "realms/*.toml",
                format!(
                    "CrossRealmPortal '{}' references unknown map {} -> {}",
                    portal.label, portal.source_map_id, portal.target_map_id
                ),
            ));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn validate_layered_plane(
    data: &GameData,
    plane: RealmPlane,
    id_prefix: &str,
    expected_count: u8,
    expected_cat: MapCategory,
    strata: &[(std::ops::RangeInclusive<u8>, StratumBand)],
    min_dist: f32,
    errors: &mut Vec<DataValidationError>,
) {
    let file_tag = match plane {
        RealmPlane::NineHeavens => "realms/nine_heavens.toml",
        RealmPlane::EighteenHells => "realms/hells_*.toml",
        RealmPlane::MortalKyushu => "realms/kyushu.toml",
    };
    let nodes = data.realm_atlas.nodes_in(plane);
    if nodes.len() != expected_count as usize {
        errors.push(DataValidationError::new(
            file_tag,
            format!("Expected {expected_count} layers in {plane:?}, got {}", nodes.len()),
        ));
    }
    for layer in 1..=expected_count {
        let expected_id = format!("{id_prefix}{layer:02}");
        match nodes.iter().find(|n| n.layer == layer) {
            None => errors.push(DataValidationError::new(
                file_tag,
                format!("Missing layer {layer} ({expected_id}) in {plane:?}"),
            )),
            Some(node) => {
                if node.id != expected_id {
                    errors.push(DataValidationError::new(
                        file_tag,
                        format!("Layer {layer} expected id '{expected_id}', got '{}'", node.id),
                    ));
                }
                if let Some((_, want_band)) = strata.iter().find(|(r, _)| r.contains(&layer)) {
                    if node.stratum != *want_band {
                        errors.push(DataValidationError::new(
                            file_tag,
                            format!("Node '{}' stratum {:?} != expected {:?}", node.id, node.stratum, want_band),
                        ));
                    }
                }
                match data.expansion_map(&node.id) {
                    None => errors.push(DataValidationError::new(
                        file_tag,
                        format!("Layered node '{}' missing in maps.expansion_maps", node.id),
                    )),
                    Some(em) if em.category != expected_cat => errors.push(DataValidationError::new(
                        file_tag,
                        format!("Node '{}' expansion category {:?} != {:?}", node.id, em.category, expected_cat),
                    )),
                    _ => {}
                }
            }
        }
    }
    validate_spacing(&nodes, min_dist, file_tag, errors);
}

fn validate_spacing(
    nodes: &[&RealmNodeSpec],
    min_dist: f32,
    file_tag: &'static str,
    errors: &mut Vec<DataValidationError>,
) {
    for (i, a) in nodes.iter().enumerate() {
        for b in nodes.iter().skip(i + 1) {
            let dx = a.pos[0] - b.pos[0];
            let dy = a.pos[1] - b.pos[1];
            let d = (dx * dx + dy * dy).sqrt();
            if d < min_dist {
                errors.push(DataValidationError::new(
                    file_tag,
                    format!("Nodes '{}' and '{}' too close ({d:.3} < {min_dist:.3})", a.id, b.id),
                ));
            }
        }
    }
}

fn validate_plane_connectivity(
    atlas: &crate::realm_atlas_schema::RealmAtlasConfig,
    plane: RealmPlane,
    errors: &mut Vec<DataValidationError>,
) {
    let nodes = atlas.nodes_in(plane);
    let node_set: HashSet<&str> = nodes.iter().map(|n| n.id.as_str()).collect();
    let mut adj: HashMap<&str, Vec<&str>> = HashMap::new();
    for edge in atlas.routes_in(plane) {
        if !node_set.contains(edge.from.as_str()) || !node_set.contains(edge.to.as_str()) {
            errors.push(DataValidationError::new(
                "realms/*.toml",
                format!("SpiritVeinEdge {} -> {} references node outside {:?}", edge.from, edge.to, plane),
            ));
            continue;
        }
        adj.entry(edge.from.as_str()).or_default().push(edge.to.as_str());
        adj.entry(edge.to.as_str()).or_default().push(edge.from.as_str());
    }
    let Some(first) = nodes.first() else { return };
    let mut visited = HashSet::new();
    let mut q = VecDeque::new();
    visited.insert(first.id.as_str());
    q.push_back(first.id.as_str());
    while let Some(cur) = q.pop_front() {
        if let Some(nbrs) = adj.get(cur) {
            for &nxt in nbrs {
                if visited.insert(nxt) {
                    q.push_back(nxt);
                }
            }
        }
    }
    if visited.len() != nodes.len() {
        errors.push(DataValidationError::new(
            "realms/*.toml",
            format!("Plane {:?} spirit-vein graph disconnected ({}/{})", plane, visited.len(), nodes.len()),
        ));
    }
}

fn validate_drop_refs(data: &GameData, node: &RealmNodeSpec, errors: &mut Vec<DataValidationError>) {
    for drop_id in &node.featured_drops {
        let known = data.artifact(drop_id).is_some()
            || data.gems.gems.iter().any(|g| g.id == *drop_id)
            || data.gems.spirit_anchor_jade.id == *drop_id
            || data.medicines.medicines.iter().any(|m| m.id == *drop_id)
            || data.enlightenment.schools.iter().any(|e| e.id == *drop_id)
            || data.items.get(drop_id).is_some();
        if !known {
            errors.push(DataValidationError::new(
                "realms/*.toml",
                format!("Realm node '{}' unknown featured_drop '{drop_id}'", node.id),
            ));
        }
    }
}

fn is_valid_hex_color(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 7 && b[0] == b'#' && b[1..].iter().all(|c| c.is_ascii_hexdigit())
}
