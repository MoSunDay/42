//! Character creation automatic takeover, legacy-character non-intrusive backfill,
//! veteran skip telemetry signaling, and wire snapshot projection.

use serde::{Deserialize, Serialize};
use shared_proto::{CharSnapshot, GuideProgressSnapshot, WireGuideMode};

use crate::error::GuideError;
use crate::ports::{GuideDomainEvent, GuideMode};
use crate::spec::{ordered_step_ids, GuideSpec};
use crate::state::{
    evaluate_domain_event, init_guide_state, next_actionable_step, skip_guide, GuideProgressState,
};

/// Pure factual summary extracted from a character's persisted state for onboarding bootstrap.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CharacterOnboardingFacts {
    pub sect_chosen: bool,
    pub class_id_key: String,
    pub talent_points_spent: u8,
    pub life_skill_learned: bool,
    pub has_identified_equip: bool,
    pub has_equipped_item: bool,
    pub has_socketed_gem: bool,
    pub has_enlightened_equip: bool,
    pub has_pet: bool,
    pub has_pet_loadout: bool,
    pub has_equipped_artifact: bool,
    #[serde(default)]
    pub has_npc_bond_talk: bool,
    #[serde(default)]
    pub has_npc_gift: bool,
    pub guild_id: Option<u64>,
}

/// Telemetry signal emitted when an experienced player skips active onboarding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VeteranSkipSignal {
    pub prior_mode: GuideMode,
    pub completed_count: usize,
    pub claimed_count: usize,
    pub skipped_at_ms: i64,
    pub telemetry_tag: String,
}

/// Pure output returned by [`skip_guide_with_signal`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VeteranSkipOutcome {
    pub next_state: GuideProgressState,
    pub signal: VeteranSkipSignal,
}

/// Extract pure onboarding facts from an authoritative [`CharSnapshot`] plus life-skill status.
pub fn extract_character_facts(
    snapshot: &CharSnapshot,
    life_skill_learned: bool,
) -> CharacterOnboardingFacts {
    let talent_points_spent = snapshot
        .talents
        .iter()
        .fold(0u8, |acc, t| acc.saturating_add(t.rank));

    CharacterOnboardingFacts {
        sect_chosen: snapshot.sect_chosen,
        class_id_key: format!("{:?}", snapshot.class_id).to_ascii_lowercase(),
        talent_points_spent,
        life_skill_learned,
        has_identified_equip: snapshot.equipment.iter().any(|e| e.identified),
        has_equipped_item: snapshot.equipment.iter().any(|e| e.equipped),
        has_socketed_gem: snapshot
            .equipment
            .iter()
            .any(|e| e.gem_kind.is_some() && e.gem_level > 0),
        has_enlightened_equip: snapshot
            .equipment
            .iter()
            .any(|e| e.enlightenment.is_some()),
        has_pet: !snapshot.pets.is_empty(),
        has_pet_loadout: snapshot.pets.iter().any(|p| p.loadout_slot.is_some()),
        has_equipped_artifact: snapshot
            .artifacts
            .iter()
            .any(|a| a.equipped_slot.is_some()),
        has_npc_bond_talk: false,
        has_npc_gift: false,
        guild_id: snapshot.guild_id,
    }
}

/// Decide the initial [`GuideMode`] on first login/character creation:
/// - Un-sected plain-robed wanderers (`sect_chosen == false`) immediately enter `GuideMode::Active`.
/// - Existing sected characters receive non-intrusive `GuideMode::OptionalBanner`.
pub const fn resolve_initial_guide_mode(facts: &CharacterOnboardingFacts) -> GuideMode {
    if !facts.sect_chosen {
        GuideMode::Active
    } else {
        GuideMode::OptionalBanner
    }
}

/// Bootstrap a character's initial [`GuideProgressState`], automatically backfilling
/// already-achieved milestones for legacy characters without ever double-granting rewards.
pub fn bootstrap_guide_state_for_character(
    spec: &GuideSpec,
    facts: &CharacterOnboardingFacts,
    now_ms: i64,
) -> Result<GuideProgressState, GuideError> {
    let mode = resolve_initial_guide_mode(facts);
    let mut state = init_guide_state(spec, mode, now_ms)?;
    if mode == GuideMode::Active {
        return Ok(state);
    }

    for event in derive_legacy_backfill_events(facts) {
        let outcome = evaluate_domain_event(spec, &state, &event, now_ms)?;
        state = outcome.next_state;
    }
    Ok(state)
}

/// Opt into active step-by-step guidance from `OptionalBanner` or `Skipped` mode,
/// strictly preserving `completed_steps`, `claimed_steps`, and `claimed_kits` (zero double reward).
pub fn activate_optional_guide(
    spec: &GuideSpec,
    state: &GuideProgressState,
    now_ms: i64,
) -> Result<GuideProgressState, GuideError> {
    if state.mode == GuideMode::Graduated {
        return Err(GuideError::GuideAlreadyGraduated);
    }
    let mut next = state.clone();
    next.mode = GuideMode::Active;
    next.replay_chapter_id = None;
    next.updated_at_ms = now_ms;
    next.current_step_id = next_actionable_step(spec, &next);
    Ok(next)
}

