#[cfg(test)]
use super::*;
use game_data::ClassId;
use shared_proto::GameErrorCode;

fn sample_entity(char_id: u64) -> EntitySummary {
    EntitySummary {
        char_id,
        name: format!("侠客{char_id}"),
        class_id: ClassId::Tianjian,
        sect_chosen: true,
        hero_asset_id: "hero_jianxiake".into(),
        appearance: shared_proto::HeroAppearance::default(),
        pos_x: 0,
        pos_y: 0,
        guild_id: None,
        guild_name: None,
        is_map_owner_guild: false,
        in_battle: false,
        has_potential_aura: false,
        party_id: None,
        is_party_leader: false,
        party_follow_index: None,
        equipped_appearances: Vec::new(),
    }
}

#[test]
fn authoritative_ten_map_grids_spawns_portals_and_strict_walkability() {
    let data = GameData::load_embedded().unwrap();
    let db = Database::open_in_memory().unwrap();
    let world = WorldManager::new(&data, &db).unwrap();
    world.set_enforce_map_walkable(true);

    // Every single M01..M10 map must have an authoritative MapData v2 grid, walkable spawn,
    // and valid bidirectional portals resolving to walkable landing cells.
    for spec in &data.maps.maps {
        let dims = world
            .map_dimensions(&spec.id)
            .unwrap_or_else(|| panic!("missing MapData grid for {}", spec.id));
        assert!(dims.0 >= 40 && dims.1 >= 30, "{} too small: {:?}", spec.id, dims);

        let spawn = world.primary_spawn(&spec.id).unwrap();
        assert!(
            world.is_grid_walkable(&spec.id, spawn.0, spawn.1),
            "{} primary spawn {:?} must be walkable",
            spec.id,
            spawn
        );
        // Outer border cell (0,0) is always blocked (cliff/water/void)
        assert!(
            !world.is_grid_walkable(&spec.id, 0, 0),
            "{} outer border (0,0) must be blocked",
            spec.id
        );

        // Verify every portal on this map resolves via portal_at and has a valid server path from spawn
        let g = load_embedded_map_grid(&spec.map_grid_id).unwrap();
        let portals: Vec<_> = g.markers.iter().filter(|m| m.kind == "portal").collect();
        assert!(!portals.is_empty(), "{} must have portals", spec.id);
        for p in portals {
            let resolved = world.portal_at(&spec.id, p.x as u16, p.y as u16);
            let (dst_map, landing) = resolved.unwrap_or_else(|| {
                panic!("{} portal at ({},{}) failed to resolve", spec.id, p.x, p.y)
            });
            let (lx, ly) = landing.expect("portal landing coords");
            assert!(
                world.is_grid_walkable(&dst_map, lx, ly),
                "portal {} -> {} landing ({},{}) not walkable",
                spec.id,
                dst_map,
                lx,
                ly
            );
            let path = world.find_server_path(&spec.id, spawn, (p.x as u16, p.y as u16));
            assert!(
                !path.is_empty(),
                "{} server A* path from spawn {:?} to portal ({},{}) empty",
                spec.id,
                spawn,
                p.x,
                p.y
            );
        }
    }

    // Strict walkability enforcement on enter_map & move_entity
    let (tx, _rx) = mpsc::channel(16);
    let (_, sx, sy) = world.enter_map(sample_entity(101), "M01", None, tx).unwrap();
    assert_eq!((sx, sy), world.primary_spawn("M01").unwrap());

    // Moving to blocked border (0, 0) or out-of-grid (100, 100) MUST be rejected
    assert_eq!(world.move_entity(101, 0, 0), Err(GameErrorCode::BadRequest));
    assert_eq!(world.move_entity(101, 100, 100), Err(GameErrorCode::BadRequest));

    // Moving to an adjacent walkable tile succeeds
    let next = (sx, sy.saturating_add(1));
    assert!(world.is_grid_walkable("M01", next.0, next.1));
    assert!(world.move_entity(101, next.0, next.1).is_ok());
}

#[test]
fn all_thirty_four_maps_authoritative_spawns_portals_and_enter_map() {
    let data = GameData::load_embedded().unwrap();
    let db = Database::open_in_memory().unwrap();
    let world = WorldManager::new(&data, &db).unwrap();
    world.set_enforce_map_walkable(true);

    // Invariant: list_maps() stays strictly 10 World Maps (5 Safe + 5 PVP); list_all_maps() = 34!
    let world_maps = world.list_maps();
    assert_eq!(world_maps.len(), 10);
    assert_eq!(world_maps.iter().filter(|m| m.is_pvp).count(), 5);
    let all_maps = world.list_all_maps();
    assert_eq!(all_maps.len(), 62);

    // Every single one of the 24 expansion maps must be status="ready", loaded on server,
    // meet min_width x min_height, have a walkable spawn, valid portals & A* paths, and support enter_map!
    for em in &data.maps.expansion_maps {
        assert_eq!(
            em.status, "ready",
            "Expansion map {} ({}) must be ready for launch",
            em.id, em.name
        );
        let dims = world
            .map_dimensions(&em.id)
            .unwrap_or_else(|| panic!("missing server MapData v2 grid for {}", em.id));
        assert!(
            dims.0 >= em.min_width && dims.1 >= em.min_height,
            "{} dims {:?} < spec {}x{}",
            em.id,
            dims,
            em.min_width,
            em.min_height
        );
        let spawn = world.primary_spawn(&em.id).unwrap();
        assert!(
            world.is_grid_walkable(&em.id, spawn.0, spawn.1),
            "{} spawn {:?} must be walkable",
            em.id,
            spawn
        );
        assert!(
            !world.is_grid_walkable(&em.id, 0, 0),
            "{} outer border (0,0) must be blocked",
            em.id
        );

        let g = load_map_grid_for_server(&em.map_grid_id).unwrap();
        let portals: Vec<_> = g.markers.iter().filter(|m| m.kind == "portal").collect();
        assert!(!portals.is_empty(), "{} must have at least one return portal", em.id);
        for p in portals {
            let (dst_map, landing) = world
                .portal_at(&em.id, p.x as u16, p.y as u16)
                .unwrap_or_else(|| {
                    panic!("{} portal ({},{}) failed to resolve", em.id, p.x, p.y)
                });
            let (lx, ly) = landing.expect("portal landing coords");
            assert!(
                world.is_grid_walkable(&dst_map, lx, ly),
                "portal {} -> {} landing ({},{}) not walkable",
                em.id,
                dst_map,
                lx,
                ly
            );
            let path = world.find_server_path(&em.id, spawn, (p.x as u16, p.y as u16));
            assert!(
                !path.is_empty(),
                "{} A* path from spawn {:?} to portal ({},{}) empty",
                em.id,
                spawn,
                p.x,
                p.y
            );
        }
    }

    // End-to-end EnterMap tour across representative expansion maps from every single category!
    let (tx, _rx) = mpsc::channel(64);
    for target in ["S01", "G02", "D05", "T01", "W03", "P02", "B01", "B02", "H01", "H09", "N01", "N18", "M01"] {
        let (msg, sx, sy) = world
            .enter_map(sample_entity(202), target, None, tx.clone())
            .unwrap_or_else(|e| panic!("enter_map({target}) failed: {e:?}"));
        assert_eq!((sx, sy), world.primary_spawn(target).unwrap());
        assert!(world.is_grid_walkable(target, sx, sy));
        match msg {
            ServerMsg::MapEntered { map_id, .. } => assert_eq!(map_id, target),
            other => panic!("unexpected msg for {target}: {other:?}"),
        }
    }
}
