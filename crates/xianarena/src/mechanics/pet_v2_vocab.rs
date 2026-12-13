//! Pet System v2 Semantic Vocabulary & Fixed-Width Observation Encoder for `xianarena`.
//!
//! Covers:
//! - All 86 structured pet skills (38 paired general Low/High + 10 special pet skills)
//! - All 32 original Xianxia pet species (`PetArchetypeVocabEntry`)
//! - 5-tier Tiangan Grade encoding (`戊=0, 丁=1, 丙=2, 乙=3, 甲=4`)
//! - Fixed-width `PET_V2_OBS_DIM = 32` normalized feature vector for RL / Search / Diagnostics

use std::collections::BTreeMap;

use game_data::{GameData, Grade, PetRole, PetSkillCategory, PetSkillTier, PetSkillTrigger};
use serde::{Deserialize, Serialize};
use shared_proto::PetSnapshot;

pub const PET_V2_OBS_DIM: usize = 32;
pub const TIANGAN_GRADE_COUNT: usize = 5;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PetSkillVocabEntry {
    pub token_id: u16,
    pub skill_id: String,
    pub family_id: String,
    pub name: String,
    pub tier: PetSkillTier,
    pub category: PetSkillCategory,
    pub trigger: PetSkillTrigger,
    pub primary_pct: f32,
    pub secondary_pct: f32,
    pub chance_pct: f32,
    pub is_active: bool,
    pub semantic_tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PetSpeciesVocabEntry {
    pub species_idx: u16,
    pub archetype_id: String,
    pub name: String,
    pub role: PetRole,
    pub innate_special_skill: Option<String>,
    pub innate_general_pool_len: usize,
    pub source_maps: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PetV2SemanticVocab {
    pub skills: Vec<PetSkillVocabEntry>,
    pub species: Vec<PetSpeciesVocabEntry>,
    pub skill_to_token: BTreeMap<String, u16>,
    pub species_to_idx: BTreeMap<String, u16>,
    pub tiangan_labels: [String; TIANGAN_GRADE_COUNT],
}

/// Canonical Tiangan index (`戊=0, 丁=1, 丙=2, 乙=3, 甲=4`).
pub const fn grade_to_tiangan_idx(grade: Grade) -> usize {
    match grade {
        Grade::Wu => 0,
        Grade::Ding => 1,
        Grade::Bing => 2,
        Grade::Yi => 3,
        Grade::Jia => 4,
    }
}

/// 5-dim one-hot Tiangan grade vector (`[戊, 丁, 丙, 乙, 甲]`).
pub const fn tiangan_one_hot(grade: Grade) -> [f32; TIANGAN_GRADE_COUNT] {
    let mut out = [0.0f32; TIANGAN_GRADE_COUNT];
    out[grade_to_tiangan_idx(grade)] = 1.0;
    out
}

/// Pure builder: assemble the complete deterministic 86-skill + 32-species + Tiangan vocabulary.
pub fn build_pet_v2_semantic_vocab(data: &GameData) -> PetV2SemanticVocab {
    let mut skills = Vec::with_capacity(data.pet_skills.total_skill_count());
    let mut skill_to_token = BTreeMap::new();
    let mut next_tok = 0u16;

    for fam in &data.pet_skills.general_families {
        for (tier, spec) in [(PetSkillTier::Low, &fam.low), (PetSkillTier::High, &fam.high)] {
            skill_to_token.insert(spec.id.clone(), next_tok);
            skills.push(PetSkillVocabEntry {
                token_id: next_tok,
                skill_id: spec.id.clone(),
                family_id: fam.family_id.clone(),
                name: spec.name.clone(),
                tier,
                category: fam.category,
                trigger: fam.trigger,
                primary_pct: spec.primary_pct,
                secondary_pct: spec.secondary_pct,
                chance_pct: spec.chance_pct,
                is_active: spec.active.is_some(),
                semantic_tags: fam.semantic_tags.clone(),
            });
            next_tok += 1;
        }
    }

    for sp in &data.pet_skills.special_skills {
        skill_to_token.insert(sp.id.clone(), next_tok);
        skills.push(PetSkillVocabEntry {
            token_id: next_tok,
            skill_id: sp.id.clone(),
            family_id: sp.id.clone(),
            name: sp.name.clone(),
            tier: PetSkillTier::Special,
            category: sp.category,
            trigger: sp.trigger,
            primary_pct: sp.primary_pct,
            secondary_pct: sp.secondary_pct,
            chance_pct: sp.chance_pct,
            is_active: sp.active.is_some(),
            semantic_tags: sp.semantic_tags.clone(),
        });
        next_tok += 1;
    }

    let mut species = Vec::with_capacity(data.pets.archetypes.len());
    let mut species_to_idx = BTreeMap::new();
    for (i, arch) in data.pets.archetypes.iter().enumerate() {
        let idx = i as u16;
        species_to_idx.insert(arch.id.clone(), idx);
        species.push(PetSpeciesVocabEntry {
            species_idx: idx,
            archetype_id: arch.id.clone(),
            name: arch.name.clone(),
            role: arch.role,
            innate_special_skill: arch.innate_special_skill.clone(),
            innate_general_pool_len: arch.innate_general_pool.len(),
            source_maps: arch.source_maps.clone(),
        });
    }

    PetV2SemanticVocab {
        skills,
        species,
        skill_to_token,
        species_to_idx,
        tiangan_labels: [
            "戊".into(),
            "丁".into(),
            "丙".into(),
            "乙".into(),
            "甲".into(),
        ],
    }
}

fn has_fam(skills: &[String], fam: &str) -> bool {
    let low = format!("{fam}_low");
    let high = format!("{fam}_high");
    skills.iter().any(|s| s == fam || s == &low || s == &high)
}

/// Encode a `PetSnapshot` into a fixed-width normalized `PET_V2_OBS_DIM = 32` observation vector.
pub fn encode_pet_v2_observation(data: &GameData, pet: &PetSnapshot) -> [f32; PET_V2_OBS_DIM] {
    let mut v = [0.0f32; PET_V2_OBS_DIM];

    // [0..5]: Tiangan 5-hot grade (戊/丁/丙/乙/甲)
    let oh = tiangan_one_hot(pet.grade);
    v[0..5].copy_from_slice(&oh);

    // [5..9]: 3-factor rating breakdown & total score normalized
    v[5] = (pet.rating_breakdown.aptitude_score as f32 / 100.0).clamp(0.0, 1.0);
    v[6] = (pet.rating_breakdown.skill_count_score as f32 / 90.0).clamp(0.0, 1.0);
    v[7] = (pet.rating_breakdown.skill_tier_score as f32 / 110.0).clamp(0.0, 1.0);
    v[8] = (pet.rating_score as f32 / 300.0).clamp(0.0, 1.0);

    // [9..14]: Aptitude, burn_active (+10%), generation, tradable, skill slot fill ratio
    let rf = &data.pets.rating_formula;
    let apt_span = (rf.aptitude_max.saturating_sub(rf.aptitude_min)).max(1) as f32;
    v[9] = ((pet.aptitude.saturating_sub(rf.aptitude_min)) as f32 / apt_span).clamp(0.0, 1.0);
    v[10] = if pet.burn_active { 1.0 } else { 0.0 };
    v[11] = (pet.generation.min(10) as f32) / 10.0;
    v[12] = if pet.tradable && !pet.burn_active { 1.0 } else { 0.0 };
    v[13] = (pet.skills.len().min(9) as f32) / 9.0;

    // [14..19]: Role 5-hot
    let role_idx = match pet.role {
        PetRole::SpeedSupport => 0,
        PetRole::TurtleTank => 1,
        PetRole::PhysicalBurst => 2,
        PetRole::MagicFinisher => 3,
        PetRole::ShieldGuard => 4,
    };
    v[14 + role_idx] = 1.0;

    // [19..22]: Low / High / Special skill tier fractions
    let (mut low_c, mut high_c, mut sp_c, mut active_c) = (0u8, 0u8, 0u8, 0u8);
    for sid in &pet.skills {
        if let Some(e) = data.pet_skills.find_skill(sid) {
            match e.tier {
                PetSkillTier::Low => low_c += 1,
                PetSkillTier::High => high_c += 1,
                PetSkillTier::Special => sp_c += 1,
            }
            if e.active.is_some() {
                active_c += 1;
            }
        }
    }
    v[19] = (low_c as f32 / 9.0).clamp(0.0, 1.0);
    v[20] = (high_c as f32 / 9.0).clamp(0.0, 1.0);
    v[21] = (sp_c as f32 / 2.0).clamp(0.0, 1.0);

    // [22..31]: 6 tactical counter-loop presence indicators + active spell/special readiness
    v[22] = if has_fam(&pet.skills, "p_perception") { 1.0 } else { 0.0 };
    v[23] = if has_fam(&pet.skills, "p_stealth") { 1.0 } else { 0.0 };
    v[24] = if has_fam(&pet.skills, "p_judgment") { 1.0 } else { 0.0 };
    v[25] = if has_fam(&pet.skills, "p_revive_lotus") || has_fam(&pet.skills, "p_last_stand") { 1.0 } else { 0.0 };
    v[26] = if has_fam(&pet.skills, "p_exorcism") { 1.0 } else { 0.0 };
    v[27] = if has_fam(&pet.skills, "p_undying_wraith") { 1.0 } else { 0.0 };
    v[28] = if has_fam(&pet.skills, "p_ambush") { 1.0 } else { 0.0 };
    v[29] = if has_fam(&pet.skills, "p_thorns") || has_fam(&pet.skills, "p_riposte") { 1.0 } else { 0.0 };
    v[30] = (active_c as f32 / 4.0).clamp(0.0, 1.0);
    v[31] = if pet.skills.iter().any(|s| s.starts_with("sp_")) { 1.0 } else { 0.0 };

    v
}
