//! Pure-functional Pre-World-Guild-War Pet System v2 preparation workflow for `agent-fleet`.
//!
//! Plans deterministic `ClientMsg` sequences per agent before Guild War kickoff:
//! 1. Pre-fusion Low Skill Book padding (`LearnPetBook`)
//! 2. Favorable Pet Fusion (`FusePets`) when 2 eligible non-burned material pets & silver exist
//! 3. Upgrade Pill (`UsePetUpgradePill`) consumption on the top starter pet with remaining Low skills
//! 4. Loadout ordering (`SetPetLoadout`) placing the highest-rated pet in `#1` starter slot
//! 5. Optional World Guild War Burn Ignition (`IgnitePetBurn { confirmed: true }`) for `+10%` burst

use game_core::{
    list_upgradable_low_skills, preview_fusion, PetInstance, FUSION_SILVER_COST, MAX_PET_SKILLS,
};
use game_data::{GameData, Grade};
use serde::{Deserialize, Serialize};
use shared_proto::{CharSnapshot, ClientMsg, PetSnapshot};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PetWarPrepPlan {
    pub char_id: u64,
    pub starter_pet_id: Option<u64>,
    pub starter_grade: Option<Grade>,
    pub planned_fusions: usize,
    pub planned_pill_upgrades: usize,
    pub planned_book_learns: usize,
    pub planned_burn_ignitions: usize,
    pub commands: Vec<ClientMsg>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FleetPetPrepSummary {
    pub agents_evaluated: usize,
    pub total_fusions_planned: usize,
    pub total_pills_planned: usize,
    pub total_books_planned: usize,
    pub total_burns_planned: usize,
    pub jia_starters: usize,
    pub yi_or_higher_starters: usize,
}

/// Pure planner: build an ordered pre-World-Guild-War pet preparation `ClientMsg` list for one agent.
pub fn plan_pre_war_pet_prep(
    data: &GameData,
    snap: &CharSnapshot,
    war_all_in: bool,
) -> PetWarPrepPlan {
    let mut commands = Vec::new();
    let mut planned_books = 0usize;
    let mut planned_fusions = 0usize;
    let mut planned_pills = 0usize;
    let mut planned_burns = 0usize;

    let mut ranked: Vec<&PetSnapshot> = snap.pets.iter().collect();
    ranked.sort_by(|a, b| {
        b.rating_score
            .cmp(&a.rating_score)
            .then_with(|| b.skills.len().cmp(&a.skills.len()))
            .then_with(|| b.aptitude.cmp(&a.aptitude))
            .then_with(|| a.pet_id.cmp(&b.pet_id))
    });

    let starter = ranked.first().copied();

    // 1. Pre-fusion or starter low-skill book padding (only on unburned pets with open slots)
    if let Some(target_pet) = ranked.iter().copied().find(|p| !p.burn_active && p.skills.len() < MAX_PET_SKILLS) {
        if let Some(book) = snap.pet_skill_books.iter().find(|b| {
            b.count > 0
                && !target_pet.skills.iter().any(|s| s == &b.skill_id)
                && data
                    .pet_skills
                    .family_of(&b.skill_id)
                    .is_some_and(|fam| !target_pet.skills.iter().any(|s| data.pet_skills.family_of(s) == Some(fam)))
        }) {
            commands.push(ClientMsg::LearnPetBook {
                pet_id: target_pet.pet_id,
                skill_id: book.skill_id.clone(),
            });
            planned_books += 1;
        }
    }

    // 2. Opportunistic fusion between two unburned non-starter spare pets when silver >= 25,000
    let unburned_spares: Vec<&PetSnapshot> = ranked
        .iter()
        .copied()
        .skip(1)
        .filter(|p| !p.burn_active)
        .collect();
    if snap.silver >= FUSION_SILVER_COST && unburned_spares.len() >= 2 {
        let main_inst = PetInstance::from_snapshot(unburned_spares[0]);
        let sub_inst = PetInstance::from_snapshot(unburned_spares[1]);
        if let Ok(pv) = preview_fusion(data, &main_inst, &sub_inst) {
            if pv.merged_skill_pool.len() >= 4 {
                commands.push(ClientMsg::FusePets {
                    main_pet_id: main_inst.pet_id,
                    sub_pet_id: sub_inst.pet_id,
                });
                planned_fusions += 1;
            }
        }
    }

    // 3. Consume 化灵丹 on the highest-rated pet that still has at least 1 upgradable Low skill
    if snap.pet_upgrade_pills > 0 {
        let mut pills_left = snap.pet_upgrade_pills;
        for p in &ranked {
            if pills_left == 0 {
                break;
            }
            let low_cnt = list_upgradable_low_skills(data, &PetInstance::from_snapshot(p)).len();
            let to_use = (low_cnt as u32).min(pills_left);
            for _ in 0..to_use {
                commands.push(ClientMsg::UsePetUpgradePill { pet_id: p.pet_id });
                planned_pills += 1;
                pills_left -= 1;
            }
        }
    }

    // 4. Put highest-rated pet in #1 starter loadout slot
    if let Some(top) = starter {
        if top.loadout_slot != Some(0) {
            commands.push(ClientMsg::SetPetLoadout {
                pet_id: top.pet_id,
                loadout_slot: 0,
            });
        }
        // 5. All-in World Guild War mode: ignite burn (+10% stats) on starter if not already burned
        if war_all_in && !top.burn_active && top.grade >= Grade::Bing {
            commands.push(ClientMsg::IgnitePetBurn {
                pet_id: top.pet_id,
                confirmed: true,
            });
            planned_burns += 1;
        }
    }

    PetWarPrepPlan {
        char_id: snap.char_id,
        starter_pet_id: starter.map(|p| p.pet_id),
        starter_grade: starter.map(|p| p.grade),
        planned_fusions,
        planned_pill_upgrades: planned_pills,
        planned_book_learns: planned_books,
        planned_burn_ignitions: planned_burns,
        commands,
    }
}

/// Aggregate pet preparation telemetry across a squad or full 1,000-agent fleet.
pub fn summarize_fleet_pet_prep(plans: &[PetWarPrepPlan]) -> FleetPetPrepSummary {
    let mut out = FleetPetPrepSummary {
        agents_evaluated: plans.len(),
        ..FleetPetPrepSummary::default()
    };
    for p in plans {
        out.total_fusions_planned += p.planned_fusions;
        out.total_pills_planned += p.planned_pill_upgrades;
        out.total_books_planned += p.planned_book_learns;
        out.total_burns_planned += p.planned_burn_ignitions;
        if p.starter_grade == Some(Grade::Jia) {
            out.jia_starters += 1;
        }
        if matches!(p.starter_grade, Some(Grade::Yi | Grade::Jia)) {
            out.yi_or_higher_starters += 1;
        }
    }
    out
}
