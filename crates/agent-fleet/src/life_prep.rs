//! Pure-functional zero-LLM XianLife four-track division-of-labor playbook for 1,000+ Agent Fleet.
//!
//! Coordinates:
//! - Balanced 25%/25%/25%/25% profession selection across EquipForge / Alchemy / ArtifactCraft / BeastTaming
//!   with smooth supply/demand scarcity nudging;
//! - Surplus battle vigor crystallization into tradable `item_vigor_talisman` (凝精灵符);
//! - Own-track crafting & profitable 仙坊代工 commission fulfillment;
//! - Unbound Bing+ product listing on the Market & cross-track commission requests to top-ranked masters.

use serde::{Deserialize, Serialize};
use shared_proto::{
    CharSnapshot, ClientMsg, LifeCommand, LifeCommissionPayload, LifeCommissionView,
    LifeProfileView, LifeRankEntryView, WireCommissionStatus, WireLifeSkillKind,
};

pub const ITEM_VIGOR_TALISMAN: &str = "item_vigor_talisman";
pub const ITEM_HEAL_PILL_BING: &str = "med_heal_lingzhi_bing";
pub const ITEM_ESSENCE_MINOR: &str = "item_artifact_essence_minor";

pub const ALL_FOUR_TRACKS: [WireLifeSkillKind; 4] = [
    WireLifeSkillKind::EquipForge,
    WireLifeSkillKind::Alchemy,
    WireLifeSkillKind::ArtifactCraft,
    WireLifeSkillKind::BeastTaming,
];

/// Immutable configuration tuning Agent Fleet XianLife autonomous participation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LifeFleetPolicy {
    pub craft_vigor_threshold: u32,
    pub talisman_surplus_vigor: u32,
    pub talisman_list_price_silver: u64,
    pub pill_list_price_silver: u64,
    pub essence_list_price_silver: u64,
    pub min_commission_fee_silver: u64,
    pub default_commission_fee_silver: u64,
    pub min_silver_reserve: u64,
}

impl Default for LifeFleetPolicy {
    fn default() -> Self {
        Self {
            craft_vigor_threshold: 80,
            talisman_surplus_vigor: 750,
            talisman_list_price_silver: 18_000,
            pill_list_price_silver: 6_500,
            essence_list_price_silver: 9_500,
            min_commission_fee_silver: 12_000,
            default_commission_fee_silver: 18_000,
            min_silver_reserve: 35_000,
        }
    }
}

/// Deterministic zero-LLM life-skill command plan emitted for one fleet agent tick.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentLifePlaybookPlan {
    pub char_id: u64,
    pub assigned_track: WireLifeSkillKind,
    pub chose_profession: bool,
    pub accepted_commission_id: Option<u64>,
    pub crafted_own_track: bool,
    pub crystallized_talisman: bool,
    pub posted_cross_track_commission: bool,
    pub listed_market_stacks: usize,
    pub commands: Vec<ClientMsg>,
}

/// Aggregate fleet-wide metrics for validating 25%/25%/25%/25% balance & economy circulation.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FleetLifePrepSummary {
    pub agents_evaluated: usize,
    pub track_counts: [usize; 4],
    pub total_professions_chosen: usize,
    pub total_own_crafts: usize,
    pub total_talismans_crystallized: usize,
    pub total_commissions_posted: usize,
    pub total_commissions_accepted: usize,
    pub total_market_listings: usize,
}

pub const fn track_to_index(kind: WireLifeSkillKind) -> usize {
    match kind {
        WireLifeSkillKind::EquipForge => 0,
        WireLifeSkillKind::Alchemy => 1,
        WireLifeSkillKind::ArtifactCraft => 2,
        WireLifeSkillKind::BeastTaming => 3,
    }
}

/// Pure balanced 25%/25%/25%/25% profession selector with bounded market-scarcity nudging.
///
/// `scarcity_bps` expresses relative demand (`10_000` = neutral, `> 10_000` = scarce track).
/// Keeps every track strictly within a healthy band (~22%..28%) while filling shortages first.
pub fn assign_balanced_profession(
    agent_index: usize,
    current_counts: [usize; 4],
    scarcity_bps: [u32; 4],
) -> WireLifeSkillKind {
    let total: usize = current_counts.iter().sum();
    let max_allowed_excess = (total / 32).max(2);
    let min_count = current_counts.iter().copied().min().unwrap_or(0);

    let mut best_idx = agent_index % 4;
    let mut best_score = i64::MIN;

    for idx in 0..4 {
        let count = current_counts[idx];
        let scarcity_bonus = (scarcity_bps[idx].clamp(8_000, 13_000) as i64 - 10_000) / 250;
        let imbalance_penalty = if count > min_count + max_allowed_excess {
            -10_000
        } else {
            -((count as i64) * 100)
        };
        let tie_breaker = if idx == (agent_index % 4) { 1 } else { 0 };
        let score = imbalance_penalty + scarcity_bonus * 25 + tie_breaker;
        if score > best_score {
            best_score = score;
            best_idx = idx;
        }
    }
    ALL_FOUR_TRACKS[best_idx]
}

