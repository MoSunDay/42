//! Combat mechanics catalog & pet skill/trait semantic audit module.
//!
//! Provides structured introspection over all hero skills, summon pet active skills,
//! 15 pet traits, 24 tactical artifacts, and 9 medicines — serving both deterministic
//! rule verification and downstream Entity-Skill semantic encoding.

pub mod pet_v2_vocab;

pub use pet_v2_vocab::{
    build_pet_v2_semantic_vocab, encode_pet_v2_observation, grade_to_tiangan_idx, tiangan_one_hot,
    PetSkillVocabEntry, PetSpeciesVocabEntry, PetV2SemanticVocab, PET_V2_OBS_DIM,
    TIANGAN_GRADE_COUNT,
};

use game_data::{GameData, PetRole, SkillKind, TargetScope};
use serde::{Deserialize, Serialize};

/// Canonical descriptor of all 15 summon pet traits implemented in `game-core`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PetTraitDescriptor {
    pub key: &'static str,
    pub label: &'static str,
    pub category: &'static str,
    pub summary: &'static str,
}

pub const CANONICAL_PET_TRAITS: &[PetTraitDescriptor] = &[
    PetTraitDescriptor {
        key: "swift_feed",
        label: "疾速喂药",
        category: "speed_support",
        summary: "使用药品速度倍率提升至 1.20x，稳定快于主人出手解封/回血",
    },
    PetTraitDescriptor {
        key: "blessed_revive_low",
        label: "初级神佑",
        category: "survival",
        summary: "受致命伤时 15% 概率触发神佑复生保留 40% 气血（单次出场最多 1 次）",
    },
    PetTraitDescriptor {
        key: "blessed_revive_med",
        label: "中级神佑",
        category: "survival",
        summary: "受致命伤时 25% 概率触发神佑复生保留 55% 气血（单次出场最多 1 次）",
    },
    PetTraitDescriptor {
        key: "stealth_opening",
        label: "隐身开局",
        category: "stealth",
        summary: "出场附带 2 回合隐身，免疫无感知敌方攻击与技能，辅助/喂药不破隐，主动进攻破隐",
    },
    PetTraitDescriptor {
        key: "iron_shell",
        label: "玄铁硬甲",
        category: "mitigation",
        summary: "常驻降低受到的物理伤害 12%（与减伤状态叠加封顶 75%）",
    },
    PetTraitDescriptor {
        key: "anti_crit",
        label: "稳心抗暴",
        category: "mitigation",
        summary: "完全免疫敌方物理与法术暴击",
    },
    PetTraitDescriptor {
        key: "magic_burst",
        label: "法灵爆发",
        category: "magic_offense",
        summary: "普通攻击转为法攻结算，无视物理防御与防御减伤",
    },
    PetTraitDescriptor {
        key: "magic_crit",
        label: "灵慧法暴",
        category: "magic_offense",
        summary: "基础暴击率永久 +6%",
    },
    PetTraitDescriptor {
        key: "perception",
        label: "灵眸感知",
        category: "anti_stealth",
        summary: "无视目标隐身状态，对隐身单位造成额外 +10% 伤害",
    },
    PetTraitDescriptor {
        key: "double_strike",
        label: "龙威连击",
        category: "phys_offense",
        summary: "物理普攻命中且双方存活时 35% 概率追加 1 次 65% 倍率追击",
    },
    PetTraitDescriptor {
        key: "phys_crit",
        label: "裂空物暴",
        category: "phys_offense",
        summary: "基础暴击率永久 +6%",
    },
    PetTraitDescriptor {
        key: "vampiric",
        label: "嗜血汲灵",
        category: "sustain",
        summary: "物理普攻与物理主动技造成伤害的 20% 转化为自身气血回复",
    },
    PetTraitDescriptor {
        key: "guardian_shield",
        label: "岩盾初成",
        category: "mitigation",
        summary: "出场自带 18% 最大气血吸收护盾",
    },
    PetTraitDescriptor {
        key: "thorns_counter",
        label: "玄岩反震",
        category: "counter",
        summary: "受到近战物理普攻或物理技能伤害时，反震 20% 实际掉血伤害",
    },
    PetTraitDescriptor {
        key: "seal_resist",
        label: "定心抗封",
        category: "control_resist",
        summary: "基础抗封率永久 +10%",
    },
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PetSkillEntry {
    pub archetype_id: String,
    pub archetype_name: String,
    pub role: PetRole,
    pub skill_id: String,
    pub skill_name: String,
    pub kind: SkillKind,
    pub target: TargetScope,
    pub max_targets: u8,
    pub mp_cost: u32,
    pub cooldown_turns: u8,
    pub power_pct: f32,
    pub hits: u8,
    pub speed_factor: f32,
    pub ignore_def_pct: f32,
    pub status_effect: Option<String>,
    pub status_turns: u8,
    pub semantic_tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CombatMechanicsCatalog {
    pub hero_classes: usize,
    pub hero_active_skills: usize,
    pub hero_talents: usize,
    pub pet_archetypes: usize,
    pub pet_active_skills: usize,
    pub declared_pet_traits: usize,
    pub canonical_pet_traits: usize,
    pub artifacts: usize,
    pub medicines: usize,
    pub pet_skills: Vec<PetSkillEntry>,
}

/// Build a full structured summary of hero + summon pet combat mechanics from `GameData`.
pub fn build_mechanics_catalog(data: &GameData) -> CombatMechanicsCatalog {
    let mut pet_skills = Vec::new();
    let mut trait_set = std::collections::BTreeSet::new();

    for arch in &data.pets.archetypes {
        for tr in &arch.traits {
            trait_set.insert(tr.clone());
        }
        for s in &arch.active_skills {
            pet_skills.push(PetSkillEntry {
                archetype_id: arch.id.clone(),
                archetype_name: arch.name.clone(),
                role: arch.role,
                skill_id: s.id.clone(),
                skill_name: s.name.clone(),
                kind: s.kind,
                target: s.target,
                max_targets: s.max_targets,
                mp_cost: s.mp_cost,
                cooldown_turns: s.cooldown_turns,
                power_pct: s.power_pct,
                hits: s.hits,
                speed_factor: s.speed_factor,
                ignore_def_pct: s.ignore_def_pct,
                status_effect: s.status_effect.clone(),
                status_turns: s.status_turns,
                semantic_tags: s.semantic_tags.clone(),
            });
        }
    }

    let hero_active_skills = data
        .classes
        .classes
        .iter()
        .map(|c| c.skills.len())
        .sum();
    let hero_talents = data
        .classes
        .classes
        .iter()
        .map(|c| c.talents.len())
        .sum();

    CombatMechanicsCatalog {
        hero_classes: data.classes.classes.len(),
        hero_active_skills,
        hero_talents,
        pet_archetypes: data.pets.archetypes.len(),
        pet_active_skills: pet_skills.len(),
        declared_pet_traits: trait_set.len(),
        canonical_pet_traits: CANONICAL_PET_TRAITS.len(),
        artifacts: data.artifacts.artifacts.len(),
        medicines: data.medicines.medicines.len(),
        pet_skills,
    }
}

/// Audit that every trait declared in `pets.toml` has a canonical implementation entry and every
/// archetype defines >= 2 active skills with non-empty semantic tags.
pub fn audit_pet_mechanics(data: &GameData) -> Result<CombatMechanicsCatalog, Vec<String>> {
    let mut errs = Vec::new();
    let canonical_keys: std::collections::BTreeSet<&str> =
        CANONICAL_PET_TRAITS.iter().map(|t| t.key).collect();

    for arch in &data.pets.archetypes {
        for tr in &arch.traits {
            if !canonical_keys.contains(tr.as_str()) {
                errs.push(format!(
                    "archetype '{}' declares uncatalogued trait '{}'",
                    arch.id, tr
                ));
            }
        }
        if arch.active_skills.len() < 2 && arch.innate_general_pool.len() < 3 {
            errs.push(format!(
                "archetype '{}' has only {} active skills and {} general pool entries",
                arch.id,
                arch.active_skills.len(),
                arch.innate_general_pool.len()
            ));
        }
        for s in &arch.active_skills {
            if s.semantic_tags.is_empty() {
                errs.push(format!(
                    "pet skill '{}' is missing semantic_tags metadata",
                    s.id
                ));
            }
        }
    }

    if errs.is_empty() {
        Ok(build_mechanics_catalog(data))
    } else {
        Err(errs)
    }
}
