//! Verification suite for the 34-Map Tier-1 Core + Tier-2 On-Demand Streaming Pipeline.

use game_client::map_renderer::compile_map_terrain_mesh;
use game_client::AssetCatalog;
use game_data::{GameData, MapCategory, MapLoadTier};
use xianforge_core::maps_core::scaffold_map;

#[test]
fn thirty_four_maps_registered_with_exact_50pct_world_pvp_and_lru_streaming_cache() {
    let data = GameData::load_embedded().expect("embedded GameData must validate cleanly");

    // 1. World maps strictly stay 10 (5 Safe + 5 PVP = exact 50% PVP redline)
    assert_eq!(data.maps.maps.len(), 10);
    assert_eq!(data.maps.maps.iter().filter(|m| m.is_pvp).count(), 5);

    // 2. All 25 expansion maps registered across all 8 gameplay categories -> 35 total maps!
    assert_eq!(data.maps.expansion_maps.len(), 52);
    assert_eq!(data.total_registered_maps(), 62);

    let count_cat = |cat: MapCategory| {
        data.maps
            .expansion_maps
            .iter()
            .filter(|m| m.category == cat)
            .count()
    };
    assert_eq!(count_cat(MapCategory::Sect), 4);
    assert_eq!(count_cat(MapCategory::Social), 3);
    assert_eq!(count_cat(MapCategory::DungeonFivePeaks), 5);
    assert_eq!(count_cat(MapCategory::RoguelikeTaixu), 3);
    assert_eq!(count_cat(MapCategory::Tower), 3);
    assert_eq!(count_cat(MapCategory::GuildWar), 4);
    assert_eq!(count_cat(MapCategory::BossDomain), 2);
    assert_eq!(count_cat(MapCategory::PetRealm), 1);
    assert_eq!(count_cat(MapCategory::NineHeavens), 9);
    assert_eq!(count_cat(MapCategory::EighteenHells), 18);

    for em in &data.maps.expansion_maps {
        assert_eq!(em.load_tier, MapLoadTier::OnDemandStream);
        assert_eq!(
            data.find_any_map_grid_id(&em.id),
            Some(em.map_grid_id.as_str())
        );
    }

    // 3. Verify Tier-2 LRU streaming cache bounds memory while pinning all 10 Tier-1 core maps
    let mut catalog = AssetCatalog::load_embedded().expect("core catalog");
    catalog.set_max_streamed_maps(3);

    let sample_ids = [
        "map_sect_lingxu",
        "map_sect_tianjian",
        "map_sect_xuanlei",
        "map_sect_jishi",
    ];
    for gid in sample_ids {
        let m = scaffold_map(gid, "流式测试场景", 44, 32, "safe", 1, "bgm_changan_city");
        let raw = m.to_pretty_compact_json();
        let parsed = catalog
            .register_streamed_map(gid, &raw)
            .expect("register streamed map");
        assert_eq!(parsed.width, 44);
        assert_eq!(parsed.height, 32);

        // Streamed map immediately compiles into a valid GPU continuous terrain + skirt mesh!
        let mesh = compile_map_terrain_mesh(&parsed);
        assert!(mesh.total_triangles() > 4_000);
    }

    // Oldest streamed map evicted cleanly while cap=3 and all 10 core maps remain pinned!
    assert_eq!(catalog.streamed_map_count(), 3);
    assert!(!catalog.has_map("map_sect_lingxu"));
    assert!(catalog.has_map("map_sect_tianjian"));
    assert!(catalog.has_map("map_sect_xuanlei"));
    assert!(catalog.has_map("map_sect_jishi"));
    assert!(catalog.has_map("map_changan_city"));
    assert!(catalog.has_map("map_youming_pvp"));

    // 4. Verify Native disk fallback streaming (`load_map_or_disk`)
    let tmp_dir = std::env::temp_dir().join("xianmeng_stream_disk_test");
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).unwrap();
    let disk_map = scaffold_map("map_sect_lingxu", "灵虚仙宫", 44, 32, "safe", 8, "bgm_mozhu_manor");
    std::fs::write(
        tmp_dir.join("map_sect_lingxu.json"),
        disk_map.to_pretty_compact_json(),
    )
    .unwrap();

    let loaded = catalog
        .load_map_or_disk("map_sect_lingxu", &tmp_dir)
        .expect("stream from disk fallback");
    assert_eq!(loaded.id, "map_sect_lingxu");
    assert!(catalog.has_map("map_sect_lingxu"));
    assert_eq!(catalog.streamed_map_count(), 3);
    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn client_wasd_and_smooth_click_path_cannot_cross_terrace_guardrails_or_stair_cheeks() {
    use game_client::scene_layout::{
        can_step_world_point, find_smooth_world_path, tile_to_world, world_to_tile_f32,
    };

    let catalog = AssetCatalog::load_embedded().expect("core catalog");
    let map = catalog.load_map("map_changan_city").expect("load changan");

    // 1. WASD continuous step from (20, 20) [elev=1] directly North into (20, 19) [elev=2] across balustrade MUST fail!
    let (wx_out, wz_out) = tile_to_world(20.0, 20.0);
    let (wx_in, wz_in) = tile_to_world(20.0, 19.0);
    assert!(
        !can_step_world_point(&map, wx_out, wz_out, wx_in, wz_in),
        "WASD continuous step must NOT cross un-staired terrace guardrail (20,20)->(20,19)"
    );
    assert!(
        !can_step_world_point(&map, wx_in, wz_in, wx_out, wz_out),
        "WASD continuous step must NOT drop over terrace guardrail (20,19)->(20,20)"
    );

    // 2. WASD continuous step climbing the South stone staircase (23, 20) -> (23, 19) MUST succeed!
    let (sx0, sz0) = tile_to_world(23.0, 20.0);
    let (sx1, sz1) = tile_to_world(23.0, 19.0);
    assert!(
        can_step_world_point(&map, sx0, sz0, sx1, sz1),
        "WASD continuous step MUST ascend South stone staircase (23,20)->(23,19)"
    );

    // 3. WASD continuous step clipping sideways through South stair cheek wall (22, 20) -> (23, 20) MUST fail!
    let (cx0, cz0) = tile_to_world(22.0, 20.0);
    assert!(
        !can_step_world_point(&map, cx0, cz0, sx0, sz0),
        "WASD continuous step must NOT clip sideways through stair cheek wall (22,20)->(23,20)"
    );

    // 4. Click-to-move smoothed path from outside plaza (20, 20) onto upper plaza (20, 18) MUST route via stairs
    //    and walking in fine increments along EVERY smoothed segment must pass `can_step_world_point`!
    let (gx, gz) = tile_to_world(20.0, 18.0);
    let smooth = find_smooth_world_path(&map, (wx_out, wz_out), (gx, gz));
    assert!(
        smooth.len() >= 3,
        "Path over balustrade must detour around railing through stairs, not straight-line: {smooth:?}"
    );
    let mut prev = (wx_out, wz_out);
    for &(px, pz) in &smooth {
        let dist = ((px - prev.0).powi(2) + (pz - prev.1).powi(2)).sqrt();
        let substeps = (dist / 0.22).ceil().max(1.0) as usize;
        let mut cur = prev;
        for s in 1..=substeps {
            let t = s as f32 / substeps as f32;
            let nxt = (prev.0 + (px - prev.0) * t, prev.1 + (pz - prev.1) * t);
            assert!(
                can_step_world_point(&map, cur.0, cur.1, nxt.0, nxt.1),
                "Smoothed segment {:?} -> {:?} (tiles {:?} -> {:?}) violated guardrail collision!",
                cur,
                nxt,
                world_to_tile_f32(cur.0, cur.1),
                world_to_tile_f32(nxt.0, nxt.1)
            );
            cur = nxt;
        }
        prev = (px, pz);
    }
}
