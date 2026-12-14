//! Unified `ItemDefId` Semantic Vocabulary for `xianarena` ML tokenization & evaluation.
//!
//! Compiles continuous mechanism feature vectors (`ITEM_SEMANTIC_DIM = 32`) directly from
//! `GameData::items` (`ItemCatalog`) across all 210 canonical items, 10 categories, and 43
//! subcategories, while bridging legacy runtime IDs (`medicine_id`, `artifact_id`, aliases)
//! cleanly onto canonical `ItemDefId`s.

use std::collections::BTreeMap;

use game_data::{
    BindPolicy, GameData, Grade, ItemCategory, ItemDef, ItemDomainRef, StorageMode, TradePolicy,
    UsableContext,
};
use serde::{Deserialize, Serialize};

pub const ITEM_VOCAB_SCHEMA_VERSION: u32 = 1;
pub const ITEM_SEMANTIC_DIM: usize = 32;

/// One compiled semantic item entry indexed by canonical `ItemDefId`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemSemanticEntry {
    pub index: usize,
    pub item_def_id: String,
    pub category_code: String,
    pub sub_category_code: String,
    pub features: [f32; ITEM_SEMANTIC_DIM],
}

/// Complete canonical `ItemDefId` semantic vocabulary compiled dynamically from `GameData::items`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemSemanticVocab {
    pub schema_version: u32,
    pub semantic_dim: usize,
    pub entries: Vec<ItemSemanticEntry>,
    pub id_to_index: BTreeMap<String, usize>,
    pub alias_to_canonical: BTreeMap<String, String>,
}

fn category_slot(cat: ItemCategory) -> usize {
    match cat {
        ItemCategory::Equipment => 0,
        ItemCategory::Artifact => 1,
        ItemCategory::Gem => 2,
        ItemCategory::Enlightenment => 3,
        ItemCategory::Medicine => 4,
        ItemCategory::Material => 5,
        ItemCategory::Treasure => 6,
        ItemCategory::PetBook => 7,
        ItemCategory::Container => 8,
        ItemCategory::Currency => 9,
    }
}

fn grade_slot(grade: Grade) -> usize {
    match grade {
        Grade::Wu => 0,
        Grade::Ding => 1,
        Grade::Bing => 2,
        Grade::Yi => 3,
        Grade::Jia => 4,
    }
}

fn encode_item_features(def: &ItemDef, data: &GameData) -> [f32; ITEM_SEMANTIC_DIM] {
    let mut f = [0.0f32; ITEM_SEMANTIC_DIM];

    // 0..10: 10-dim ItemCategory one-hot
    f[category_slot(def.category)] = 1.0;

    // 10..15: 5-dim TianGan Grade one-hot (戊/丁/丙/乙/甲)
    let grade = def.fixed_grade.unwrap_or(Grade::Ding);
    f[10 + grade_slot(grade)] = 1.0;

    // 15..22: Storage, Trade, Bind, War-epoch & Usable policies
    f[15] = match def.storage_mode {
        StorageMode::UniqueInstance => 1.0,
        StorageMode::Stackable => 0.5,
        StorageMode::CurrencyLedger => 0.25,
    };
    f[16] = ((def.max_stack as f32).ln_1p() / 10.0).clamp(0.0, 1.0);
    f[17] = match def.trade_policy {
        TradePolicy::AlwaysBound => 0.0,
        TradePolicy::ByGradeBingPlus => if grade.is_tradable() { 1.0 } else { 0.0 },
        TradePolicy::ByGemLevelMin { min_level } => match def.domain_ref {
            ItemDomainRef::Gem { level, .. } if level >= min_level => 1.0,
            _ => 0.0,
        },
        TradePolicy::AlwaysTradable => 1.0,
    };
    f[18] = if def.bind_policy == BindPolicy::BindOnPickup { 1.0 } else { 0.0 };
    f[19] = if def.war_epoch_sensitive { 1.0 } else { 0.0 };
    f[20] = match def.usable_context {
        UsableContext::None => 0.0,
        UsableContext::WorldOnly => 0.25,
        UsableContext::BattleOnly => 0.5,
        UsableContext::Both => 0.75,
        UsableContext::OpenContainer => 0.85,
        UsableContext::TargetEquipment | UsableContext::TargetPet => 1.0,
    };
    f[21] = (def.source_maps.len() as f32 / 10.0).clamp(0.0, 1.0);

    // 22..32: Domain mechanism semantics
    match &def.domain_ref {
        ItemDomainRef::Equipment { .. } => {
            f[22] = 1.0;
        }
        ItemDomainRef::Artifact { artifact_id } => {
            f[23] = 1.0;
            if let Some(a) = data.artifact(artifact_id) {
                f[24] = (a.rage_cost as f32 / 150.0).clamp(0.0, 1.5);
                f[25] = (a.duration_turns as f32 / 5.0).clamp(0.0, 1.0);
            }
        }
        ItemDomainRef::Gem { level, .. } => {
            f[26] = (*level as f32 / 10.0).clamp(0.0, 1.0);
            f[27] = if *level >= 7 { 1.0 } else { 0.0 }; // activates equipment potential
        }
        ItemDomainRef::Medicine { medicine_id, .. } => {
            f[28] = 1.0;
            if let Some(m) = data.medicine(medicine_id) {
                f[29] = (m.base_value as f32 / 2000.0).clamp(0.0, 2.0);
                f[30] = if m.can_revive { 1.0 } else { 0.0 };
            }
        }
        ItemDomainRef::SpiritAnchorJade
        | ItemDomainRef::BurnRenewalElixir
        | ItemDomainRef::VigorTalisman { .. }
        | ItemDomainRef::ArtifactEssence { .. } => {
            f[31] = 1.0; // war-epoch persistence/renewal treasure
        }
        ItemDomainRef::PetUpgradePill
        | ItemDomainRef::PetWashPill
        | ItemDomainRef::PetCaptureTool { .. }
        | ItemDomainRef::PetLureIncense { .. }
        | ItemDomainRef::PetSkillBook { .. } => {
            f[31] = 0.6;
        }
        ItemDomainRef::Container { .. } => {
            f[31] = 0.4;
        }
        _ => {}
    }

    f
}

