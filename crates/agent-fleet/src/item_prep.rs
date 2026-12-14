//! Pure-functional Pre-World-Guild-War Unified `ItemDefId` Preparation & Market Trading Planner
//! for `agent-fleet`.
//!
//! Identifies scarce forging materials (`ItemCategory::Material`), `elixir_burn_renewal`
//! (九转续燃灵药), and `elixir_pet_upgrade` (化灵丹) via `ItemCatalog`, auto-opens random containers,
//! purchases affordable scarce stacks, and lists surplus unbound tradable stacks via `MarketListStack`.

use game_data::{ContainerMode, GameData, Grade, ItemCategory, ItemDomainRef, ItemSubCategory, TradePolicy};
use serde::{Deserialize, Serialize};
use shared_proto::{
    CharSnapshot, ClientMsg, InventoryAction, ItemContainer, MarketItemPayload, MarketListingView,
};

pub const ITEM_BURN_RENEWAL_ELIXIR: &str = "elixir_burn_renewal";
pub const ITEM_PET_UPGRADE_PILL: &str = "elixir_pet_upgrade";
pub const ITEM_PRIME_ESSENCE: &str = "mat_taixu_prime_essence";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemPrepPolicy {
    pub target_burn_renewal: u32,
    pub target_pet_upgrade: u32,
    pub target_regional_forge_mat: u32,
    pub target_prime_essence: u32,
    pub max_unit_price_elixir: u64,
    pub max_unit_price_material: u64,
    pub surplus_material_sell_price: u64,
    pub surplus_elixir_sell_price: u64,
    pub min_silver_reserve: u64,
}