/// Skip active guidance with explicit confirmation and emit a `veteran_skip` AI telemetry signal.
pub fn skip_guide_with_signal(
    state: &GuideProgressState,
    confirmed: bool,
    now_ms: i64,
) -> Result<VeteranSkipOutcome, GuideError> {
    let prior_mode = state.mode;
    let next_state = skip_guide(state, confirmed, now_ms)?;
    let signal = VeteranSkipSignal {
        prior_mode,
        completed_count: next_state.completed_steps.len(),
        claimed_count: next_state.claimed_steps.len(),
        skipped_at_ms: now_ms,
        telemetry_tag: "veteran_skip".into(),
    };
    Ok(VeteranSkipOutcome { next_state, signal })
}

/// Purely project internal [`GuideProgressState`] into wire [`GuideProgressSnapshot`].
pub fn to_wire_snapshot(spec: &GuideSpec, state: &GuideProgressState) -> GuideProgressSnapshot {
    let ordered = ordered_step_ids(spec);
    let mode = match state.mode {
        GuideMode::Active => WireGuideMode::Active,
        GuideMode::OptionalBanner => WireGuideMode::OptionalBanner,
        GuideMode::Skipped => WireGuideMode::Skipped,
        GuideMode::Graduated => WireGuideMode::Graduated,
    };
    GuideProgressSnapshot {
        guide_schema_version: state.guide_schema_version,
        mode,
        current_step_id: state.current_step_id.clone(),
        replay_chapter_id: state.replay_chapter_id.clone(),
        completed_steps: state.completed_steps.iter().cloned().collect(),
        claimed_steps: state.claimed_steps.iter().cloned().collect(),
        passed_quizzes: state.passed_quizzes.iter().cloned().collect(),
        completed_count: state.completed_steps.len() as u16,
        total_count: ordered.len() as u16,
        graduated_at_ms: state.graduated_at_ms,
    }
}

fn derive_legacy_backfill_events(facts: &CharacterOnboardingFacts) -> Vec<GuideDomainEvent> {
    let mut events = Vec::new();
    if facts.sect_chosen {
        events.push(GuideDomainEvent::WorldHudExplored);
        events.push(GuideDomainEvent::SectSelected {
            class_id: facts.class_id_key.clone(),
        });
    }
    if facts.talent_points_spent > 0 {
        events.push(GuideDomainEvent::TalentsAllocated {
            points_spent: facts.talent_points_spent,
        });
    }
    if facts.life_skill_learned {
        events.push(GuideDomainEvent::LifeSkillLearned {
            profession: "legacy_learned".into(),
        });
    }
    if facts.has_identified_equip {
        events.push(GuideDomainEvent::EquipCrafted {
            appearance_id: "legacy".into(),
        });
        events.push(GuideDomainEvent::EquipIdentified {
            slot: "weapon".into(),
            grade: "Bing".into(),
        });
    }
    if facts.has_equipped_item {
        events.push(GuideDomainEvent::EquipEquipped {
            slot: "weapon".into(),
        });
    }
    if facts.has_socketed_gem {
        events.push(GuideDomainEvent::GemSynthed {
            gem_kind: "chiyang".into(),
            target_level: 2,
        });
        events.push(GuideDomainEvent::GemSocketed {
            gem_kind: "chiyang".into(),
            level: 2,
        });
    }
    if facts.has_enlightened_equip {
        events.push(GuideDomainEvent::EquipEnlightened {
            school: "yanyang".into(),
        });
    }
    if facts.has_pet {
        events.push(GuideDomainEvent::WildPetCaptured {
            map_id: "L01".into(),
            grade: "Bing".into(),
        });
    }
    if facts.has_pet_loadout {
        events.push(GuideDomainEvent::PetLoadoutSet { slot_idx: 0 });
    }
    if facts.has_equipped_artifact {
        events.push(GuideDomainEvent::ArtifactEquipped {
            artifact_id: "art_cangqiong_drum".into(),
            slot_idx: 0,
        });
    }
    if facts.has_npc_bond_talk {
        events.push(GuideDomainEvent::NpcTalked {
            npc_id: "npc_m01_taishang_elder".into(),
            talked_today_count: 1,
        });
    }
    if facts.has_npc_gift {
        events.push(GuideDomainEvent::NpcGifted {
            npc_id: "npc_m01_taishang_elder".into(),
            new_affinity: 24,
        });
    }
    if let Some(guild_id) = facts.guild_id {
        events.push(GuideDomainEvent::GuildJoinedOrCreated { guild_id });
    }
    events
}
