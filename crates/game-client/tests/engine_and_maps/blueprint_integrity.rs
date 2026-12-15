use std::collections::BTreeSet;
use std::path::Path;

use game_client::{
    AssetCatalog, AUDIO_BLUEPRINTS, EXPANDED_PET_BLUEPRINTS, ITEM_BLUEPRINTS, MAP_BLUEPRINTS,
    VISUAL_BLUEPRINTS,
};
use game_data::{GameData, Grade};
use xianforge_core::{find_walkable_path, rarity_palette};

#[test]
fn full_game_data_asset_catalog_zero_broken_links() {
    let data = GameData::load_embedded().expect("embedded GameData must be valid");
    let catalog = AssetCatalog::load_embedded().expect("embedded AssetCatalog must load");

    let report = catalog
        .validate_against_game_data(&data)
        .unwrap_or_else(|errs| panic!("Asset integrity validation failed:\n{}", errs.join("\n")));

    assert_eq!(report.classes_verified, 4);
    assert_eq!(report.skills_vfx_verified, 26);
    assert_eq!(report.pets_verified, 32);
    assert_eq!(report.equipment_slots_verified, 6);
    assert_eq!(report.gems_verified, 6);
    assert_eq!(report.medicines_verified, 13);
    assert_eq!(report.distinct_medicine_blueprints, 8);
    assert_eq!(report.artifacts_verified, 24);
    assert_eq!(report.distinct_artifact_blueprints, 24);
    assert_eq!(report.maps_verified, 10);
    assert_eq!(report.boss_variants_verified, 3);
    assert!(report.vfx_verified >= 43);
    assert_eq!(report.bgm_verified, 7);
    assert!(report.sfx_verified >= 66);
    assert!(report.ui_components >= 20);
    assert_eq!(report.visual_blueprints, AssetCatalog::total_visual_blueprints());
    assert_eq!(report.map_blueprints, MAP_BLUEPRINTS.len());
    assert_eq!(report.audio_blueprints, AUDIO_BLUEPRINTS.len());

    // Zero-huge-image guarantee: entire game's 239+ pure-text blueprints stay well under 384 KB raw (< 50 KB gzip)!
    assert_eq!(report.items_catalog_verified, 222);
    assert!(
        report.embedded_text_bytes < 384 * 1024,
        "Pure-text declarative asset catalog unexpectedly large: {} bytes",
        report.embedded_text_bytes
    );

    assert_eq!(AssetCatalog::boss_asset_id_for_activity("star_mansions"), Some("boss_star_mansion"));
    assert_eq!(AssetCatalog::boss_asset_id_for_activity("hexagram_trials"), Some("boss_hexagram_sovereign"));
    assert_eq!(AssetCatalog::boss_asset_id_for_activity("five_peaks_purge"), Some("boss_five_peaks_demon"));
}

#[test]
fn every_embedded_visual_blueprint_compiles_cleanly_including_extends_and_grades() {
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let mut compiled = 0usize;
    for id in catalog.visual_ids() {
        let model = catalog
            .compile_visual(id)
            .unwrap_or_else(|e| panic!("Visual blueprint '{id}' failed to compile: {e}"));
        assert!(model.vertex_count() > 50, "Too few vertices in '{id}': {}", model.vertex_count());
        assert!(model.triangle_count() > 50, "Too few triangles in '{id}': {}", model.triangle_count());
        compiled += 1;
    }
    assert_eq!(compiled, AssetCatalog::total_visual_blueprints());

    // Verify all 4 medicine categories support dynamic Tiangan quality frame tinting
    for med_id in ["item_med_heal", "item_med_mp", "item_med_cleanse_seal", "item_med_cleanse_debuff"] {
        for (grade, expected_rarity) in [
            (Grade::Ding, "grade_ding"),
            (Grade::Bing, "grade_bing"),
            (Grade::Yi, "grade_yi"),
            (Grade::Jia, "grade_jia"),
        ] {
            let m = catalog
                .compile_visual_with_grade(med_id, grade)
                .unwrap_or_else(|e| panic!("Medicine '{med_id}' grade {grade:?} compile failed: {e}"));
            assert_eq!(m.rarity, expected_rarity);
            let rp = rarity_palette(&m.rarity);
            assert!(rp.border.starts_with('#'));
        }
    }

    // Verify derived Boss variants genuinely scale & dye from base templates without redrawing
    let base_golem = catalog.compile_visual("mob_rune_golem").unwrap();
    let demon_boss = catalog.compile_visual("boss_five_peaks_demon").unwrap();
    assert!(
        demon_boss.bones.get("root").unwrap().rest_scale[0]
            > base_golem.bones.get("root").unwrap().rest_scale[0],
        "boss_five_peaks_demon must scale up root bone via bone_edits"
    );
    let star_boss = catalog.compile_visual("boss_star_mansion").unwrap();
    let hex_boss = catalog.compile_visual("boss_hexagram_sovereign").unwrap();
    assert!(star_boss.triangle_count() > 500);
    assert!(hex_boss.triangle_count() > 500);
}

