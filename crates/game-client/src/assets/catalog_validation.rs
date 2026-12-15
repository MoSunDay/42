//! Cross-validation of `GameData` asset references against embedded blueprints and procedural
//! 3D equipment icons (`xianforge_core`).

use std::collections::BTreeSet;

use game_data::GameData;
use xianforge_core::{analyze_map_connectivity, generate_xianmeng_ui_components};

use super::catalog::{AssetCatalog, AssetCoverageReport, AUDIO_BLUEPRINTS, VISUAL_BLUEPRINTS};

impl AssetCatalog {
    /// Cross-validate 100% of `GameData` asset references against embedded declarative blueprints.
    /// Zero broken links, zero duplicate artifact placeholders, valid walkability grids on all 10 maps.
    pub fn validate_against_game_data(&self, data: &GameData) -> Result<AssetCoverageReport, Vec<String>> {
        let mut errors = Vec::new();
        let mut skills_vfx_verified = 0usize;

        // 1. 4 Classes, 26 distinct skill VFX & 4 class passive VFX
        let mut seen_skill_vfx = BTreeSet::new();
        for cls in &data.classes.classes {
            if !self.has_visual(&cls.hero_asset_id) {
                errors.push(format!("Class {:?} missing hero_asset_id '{}'", cls.id, cls.hero_asset_id));
            }
            for sk in &cls.skills {
                if !self.has_visual(&sk.vfx_asset_id) {
                    errors.push(format!("Skill '{}' missing vfx_asset_id '{}'", sk.id, sk.vfx_asset_id));
                } else if !seen_skill_vfx.insert(sk.vfx_asset_id.clone()) {
                    errors.push(format!(
                        "Skill '{}' reuses duplicate vfx_asset_id '{}' (expected 26 unique skill VFX)",
                        sk.id, sk.vfx_asset_id
                    ));
                } else {
                    skills_vfx_verified += 1;
                }
            }
        }
        for pv in ["vfx_passive_lingxu", "vfx_passive_tianjian", "vfx_passive_xuanlei", "vfx_passive_jishi"] {
            if !self.has_visual(pv) {
                errors.push(format!("Missing class passive trigger VFX blueprint '{pv}'"));
            }
        }

        // 2. 5 Summon Pet Archetypes
        for pet in &data.pets.archetypes {
            if !self.has_visual(&pet.asset_id) {
                errors.push(format!("Pet '{}' missing asset_id '{}'", pet.id, pet.asset_id));
            }
        }

        // 3. 6 Equipment Slots
        for slot in &data.equipment.slots {
            if !self.has_visual(&slot.asset_id) {
                errors.push(format!("Equipment slot {:?} missing asset_id '{}'", slot.slot, slot.asset_id));
            }
        }

        // 4. 6 Gems + S-grade Taixu Spirit Anchor Jade + Enlightenment Stone
        for gem in &data.gems.gems {
            if !self.has_visual(&gem.asset_id) {
                errors.push(format!("Gem '{}' missing asset_id '{}'", gem.id, gem.asset_id));
            }
        }
        if !self.has_visual(&data.gems.spirit_anchor_jade.asset_id) {
            errors.push(format!(
                "Spirit Anchor Jade missing asset_id '{}'",
                data.gems.spirit_anchor_jade.asset_id
            ));
        }
        if !self.has_visual(&data.enlightenment.stone_asset_id) {
            errors.push(format!(
                "Enlightenment stone missing asset_id '{}'",
                data.enlightenment.stone_asset_id
            ));
        }

        // 5. 4 Medicine Categories (all 9 medicine entries must point to valid dedicated medicine blueprints)
        let mut med_assets = BTreeSet::new();
        for med in &data.medicines.medicines {
            if !self.has_visual(&med.asset_id) {
                errors.push(format!("Medicine '{}' missing asset_id '{}'", med.id, med.asset_id));
            } else {
                med_assets.insert(med.asset_id.clone());
            }
        }
        if med_assets.len() < 4 {
            errors.push(format!(
                "Expected 4 distinct medicine category blueprints, found {}",
                med_assets.len()
            ));
        }

        // 6. All 24 Tactical Artifacts must resolve to 24 DISTINCT visual blueprints
        let mut art_assets = BTreeSet::new();
        for art in &data.artifacts.artifacts {
            if !self.has_visual(&art.asset_id) {
                errors.push(format!("Artifact '{}' missing asset_id '{}'", art.id, art.asset_id));
            } else if !art_assets.insert(art.asset_id.clone()) {
                errors.push(format!(
                    "Artifact '{}' reuses duplicate asset_id '{}' (each of 24 artifacts must have its own blueprint)",
                    art.id, art.asset_id
                ));
            }
        }

        // 7. All 10 World Maps (grid JSON, connectivity, props, portals, landmarks, BGM)
        for map_spec in &data.maps.maps {
            if !self.has_audio(&map_spec.bgm_asset_id) {
                errors.push(format!("Map '{}' missing bgm_asset_id '{}'", map_spec.id, map_spec.bgm_asset_id));
            }
            for lm in &map_spec.landmark_asset_ids {
                if !self.has_visual(lm) {
                    errors.push(format!("Map '{}' missing landmark_asset_id '{}'", map_spec.id, lm));
                }
            }
            match self.load_map(&map_spec.map_grid_id) {
                Ok(mdata) => {
                    let expected_zone = if map_spec.is_pvp { "pvp" } else { "safe" };
                    if mdata.zone_type != expected_zone {
                        errors.push(format!(
                            "Map '{}' grid '{}' zone_type='{}' mismatches maps.toml is_pvp={}",
                            map_spec.id, map_spec.map_grid_id, mdata.zone_type, map_spec.is_pvp
                        ));
                    }
                    if mdata.bgm != map_spec.bgm_asset_id {
                        errors.push(format!(
                            "Map '{}' grid '{}' bgm='{}' mismatches maps.toml bgm_asset_id='{}'",
                            map_spec.id, map_spec.map_grid_id, mdata.bgm, map_spec.bgm_asset_id
                        ));
                    }
                    let conn = analyze_map_connectivity(&mdata);
                    if !conn.errors.is_empty() {
                        errors.push(format!(
                            "Map '{}' grid '{}' connectivity errors: {:?}",
                            map_spec.id, map_spec.map_grid_id, conn.errors
                        ));
                    }
                    if conn.islands != 1 {
                        errors.push(format!(
                            "Map '{}' grid '{}' has {} disconnected walkable islands (expected 1)",
                            map_spec.id, map_spec.map_grid_id, conn.islands
                        ));
                    }
                    for prop in &mdata.props {
                        if !self.has_visual(&prop.asset_id) {
                            errors.push(format!(
                                "Map '{}' grid '{}' prop '{}' references unknown asset_id '{}'",
                                map_spec.id, map_spec.map_grid_id, prop.label, prop.asset_id
                            ));
                        }
                    }
                    for mk in &mdata.markers {
                        if !mdata.is_walkable(mk.x, mk.y) {
                            errors.push(format!(
                                "Map '{}' grid '{}' marker '{}' ({}) at ({},{}) sits on blocked cell",
                                map_spec.id, map_spec.map_grid_id, mk.label, mk.kind, mk.x, mk.y
                            ));
                        }
                        if mk.kind == "portal" && !self.has_map(&mk.target_map) {
                            errors.push(format!(
                                "Map '{}' grid '{}' portal '{}' points to unknown target_map '{}'",
                                map_spec.id, map_spec.map_grid_id, mk.label, mk.target_map
                            ));
                        }
                    }
                }
                Err(e) => {
                    errors.push(format!("Map '{}' failed loading grid '{}': {e}", map_spec.id, map_spec.map_grid_id));
                }
            }
        }

        // 8. 3 Derived Challenge Boss Variants
        let boss_ids = ["boss_star_mansion", "boss_hexagram_sovereign", "boss_five_peaks_demon"];
        for bid in boss_ids {
            if !self.has_visual(bid) {
                errors.push(format!("Missing challenge boss blueprint '{bid}'"));
            }
        }

        // 9. Master ItemCatalog (210 canonical items) <-> Embedded ITEM_BLUEPRINTS (81 files) 100% binding
        let mut bound_item_assets = BTreeSet::new();
        for def in &data.items.items {
            if !self.has_visual(&def.icon_asset_id) {
                errors.push(format!(
                    "ItemDef '{}' missing embedded icon_asset_id '{}'",
                    def.id, def.icon_asset_id
                ));
            } else {
                bound_item_assets.insert(def.icon_asset_id.clone());
            }
        }
        // Compatibility icons still referenced by legacy medicines.toml / enlightenment.toml
        let mut compat_item_assets = BTreeSet::new();
        for med in &data.medicines.medicines {
            compat_item_assets.insert(med.asset_id.clone());
        }
        compat_item_assets.insert(data.enlightenment.stone_asset_id.clone());
        for eq_slot in &data.equipment.slots {
            compat_item_assets.insert(eq_slot.asset_id.clone());
        }
        for bp in super::item_blueprints::ITEM_BLUEPRINTS {
            if !bound_item_assets.contains(bp.id) && !compat_item_assets.contains(bp.id) {
                errors.push(format!(
                    "Orphan embedded item blueprint '{}' not bound by any ItemDef",
                    bp.id
                ));
            }
        }

        if !errors.is_empty() {
            return Err(errors);
        }

        let vfx_verified = VISUAL_BLUEPRINTS
            .iter()
            .chain(super::pet_blueprints::EXPANDED_PET_BLUEPRINTS.iter())
            .chain(super::life_vfx_blueprints::LIFE_VFX_BLUEPRINTS.iter())
            .filter(|b| b.group == "vfx")
            .count();
        let bgm_verified = AUDIO_BLUEPRINTS.iter().filter(|b| b.group == "bgm").count();
        let sfx_verified = AUDIO_BLUEPRINTS.iter().filter(|b| b.group == "sfx").count();
        let ui_components = generate_xianmeng_ui_components().len();

        Ok(AssetCoverageReport {
            visual_blueprints: self.visuals.len(),
            map_blueprints: self.maps.len(),
            audio_blueprints: self.audios.len(),
            ui_components,
            embedded_text_bytes: Self::total_embedded_bytes(),
            classes_verified: data.classes.classes.len(),
            skills_vfx_verified,
            pets_verified: data.pets.archetypes.len(),
            equipment_slots_verified: data.equipment.slots.len(),
            gems_verified: data.gems.gems.len(),
            medicines_verified: data.medicines.medicines.len(),
            distinct_medicine_blueprints: med_assets.len(),
            artifacts_verified: data.artifacts.artifacts.len(),
            distinct_artifact_blueprints: art_assets.len(),
            maps_verified: data.maps.maps.len(),
            boss_variants_verified: boss_ids.len(),
            vfx_verified,
            bgm_verified,
            sfx_verified,
            items_catalog_verified: data.items.items.len(),
            distinct_item_blueprints: bound_item_assets.len(),
        })
    }
}
