//! Unified Declarative Loot Dispatcher (`loot.rs`, <= 350 lines).
//!
//! Expands validated `loot_tables.toml` DAGs deterministically via `DeterministicRng`,
//! applies map filters & conqueror +15% territory silver bonuses, and atomically grants
//! rewards through `InventoryService::tx_grant_items` with structured `RewardGrantView` receipts.

use game_core::DeterministicRng;
use game_data::{GameData, Grade, ItemDomainRef, LootEntrySpec, StorageMode};
use serde::{Deserialize, Serialize};
use shared_proto::GameErrorCode;

use crate::db::{DbError, TursoTx};
use crate::inventory::{tx_grant_items, ItemGrant};

/// Structured reward receipt returned to gameplay managers, WS feedback, CLI, and analytics.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RewardGrantView {
    pub item_def_id: String,
    pub name: String,
    pub qty: u32,
    pub bound: bool,
    pub grade: Option<Grade>,
    pub item_uid: Option<u64>,
}

impl RewardGrantView {
    pub fn format_summary_line(&self) -> String {
        if self.item_def_id == "cur_silver" {
            return format!("银两 +{}", self.qty);
        }
        if self.item_def_id == "treasure_taixu_spirit_anchor_jade" {
            return format!("【甲品至宝】{} ×{}！", self.name, self.qty);
        }
        if let (Some(g), Some(_)) = (self.grade, self.item_uid) {
            return format!("{}「{}」×{}", g.zh_title(), self.name, self.qty);
        }
        format!("{} ×{}", self.name, self.qty)
    }
}

/// Execution context for expanding & dispatching a declarative loot table.
#[derive(Debug, Clone, Copy)]
pub struct LootContext<'a> {
    pub activity_id: &'a str,
    pub map_id: Option<&'a str>,
    pub is_map_owner: bool,
    pub silver_override: Option<u32>,
    pub extra_rolls: u8,
    pub seed: u64,
}

impl<'a> LootContext<'a> {
    pub fn new(activity_id: &'a str, seed: u64) -> Self {
        Self {
            activity_id,
            map_id: None,
            is_map_owner: false,
            silver_override: None,
            extra_rolls: 0,
            seed,
        }
    }

    pub fn with_map(mut self, map_id: &'a str, is_map_owner: bool) -> Self {
        self.map_id = Some(map_id);
        self.is_map_owner = is_map_owner;
        self
    }

    pub fn with_silver_override(mut self, silver: u32) -> Self {
        self.silver_override = Some(silver);
        self
    }

    pub fn with_extra_rolls(mut self, extra_rolls: u8) -> Self {
        self.extra_rolls = extra_rolls;
        self
    }
}

/// Result of dispatching a declarative loot table inside a Turso transaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LootDispatchOutcome {
    pub grants: Vec<RewardGrantView>,
    pub summary_lines: Vec<String>,
    pub s_grade_alert: Option<String>,
}

struct PendingDrop {
    grant: ItemGrant,
    alert: bool,
}

/// Atomically expand `table_id` and grant all resulting items via `InventoryService::tx_grant_items`.
pub fn tx_dispatch_loot_table(
    tx: &TursoTx<'_>,
    data: &GameData,
    char_id: u64,
    table_id: &str,
    ctx: LootContext<'_>,
) -> Result<LootDispatchOutcome, DbError> {
    let mut rng = DeterministicRng::new(
        ctx.seed ^ char_id.wrapping_mul(0xBF58_476D) ^ fnv1a_hash(table_id),
    );
    let mut pending = Vec::new();
    expand_table_recursive(data, table_id, &ctx, 0, &mut rng, &mut pending)?;
    dispatch_pending_in_tx(tx, data, char_id, ctx.activity_id, pending)
}

