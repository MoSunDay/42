//! Pure domain-event predicate matcher mapping authoritative gameplay actions to guide steps.

use std::collections::BTreeSet;

use crate::ports::GuideDomainEvent;
use crate::spec::{CompletionPredicate, GuideStepSpec};

/// Compute the stable canonical key for a completion predicate within a step.
pub fn predicate_key(step_id: &str, pred_idx: usize) -> String {
    format!("{step_id}#p{pred_idx}")
}

/// Check whether a single authoritative [`GuideDomainEvent`] satisfies a [`CompletionPredicate`].
pub fn event_matches_predicate(pred: &CompletionPredicate, event: &GuideDomainEvent) -> bool {
    match (pred, event) {
        (CompletionPredicate::WorldHudExplored, GuideDomainEvent::WorldHudExplored) => true,
        (CompletionPredicate::SectSelected, GuideDomainEvent::SectSelected { class_id }) => {
            !class_id.trim().is_empty()
        }
        (
            CompletionPredicate::TalentsAllocated { min_points },
            GuideDomainEvent::TalentsAllocated { points_spent },
        ) => points_spent >= min_points,
        (
            CompletionPredicate::EnteredMap { map_id: expected },
            GuideDomainEvent::EnteredMap { map_id: actual },
        ) => expected == actual,
        (
            CompletionPredicate::BattleWon {
                battle_kind: expected_kind,
                drill_id: expected_drill,
            },
            GuideDomainEvent::BattleCompleted {
                battle_kind,
                drill_id,
                won,
            },
        ) => {
            *won
                && expected_kind
                    .as_deref()
                    .is_none_or(|want| want == battle_kind.as_str())
                && expected_drill
                    .as_deref()
                    .is_none_or(|want| drill_id.as_deref() == Some(want))
        }
        (
            CompletionPredicate::VigorEarned { min_delta },
            GuideDomainEvent::VigorEarned { delta, .. },
        ) => delta >= min_delta,
        (CompletionPredicate::LifeSkillLearned, GuideDomainEvent::LifeSkillLearned { profession }) => {
            !profession.trim().is_empty()
        }
        (
            CompletionPredicate::LifeCraftCompleted,
            GuideDomainEvent::LifeCraftCompleted { .. },
        ) => true,
        (
            CompletionPredicate::CommissionInteracted,
            GuideDomainEvent::CommissionInteracted { .. },
        ) => true,
        (CompletionPredicate::EquipCrafted, GuideDomainEvent::EquipCrafted { .. }) => true,
        (CompletionPredicate::EquipIdentified, GuideDomainEvent::EquipIdentified { .. }) => true,
        (CompletionPredicate::EquipEquipped, GuideDomainEvent::EquipEquipped { .. }) => true,
        (CompletionPredicate::BoundItemSalvaged, GuideDomainEvent::BoundItemSalvaged) => true,
        (CompletionPredicate::GemSynthed, GuideDomainEvent::GemSynthed { .. }) => true,
        (CompletionPredicate::GemSocketed, GuideDomainEvent::GemSocketed { .. }) => true,
        (CompletionPredicate::EquipEnlightened, GuideDomainEvent::EquipEnlightened { .. }) => true,
        (CompletionPredicate::EquipBurnReviewed, GuideDomainEvent::EquipBurnReviewed) => true,
        (CompletionPredicate::MarketTryOnInspected, GuideDomainEvent::MarketTryOnInspected) => true,
        (
            CompletionPredicate::WildPetCaptured { map_id: expected },
            GuideDomainEvent::WildPetCaptured { map_id, .. },
        ) => expected.as_deref().is_none_or(|want| want == map_id.as_str()),
        (CompletionPredicate::PetWashed, GuideDomainEvent::PetWashed) => true,
        (CompletionPredicate::PetBookLearned, GuideDomainEvent::PetBookLearned { .. }) => true,
        (CompletionPredicate::PetFused, GuideDomainEvent::PetFused { .. }) => true,
        (CompletionPredicate::PetLoadoutSet, GuideDomainEvent::PetLoadoutSet { .. }) => true,
        (CompletionPredicate::ArtifactEquipped, GuideDomainEvent::ArtifactEquipped { .. }) => true,
        (
            CompletionPredicate::ArtifactRecharged,
            GuideDomainEvent::ArtifactRecharged { added_charges, .. },
        ) => *added_charges > 0,
        (CompletionPredicate::BattleArtifactCast, GuideDomainEvent::BattleArtifactCast { .. }) => {
            true
        }
        (
            CompletionPredicate::BattleMedicineUsed { min_same_turn },
            GuideDomainEvent::BattleMedicineUsed {
                same_turn_count, ..
            },
        ) => same_turn_count >= min_same_turn,
        (
            CompletionPredicate::PartyFormationAdjusted,
            GuideDomainEvent::PartyFormationAdjusted { .. },
        ) => true,
        (CompletionPredicate::BattleMarkSet, GuideDomainEvent::BattleMarkSet { .. }) => true,
        (CompletionPredicate::NpcTalked, GuideDomainEvent::NpcTalked { .. }) => true,
        (
            CompletionPredicate::NpcDialogueEventResolved,
            GuideDomainEvent::NpcDialogueEventResolved { .. },
        ) => true,
        (CompletionPredicate::NpcGifted, GuideDomainEvent::NpcGifted { .. }) => true,
        (
            CompletionPredicate::NpcPartyInvited { require_accepted },
            GuideDomainEvent::NpcPartyInvited { accepted, .. },
        ) => !require_accepted || *accepted,
        (
            CompletionPredicate::ActivityProgressed {
                activity_id: expected_act,
                min_steps,
                require_win,
            },
            GuideDomainEvent::ActivityProgressed {
                activity_id,
                progress_steps,
                won,
            },
        ) => expected_act == activity_id && progress_steps >= min_steps && (!require_win || *won),
        (
            CompletionPredicate::GuildJoinedOrCreated,
            GuideDomainEvent::GuildJoinedOrCreated { .. },
        ) => true,
        (
            CompletionPredicate::GraduationBattleWon,
            GuideDomainEvent::GraduationBattleWon { .. },
        ) => true,
        (
            CompletionPredicate::TipAcknowledged { step_id: expected },
            GuideDomainEvent::TipAcknowledged { step_id, .. },
        ) => expected == step_id,
        (
            CompletionPredicate::QuizPassed { quiz_id: expected },
            GuideDomainEvent::QuizPassed { quiz_id },
        ) => expected == quiz_id,
        _ => false,
    }
}

/// Check whether every predicate declared by `step` is present in `satisfied_predicates`.
pub fn step_predicates_satisfied(
    step: &GuideStepSpec,
    satisfied_predicates: &BTreeSet<String>,
) -> bool {
    !step.predicates.is_empty()
        && (0..step.predicates.len())
            .all(|idx| satisfied_predicates.contains(&predicate_key(&step.id, idx)))
}
