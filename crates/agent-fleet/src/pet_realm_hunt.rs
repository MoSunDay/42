//! Zero-LLM Fleet Pet Realm Hunt Planner (`L01` 万灵栖境):
//! Drives autonomous capture-tool checks, hourly Bing+ spawn rushes, post-capture low-grade
//! wash-pill recycling (`ReleasePet`), and high-grade `Bing+` fusion / free-market supply.

use game_core::{preview_fusion, PetInstance, FUSION_SILVER_COST, MAX_PET_LOADOUT_SLOTS};
use game_data::{GameData, Grade};
use serde::{Deserialize, Serialize};
use shared_proto::{
    CharSnapshot, ClientMsg, ItemContainer, PetRealmSpawnState, PetRealmSpawnView, PetSnapshot,
};

pub const ROPE_ITEM_ID: &str = "item_pet_capture_rope";
pub const JADE_NET_ITEM_ID: &str = "item_pet_capture_jade_net";

/// Pure deterministic `pet_realm_hunt` action plan for a single fleet agent.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PetRealmHuntPlan {
    pub char_id: u64,
    pub rope_stock: u32,
    pub jade_net_stock: u32,
    pub lure_stock: u32,
    pub should_enter_l01: bool,
    pub should_use_lure: bool,
    pub target_hourly_spawn_id: Option<u64>,
    pub fodder_released: usize,
    pub bing_plus_kept: usize,
    pub planned_fusions: usize,
    pub planned_market_listings: usize,
    pub commands: Vec<ClientMsg>,
}

/// Fleet-wide rollup telemetry across all evaluated `pet_realm_hunt` agents.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FleetPetRealmHuntSummary {
    pub agents_evaluated: usize,
    pub agents_entering_l01: usize,
    pub agents_rushing_hourly_spawn: usize,
    pub total_fodder_released: usize,
    pub total_bing_plus_kept: usize,
    pub total_fusions_planned: usize,
    pub total_market_listings_planned: usize,
}

fn bag_stock(snap: &CharSnapshot, item_def_id: &str) -> u32 {
    snap.inventory
        .stacks
        .iter()
        .filter(|s| s.container == ItemContainer::Bag && s.item_def_id == item_def_id)
        .map(|s| s.count)
        .sum()
}