fn owned_unbound_stack(snap: &CharSnapshot, item_def_id: &str) -> u32 {
    snap.inventory
        .stacks
        .iter()
        .filter(|s| s.item_def_id == item_def_id && !s.bound)
        .map(|s| s.count)
        .sum()
}

fn owned_any_stack(snap: &CharSnapshot, item_def_id: &str) -> u32 {
    snap.inventory.stack_count(item_def_id, None)
}

fn select_top_master(
    leaderboards: &[(WireLifeSkillKind, Vec<LifeRankEntryView>)],
    target_track: WireLifeSkillKind,
    self_char_id: u64,
) -> Option<u64> {
    leaderboards
        .iter()
        .find(|(k, _)| *k == target_track)
        .and_then(|(_, rows)| {
            rows.iter()
                .find(|r| r.char_id != self_char_id)
                .map(|r| r.char_id)
        })
}

fn pick_cross_track_request(
    own_track: WireLifeSkillKind,
    snap: &CharSnapshot,
) -> Option<(WireLifeSkillKind, LifeCommissionPayload)> {
    match own_track {
        WireLifeSkillKind::Alchemy => Some((
            WireLifeSkillKind::EquipForge,
            LifeCommissionPayload::ForgeEquip {
                recipe_id: "forge_equip_standard".into(),
                appearance_id: "app_armor_qingyun_robe".into(),
            },
        )),
        WireLifeSkillKind::EquipForge
        | WireLifeSkillKind::ArtifactCraft
        | WireLifeSkillKind::BeastTaming => {
            if owned_any_stack(snap, "mat_spirit_herb_dew") >= 2 {
                Some((
                    WireLifeSkillKind::Alchemy,
                    LifeCommissionPayload::BrewMedicine {
                        recipe_id: "alchemy_heal_bing".into(),
                    },
                ))
            } else {
                Some((
                    WireLifeSkillKind::EquipForge,
                    LifeCommissionPayload::ForgeEquip {
                        recipe_id: "forge_equip_standard".into(),
                        appearance_id: "app_armor_qingyun_robe".into(),
                    },
                ))
            }
        }
    }
}

