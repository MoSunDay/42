//! Regression tests for stair-gated elevation climbing, railing/balustrade edge blocking,
//! stair cheek-wall blocking, diagonal anti-corner-cutting, smooth stair ramping, and
//! full 34-map detail & connectivity hygiene.

use std::fs;
use std::path::PathBuf;

use xianforge_core::{
    analyze_map_connectivity, find_walkable_path, parse_json, stair_uphill_dir, MapData,
};

fn load_map_file(rel: &str) -> MapData {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel);
    let raw = fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    let val = parse_json(&raw).unwrap_or_else(|e| panic!("parse {}: {e}", path.display()));
    MapData::from_value(&val).unwrap_or_else(|e| panic!("decode {}: {e}", path.display()))
}

#[test]
fn all_34_production_and_expansion_maps_pass_stair_gated_connectivity_and_detail_audit() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut checked = 0usize;
    for dir_rel in ["assets/maps", "assets/maps_ext"] {
        let dir = root.join(dir_rel);
        let mut entries: Vec<PathBuf> = fs::read_dir(&dir)
            .unwrap_or_else(|e| panic!("read_dir {}: {e}", dir.display()))
            .filter_map(|e| e.ok().map(|x| x.path()))
            .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("json"))
            .collect();
        entries.sort();
        for path in entries {
            let raw = fs::read_to_string(&path).expect("read map json");
            let val = parse_json(&raw).expect("parse map json");
            let map = MapData::from_value(&val).expect("decode MapData");
            let conn = analyze_map_connectivity(&map);
            assert!(
                conn.errors.is_empty(),
                "Map {} failed stair-gated connectivity: {:?}",
                map.id,
                conn.errors
            );
            assert_eq!(
                conn.islands, 1,
                "Map {} has {} disconnected walkable islands under stair-gated rules",
                map.id, conn.islands
            );
            let details = map.validate_map_details();
            assert!(
                details.is_empty(),
                "Map {} failed validate_map_details: {:?}",
                map.id,
                details
            );
            checked += 1;
        }
    }
    assert_eq!(checked, 62, "expected 10 core + 52 expansion maps (incl. 9 Heavens & 18 Hells)");
}

#[test]
fn changan_city_enforces_stone_stairs_and_blocks_railing_and_cheek_shortcuts() {
    let m = load_map_file("assets/maps/map_changan_city.json");
    assert!(m.has_stair_system(), "Changan must have stone stairs");

    // 1. Direct orthogonal climb across un-staired terrace balustrade edges MUST be blocked!
    // South plaza rim (y=20 elev=1 -> y=19 elev=2): only (23,20) and (24,20) have stairs.
    for x in 18..=29 {
        if x == 23 || x == 24 {
            assert!(
                m.can_step_between(x, 20, x, 19),
                "Changan South stair ({x},20)->({x},19) must be climbable"
            );
            assert!(
                m.can_step_between(x, 19, x, 20),
                "Changan South stair ({x},19)->({x},20) must be descendable"
            );
            assert!(
                !m.is_terrace_railing_edge(x, 19, 0, 1),
                "Stair opening at ({x},19) south edge must NOT have a balustrade"
            );
        } else {
            assert!(
                !m.can_step_between(x, 20, x, 19),
                "Un-staired terrace edge ({x},20)->({x},19) MUST block guardrail crossing!"
            );
            assert!(
                !m.can_step_between(x, 19, x, 20),
                "Un-staired terrace edge ({x},19)->({x},20) MUST block dropping over guardrail!"
            );
            assert!(
                m.is_terrace_railing_edge(x, 19, 0, 1),
                "Un-staired terrace edge ({x},19) south edge must render a continuous balustrade"
            );
        }
    }

    // West rim (x=17 elev=1 -> x=18 elev=2): only (17,15) has an East-climbing stair!
    assert!(m.can_step_between(17, 15, 18, 15));
    assert!(!m.can_step_between(17, 13, 18, 13));
    assert!(!m.can_step_between(17, 17, 18, 17));
    assert!(m.is_terrace_railing_edge(18, 13, -1, 0));
    assert!(!m.is_terrace_railing_edge(18, 15, -1, 0));

    // East rim (x=30 elev=1 -> x=29 elev=2): only (30,15) has a West-climbing stair!
    assert!(m.can_step_between(30, 15, 29, 15));
    assert!(!m.can_step_between(30, 13, 29, 13));
    assert!(m.is_terrace_railing_edge(29, 13, 1, 0));

    // North palace terrace rim (y=8 elev=2 -> y=7 elev=3): twin stairs at (23,8) and (24,8)
    assert!(m.can_step_between(23, 8, 23, 7));
    assert!(m.can_step_between(24, 8, 24, 7));
    assert!(!m.can_step_between(20, 8, 20, 7));
    assert!(!m.can_step_between(27, 8, 27, 7));

    // 2. Diagonal elevation jump / guardrail corner-cutting MUST be blocked!
    assert!(!m.can_step_between(22, 20, 23, 19));
    assert!(!m.can_step_between(23, 20, 22, 19));
    assert!(!m.can_step_between(24, 20, 25, 19));

    // 3. Walking sideways through a stair's stone cheek wall MUST be blocked,
    //    while moving laterally between twin parallel stairs (23,20) <-> (24,20) is allowed!
    assert!(!m.can_step_between(22, 20, 23, 20), "West cheek wall of (23,20) must block");
    assert!(!m.can_step_between(25, 20, 24, 20), "East cheek wall of (24,20) must block");
    assert!(
        m.can_step_between(23, 20, 24, 20),
        "Twin parallel stairs (23,20)<->(24,20) must stay connected laterally"
    );
    assert!(!m.can_step_between(17, 14, 17, 15), "North cheek wall of West stair must block");
    assert!(!m.can_step_between(17, 16, 17, 15), "South cheek wall of West stair must block");

    // 4. A* path from outside South-West plaza (20,20) onto upper plaza (20,18) MUST route via stairs!
    let path = find_walkable_path(&m, (20, 20), (20, 18)).expect("path onto plaza");
    let climbed_via_stair = path
        .windows(2)
        .any(|w| m.is_stair_transition(w[0].0, w[0].1, w[1].0, w[1].1));
    assert!(
        climbed_via_stair,
        "Path from (20,20) to (20,18) MUST ascend via a stone staircase: {path:?}"
    );
    for w in path.windows(2) {
        assert!(
            m.can_step_between(w[0].0, w[0].1, w[1].0, w[1].1),
            "Every A* hop must obey can_step_between: {:?} -> {:?}",
            w[0],
            w[1]
        );
    }
}