/// Pure function computing one agent's zero-LLM `pet_realm_hunt` plan:
/// 1. Checks capture tool stocks & enters `L01` if roster has room (`< 20`)
/// 2. Optionally burns `item_pet_lure_incense` or rushes an `Available` hourly Bing+ spawn
/// 3. Releases surplus unburned `Wu`/`Ding` fodder (`ReleasePet`) to recycle `elixir_pet_wash`
/// 4. Retains multi-skill `Bing+` summons for opportunistic fusion (`FusePets`) or lists surplus
///    tradable `Bing+` pets on the free market when `is_pet_trader == true`.
pub fn plan_pet_realm_hunt(
    data: &GameData,
    snap: &CharSnapshot,
    active_spawns: &[PetRealmSpawnView],
    lure_active: bool,
    is_pet_trader: bool,
) -> PetRealmHuntPlan {
    let map_id = data.pet_realm.map_id.as_str();
    let lure_id = data.pet_realm.lure_incense_item_id.as_str();
    let rope_stock = bag_stock(snap, ROPE_ITEM_ID);
    let jade_net_stock = bag_stock(snap, JADE_NET_ITEM_ID);
    let lure_stock = bag_stock(snap, lure_id);

    let mut commands = Vec::new();
    let (mut fodder_released, mut planned_fusions, mut planned_market_listings) = (0, 0, 0);

    let mut ranked: Vec<&PetSnapshot> = snap.pets.iter().collect();
    ranked.sort_by(|a, b| {
        b.rating_score
            .cmp(&a.rating_score)
            .then_with(|| b.aptitude.cmp(&a.aptitude))
            .then_with(|| a.pet_id.cmp(&b.pet_id))
    });
    let starter_id = ranked.first().map(|p| p.pet_id);
    let bing_plus_kept = ranked
        .iter()
        .filter(|p| matches!(p.grade, Grade::Bing | Grade::Yi | Grade::Jia))
        .count();

    let mut released_ids: Vec<u64> = Vec::new();
    for p in &ranked {
        if Some(p.pet_id) == starter_id || p.burn_active {
            continue;
        }
        if matches!(p.grade, Grade::Wu | Grade::Ding) {
            commands.push(ClientMsg::ReleasePet { pet_id: p.pet_id });
            released_ids.push(p.pet_id);
            fodder_released += 1;
        }
    }

    let spare_bing_plus: Vec<&PetSnapshot> = ranked
        .iter()
        .copied()
        .filter(|p| {
            Some(p.pet_id) != starter_id
                && !p.burn_active
                && !released_ids.contains(&p.pet_id)
                && matches!(p.grade, Grade::Bing | Grade::Yi | Grade::Jia)
        })
        .collect();

    if is_pet_trader {
        if let Some(sell_pet) = spare_bing_plus.iter().find(|p| p.tradable && p.loadout_slot.is_none()) {
            let price = match sell_pet.grade {
                Grade::Jia => 85_000,
                Grade::Yi => 38_000,
                _ => 16_000,
            };
            commands.push(ClientMsg::MarketListItem {
                item_id: sell_pet.pet_id,
                price_silver: price,
            });
            planned_market_listings += 1;
        }
    } else if snap.silver >= FUSION_SILVER_COST && spare_bing_plus.len() >= 2 {
        let m = PetInstance::from_snapshot(spare_bing_plus[0]);
        let s = PetInstance::from_snapshot(spare_bing_plus[1]);
        if preview_fusion(data, &m, &s).is_ok_and(|pv| pv.merged_skill_pool.len() >= 4) {
            commands.push(ClientMsg::FusePets {
                main_pet_id: m.pet_id,
                sub_pet_id: s.pet_id,
            });
            planned_fusions += 1;
        }
    }

    let projected_roster = snap.pets.len().saturating_sub(fodder_released);
    let has_capacity = projected_roster < MAX_PET_LOADOUT_SLOTS;
    let should_enter_l01 = has_capacity && snap.map_id != map_id;
    if should_enter_l01 {
        commands.push(ClientMsg::EnterMap {
            map_id: map_id.to_string(),
        });
    }
    let should_use_lure = has_capacity && !lure_active && lure_stock > 0;
    if should_use_lure {
        commands.push(ClientMsg::UsePetLureIncense);
    }
    let target_hourly_spawn_id = if has_capacity {
        active_spawns
            .iter()
            .find(|s| s.state == PetRealmSpawnState::Available)
            .map(|s| s.spawn_id)
    } else {
        None
    };
    if let Some(sid) = target_hourly_spawn_id {
        commands.push(ClientMsg::EngagePetRealmSpawn { spawn_id: sid });
    }

    PetRealmHuntPlan {
        char_id: snap.char_id,
        rope_stock,
        jade_net_stock,
        lure_stock,
        should_enter_l01,
        should_use_lure,
        target_hourly_spawn_id,
        fodder_released,
        bing_plus_kept,
        planned_fusions,
        planned_market_listings,
        commands,
    }
}

/// Aggregate `pet_realm_hunt` telemetry across an entire agent fleet.
pub fn summarize_fleet_pet_realm_hunt(plans: &[PetRealmHuntPlan]) -> FleetPetRealmHuntSummary {
    let mut out = FleetPetRealmHuntSummary {
        agents_evaluated: plans.len(),
        ..FleetPetRealmHuntSummary::default()
    };
    for p in plans {
        if p.should_enter_l01 {
            out.agents_entering_l01 += 1;
        }
        if p.target_hourly_spawn_id.is_some() {
            out.agents_rushing_hourly_spawn += 1;
        }
        out.total_fodder_released += p.fodder_released;
        out.total_bing_plus_kept += p.bing_plus_kept;
        out.total_fusions_planned += p.planned_fusions;
        out.total_market_listings_planned += p.planned_market_listings;
    }
    out
}
