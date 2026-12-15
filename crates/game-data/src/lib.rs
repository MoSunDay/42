//! Strongly-typed static configuration tables and startup redline validators for 《仙盟斩道》.
//!
//! 100% `wasm32-unknown-unknown` compatible: embeds all 9 canonical TOML tables via `include_str!`
//! while also supporting dynamic override loading for modding/testing.

pub mod challenge_tier_schema;
pub mod container_schema;
pub mod economy_schema;
pub mod guide_schema;
pub mod map_schema;
pub mod daily_guide_schema;
pub mod npc_schema;
pub mod realm_atlas_schema;
pub mod equipment_appearance_schema;
pub mod item_catalog;
pub mod item_schema;
pub mod loot_schema;
pub mod party_schema;
pub mod pet_catalog_schema;
pub mod pet_realm_schema;
pub mod pet_skill_schema;
pub mod schema;
pub mod validate;
pub mod validate_equipment;
pub mod validate_guide;
pub mod validate_items;
pub mod validate_loot;
pub mod validate_party;
pub mod validate_pet_realm;
pub mod validate_challenge_tiers;
pub mod validate_pet_skills;
pub mod validate_pets;
pub mod validate_npcs;
pub mod validate_realms;

pub use challenge_tier_schema::*;
pub use container_schema::*;
pub use equipment_appearance_schema::*;
pub use guide_schema::*;
pub use item_catalog::ItemCatalog;
pub use item_schema::*;
pub use loot_schema::*;
pub use party_schema::*;
pub use pet_catalog_schema::*;
pub use pet_realm_schema::*;
pub use pet_skill_schema::*;
pub use daily_guide_schema::*;
pub use npc_schema::*;
pub use realm_atlas_schema::*;
pub use schema::*;
pub use validate::{validate_game_data, DataValidationError};

use thiserror::Error;

#[derive(Debug, Error)]
pub enum GameDataError {
    #[error("TOML parse error in {file}: {source}")]
    Toml {
        file: &'static str,
        #[source]
        source: toml::de::Error,
    },
    #[error("Game data invariant validation failed ({count} errors): {errors:?}", count = .0.len(), errors = .0)]
    Validation(Vec<DataValidationError>),
}

/// Raw TOML text bundle for all 9 game configuration tables.
#[derive(Debug, Clone, Copy)]
pub struct TomlBundle<'a> {
    pub classes: &'a str,
    pub equipment: &'a str,
    pub equipment_appearances: &'a str,
    pub gems: &'a str,
    pub enlightenment: &'a str,
    pub artifacts: &'a str,
    pub maps: &'a str,
    pub activities: &'a str,
    pub pets: &'a str,
    pub pets_offense: &'a str,
    pub pets_support: &'a str,
    pub medicines: &'a str,
    pub economy: &'a str,
    pub party_formation: &'a str,
    pub pet_skills_general: &'a str,
    pub pet_skills_special: &'a str,
    pub item_categories: &'a str,
    pub equipment_items: &'a str,
    pub artifact_items: &'a str,
    pub gem_items: &'a str,
    pub enlightenment_items: &'a str,
    pub medicine_items: &'a str,
    pub material_treasure_items: &'a str,
    pub pet_book_items: &'a str,
    pub container_currency_items: &'a str,
    pub life_skill_items: &'a str,
    pub item_legacy_aliases: &'a str,
    pub loot_tables: &'a str,
    pub loot_tables_containers: &'a str,
    pub containers: &'a str,
    pub pet_realm: &'a str,
    pub newbie_guide: &'a str,
    pub newbie_guide_ch01_02: &'a str,
    pub newbie_guide_ch03_04: &'a str,
    pub newbie_guide_ch05_06: &'a str,
    pub newbie_guide_ch07_08: &'a str,
    pub challenge_tiers: &'a str,
    pub realm_kyushu: &'a str,
    pub realm_heavens: &'a str,
    pub realm_hells_upper: &'a str,
    pub realm_hells_lower: &'a str,
    pub npcs_existing_world: &'a str,
    pub npcs_existing_sects: &'a str,
    pub npcs_existing_hubs: &'a str,
    pub npcs_expansion_m01_m02: &'a str,
    pub npcs_expansion_m03_m05: &'a str,
    pub npcs_expansion_ext: &'a str,
    pub daily_guides: &'a str,
}

