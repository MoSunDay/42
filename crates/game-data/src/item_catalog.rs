//! Immutable read-only multi-dimensional O(1) index over the unified Master Item Dictionary
//! (`ItemCatalog`), mounted on `GameData::items`.

use std::collections::HashMap;

use crate::item_schema::{
    ItemCategoriesConfig, ItemCategory, ItemCategorySpec, ItemDef, ItemDefId, ItemDomainRef,
    ItemLegacyAlias, ItemSubCategory, ItemSubCategorySpec,
};
use crate::schema::{EnlightenmentSchool, GemKind, Grade};

/// Read-only multi-dimensional master item catalog with O(1) lookup by canonical `ItemDefId`,
/// legacy alias, category/sub-category, source map/activity, and specialized domain keys.
#[derive(Debug, Clone)]
pub struct ItemCatalog {
    pub categories: ItemCategoriesConfig,
    pub items: Vec<ItemDef>,
    pub aliases: Vec<ItemLegacyAlias>,
    by_id: HashMap<String, usize>,
    by_alias: HashMap<String, usize>,
    by_category: HashMap<ItemCategory, Vec<usize>>,
    by_sub_category: HashMap<ItemSubCategory, Vec<usize>>,
    by_source_map: HashMap<String, Vec<usize>>,
    by_source_activity: HashMap<String, Vec<usize>>,
    by_appearance_id: HashMap<String, usize>,
    by_artifact_id: HashMap<String, usize>,
    by_gem_level: HashMap<(GemKind, u8), usize>,
    by_enlightenment: HashMap<(EnlightenmentSchool, Grade), usize>,
    by_medicine_id: HashMap<String, usize>,
    by_crafting_material: HashMap<String, usize>,
    by_pet_book_skill: HashMap<String, usize>,
}

impl ItemCatalog {
    /// Build an indexed [`ItemCatalog`] from parsed category metadata, item defs, and legacy aliases.
    pub fn build(
        categories: ItemCategoriesConfig,
        items: Vec<ItemDef>,
        aliases: Vec<ItemLegacyAlias>,
    ) -> Self {
        let mut catalog = Self {
            categories,
            items,
            aliases,
            by_id: HashMap::new(),
            by_alias: HashMap::new(),
            by_category: HashMap::new(),
            by_sub_category: HashMap::new(),
            by_source_map: HashMap::new(),
            by_source_activity: HashMap::new(),
            by_appearance_id: HashMap::new(),
            by_artifact_id: HashMap::new(),
            by_gem_level: HashMap::new(),
            by_enlightenment: HashMap::new(),
            by_medicine_id: HashMap::new(),
            by_crafting_material: HashMap::new(),
            by_pet_book_skill: HashMap::new(),
        };
        catalog.rebuild_indices();
        catalog
    }