#[test]
fn every_embedded_map_has_valid_spawn_to_portal_bfs_and_all_25_audios_synthesize() {
    let catalog = AssetCatalog::load_embedded().expect("catalog");

    // 1. All 10 world maps: verify spawn -> every portal has an actual shortest walkable BFS path
    for map_id in catalog.map_ids() {
        let map = catalog.load_map(map_id).unwrap_or_else(|e| panic!("load map {map_id}: {e}"));
        let spawn = map
            .markers
            .iter()
            .find(|m| m.kind == "spawn")
            .unwrap_or_else(|| panic!("Map '{map_id}' has no spawn marker"));
        let portals: Vec<_> = map.markers.iter().filter(|m| m.kind == "portal").collect();
        assert!(!portals.is_empty(), "Map '{map_id}' must have at least 1 portal");
        for portal in portals {
            let path = find_walkable_path(&map, (spawn.x, spawn.y), (portal.x, portal.y))
                .unwrap_or_else(|| panic!("Map '{map_id}' portal '{}' unreachable via BFS", portal.label));
            assert!(path.len() >= 2);
            assert!(path.iter().all(|&(x, y)| map.is_walkable(x, y)));
        }
    }

    // 2. All 25 procedural audio blueprints (7 BGM + 18 SFX) synthesize finite, non-silent stereo buffers
    for audio_id in catalog.audio_ids() {
        let buf = catalog
            .synthesize_audio(audio_id, 0)
            .unwrap_or_else(|e| panic!("Audio blueprint '{audio_id}' synthesis failed: {e}"));
        assert!(buf.left.len() > 2000, "Audio '{audio_id}' too short: {} samples", buf.left.len());
        assert_eq!(buf.left.len(), buf.right.len());
        let peak = buf
            .left
            .iter()
            .chain(buf.right.iter())
            .map(|s| s.abs())
            .fold(0.0f32, f32::max);
        assert!(peak > 0.01 && peak.is_finite(), "Audio '{audio_id}' silent or NaN: peak={peak}");
    }
}