impl ItemSemanticVocab {
    /// Compile all canonical items in `data.items` into a deterministic semantic lookup table.
    pub fn compile(data: &GameData) -> Self {
        let mut entries = Vec::with_capacity(data.items.len());
        let mut id_to_index = BTreeMap::new();
        let mut alias_to_canonical = BTreeMap::new();

        let mut defs: Vec<&ItemDef> = data.items.items.iter().collect();
        defs.sort_by(|a, b| a.sort_order.cmp(&b.sort_order).then_with(|| a.id.as_str().cmp(b.id.as_str())));

        for def in defs {
            let idx = entries.len();
            let canonical = def.id.as_str().to_string();
            id_to_index.insert(canonical.clone(), idx);

            // Register domain runtime ID bridges (legacy medicine_id, artifact_id, equipment appearance_id)
            match &def.domain_ref {
                ItemDomainRef::Medicine { medicine_id, .. } => {
                    alias_to_canonical.insert(medicine_id.clone(), canonical.clone());
                }
                ItemDomainRef::Artifact { artifact_id } => {
                    alias_to_canonical.insert(artifact_id.clone(), canonical.clone());
                }
                ItemDomainRef::Equipment { appearance_id, .. } => {
                    alias_to_canonical.insert(appearance_id.clone(), canonical.clone());
                }
                _ => {}
            }

            entries.push(ItemSemanticEntry {
                index: idx,
                item_def_id: canonical,
                category_code: def.category.code().to_string(),
                sub_category_code: def.sub_category.code().to_string(),
                features: encode_item_features(def, data),
            });
        }

        for entry in &data.items.aliases {
            alias_to_canonical.insert(entry.legacy_id.clone(), entry.target_id.as_str().to_string());
        }

        Self {
            schema_version: ITEM_VOCAB_SCHEMA_VERSION,
            semantic_dim: ITEM_SEMANTIC_DIM,
            entries,
            id_to_index,
            alias_to_canonical,
        }
    }

    /// Resolve a canonical `ItemDefId` or legacy alias/runtime ID to its canonical `ItemDefId`.
    pub fn resolve_canonical_id<'a>(&'a self, id: &'a str) -> Option<&'a str> {
        if self.id_to_index.contains_key(id) {
            return Some(id);
        }
        self.alias_to_canonical.get(id).map(String::as_str)
    }

    /// Look up the compiled [`ItemSemanticEntry`] by canonical `ItemDefId` or legacy alias.
    pub fn entry_for(&self, id: &str) -> Option<&ItemSemanticEntry> {
        let canonical = self.resolve_canonical_id(id)?;
        let &idx = self.id_to_index.get(canonical)?;
        self.entries.get(idx)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}