    /// Rebuild all secondary O(1) lookup tables deterministically from `items` and `aliases`.
    pub fn rebuild_indices(&mut self) {
        self.by_id.clear();
        self.by_alias.clear();
        self.by_category.clear();
        self.by_sub_category.clear();
        self.by_source_map.clear();
        self.by_source_activity.clear();
        self.by_appearance_id.clear();
        self.by_artifact_id.clear();
        self.by_gem_level.clear();
        self.by_enlightenment.clear();
        self.by_medicine_id.clear();
        self.by_crafting_material.clear();
        self.by_pet_book_skill.clear();

        for (idx, item) in self.items.iter().enumerate() {
            self.by_id.entry(item.id.as_str().to_string()).or_insert(idx);
            self.by_category.entry(item.category).or_default().push(idx);
            self.by_sub_category
                .entry(item.sub_category)
                .or_default()
                .push(idx);
            for mid in &item.source_maps {
                self.by_source_map.entry(mid.clone()).or_default().push(idx);
            }
            for aid in &item.source_activities {
                self.by_source_activity
                    .entry(aid.clone())
                    .or_default()
                    .push(idx);
            }
            match &item.domain_ref {
                ItemDomainRef::Equipment { appearance_id, .. } => {
                    self.by_appearance_id.entry(appearance_id.clone()).or_insert(idx);
                }
                ItemDomainRef::Artifact { artifact_id } => {
                    self.by_artifact_id.entry(artifact_id.clone()).or_insert(idx);
                }
                ItemDomainRef::Gem { gem_kind, level } => {
                    self.by_gem_level.entry((*gem_kind, *level)).or_insert(idx);
                }
                ItemDomainRef::EnlightenmentStone { school, grade } => {
                    self.by_enlightenment.entry((*school, *grade)).or_insert(idx);
                }
                ItemDomainRef::Medicine { medicine_id, .. } => {
                    self.by_medicine_id.entry(medicine_id.clone()).or_insert(idx);
                }
                ItemDomainRef::CraftingMaterial { material_id } => {
                    self.by_crafting_material
                        .entry(material_id.clone())
                        .or_insert(idx);
                }
                ItemDomainRef::PetSkillBook { skill_id } => {
                    self.by_pet_book_skill.entry(skill_id.clone()).or_insert(idx);
                }
                ItemDomainRef::SalvageDust
                | ItemDomainRef::SpiritAnchorJade
                | ItemDomainRef::BurnRenewalElixir
                | ItemDomainRef::PetUpgradePill
                | ItemDomainRef::PetWashPill
                | ItemDomainRef::PetCaptureTool { .. }
                | ItemDomainRef::PetLureIncense { .. }
                | ItemDomainRef::VigorTalisman { .. }
                | ItemDomainRef::LifeCraftMaterial { .. }
                | ItemDomainRef::ArtifactEssence { .. }
                | ItemDomainRef::Container { .. }
                | ItemDomainRef::Currency { .. } => {}
            }
        }

        let items = &self.items;
        let sort_indices = |bucket: &mut Vec<usize>| {
            bucket.sort_by(|&a, &b| {
                items[a]
                    .sort_order
                    .cmp(&items[b].sort_order)
                    .then_with(|| items[a].id.cmp(&items[b].id))
            });
        };
        for bucket in self.by_category.values_mut() {
            sort_indices(bucket);
        }
        for bucket in self.by_sub_category.values_mut() {
            sort_indices(bucket);
        }
        for bucket in self.by_source_map.values_mut() {
            sort_indices(bucket);
        }
        for bucket in self.by_source_activity.values_mut() {
            sort_indices(bucket);
        }

        for alias in &self.aliases {
            if let Some(&target_idx) = self.by_id.get(alias.target_id.as_str()) {
                self.by_alias
                    .entry(alias.legacy_id.clone())
                    .or_insert(target_idx);
            }
        }
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// O(1) lookup strictly by canonical [`ItemDefId`].
    pub fn get(&self, id: &str) -> Option<&ItemDef> {
        self.by_id.get(id).map(|&idx| &self.items[idx])
    }

    /// O(1) lookup accepting either a canonical [`ItemDefId`] or a registered legacy alias.
    pub fn resolve(&self, id_or_alias: &str) -> Option<&ItemDef> {
        self.by_id
            .get(id_or_alias)
            .or_else(|| self.by_alias.get(id_or_alias))
            .map(|&idx| &self.items[idx])
    }

    /// Resolve any canonical ID or legacy alias into its canonical [`ItemDefId`].
    pub fn canonical_id(&self, id_or_alias: &str) -> Option<&ItemDefId> {
        self.resolve(id_or_alias).map(|d| &d.id)
    }

    pub fn by_category(&self, category: ItemCategory) -> Vec<&ItemDef> {
        self.by_category
            .get(&category)
            .map(|v| v.iter().map(|&i| &self.items[i]).collect())
            .unwrap_or_default()
    }

    pub fn by_sub_category(&self, sub: ItemSubCategory) -> Vec<&ItemDef> {
        self.by_sub_category
            .get(&sub)
            .map(|v| v.iter().map(|&i| &self.items[i]).collect())
            .unwrap_or_default()
    }

    pub fn by_source_map(&self, map_id: &str) -> Vec<&ItemDef> {
        self.by_source_map
            .get(map_id)
            .map(|v| v.iter().map(|&i| &self.items[i]).collect())
            .unwrap_or_default()
    }

    pub fn by_source_activity(&self, activity_id: &str) -> Vec<&ItemDef> {
        self.by_source_activity
            .get(activity_id)
            .map(|v| v.iter().map(|&i| &self.items[i]).collect())
            .unwrap_or_default()
    }

    pub fn for_equipment_appearance(&self, appearance_id: &str) -> Option<&ItemDef> {
        self.by_appearance_id
            .get(appearance_id)
            .map(|&i| &self.items[i])
    }

    pub fn for_artifact(&self, artifact_id: &str) -> Option<&ItemDef> {
        self.by_artifact_id.get(artifact_id).map(|&i| &self.items[i])
    }

    pub fn for_gem(&self, kind: GemKind, level: u8) -> Option<&ItemDef> {
        self.by_gem_level.get(&(kind, level)).map(|&i| &self.items[i])
    }

    pub fn for_enlightenment_stone(
        &self,
        school: EnlightenmentSchool,
        grade: Grade,
    ) -> Option<&ItemDef> {
        self.by_enlightenment
            .get(&(school, grade))
            .map(|&i| &self.items[i])
    }

    pub fn for_medicine(&self, medicine_id: &str) -> Option<&ItemDef> {
        self.by_medicine_id
            .get(medicine_id)
            .map(|&i| &self.items[i])
    }

    pub fn for_crafting_material(&self, material_id: &str) -> Option<&ItemDef> {
        self.by_crafting_material
            .get(material_id)
            .map(|&i| &self.items[i])
    }

    pub fn for_pet_book_skill(&self, skill_id: &str) -> Option<&ItemDef> {
        self.by_pet_book_skill
            .get(skill_id)
            .map(|&i| &self.items[i])
    }

    pub fn category_spec(&self, category: ItemCategory) -> Option<&ItemCategorySpec> {
        self.categories.categories.iter().find(|c| c.id == category)
    }

    pub fn sub_category_spec(&self, sub: ItemSubCategory) -> Option<&ItemSubCategorySpec> {
        self.categories.sub_categories.iter().find(|s| s.id == sub)
    }

    pub fn all_sorted(&self) -> Vec<&ItemDef> {
        let mut refs: Vec<&ItemDef> = self.items.iter().collect();
        refs.sort_by(|a, b| a.sort_order.cmp(&b.sort_order).then_with(|| a.id.cmp(&b.id)));
        refs
    }
}