impl TomlBundle<'static> {
    pub const fn embedded() -> Self {
        Self {
            classes: include_str!("../data/classes.toml"),
            equipment: include_str!("../data/equipment.toml"),
            equipment_appearances: include_str!("../data/equipment_appearances.toml"),
            gems: include_str!("../data/gems.toml"),
            enlightenment: include_str!("../data/enlightenment.toml"),
            artifacts: include_str!("../data/artifacts.toml"),
            maps: include_str!("../data/maps.toml"),
            activities: include_str!("../data/activities.toml"),
            pets: include_str!("../data/pets.toml"),
            pets_offense: include_str!("../data/pets_offense.toml"),
            pets_support: include_str!("../data/pets_support.toml"),
            medicines: include_str!("../data/medicines.toml"),
            economy: include_str!("../data/economy_model.toml"),
            party_formation: include_str!("../data/party_formation.toml"),
            pet_skills_general: include_str!("../data/pet_skills_general.toml"),
            pet_skills_special: include_str!("../data/pet_skills_special.toml"),
            item_categories: include_str!("../data/items/categories.toml"),
            equipment_items: include_str!("../data/items/equipment_items.toml"),
            artifact_items: include_str!("../data/items/artifact_items.toml"),
            gem_items: include_str!("../data/items/gem_items.toml"),
            enlightenment_items: include_str!("../data/items/enlightenment_items.toml"),
            medicine_items: include_str!("../data/items/medicine_items.toml"),
            material_treasure_items: include_str!("../data/items/material_treasure_items.toml"),
            pet_book_items: include_str!("../data/items/pet_book_items.toml"),
            container_currency_items: include_str!("../data/items/container_currency_items.toml"),
            life_skill_items: include_str!("../data/items/life_skill_items.toml"),
            item_legacy_aliases: include_str!("../data/items/legacy_aliases.toml"),
            loot_tables: include_str!("../data/loot_tables.toml"),
            loot_tables_containers: include_str!("../data/loot_tables_containers.toml"),
            containers: include_str!("../data/containers.toml"),
            pet_realm: include_str!("../data/pet_realm.toml"),
            newbie_guide: include_str!("../data/newbie_guide.toml"),
            newbie_guide_ch01_02: include_str!("../data/newbie_guide/ch01_02.toml"),
            newbie_guide_ch03_04: include_str!("../data/newbie_guide/ch03_04.toml"),
            newbie_guide_ch05_06: include_str!("../data/newbie_guide/ch05_06.toml"),
            newbie_guide_ch07_08: include_str!("../data/newbie_guide/ch07_08.toml"),
            challenge_tiers: include_str!("../data/challenge_tiers.toml"),
            realm_kyushu: include_str!("../data/realms/kyushu.toml"),
            realm_heavens: include_str!("../data/realms/nine_heavens.toml"),
            realm_hells_upper: include_str!("../data/realms/hells_upper_mid.toml"),
            realm_hells_lower: include_str!("../data/realms/hells_lower_abyss.toml"),
            npcs_existing_world: include_str!("../data/npcs/existing_world.toml"),
            npcs_existing_sects: include_str!("../data/npcs/existing_sects.toml"),
            npcs_existing_hubs: include_str!("../data/npcs/existing_hubs.toml"),
            npcs_expansion_m01_m02: include_str!("../data/npcs/expansion_m01_m02.toml"),
            npcs_expansion_m03_m05: include_str!("../data/npcs/expansion_m03_m05.toml"),
            npcs_expansion_ext: include_str!("../data/npcs/expansion_ext.toml"),
            daily_guides: include_str!("../data/daily_guides.toml"),
        }
    }
}