impl Default for ItemPrepPolicy {
    fn default() -> Self {
        Self {
            target_burn_renewal: 2,
            target_pet_upgrade: 2,
            target_regional_forge_mat: 8,
            target_prime_essence: 2,
            max_unit_price_elixir: 35_000,
            max_unit_price_material: 6_000,
            surplus_material_sell_price: 2_800,
            surplus_elixir_sell_price: 24_000,
            min_silver_reserve: 20_000,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemWarPrepPlan {
    pub char_id: u64,
    pub containers_to_open: usize,
    pub scarce_item_def_ids: Vec<String>,
    pub market_buys_planned: usize,
    pub market_queries_planned: usize,
    pub surplus_listings_planned: usize,
    pub commands: Vec<ClientMsg>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FleetItemPrepSummary {
    pub agents_evaluated: usize,
    pub total_containers_opened: usize,
    pub total_market_buys: usize,
    pub total_market_queries: usize,
    pub total_surplus_listings: usize,
    pub agents_with_scarce_elixirs: usize,
}

fn owned_total(snap: &CharSnapshot, item_def_id: &str) -> u32 {
    snap.inventory.stack_count(item_def_id, None)
}

fn is_stack_tradable(data: &GameData, item_def_id: &str, bound: bool) -> bool {
    if bound {
        return false;
    }
    let Some(def) = data.items.resolve(item_def_id) else {
        return false;
    };
    match def.trade_policy {
        TradePolicy::AlwaysBound => false,
        TradePolicy::AlwaysTradable => true,
        TradePolicy::ByGradeBingPlus => def.fixed_grade.unwrap_or(Grade::Ding).is_tradable(),
        TradePolicy::ByGemLevelMin { min_level } => match def.domain_ref {
            ItemDomainRef::Gem { level, .. } => level >= min_level,
            _ => false,
        },
    }
}

fn unit_price_of_listing(l: &MarketListingView) -> (u32, u64) {
    match &l.item {
        MarketItemPayload::Stack { count, .. } if *count > 0 => (*count, l.price_silver / u64::from(*count)),
        _ => (1, l.price_silver),
    }
}

/// Pure planner: evaluate one agent's `CharSnapshot` + live market listings using canonical `ItemDefId`s
/// and emit ordered pre-war item preparation & trading commands.
pub fn plan_pre_war_item_prep(
    data: &GameData,
    snap: &CharSnapshot,
    market_listings: &[MarketListingView],
    policy: &ItemPrepPolicy,
) -> ItemWarPrepPlan {
    let mut commands = Vec::new();
    let mut containers_to_open = 0usize;
    let mut scarce_item_def_ids = Vec::new();
    let mut market_buys_planned = 0usize;
    let mut market_queries_planned = 0usize;
    let mut surplus_listings_planned = 0usize;
    let mut silver_budget = snap.silver.saturating_sub(policy.min_silver_reserve);

    // 1. Open all random-pool containers in bag so their materials/gems/elixirs enter war stock
    for st in &snap.inventory.stacks {
        if st.container != ItemContainer::Bag || st.count == 0 {
            continue;
        }
        let Some(def) = data.items.resolve(&st.item_def_id) else { continue };
        if let ItemDomainRef::Container { container_id } = &def.domain_ref {
            if data.containers.get(container_id).is_some_and(|c| matches!(c.mode, ContainerMode::RandomPool { .. } | ContainerMode::FixedBundle { .. })) {
                commands.push(ClientMsg::Inventory(InventoryAction::OpenContainerItem {
                    item_def_id: def.id.as_str().to_string(),
                    qty: st.count,
                    choice_item_def_id: None,
                }));
                containers_to_open += st.count as usize;
            }
        }
    }

    // 2. Check scarce high-priority war items by canonical ItemDefId (elixirs + apex/regional forge materials)
    let mut demand_targets: Vec<(&str, u32, u64, ItemCategory, ItemSubCategory)> = vec![
        (ITEM_BURN_RENEWAL_ELIXIR, policy.target_burn_renewal, policy.max_unit_price_elixir, ItemCategory::Treasure, ItemSubCategory::BurnRenewal),
        (ITEM_PET_UPGRADE_PILL, policy.target_pet_upgrade, policy.max_unit_price_elixir, ItemCategory::Treasure, ItemSubCategory::PetElixir),
        (ITEM_PRIME_ESSENCE, policy.target_prime_essence, policy.max_unit_price_material * 3, ItemCategory::Material, ItemSubCategory::ApexEssence),
    ];
    if let Some(primary_mat) = data
        .items
        .by_sub_category(ItemSubCategory::RegionalForge)
        .into_iter()
        .min_by_key(|d| owned_total(snap, d.id.as_str()))
    {
        demand_targets.push((
            primary_mat.id.as_str(),
            policy.target_regional_forge_mat,
            policy.max_unit_price_material,
            ItemCategory::Material,
            ItemSubCategory::RegionalForge,
        ));
    }

    for (def_id, target_qty, max_unit_price, cat, sub) in demand_targets {
        let have = owned_total(snap, def_id);
        if have >= target_qty {
            continue;
        }
        let mut need = target_qty - have;
        scarce_item_def_ids.push(def_id.to_string());

        let mut matching: Vec<&MarketListingView> = market_listings
            .iter()
            .filter(|l| l.item_def_id == def_id && l.seller_char_id != snap.char_id)
            .collect();
        matching.sort_by_key(|l| unit_price_of_listing(l).1);

        let mut bought_any = false;
        for l in matching {
            if need == 0 {
                break;
            }
            let (avail, unit_p) = unit_price_of_listing(l);
            if unit_p == 0 || unit_p > max_unit_price || silver_budget < unit_p {
                continue;
            }
            let max_afford = (silver_budget / unit_p).min(u64::from(u32::MAX)) as u32;
            let buy_qty = need.min(avail).min(max_afford);
            if buy_qty == 0 {
                continue;
            }
            commands.push(ClientMsg::MarketBuyQty {
                listing_id: l.listing_id,
                qty: Some(buy_qty),
            });
            silver_budget = silver_budget.saturating_sub(unit_p * u64::from(buy_qty));
            need -= buy_qty;
            market_buys_planned += 1;
            bought_any = true;
        }
        if !bought_any && silver_budget >= max_unit_price {
            commands.push(ClientMsg::MarketQueryFiltered {
                category: Some(cat),
                sub_category: Some(sub),
                item_def_id: Some(def_id.to_string()),
                grade_filter: None,
                min_price: None,
                max_price: Some(max_unit_price * u64::from(need.max(1))),
                keyword: None,
            });
            market_queries_planned += 1;
        }
    }

    // 3. List surplus unbound tradable stacks above war reserve to supply alliance economy
    for st in &snap.inventory.stacks {
        if st.container != ItemContainer::Bag || !is_stack_tradable(data, &st.item_def_id, st.bound) {
            continue;
        }
        let Some(def) = data.items.resolve(&st.item_def_id) else { continue };
        let (keep, unit_price) = match def.id.as_str() {
            ITEM_BURN_RENEWAL_ELIXIR => (policy.target_burn_renewal + 1, policy.surplus_elixir_sell_price),
            ITEM_PET_UPGRADE_PILL => (policy.target_pet_upgrade + 1, policy.surplus_elixir_sell_price),
            _ if def.category == ItemCategory::Material => (policy.target_regional_forge_mat + 4, policy.surplus_material_sell_price),
            _ => continue,
        };
        if st.count > keep {
            commands.push(ClientMsg::MarketListStack {
                item_def_id: def.id.as_str().to_string(),
                count: st.count - keep,
                unit_price_silver: unit_price,
            });
            surplus_listings_planned += 1;
        }
    }

    ItemWarPrepPlan {
        char_id: snap.char_id,
        containers_to_open,
        scarce_item_def_ids,
        market_buys_planned,
        market_queries_planned,
        surplus_listings_planned,
        commands,
    }
}

/// Aggregate unified item preparation telemetry across a squad or full 1,000-agent fleet.
pub fn summarize_fleet_item_prep(plans: &[ItemWarPrepPlan]) -> FleetItemPrepSummary {
    let mut out = FleetItemPrepSummary {
        agents_evaluated: plans.len(),
        ..FleetItemPrepSummary::default()
    };
    for p in plans {
        out.total_containers_opened += p.containers_to_open;
        out.total_market_buys += p.market_buys_planned;
        out.total_market_queries += p.market_queries_planned;
        out.total_surplus_listings += p.surplus_listings_planned;
        if p.scarce_item_def_ids
            .iter()
            .any(|id| id == ITEM_BURN_RENEWAL_ELIXIR || id == ITEM_PET_UPGRADE_PILL)
        {
            out.agents_with_scarce_elixirs += 1;
        }
    }
    out
}