/// Atomically grant explicit canonical `ItemGrant` entries via `InventoryService::tx_grant_items`.
pub fn tx_grant_structured_rewards(
    tx: &TursoTx<'_>,
    data: &GameData,
    char_id: u64,
    activity_id: &str,
    grants: &[ItemGrant],
) -> Result<LootDispatchOutcome, DbError> {
    let pending = grants
        .iter()
        .cloned()
        .map(|grant| PendingDrop {
            alert: grant.grade_override == Some(Grade::Jia),
            grant,
        })
        .collect();
    dispatch_pending_in_tx(tx, data, char_id, activity_id, pending)
}

fn dispatch_pending_in_tx(
    tx: &TursoTx<'_>,
    data: &GameData,
    char_id: u64,
    activity_id: &str,
    pending: Vec<PendingDrop>,
) -> Result<LootDispatchOutcome, DbError> {
    if pending.is_empty() {
        return Ok(LootDispatchOutcome {
            grants: Vec::new(),
            summary_lines: Vec::new(),
            s_grade_alert: None,
        });
    }
    let source_tag = format!("activity:{activity_id}");
    let raw_grants: Vec<ItemGrant> = pending.iter().map(|p| p.grant.clone()).collect();
    let granted = tx_grant_items(tx, data, char_id, &raw_grants, &source_tag)?;
    let act_title = data.activity(activity_id).map(|a| a.name.as_str()).unwrap_or(activity_id);

    let (mut views, mut summary_lines) = (Vec::with_capacity(granted.len()), Vec::with_capacity(granted.len()));
    let mut s_grade_alert = None;
    let mut p_idx = 0usize;
    let mut remain = pending.first().map(|p| entry_span(data, &p.grant)).unwrap_or(0);

    for entry in granted {
        while p_idx < pending.len() && remain == 0 {
            p_idx += 1;
            if let Some(p) = pending.get(p_idx) {
                remain = entry_span(data, &p.grant);
            }
        }
        let orig = pending.get(p_idx);
        remain = remain.saturating_sub(1);
        let def = data.items.get(&entry.item_def_id);
        let name = def.map(|d| d.name.clone()).unwrap_or_else(|| entry.item_def_id.clone());
        let grade = orig.and_then(|p| p.grant.grade_override).or_else(|| def.and_then(|d| d.fixed_grade));
        if (orig.is_some_and(|p| p.alert) || grade == Some(Grade::Jia)) && s_grade_alert.is_none() {
            s_grade_alert = Some(format!("{act_title}爆出甲品「{name}」！"));
        }
        let view = RewardGrantView {
            item_def_id: entry.item_def_id,
            name,
            qty: entry.qty,
            bound: entry.bound,
            grade,
            item_uid: entry.item_uid,
        };
        summary_lines.push(view.format_summary_line());
        views.push(view);
    }
    Ok(LootDispatchOutcome { grants: views, summary_lines, s_grade_alert })
}

fn entry_span(data: &GameData, g: &ItemGrant) -> u32 {
    if data.items.resolve(&g.item_def_id).map(|d| d.storage_mode) == Some(StorageMode::UniqueInstance) {
        g.qty.max(1)
    } else {
        1
    }
}