/// Complete, validated, strongly-typed static game configuration database.
#[derive(Debug, Clone)]
pub struct GameData {
    pub classes: ClassesConfig,
    pub equipment: EquipmentConfig,
    pub equipment_appearances: EquipmentAppearancesConfig,
    pub gems: GemsConfig,
    pub enlightenment: EnlightenmentConfig,
    pub artifacts: ArtifactsConfig,
    pub maps: MapsConfig,
    pub activities: ActivitiesConfig,
    pub pets: PetsConfig,
    pub medicines: MedicinesConfig,
    pub economy: EconomyConfig,
    pub party_formation: PartyFormationConfig,
    pub pet_skills: PetSkillBookConfig,
    pub items: ItemCatalog,
    pub loot_tables: LootTablesConfig,
    pub containers: ContainersConfig,
    pub pet_realm: PetRealmConfig,
    pub newbie_guide: NewbieGuideConfig,
    pub challenge_tiers: ChallengeTiersConfig,
    pub realm_atlas: RealmAtlasConfig,
    pub npcs: NpcCatalog,
    pub daily_guides: DailyGuideCatalog,
}

impl GameData {
    /// Load and strictly validate the embedded canonical configuration tables.
    pub fn load_embedded() -> Result<Self, GameDataError> {
        Self::load_from_bundle(TomlBundle::embedded())
    }

    /// Parse all 9 tables from TOML strings and enforce all startup redline invariants.
    pub fn load_from_bundle(bundle: TomlBundle<'_>) -> Result<Self, GameDataError> {
        let data = Self::parse_unchecked(bundle)?;
        validate_game_data(&data).map_err(GameDataError::Validation)?;
        Ok(data)
    }