#[test]
fn stair_orientation_and_smooth_surface_height_ramp_are_consistent() {
    assert_eq!(stair_uphill_dir(0.0), (0, -1));
    assert_eq!(stair_uphill_dir(180.0), (0, 1));
    assert_eq!(stair_uphill_dir(-90.0), (1, 0));
    assert_eq!(stair_uphill_dir(270.0), (1, 0));
    assert_eq!(stair_uphill_dir(90.0), (-1, 0));

    let m = load_map_file("assets/maps/map_changan_city.json");
    // Stair at (23, 20) climbs North (0, -1) from elev=1 (0.0m) to elev=2 (0.42m)
    let h_foot = m.sample_surface_height(23.0, 20.45);
    let h_mid = m.sample_surface_height(23.0, 20.0);
    let h_top = m.sample_surface_height(23.0, 19.55);
    assert!(
        h_foot < h_mid && h_mid < h_top,
        "Stair surface height must increase monotonically uphill: foot={h_foot}, mid={h_mid}, top={h_top}"
    );
    assert!((h_mid - 0.21).abs() < 0.05, "Mid-stair height should be ~0.21m, got {h_mid}");

    // Non-stair terrace rim cell (20, 19) at elev=2 (0.42m) next to (20, 20) at elev=1 (0.0m)
    // must stay flat at 0.42m near its own edge instead of bleeding down into the cliff!
    let h_rim = m.sample_surface_height(20.0, 19.40);
    assert!(
        (h_rim - 0.42).abs() < 0.02,
        "Flat terrace rim near balustrade must not sink into cliff drop: got {h_rim}"
    );
}

#[test]
fn guild_war_battlefield_maps_preserve_fair_east_west_traversal() {
    for rel in [
        "assets/maps_ext/map_guild_war_citadel.json",
        "assets/maps_ext/map_guild_war_sky_isle.json",
        "assets/maps_ext/map_guild_war_abyss_rift.json",
    ] {
        let m = load_map_file(rel);
        let spawns: Vec<(usize, usize)> = m
            .markers
            .iter()
            .filter(|mk| mk.kind == "spawn" || mk.kind == "war_gate")
            .map(|mk| (mk.x, mk.y))
            .collect();
        let center = m
            .markers
            .iter()
            .filter(|mk| matches!(mk.kind.as_str(), "boss" | "guild_flag"))
            .map(|mk| (mk.x, mk.y))
            .min_by_key(|(x, _)| x.abs_diff(m.width / 2))
            .expect("center guild war objective");
        let west = spawns
            .iter()
            .min_by_key(|(x, _)| *x)
            .copied()
            .expect("west base");
        let east = spawns
            .iter()
            .max_by_key(|(x, _)| *x)
            .copied()
            .expect("east base");
        let w_len = find_walkable_path(&m, west, center)
            .expect("west->center path")
            .len();
        let e_len = find_walkable_path(&m, east, center)
            .expect("east->center path")
            .len();
        assert!(
            w_len.abs_diff(e_len) <= 3,
            "Map {} East-West center distance imbalance: west={w_len}, east={e_len}",
            m.id
        );
    }
}
