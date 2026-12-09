//! Base-1 core skills + fixed tactical build points ("道途专精") validator and resolver.
//!
//! Every character starts with all 6 core class skills immediately at Rank 1 (zero level grinding),
//! plus `data.classes.bonus_skill_points` (6) tactical points to invest into class specialization
//! routes (e.g., Physical single-target vs AoE, Healer single vs group / phys-immune vs magic-AoE,
//! Sealer artifact-lock vs medicine-lock, Mage AoE vs burst).

use std::collections::BTreeMap;

use game_data::{ClassId, GameData};
use serde::{Deserialize, Serialize};
use shared_proto::{GameErrorCode, TalentAllocation};

use crate::CoreError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillBuild {
    pub class_id: ClassId,
    pub allocations: BTreeMap<String, u8>,
}

impl SkillBuild {
    /// Default fresh-character build: all 6 core skills at Rank 1, 0 bonus points spent yet.
    pub fn base_only(class_id: ClassId) -> Self {
        Self {
            class_id,
            allocations: BTreeMap::new(),
        }
    }

    /// Validate a player's build point allocation against class definitions, point cap, max ranks,
    /// and mutually exclusive route forks.
    pub fn validate_and_create(
        data: &GameData,
        class_id: ClassId,
        entries: &[TalentAllocation],
    ) -> Result<Self, CoreError> {
        let cls = data
            .class(class_id)
            .ok_or(CoreError::UnknownClass(class_id))?;
        let mut map = BTreeMap::new();
        let mut total_points: u16 = 0;

        for entry in entries {
            if entry.rank == 0 {
                continue;
            }
            if map.contains_key(&entry.talent_id) {
                return Err(CoreError::rejected(
                    GameErrorCode::InvalidTalentAllocation,
                    format!("duplicate talent allocation '{}'", entry.talent_id),
                ));
            }
            let spec = cls
                .talents
                .iter()
                .find(|t| t.id == entry.talent_id)
                .ok_or_else(|| {
                    CoreError::rejected(
                        GameErrorCode::InvalidTalentAllocation,
                        format!(
                            "talent '{}' does not belong to class {:?}",
                            entry.talent_id, class_id
                        ),
                    )
                })?;
            if entry.rank > spec.max_rank {
                return Err(CoreError::rejected(
                    GameErrorCode::InvalidTalentAllocation,
                    format!(
                        "talent '{}' rank {} exceeds max_rank {}",
                        spec.id, entry.rank, spec.max_rank
                    ),
                ));
            }
            total_points = total_points.saturating_add(entry.rank as u16);
            map.insert(entry.talent_id.clone(), entry.rank);
        }

        if total_points > data.classes.bonus_skill_points as u16 {
            return Err(CoreError::rejected(
                GameErrorCode::InvalidTalentAllocation,
                format!(
                    "spent {} skill points, exceeding fixed budget {}",
                    total_points, data.classes.bonus_skill_points
                ),
            ));
        }

        // Enforce mutually exclusive route forks (e.g., 禁器 vs 断药, 物理免伤 vs 法术面伤)
        for (tid, &rank) in &map {
            if rank == 0 {
                continue;
            }
            if let Some(spec) = cls.talents.iter().find(|t| &t.id == tid) {
                for ex in &spec.exclusive_with {
                    if map.get(ex).copied().unwrap_or(0) > 0 {
                        return Err(CoreError::rejected(
                            GameErrorCode::InvalidTalentAllocation,
                            format!(
                                "talent '{}' ({}) is mutually exclusive with '{}'",
                                spec.id, spec.name, ex
                            ),
                        ));
                    }
                }
            }
        }

        Ok(Self {
            class_id,
            allocations: map,
        })
    }

    pub fn rank(&self, talent_id: &str) -> u8 {
        self.allocations.get(talent_id).copied().unwrap_or(0)
    }

    pub fn points_spent(&self) -> u8 {
        self.allocations
            .values()
            .copied()
            .fold(0u8, u8::saturating_add)
    }

    pub fn points_remaining(&self, data: &GameData) -> u8 {
        data.classes
            .bonus_skill_points
            .saturating_sub(self.points_spent())
    }

    /// Returns all active skills available to this build:
    /// all 6 core skills (Rank 1) + any branch-unlocked skills whose required talent rank >= 1.
    pub fn unlocked_skills(&self, data: &GameData) -> Result<Vec<String>, CoreError> {
        let cls = data
            .class(self.class_id)
            .ok_or(CoreError::UnknownClass(self.class_id))?;
        let mut out = Vec::new();
        for skill in &cls.skills {
            match &skill.required_talent {
                None => out.push(skill.id.clone()),
                Some(req) if self.rank(req) > 0 => out.push(skill.id.clone()),
                Some(_) => {}
            }
        }
        Ok(out)
    }

    pub fn to_allocations(&self) -> Vec<TalentAllocation> {
        self.allocations
            .iter()
            .map(|(id, &rank)| TalentAllocation {
                talent_id: id.clone(),
                rank,
            })
            .collect()
    }
}