    /// Parse without running invariant checks (useful for negative validation unit tests).
    pub fn parse_unchecked(bundle: TomlBundle<'_>) -> Result<Self, GameDataError> {
        let classes: ClassesConfig =
            toml::from_str(bundle.classes).map_err(|source| GameDataError::Toml { file: "classes.toml", source })?;
        let equipment: EquipmentConfig =
            toml::from_str(bundle.equipment).map_err(|source| GameDataError::Toml { file: "equipment.toml", source })?;
        let equipment_appearances: EquipmentAppearancesConfig = toml::from_str(bundle.equipment_appearances)
            .map_err(|source| GameDataError::Toml { file: "equipment_appearances.toml", source })?;
        let gems: GemsConfig =
            toml::from_str(bundle.gems).map_err(|source| GameDataError::Toml { file: "gems.toml", source })?;
        let enlightenment: EnlightenmentConfig = toml::from_str(bundle.enlightenment)
            .map_err(|source| GameDataError::Toml { file: "enlightenment.toml", source })?;
        let artifacts: ArtifactsConfig =
            toml::from_str(bundle.artifacts).map_err(|source| GameDataError::Toml { file: "artifacts.toml", source })?;
        let mut maps: MapsConfig =
            toml::from_str(bundle.maps).map_err(|source| GameDataError::Toml { file: "maps.toml", source })?;
        let activities: ActivitiesConfig =
            toml::from_str(bundle.activities).map_err(|source| GameDataError::Toml { file: "activities.toml", source })?;
        let mut pets: PetsConfig =
            toml::from_str(bundle.pets).map_err(|source| GameDataError::Toml { file: "pets.toml", source })?;
        let pets_off: PetCatalogExpansionFile = toml::from_str(bundle.pets_offense)
            .map_err(|source| GameDataError::Toml { file: "pets_offense.toml", source })?;
        let pets_sup: PetCatalogExpansionFile = toml::from_str(bundle.pets_support)
            .map_err(|source| GameDataError::Toml { file: "pets_support.toml", source })?;
        pets.archetypes.extend(pets_off.archetypes);
        pets.archetypes.extend(pets_sup.archetypes);
        let medicines: MedicinesConfig =
            toml::from_str(bundle.medicines).map_err(|source| GameDataError::Toml { file: "medicines.toml", source })?;
        let economy: EconomyConfig = toml::from_str(bundle.economy)
            .map_err(|source| GameDataError::Toml { file: "economy_model.toml", source })?;
        let party_formation: PartyFormationConfig = toml::from_str(bundle.party_formation)
            .map_err(|source| GameDataError::Toml { file: "party_formation.toml", source })?;
        let pet_skills_general: PetGeneralSkillsFile = toml::from_str(bundle.pet_skills_general)
            .map_err(|source| GameDataError::Toml { file: "pet_skills_general.toml", source })?;
        let pet_skills_special: PetSpecialSkillsFile = toml::from_str(bundle.pet_skills_special)
            .map_err(|source| GameDataError::Toml { file: "pet_skills_special.toml", source })?;
        let pet_skills = PetSkillBookConfig::from_parts(pet_skills_general, pet_skills_special);
        let item_categories: ItemCategoriesConfig = toml::from_str(bundle.item_categories)
            .map_err(|source| GameDataError::Toml {
                file: "items/categories.toml",
                source,
            })?;
        let item_def_sources: [(&'static str, &str); 9] = [
            ("items/equipment_items.toml", bundle.equipment_items),
            ("items/artifact_items.toml", bundle.artifact_items),
            ("items/gem_items.toml", bundle.gem_items),
            ("items/enlightenment_items.toml", bundle.enlightenment_items),
            ("items/medicine_items.toml", bundle.medicine_items),
            ("items/material_treasure_items.toml", bundle.material_treasure_items),
            ("items/pet_book_items.toml", bundle.pet_book_items),
            ("items/container_currency_items.toml", bundle.container_currency_items),
            ("items/life_skill_items.toml", bundle.life_skill_items),
        ];
        let mut item_defs = Vec::with_capacity(220);
        for (file, raw) in item_def_sources {
            let parsed: ItemDefsFile =
                toml::from_str(raw).map_err(|source| GameDataError::Toml { file, source })?;
            item_defs.extend(parsed.items);
        }
        let aliases_file: ItemLegacyAliasesFile = toml::from_str(bundle.item_legacy_aliases)
            .map_err(|source| GameDataError::Toml {
                file: "items/legacy_aliases.toml",
                source,
            })?;

        let items = ItemCatalog::build(item_categories, item_defs, aliases_file.aliases);
        let mut loot_tables: LootTablesConfig = toml::from_str(bundle.loot_tables)
            .map_err(|source| GameDataError::Toml {
                file: "loot_tables.toml",
                source,
            })?;
        let container_loot: LootTablesConfig = toml::from_str(bundle.loot_tables_containers)
            .map_err(|source| GameDataError::Toml {
                file: "loot_tables_containers.toml",
                source,
            })?;
        loot_tables.tables.extend(container_loot.tables);
        let containers: ContainersConfig = toml::from_str(bundle.containers)
            .map_err(|source| GameDataError::Toml {
                file: "containers.toml",
                source,
            })?;
        let pet_realm: PetRealmConfig = toml::from_str(bundle.pet_realm)
            .map_err(|source| GameDataError::Toml {
                file: "pet_realm.toml",
                source,
            })?;
        let mut newbie_guide: NewbieGuideConfig = toml::from_str(bundle.newbie_guide)
            .map_err(|source| GameDataError::Toml {
                file: "newbie_guide.toml",
                source,
            })?;
        for (file, raw) in [
            ("newbie_guide/ch01_02.toml", bundle.newbie_guide_ch01_02),
            ("newbie_guide/ch03_04.toml", bundle.newbie_guide_ch03_04),
            ("newbie_guide/ch05_06.toml", bundle.newbie_guide_ch05_06),
            ("newbie_guide/ch07_08.toml", bundle.newbie_guide_ch07_08),
        ] {
            let part: GuideStepsFile =
                toml::from_str(raw).map_err(|source| GameDataError::Toml { file, source })?;
            newbie_guide.steps.extend(part.steps);
        }
        let challenge_tiers: ChallengeTiersConfig = toml::from_str(bundle.challenge_tiers)
            .map_err(|source| GameDataError::Toml {
                file: "challenge_tiers.toml",
                source,
            })?;
        let realm_kyushu: RealmAtlasFile = toml::from_str(bundle.realm_kyushu)
            .map_err(|source| GameDataError::Toml { file: "realms/kyushu.toml", source })?;
        let realm_heavens: RealmAtlasFile = toml::from_str(bundle.realm_heavens)
            .map_err(|source| GameDataError::Toml { file: "realms/nine_heavens.toml", source })?;
        let realm_hells_upper: RealmAtlasFile = toml::from_str(bundle.realm_hells_upper)
            .map_err(|source| GameDataError::Toml { file: "realms/hells_upper_mid.toml", source })?;
        let realm_hells_lower: RealmAtlasFile = toml::from_str(bundle.realm_hells_lower)
            .map_err(|source| GameDataError::Toml { file: "realms/hells_lower_abyss.toml", source })?;
        let realm_atlas = RealmAtlasConfig::merge_files(&[
            realm_kyushu,
            realm_heavens,
            realm_hells_upper,
            realm_hells_lower,
        ]);
        let mut all_npcs = Vec::new();
        for (file, raw) in [
            ("npcs/existing_world.toml", bundle.npcs_existing_world),
            ("npcs/existing_sects.toml", bundle.npcs_existing_sects),
            ("npcs/existing_hubs.toml", bundle.npcs_existing_hubs),
            ("npcs/expansion_m01_m02.toml", bundle.npcs_expansion_m01_m02),
            ("npcs/expansion_m03_m05.toml", bundle.npcs_expansion_m03_m05),
            ("npcs/expansion_ext.toml", bundle.npcs_expansion_ext),
        ] {
            let part: NpcCatalogFile =
                toml::from_str(raw).map_err(|source| GameDataError::Toml { file, source })?;
            all_npcs.extend(part.npcs);
        }
        let npcs = NpcCatalog { npcs: all_npcs };
        let daily_guides: DailyGuideCatalog = toml::from_str(bundle.daily_guides)
            .map_err(|source| GameDataError::Toml { file: "daily_guides.toml", source })?;
        for node in &realm_atlas.nodes {
            if let Some(em) = node.to_expansion_map() {
                if !maps.expansion_maps.iter().any(|existing| existing.id == em.id) {
                    maps.expansion_maps.push(em);
                }
            }
        }

        Ok(Self {
            classes,
            equipment,
            equipment_appearances,
            gems,
            enlightenment,
            artifacts,
            maps,
            activities,
            pets,
            medicines,
            economy,
            party_formation,
            pet_skills,
            items,
            loot_tables,
            containers,
            pet_realm,
            newbie_guide,
            challenge_tiers,
            realm_atlas,
            npcs,
            daily_guides,
        })
    }

    pub fn class(&self, id: ClassId) -> Option<&ClassSpec> {
        self.classes.classes.iter().find(|c| c.id == id)
    }

    pub fn skill(&self, id: &str) -> Option<&SkillSpec> {
        self.classes
            .classes
            .iter()
            .flat_map(|c| c.skills.iter())
            .find(|s| s.id == id)
    }

    pub fn artifact(&self, id: &str) -> Option<&ArtifactSpec> {
        self.artifacts.artifacts.iter().find(|a| a.id == id)
    }

    pub fn map(&self, id: &str) -> Option<&MapSpec> {
        self.maps.maps.iter().find(|m| m.id == id)
    }

    pub fn expansion_map(&self, id: &str) -> Option<&ExpansionMapSpec> {
        self.maps.expansion_maps.iter().find(|m| m.id == id)
    }

    /// Resolve any canonical World Map (`M01`..`M10`) or Expansion Map (`S01`..`B02`) ID
    /// into its declarative `map_grid_id`.
    pub fn find_any_map_grid_id(&self, map_id: &str) -> Option<&str> {
        if let Some(m) = self.map(map_id) {
            return Some(m.map_grid_id.as_str());
        }
        if let Some(em) = self.expansion_map(map_id) {
            return Some(em.map_grid_id.as_str());
        }
        None
    }

    /// Total registered maps across core World Maps (10) and Expansion Maps (25).
    pub fn total_registered_maps(&self) -> usize {
        self.maps.maps.len() + self.maps.expansion_maps.len()
    }

    pub fn realm_node(&self, map_id: &str) -> Option<&RealmNodeSpec> {
        self.realm_atlas.node(map_id)
    }

    pub fn realm_nodes(&self, plane: RealmPlane) -> Vec<&RealmNodeSpec> {
        self.realm_atlas.nodes_in(plane)
    }

    pub fn activity(&self, id: &str) -> Option<&ActivitySpec> {
        self.activities.activities.iter().find(|a| a.id == id)
    }

    pub fn pet(&self, id: &str) -> Option<&PetArchetypeSpec> {
        self.pets.archetypes.iter().find(|p| p.id == id)
    }

    pub fn pet_skill(&self, id: &str) -> Option<&PetSkillSpec> {
        self.pets
            .archetypes
            .iter()
            .flat_map(|p| p.active_skills.iter())
            .find(|s| s.id == id)
    }

    pub fn pet_skills_for(&self, archetype_id: &str) -> &[PetSkillSpec] {
        let Some(spec) = self.pet(archetype_id) else {
            return &[];
        };
        if !spec.active_skills.is_empty() {
            return spec.active_skills.as_slice();
        }
        self.pets
            .archetypes
            .iter()
            .find(|p| p.role == spec.role && !p.active_skills.is_empty())
            .map(|p| p.active_skills.as_slice())
            .unwrap_or(&[])
    }

    pub fn medicine(&self, id: &str) -> Option<&MedicineSpec> {
        if let Some(m) = self.medicines.medicines.iter().find(|m| m.id == id) {
            return Some(m);
        }
        if let Some(def) = self.items.resolve(id) {
            if let ItemDomainRef::Medicine { medicine_id, .. } = &def.domain_ref {
                return self.medicines.medicines.iter().find(|m| m.id == *medicine_id);
            }
        }
        None
    }

    pub fn party_effect(&self, kind: PartyEffectKind) -> Option<&PartyEffectSpec> {
        self.party_formation.effects.iter().find(|e| e.id == kind)
    }

    pub fn equip_slot_spec(&self, slot: EquipSlot) -> Option<&EquipSlotSpec> {
        self.equipment.slots.iter().find(|s| s.slot == slot)
    }

    pub fn equipment_appearance(&self, id: &str) -> Option<&EquipmentAppearanceSpec> {
        self.equipment_appearances
            .appearances
            .iter()
            .find(|a| a.id == id)
    }

    pub fn appearances_for_slot(&self, slot: EquipSlot) -> Vec<&EquipmentAppearanceSpec> {
        self.equipment_appearances
            .appearances
            .iter()
            .filter(|a| a.slot == slot)
            .collect()
    }

    pub fn default_appearance_for_slot(&self, slot: EquipSlot) -> Option<&EquipmentAppearanceSpec> {
        self.equipment_appearances
            .appearances
            .iter()
            .find(|a| a.slot == slot)
    }

    /// Return all equipment appearances matching a canonical 4-type weapon archetype.
    pub fn weapons_by_type(&self, wt: WeaponType) -> Vec<&EquipmentAppearanceSpec> {
        self.equipment_appearances
            .appearances
            .iter()
            .filter(|a| a.slot == EquipSlot::Weapon && a.weapon_type == Some(wt))
            .collect()
    }

    /// Return ordered summaries of all distinct equipment sets (`style_tag`).
    pub fn equipment_sets(&self) -> Vec<EquipmentSetSummary> {
        let mut order: Vec<String> = Vec::new();
        let mut by_tag: std::collections::HashMap<&str, EquipmentSetSummary> =
            std::collections::HashMap::new();
        for a in &self.equipment_appearances.appearances {
            let entry = by_tag.entry(a.style_tag.as_str()).or_insert_with(|| {
                order.push(a.style_tag.clone());
                EquipmentSetSummary {
                    style_tag: a.style_tag.clone(),
                    set_name: if a.set_name.is_empty() {
                        a.style_tag.clone()
                    } else {
                        a.set_name.clone()
                    },
                    weapon_type: None,
                    piece_count: 0,
                }
            });
            if !a.set_name.is_empty() && entry.set_name == entry.style_tag {
                entry.set_name = a.set_name.clone();
            }
            if a.slot == EquipSlot::Weapon && a.weapon_type.is_some() {
                entry.weapon_type = a.weapon_type;
            }
            entry.piece_count += 1;
        }
        order
            .into_iter()
            .filter_map(|tag| by_tag.remove(tag.as_str()))
            .collect()
    }

    pub fn crafting_material(&self, id: &str) -> Option<&CraftingMaterialSpec> {
        self.equipment
            .crafting_materials
            .iter()
            .find(|m| m.id == id)
    }

    pub fn pet_catalog_skill(&self, skill_id: &str) -> Option<PetSkillCatalogEntry<'_>> {
        self.pet_skills.find_skill(skill_id)
    }