/// Pure zero-LLM decision planner for a single fleet agent's XianLife cycle.
#[allow(clippy::too_many_arguments)]
pub fn plan_agent_life_cycle(
    agent_index: usize,
    snap: &CharSnapshot,
    profile: &LifeProfileView,
    open_commissions: &[LifeCommissionView],
    leaderboards: &[(WireLifeSkillKind, Vec<LifeRankEntryView>)],
    track_counts: [usize; 4],
    scarcity_bps: [u32; 4],
    policy: &LifeFleetPolicy,
) -> AgentLifePlaybookPlan {
    let mut commands = Vec::new();
    let mut remaining_vigor = profile.current_vigor;
    let mut remaining_silver = snap.silver;

    // 1. Profession lock selection (25%/25%/25%/25% balanced)
    let (assigned_track, chose_profession) = match profile.profession {
        Some(existing) => (existing, false),
        None => {
            let chosen = assign_balanced_profession(agent_index, track_counts, scarcity_bps);
            commands.push(ClientMsg::Life(LifeCommand::ChooseProfession { kind: chosen }));
            (chosen, true)
        }
    };

    // 2. Accept highest-fee matching open commission if vigor permits
    let mut accepted_commission_id = None;
    let best_order = open_commissions
        .iter()
        .filter(|o| {
            o.status == WireCommissionStatus::Open
                && o.profession == assigned_track
                && o.client_char_id != snap.char_id
                && o.target_crafter_char_id.is_none_or(|cid| cid == snap.char_id)
                && o.fee_silver >= policy.min_commission_fee_silver
                && remaining_vigor >= o.vigor_cost
        })
        .max_by_key(|o| o.fee_silver);
    if let Some(order) = best_order {
        commands.push(ClientMsg::Life(LifeCommand::AcceptCommission {
            commission_id: order.commission_id,
        }));
        remaining_vigor = remaining_vigor.saturating_sub(order.vigor_cost);
        accepted_commission_id = Some(order.commission_id);
    }

    // 3. Crystallize surplus battle vigor into tradable 凝精灵符 when near cap
    let mut crystallized_talisman = false;
    if remaining_vigor >= policy.talisman_surplus_vigor && remaining_silver >= 2_000 {
        commands.push(ClientMsg::Life(LifeCommand::CraftVigorTalisman { count: 1 }));
        remaining_vigor = remaining_vigor.saturating_sub(100);
        remaining_silver = remaining_silver.saturating_sub(2_000);
        crystallized_talisman = true;
    }

    // 4. Own-track production when vigor >= threshold & resources available
    let mut crafted_own_track = false;
    if accepted_commission_id.is_none() && remaining_vigor >= policy.craft_vigor_threshold {
        let craft_cmd = match assigned_track {
            WireLifeSkillKind::EquipForge if remaining_silver >= 12_000 => Some((
                80u32,
                12_000u64,
                LifeCommand::ExecuteForgeEquip {
                    recipe_id: "forge_equip_standard".into(),
                    appearance_id: "app_armor_qingyun_robe".into(),
                },
            )),
            WireLifeSkillKind::Alchemy
                if remaining_silver >= 3_000 && owned_any_stack(snap, "mat_spirit_herb_dew") >= 2 =>
            {
                Some((
                    40u32,
                    3_000u64,
                    LifeCommand::ExecuteBrewMedicine {
                        recipe_id: "alchemy_heal_bing".into(),
                    },
                ))
            }
            WireLifeSkillKind::ArtifactCraft
                if remaining_silver >= 5_000 && owned_any_stack(snap, "mat_salvage_dust") >= 30 =>
            {
                Some((
                    45u32,
                    5_000u64,
                    LifeCommand::ExecuteRefineEssence {
                        recipe_id: "artifact_refine_essence_minor".into(),
                    },
                ))
            }
            WireLifeSkillKind::BeastTaming if remaining_silver >= 5_000 => {
                snap.pets.first().and_then(|pet| {
                    snap.pet_skill_books.first().map(|book| {
                        (
                            55u32,
                            5_000u64,
                            LifeCommand::ExecuteTameLearnBook {
                                pet_id: pet.pet_id,
                                low_skill_id: book.skill_id.clone(),
                                protected_skill_id: None,
                            },
                        )
                    })
                })
            }
            _ => None,
        };
        if let Some((v_cost, s_cost, cmd)) = craft_cmd {
            if remaining_vigor >= v_cost {
                commands.push(ClientMsg::Life(cmd));
                remaining_silver = remaining_silver.saturating_sub(s_cost);
                crafted_own_track = true;
            }
        }
    }

    // 5. List unbound Bing+ life-skill products on the Market
    let mut listed_market_stacks = 0usize;
    for (item_id, price) in [
        (ITEM_VIGOR_TALISMAN, policy.talisman_list_price_silver),
        (ITEM_HEAL_PILL_BING, policy.pill_list_price_silver),
        (ITEM_ESSENCE_MINOR, policy.essence_list_price_silver),
    ] {
        let qty = owned_unbound_stack(snap, item_id);
        if qty > 0 {
            commands.push(ClientMsg::MarketListStack {
                item_def_id: item_id.into(),
                count: qty.min(5),
                unit_price_silver: price,
            });
            listed_market_stacks += 1;
        }
    }

    // 6. Cross-track commission request to top-ranked master when holding surplus silver
    let mut posted_cross_track_commission = false;
    let total_need = policy.min_silver_reserve + policy.default_commission_fee_silver + 12_000;
    if remaining_silver >= total_need {
        if let Some((target_track, payload)) = pick_cross_track_request(assigned_track, snap) {
            if target_track != assigned_track {
                let target_master = select_top_master(leaderboards, target_track, snap.char_id);
                commands.push(ClientMsg::Life(LifeCommand::CreateCommission {
                    target_crafter_char_id: target_master,
                    fee_silver: policy.default_commission_fee_silver,
                    payload,
                }));
                posted_cross_track_commission = true;
            }
        }
    }

    AgentLifePlaybookPlan {
        char_id: snap.char_id,
        assigned_track,
        chose_profession,
        accepted_commission_id,
        crafted_own_track,
        crystallized_talisman,
        posted_cross_track_commission,
        listed_market_stacks,
        commands,
    }
}

/// Pure aggregate summary across all fleet agent life-skill plans.
pub fn summarize_fleet_life_plans(plans: &[AgentLifePlaybookPlan]) -> FleetLifePrepSummary {
    let mut out = FleetLifePrepSummary {
        agents_evaluated: plans.len(),
        ..FleetLifePrepSummary::default()
    };
    for p in plans {
        out.track_counts[track_to_index(p.assigned_track)] += 1;
        if p.chose_profession {
            out.total_professions_chosen += 1;
        }
        if p.crafted_own_track {
            out.total_own_crafts += 1;
        }
        if p.crystallized_talisman {
            out.total_talismans_crystallized += 1;
        }
        if p.posted_cross_track_commission {
            out.total_commissions_posted += 1;
        }
        if p.accepted_commission_id.is_some() {
            out.total_commissions_accepted += 1;
        }
        out.total_market_listings += p.listed_market_stacks;
    }
    out
}
