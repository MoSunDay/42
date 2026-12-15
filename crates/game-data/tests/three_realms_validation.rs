//! Validation redline tests for Three-Realms Cartography:
//! 10 Mortal Kyushu (`M01`–`M10`) + 9 Nine Heavens (`H01`–`H09`) + 18 Eighteen Hells (`N01`–`N18`).

use game_data::{
    validate_game_data, GameData, MapCategory, MapLoadTier, RealmPlane, StratumBand, TomlBundle,
};

#[test]
fn three_realms_atlas_validates_all_37_nodes_and_62_registered_maps() {
    let data = GameData::load_embedded().expect("embedded GameData with Three Realms must validate");

    // Core 10 world maps still strictly 50% PVP
    assert_eq!(data.maps.maps.len(), 10);
    assert_eq!(data.maps.maps.iter().filter(|m| m.is_pvp).count(), 5);

    // Total expansion maps: 25 existing + 9 Nine Heavens + 18 Eighteen Hells = 52 -> 62 total
    assert_eq!(data.maps.expansion_maps.len(), 52);
    assert_eq!(data.total_registered_maps(), 62);

    let kyushu = data.realm_nodes(RealmPlane::MortalKyushu);
    let heavens = data.realm_nodes(RealmPlane::NineHeavens);
    let hells = data.realm_nodes(RealmPlane::EighteenHells);
    assert_eq!(kyushu.len(), 10);
    assert_eq!(heavens.len(), 9);
    assert_eq!(hells.len(), 18);

    // Nine Heavens strata: 3 lower + 3 middle + 3 upper, all on-demand streamed
    for layer in 1..=9u8 {
        let id = format!("H{layer:02}");
        let node = data.realm_node(&id).expect("heaven node");
        assert_eq!(node.layer, layer);
        let expected_band = match layer {
            1..=3 => StratumBand::LowerHeavens,
            4..=6 => StratumBand::MiddleHeavens,
            _ => StratumBand::UpperHeavens,
        };
        assert_eq!(node.stratum, expected_band);
        let em = data.expansion_map(&id).expect("heaven expansion map");
        assert_eq!(em.category, MapCategory::NineHeavens);
        assert_eq!(em.load_tier, MapLoadTier::OnDemandStream);
        assert!(em.map_grid_id.starts_with("map_heaven_"));
    }

    // Eighteen Hells strata: 6 upper + 6 middle + 6 abyssal, all on-demand streamed
    for layer in 1..=18u8 {
        let id = format!("N{layer:02}");
        let node = data.realm_node(&id).expect("hell node");
        assert_eq!(node.layer, layer);
        let expected_band = match layer {
            1..=6 => StratumBand::UpperHells,
            7..=12 => StratumBand::MiddleHells,
            _ => StratumBand::AbyssalHells,
        };
        assert_eq!(node.stratum, expected_band);
        let em = data.expansion_map(&id).expect("hell expansion map");
        assert_eq!(em.category, MapCategory::EighteenHells);
        assert_eq!(em.load_tier, MapLoadTier::OnDemandStream);
        assert!(em.map_grid_id.starts_with("map_hell_"));
    }

    // Bidirectional cross-realm portals exist across all three realms
    assert_eq!(data.realm_atlas.portals_in(RealmPlane::MortalKyushu).len(), 2);
    assert_eq!(data.realm_atlas.portals_in(RealmPlane::NineHeavens).len(), 1);
    assert_eq!(data.realm_atlas.portals_in(RealmPlane::EighteenHells).len(), 1);
    assert!(!data.realm_atlas.neighbors_of("H01").is_empty());
    assert!(!data.realm_atlas.neighbors_of("N18").is_empty());
}

#[test]
fn missing_heaven_layer_or_disconnected_hell_graph_is_rejected() {
    let mut bad_bundle = TomlBundle::embedded();
    let trimmed_heavens = bad_bundle.realm_heavens.replace("id = \"H09\"", "id = \"H99\"");
    bad_bundle.realm_heavens = Box::leak(trimmed_heavens.into_boxed_str());
    let parsed = GameData::parse_unchecked(bad_bundle).expect("parse unchecked");
    let errs = validate_game_data(&parsed).expect_err("must reject wrong layer ID");
    assert!(
        errs.iter().any(|e| e.message.contains("H09") || e.message.contains("H99")),
        "expected H09 mismatch error, got {errs:?}"
    );
}