    pub fn formation_preset(&self, id: &str) -> Option<&FormationPresetSpec> {
        self.party_formation.presets.iter().find(|p| p.id == id)
    }

    pub fn loot_table(&self, id: &str) -> Option<&LootTableSpec> {
        self.loot_tables.tables.iter().find(|t| t.id == id)
    }

    pub fn item_category_spec(&self, category: ItemCategory) -> Option<&ItemCategorySpec> {
        self.items.category_spec(category)
    }

    pub fn item_sub_category_spec(&self, sub: ItemSubCategory) -> Option<&ItemSubCategorySpec> {
        self.items.sub_category_spec(sub)
    }

    pub fn item_def(&self, id: &str) -> Option<&ItemDef> {
        self.items.get(id)
    }

    pub fn resolve_item_def(&self, id_or_alias: &str) -> Option<&ItemDef> {
        self.items.resolve(id_or_alias)
    }

    pub fn challenge_tier(&self, star: ChallengeStar) -> Option<&StarTierRuleSpec> {
        self.challenge_tiers.tier(star)
    }

    pub fn dialogue_challenge_binding(
        &self,
        kind: DialogueChallengeKind,
    ) -> Option<&DialogueChallengeBindingSpec> {
        self.challenge_tiers.binding(kind)
    }

    pub fn npc(&self, id: &str) -> Option<&NpcProfileSpec> {
        self.npcs.by_id(id)
    }

    pub fn npcs_on_map(&self, map_id: &str) -> Vec<&NpcProfileSpec> {
        self.npcs.on_map(map_id)
    }

    pub fn npc_by_map_label(&self, map_id: &str, label: &str) -> Option<&NpcProfileSpec> {
        self.npcs.match_map_label(map_id, label)
    }

    pub fn daily_guide(&self, activity_id: &str) -> Option<&DailyGuideSpec> {
        self.daily_guides.by_activity_id(activity_id)
    }
}
