//! Integration tests guarding humanized NPC catalog (63 NPCs, +30 safe-zone expansion),
//! fixed sect/appearance/pet invariants, daily guide coverage, and map walkability.

use std::collections::HashSet;
use std::path::Path;

use game_data::validate_npcs::MIN_EXPANSION_SAFE_NPCS;
use game_data::{ClassId, GameData, TomlBundle};

#[test]
fn embedded_npcs_and_daily_guides_pass_all_invariants() {
    let data = GameData::load_embedded().expect("embedded game data must pass all validations");

    assert!(
        data.npcs.npcs.len() >= 63,
        "expected >= 63 humanized NPCs (33 existing + 30 expansion), got {}",
        data.npcs.npcs.len()
    );
    assert!(
        data.npcs.expansion_count() >= MIN_EXPANSION_SAFE_NPCS,
        "expected >= 30 expansion safe-zone NPCs, got {}",
        data.npcs.expansion_count()
    );

    let sects: HashSet<ClassId> = data.npcs.npcs.iter().map(|n| n.class_id).collect();
    assert_eq!(sects.len(), 4, "all 4 sects must be represented across NPCs");

    let mut safe_maps = HashSet::new();
    for npc in data.npcs.npcs.iter().filter(|n| n.is_expansion_npc) {
        let is_pvp = data
            .map(&npc.map_id)
            .map(|m| m.is_pvp)
            .or_else(|| data.expansion_map(&npc.map_id).map(|m| m.is_pvp))
            .expect("known map");
        assert!(!is_pvp, "expansion NPC {} must reside in safe zone", npc.id);
        safe_maps.insert(npc.map_id.as_str());
    }
    assert!(
        safe_maps.len() >= 10,
        "expansion NPCs should span all core and expansion safe zones, got {}",
        safe_maps.len()
    );

    for act in &data.activities.activities {
        let g = data
            .daily_guide(&act.id)
            .unwrap_or_else(|| panic!("missing daily guide for {}", act.id));
        assert!(g.steps.len() >= 3);
        let npc = data
            .npc(&g.guide_npc_id)
            .expect("daily guide must reference valid humanized NPC");
        assert_eq!(npc.map_id, g.target_map_id);
        assert_eq!((npc.pos_x, npc.pos_y), (g.target_x, g.target_y));
    }
}

#[test]
fn rejects_expansion_npc_placed_on_pvp_map() {
    let mut data = GameData::parse_unchecked(TomlBundle::embedded()).unwrap();
    let exp = data
        .npcs
        .npcs
        .iter_mut()
        .find(|n| n.is_expansion_npc)
        .expect("expansion npc");
    exp.map_id = "M06".to_string();
    let errs = game_data::validate_game_data(&data).unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.table == "npcs" && e.message.contains("safe zone")),
        "expected safe-zone error, got {errs:?}"
    );
}

fn extract_walkable_rows(raw: &str) -> Vec<&str> {
    let start = raw.find("\"walkable\"").expect("walkable field");
    let open = raw[start..].find('[').expect("walkable [") + start + 1;
    let close = raw[open..].find(']').expect("walkable ]") + open;
    raw[open..close]
        .split('"')
        .enumerate()
        .filter_map(|(i, s)| if i % 2 == 1 { Some(s) } else { None })
        .collect()
}

#[test]
fn all_safe_zone_npcs_exist_in_map_blueprints_and_stand_on_walkable_tiles() {
    let data = GameData::load_embedded().unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");

    let map_files = [
        ("M01", "assets/maps/map_changan_city.json"),
        ("M02", "assets/maps/map_qingqiu_taolin.json"),
        ("M03", "assets/maps/map_baicao_valley.json"),
        ("M04", "assets/maps/map_mozhu_manor.json"),
        ("M05", "assets/maps/map_canglan_palace.json"),
        ("S01", "assets/maps_ext/map_sect_lingxu.json"),
        ("S02", "assets/maps_ext/map_sect_tianjian.json"),
        ("S03", "assets/maps_ext/map_sect_xuanlei.json"),
        ("S04", "assets/maps_ext/map_sect_jishi.json"),
        ("G01", "assets/maps_ext/map_guild_manor.json"),
        ("G02", "assets/maps_ext/map_changan_grand_bazaar.json"),
        ("G03", "assets/maps_ext/map_dao_sparring_arena.json"),
        ("L01", "assets/maps_ext/map_wanling_sanctuary.json"),
    ];

    for (mid, rel) in map_files {
        let raw = std::fs::read_to_string(root.join(rel)).expect("read map json");
        let walkable = extract_walkable_rows(&raw);
        let props_start = raw.find("\"props\"").expect("props section");
        let props_slice = &raw[props_start..];

        for npc in data.npcs_on_map(mid) {
            let row = walkable[npc.pos_y as usize];
            if npc.is_expansion_npc {
                assert_eq!(
                    row.as_bytes()[npc.pos_x as usize],
                    b'1',
                    "expansion NPC {} on {} ({},{}) must be walkable",
                    npc.id,
                    mid,
                    npc.pos_x,
                    npc.pos_y
                );
            }
            // Verify NPC name or legacy label appears in synced map blueprint
            let has_label = props_slice.contains(&npc.name)
                || npc.legacy_labels.iter().any(|l| props_slice.contains(l.as_str()));
            assert!(
                has_label,
                "NPC {} ({}) on {} missing from synced map props/markers",
                npc.id, npc.name, mid
            );
        }
    }
}