#[test]
fn assets_directory_matches_embedded_manifest_with_zero_binary_bloat() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let assets_dir = manifest_dir.join("../../assets");
    let maps_ext_dir = assets_dir.join("maps_ext");
    let biome_themes_dir = assets_dir.join("maps").join("biome_themes");
    let materials_dir = assets_dir.join("materials");
    let mesh_graphs_dir = assets_dir.join("mesh_graphs");
    let mut disk_ids = BTreeSet::new();
    let mut streamed_ext_count = 0usize;
    let mut stack = vec![assets_dir.clone()];
    let mut total_core_disk_bytes = 0u64;

    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("read assets dir").flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
                continue;
            }
            let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
            assert!(
                matches!(ext.as_str(), "yaml" | "yml" | "json"),
                "Zero-huge-image redline violated: unexpected non-declarative file in assets/: {}",
                p.display()
            );
            let fname = p.file_name().and_then(|s| s.to_str()).unwrap();
            if fname.starts_with("batch_") {
                continue;
            }
            if p.starts_with(&maps_ext_dir) {
                // Tier-2 On-Demand Streamed Expansion Maps: validate JSON schema & single-island connectivity
                let raw = std::fs::read_to_string(&p).expect("read maps_ext json");
                let val = xianforge_core::parse_json(&raw)
                    .unwrap_or_else(|e| panic!("Invalid JSON in {}: {e}", p.display()));
                let md = xianforge_core::MapData::from_value(&val)
                    .unwrap_or_else(|e| panic!("Invalid MapData in {}: {e}", p.display()));
                let conn = xianforge_core::analyze_map_connectivity(&md);
                assert!(
                    conn.errors.is_empty() && conn.islands == 1,
                    "Streamed expansion map {} connectivity failed: islands={} errs={:?}",
                    md.id,
                    conn.islands,
                    conn.errors
                );
                streamed_ext_count += 1;
                continue;
            }
            if p.starts_with(&biome_themes_dir) {
                let raw = std::fs::read_to_string(&p).expect("read biome theme yaml");
                xianforge_core::parse_biome_theme_yaml(&raw, None)
                    .unwrap_or_else(|e| panic!("Invalid biome theme {}: {e}", p.display()));
                total_core_disk_bytes += std::fs::metadata(&p).unwrap().len();
                continue;
            }
            if p.starts_with(&materials_dir) {
                let raw = std::fs::read_to_string(&p).expect("read material library yaml");
                xianforge_core::parse_material_library_yaml(&raw)
                    .unwrap_or_else(|e| panic!("Invalid material library {}: {e}", p.display()));
                total_core_disk_bytes += std::fs::metadata(&p).unwrap().len();
                continue;
            }
            if fname == "tokens.yaml" {
                let raw = std::fs::read_to_string(&p).expect("read ui tokens yaml");
                xianforge_core::parse_ui_tokens_yaml(&raw)
                    .unwrap_or_else(|e| panic!("Invalid ui tokens {}: {e}", p.display()));
                total_core_disk_bytes += std::fs::metadata(&p).unwrap().len();
                continue;
            }
            if p.starts_with(&mesh_graphs_dir) {
                let raw = std::fs::read_to_string(&p).expect("read mesh_graph yaml");
                xianforge_core::compile_mesh_graph_yaml(&raw)
                    .unwrap_or_else(|e| panic!("Invalid mesh_graph {}: {e}", p.display()));
                total_core_disk_bytes += std::fs::metadata(&p).unwrap().len();
                continue;
            }
            total_core_disk_bytes += std::fs::metadata(&p).unwrap().len();
            let stem = p.file_stem().and_then(|s| s.to_str()).unwrap().to_string();
            disk_ids.insert(stem);
        }
    }

    let embedded_ids: BTreeSet<String> = VISUAL_BLUEPRINTS
        .iter()
        .chain(ITEM_BLUEPRINTS.iter())
        .chain(EXPANDED_PET_BLUEPRINTS.iter())
        .chain(MAP_BLUEPRINTS.iter())
        .chain(AUDIO_BLUEPRINTS.iter())
        .chain(game_client::assets::life_vfx_blueprints::LIFE_VFX_BLUEPRINTS.iter())
        .chain(game_client::assets::ui_blueprints::UI_BLUEPRINTS.iter())
        .map(|b| b.id.to_string())
        .collect();

    let missing_in_embedded: Vec<_> = disk_ids.difference(&embedded_ids).collect();
    let extra_in_embedded: Vec<_> = embedded_ids.difference(&disk_ids).collect();
    assert!(
        missing_in_embedded.is_empty(),
        "Blueprints on disk in assets/ not mounted in AssetCatalog: {:?}",
        missing_in_embedded
    );
    assert!(
        extra_in_embedded.is_empty(),
        "Blueprints in AssetCatalog missing on disk: {:?}",
        extra_in_embedded
    );
    assert!(
        total_core_disk_bytes < 512 * 1024,
        "Total Tier-1 core declarative assets/ byte footprint too large: {} bytes (streamed_ext={})",
        total_core_disk_bytes,
        streamed_ext_count
    );
}


#[test]
fn web_dist_blueprint_bundle_preserves_all_32_creatures_mounts_and_npcs() {
    let dist_bundle = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../web-client/dist/blueprints.bundle.json");
    if !dist_bundle.exists() {
        return;
    }
    let raw = std::fs::read_to_string(&dist_bundle).expect("read web-client/dist/blueprints.bundle.json");
    let bundle = game_client::BlueprintBundle::from_json(&raw).expect("parse BlueprintBundle");
    let catalog = bundle.into_catalog().expect("into_catalog");
    let data = GameData::load_embedded().expect("GameData");
    let report = catalog
        .validate_against_game_data(&data)
        .unwrap_or_else(|errs| panic!("web-client/dist/blueprints.bundle.json validation failed:\n{}", errs.join("\n")));
    assert_eq!(report.pets_verified, 32, "all 32 summon pets must exist in web-client/dist/blueprints.bundle.json");
    for pet in &data.pets.archetypes {
        let model = catalog
            .compile_visual(&pet.asset_id)
            .unwrap_or_else(|e| panic!("dist bundle pet {} ({}) failed to compile: {e}", pet.id, pet.asset_id));
        assert_eq!(model.category, "creature", "pet {} must compile as creature, not humanoid", pet.id);
    }
    for req in ["boss_five_peaks_demon", "mount_flying_sword", "mount_cloud_crane", "npc_elder_taishang"] {
        assert!(catalog.has_visual(req), "dist bundle missing required visual {req}");
    }
}