fn expand_table_recursive(
    data: &GameData,
    table_id: &str,
    ctx: &LootContext<'_>,
    depth: u8,
    rng: &mut DeterministicRng,
    out: &mut Vec<PendingDrop>,
) -> Result<(), DbError> {
    if depth > 8 {
        return Err(DbError::rejected(GameErrorCode::BadRequest, format!("掉落表 '{table_id}' 嵌套深度超限")));
    }
    let tbl = data.loot_tables.get(table_id).ok_or_else(|| {
        DbError::rejected(GameErrorCode::BadRequest, format!("未注册的掉落表 '{table_id}'"))
    })?;

    for entry in &tbl.guaranteed {
        if entry_matches_map(entry, ctx.map_id) && roll_chance(entry.chance_bps, rng) {
            emit_entry(data, entry, ctx, depth, rng, out)?;
        }
    }
    if let Some(mid) = ctx.map_id {
        for mb in tbl.map_bonuses.iter().filter(|m| m.map_id == mid) {
            for entry in &mb.extra_entries {
                if roll_chance(entry.chance_bps, rng) {
                    emit_entry(data, entry, ctx, depth, rng, out)?;
                }
            }
        }
    }

    let draws = if depth == 0 { tbl.rolls.saturating_add(ctx.extra_rolls) } else { tbl.rolls };
    if draws == 0 || tbl.weighted.is_empty() {
        return Ok(());
    }
    let mut eligible: Vec<&LootEntrySpec> = tbl
        .weighted
        .iter()
        .filter(|e| entry_matches_map(e, ctx.map_id))
        .collect();
    if eligible.is_empty() {
        eligible = tbl.weighted.iter().collect();
    }
    for _ in 0..draws {
        if eligible.is_empty() {
            break;
        }
        let total_w: u64 = eligible.iter().map(|e| u64::from(e.weight.max(1))).sum();
        let mut cursor = rng.next_u64() % total_w;
        let mut pick_idx = 0usize;
        for (i, e) in eligible.iter().enumerate() {
            let w = u64::from(e.weight.max(1));
            if cursor < w {
                pick_idx = i;
                break;
            }
            cursor -= w;
        }
        let picked = eligible[pick_idx];
        if !tbl.allow_duplicate_picks {
            eligible.remove(pick_idx);
        }
        if roll_chance(picked.chance_bps, rng) {
            emit_entry(data, picked, ctx, depth, rng, out)?;
        }
    }
    Ok(())
}

fn emit_entry(
    data: &GameData,
    entry: &LootEntrySpec,
    ctx: &LootContext<'_>,
    depth: u8,
    rng: &mut DeterministicRng,
    out: &mut Vec<PendingDrop>,
) -> Result<(), DbError> {
    if let Some(sub_id) = entry.sub_table_id.as_deref() {
        return expand_table_recursive(data, sub_id, ctx, depth + 1, rng, out);
    }
    let Some(item_id) = entry.item_def_id.as_deref() else {
        return Ok(());
    };
    let mut qty = if entry.max_qty <= entry.min_qty {
        entry.min_qty
    } else {
        entry.min_qty + (rng.next_u64() % (u64::from(entry.max_qty - entry.min_qty) + 1)) as u32
    };
    if item_id == "cur_silver" {
        if let Some(ov) = ctx.silver_override {
            qty = ov;
        }
        if ctx.is_map_owner {
            qty = ((u64::from(qty) * (100 + u64::from(data.economy.guild_owner_daily_bonus_pct))) / 100) as u32;
        }
        if qty == 0 {
            return Ok(());
        }
    }
    let grade_override = entry.grade.map(|g| clamp_artifact_grade(data, item_id, g));
    let mut grant = ItemGrant::new(item_id, qty);
    grant.grade_override = grade_override;
    grant.bound_override = entry.bound_override;
    grant.initial_charges = entry.initial_charges;
    out.push(PendingDrop {
        grant,
        alert: entry.s_grade_alert || grade_override == Some(Grade::Jia),
    });
    Ok(())
}

fn clamp_artifact_grade(data: &GameData, item_id: &str, g: Grade) -> Grade {
    if let Some(def) = data.items.get(item_id) {
        if let ItemDomainRef::Artifact { artifact_id } = &def.domain_ref {
            if let Some(spec) = data.artifact(artifact_id) {
                return g.max(spec.min_grade).min(spec.max_grade);
            }
        }
    }
    g
}

fn entry_matches_map(entry: &LootEntrySpec, map_id: Option<&str>) -> bool {
    entry.map_filter.is_empty() || map_id.is_some_and(|mid| entry.map_filter.iter().any(|m| m == mid))
}

fn roll_chance(chance_bps: u16, rng: &mut DeterministicRng) -> bool {
    chance_bps >= 10_000 || (rng.next_u64() % 10_000) < u64::from(chance_bps)
}

fn fnv1a_hash(s: &str) -> u64 {
    s.as_bytes().iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}
