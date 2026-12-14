//! Unified XianItem automation steps executed inside `xianmeng-cli auto prepare-war`:
//! - Auto-open random loot containers (`box_*`)
//! - Batch-salvage bound Wu/Ding items into `mat_salvage_dust`
//! - Stash crafting materials to Warehouse & Sort Bag
//! - Auto-list surplus unbound Bing+ stacks via `MarketListStack`
//! - Audit reserve stock of `elixir_burn_renewal` & `elixir_pet_upgrade`

use std::time::Duration;

use game_data::{ContainerMode, GameData, ItemCategory};
use serde::{Deserialize, Serialize};
use shared_proto::{ClientMsg, InventoryAction, InventoryMoveTarget, ItemContainer, ServerMsg};

use crate::runner::{collect_bound_salvage_targets, AuthedConn};

const ITEM_STEP_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SurplusMarketStep {
    pub item_def_id: String,
    #[serde(default)]
    pub keep_min: u32,
    pub unit_price_silver: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WarPrepItemHooks {
    #[serde(default)]
    pub open_random_containers: bool,
    #[serde(default)]
    pub salvage_bound_wu_ding: bool,
    #[serde(default)]
    pub stash_materials: bool,
    #[serde(default)]
    pub sort_bag: bool,
    #[serde(default)]
    pub list_surplus_stacks: Vec<SurplusMarketStep>,
    #[serde(default)]
    pub ensure_min_burn_renewal: Option<u32>,
    #[serde(default)]
    pub ensure_min_pet_upgrade: Option<u32>,
}

async fn send_and_wait_ack(
    conn: &mut AuthedConn,
    label: String,
    msg: ClientMsg,
    succeeded: &mut Vec<String>,
    skipped: &mut Vec<String>,
) -> Result<(), String> {
    conn.ws.send_msg(&msg).await?;
    let mut got_ack = false;
    for _ in 0..4 {
        match conn.ws.recv_msg_timeout(ITEM_STEP_TIMEOUT).await? {
            Some(ServerMsg::CharSnapshot(snap)) => {
                conn.char_snap = Some(*snap);
                if got_ack {
                    break;
                }
                got_ack = true;
            }
            Some(ServerMsg::InventoryFeedback { summary, inventory }) => {
                if let Some(ref mut s) = conn.char_snap {
                    s.inventory = inventory;
                }
                succeeded.push(format!("{label}:{summary}"));
                got_ack = true;
            }
            Some(ServerMsg::MarketTradeOk { listing_id, .. }) => {
                succeeded.push(format!("{label}:listing#{listing_id}"));
                got_ack = true;
            }
            Some(ServerMsg::Error { code, message }) => {
                skipped.push(format!("{label}:[{code:?}] {message}"));
                return Ok(());
            }
            Some(_) => continue,
            None => break,
        }
    }
    if !got_ack {
        skipped.push(format!("{label}:timeout"));
    }
    Ok(())
}

/// Execute unified XianItem preparation steps deterministically inside `auto prepare-war`.
pub(crate) async fn run_war_prep_item_hooks(
    conn: &mut AuthedConn,
    data: &GameData,
    hooks: &WarPrepItemHooks,
    succeeded: &mut Vec<String>,
    skipped: &mut Vec<String>,
) -> Result<(), String> {
    // 1. Auto-open all RandomPool containers currently in Bag
    if hooks.open_random_containers {
        let boxes: Vec<(String, u32)> = conn
            .char_snap
            .as_ref()
            .map(|s| {
                s.inventory
                    .stacks
                    .iter()
                    .filter(|st| st.container == ItemContainer::Bag && st.count > 0)
                    .filter_map(|st| {
                        let def = data.items.resolve(&st.item_def_id)?;
                        let game_data::ItemDomainRef::Container { container_id } = &def.domain_ref else {
                            return None;
                        };
                        let spec = data.containers.get(container_id)?;
                        matches!(spec.mode, ContainerMode::RandomPool { .. } | ContainerMode::FixedBundle { .. })
                            .then(|| (st.item_def_id.clone(), st.count.min(50)))
                    })
                    .collect()
            })
            .unwrap_or_default();
        for (def_id, qty) in boxes {
            send_and_wait_ack(
                conn,
                format!("open_box({def_id}x{qty})"),
                ClientMsg::Inventory(InventoryAction::OpenContainerItem {
                    item_def_id: def_id,
                    qty,
                    choice_item_def_id: None,
                }),
                succeeded,
                skipped,
            )
            .await?;
        }
    }

    // 2. Batch salvage bound Wu/Ding gear & salvageable stacks
    if hooks.salvage_bound_wu_ding {
        if let Some(snap) = conn.char_snap.as_ref() {
            let targets = collect_bound_salvage_targets(snap, data);
            if !targets.is_empty() {
                send_and_wait_ack(
                    conn,
                    format!("salvage_bound({})", targets.len()),
                    ClientMsg::Inventory(InventoryAction::BatchSalvage { targets }),
                    succeeded,
                    skipped,
                )
                .await?;
            }
        }
    }

    // 3. Auto-list surplus unbound Bing+ stacks on Free Market
    for step in &hooks.list_surplus_stacks {
        let unbound_have: u32 = conn
            .char_snap
            .as_ref()
            .map(|s| {
                s.inventory
                    .stacks
                    .iter()
                    .filter(|st| {
                        st.container == ItemContainer::Bag
                            && !st.bound
                            && st.item_def_id == step.item_def_id
                    })
                    .map(|st| st.count)
                    .sum()
            })
            .unwrap_or(0);
        let surplus = unbound_have.saturating_sub(step.keep_min);
        if surplus > 0 && step.unit_price_silver > 0 {
            send_and_wait_ack(
                conn,
                format!("list_surplus({}x{})", step.item_def_id, surplus),
                ClientMsg::MarketListStack {
                    item_def_id: step.item_def_id.clone(),
                    count: surplus,
                    unit_price_silver: step.unit_price_silver,
                },
                succeeded,
                skipped,
            )
            .await?;
        }
    }

    // 4. Stash crafting materials into Warehouse
    if hooks.stash_materials {
        let mats: Vec<(String, bool, u32)> = conn
            .char_snap
            .as_ref()
            .map(|s| {
                s.inventory
                    .stacks
                    .iter()
                    .filter(|st| st.container == ItemContainer::Bag && st.count > 0)
                    .filter(|st| {
                        data.items
                            .resolve(&st.item_def_id)
                            .is_some_and(|d| d.category == ItemCategory::Material && d.id.as_str() != "mat_salvage_dust")
                    })
                    .map(|st| (st.item_def_id.clone(), st.bound, st.count))
                    .collect()
            })
            .unwrap_or_default();
        for (def_id, bound, qty) in mats {
            send_and_wait_ack(
                conn,
                format!("stash_mat({def_id}x{qty})"),
                ClientMsg::Inventory(InventoryAction::MoveContainer {
                    target: InventoryMoveTarget::Stack { item_def_id: def_id, bound: Some(bound), qty },
                    from: ItemContainer::Bag,
                    to: ItemContainer::Warehouse,
                }),
                succeeded,
                skipped,
            )
            .await?;
        }
    }

    // 5. Sort bag
    if hooks.sort_bag {
        send_and_wait_ack(
            conn,
            "sort_bag".into(),
            ClientMsg::Inventory(InventoryAction::SortContainer { container: ItemContainer::Bag }),
            succeeded,
            skipped,
        )
        .await?;
    }

    // 6. Audit reserve elixirs (`elixir_burn_renewal` & `elixir_pet_upgrade`)
    if let Some(min_burn) = hooks.ensure_min_burn_renewal {
        let have = conn.char_snap.as_ref().map(|s| s.inventory.stack_count("elixir_burn_renewal", None)).unwrap_or(0);
        if have >= min_burn {
            succeeded.push(format!("reserve_ok(elixir_burn_renewal:{have}>={min_burn})"));
        } else {
            skipped.push(format!("reserve_low(elixir_burn_renewal:{have}<{min_burn})"));
        }
    }
    if let Some(min_up) = hooks.ensure_min_pet_upgrade {
        let have = conn.char_snap.as_ref().map(|s| s.inventory.stack_count("elixir_pet_upgrade", None)).unwrap_or(0);
        if have >= min_up {
            succeeded.push(format!("reserve_ok(elixir_pet_upgrade:{have}>={min_up})"));
        } else {
            skipped.push(format!("reserve_low(elixir_pet_upgrade:{have}<{min_up})"));
        }
    }

    Ok(())
}
