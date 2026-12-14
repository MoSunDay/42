//! Unified Declarative Loot Dispatcher (`loot.rs`).
//!
//! Expands validated `loot_tables.toml` DAGs deterministically via `DeterministicRng`,
//! applies map filters, conqueror +15% territory silver bonuses, and optional `crates/xiantier`
//! four-channel star difficulty reward scaling (`1★ 戊-` .. `7★ 甲+`), and atomically grants
//! rewards through `InventoryService::tx_grant_items` with structured `RewardGrantView` receipts.

use game_core::DeterministicRng;
use game_data::{
    ChallengeStar, DialogueChallengeKind, GameData, Grade, ItemDomainRef, LootEntrySpec,
    StorageMode,
};
use serde::{Deserialize, Serialize};
use shared_proto::GameErrorCode;
use xiantier::{
    compute_reward_scale, format_reward_scale_banner, resolve_extra_rolls, scale_chance_bps,
    scale_quantity_deterministic, scale_silver, shift_grade_weight, RewardScaleSpec,
    MAX_RARE_TREASURE_MULT_BPS_CAP,
};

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
    pub challenge_star: Option<ChallengeStar>,
    pub reward_scale: Option<RewardScaleSpec>,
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
            challenge_star: None,
            reward_scale: None,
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

    /// Attach a validated `crates/xiantier` four-channel star difficulty scaling vector.
    pub fn with_challenge_star(
        mut self,
        data: &GameData,
        kind: DialogueChallengeKind,
        star: ChallengeStar,
    ) -> Self {
        self.challenge_star = Some(star);
        self.reward_scale = compute_reward_scale(data, kind, star).ok().map(clamp_rare_cap);
        self
    }

    /// Attach a precomputed `RewardScaleSpec` (clamping rare multiplier `<= 2.20x` defensively).
    pub fn with_reward_scale(mut self, scale: RewardScaleSpec) -> Self {
        let clamped = clamp_rare_cap(scale);
        self.challenge_star = Some(clamped.star);
        self.reward_scale = Some(clamped);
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
    let mut bonus_rolls_budget = ctx
        .reward_scale
        .as_ref()
        .map_or(0, |sc| resolve_extra_rolls(sc, ctx.seed ^ 0x57A2_4011));
    let mut pending = Vec::new();
    expand_table_recursive(
        data,
        table_id,
        &ctx,
        0,
        &mut bonus_rolls_budget,
        &mut rng,
        &mut pending,
    )?;
    let mut outcome = dispatch_pending_in_tx(tx, data, char_id, ctx.activity_id, pending)?;
    if let Some(sc) = ctx.reward_scale.as_ref() {
        if !outcome.grants.is_empty() {
            outcome
                .summary_lines
                .insert(0, format_reward_scale_banner(sc));
        }
    }
    Ok(outcome)
}

/// Pure side-effect-free helper computing effective entry drop probability in bps under `scale`.
///
/// Rare S/Jia treasures (`s_grade_alert` or `SpiritAnchorJade`) strictly apply `rare_treasure_mult_bps`
/// clamped at `<= 2.20x` (`22_000 bps`); non-rare entries retain base chance so stackable output
/// scales cleanly via Channel 2 (`material_qty_mult_bps`) without double multiplication.
pub fn effective_entry_chance_bps(
    data: &GameData,
    entry: &LootEntrySpec,
    scale: Option<&RewardScaleSpec>,
) -> u16 {
    if entry.chance_bps >= 10_000 {
        return entry.chance_bps;
    }
    let Some(sc) = scale else {
        return entry.chance_bps;
    };
    if is_rare_treasure_entry(data, entry) {
        let rare_mult = sc.rare_treasure_mult_bps.min(MAX_RARE_TREASURE_MULT_BPS_CAP);
        scale_chance_bps(u32::from(entry.chance_bps), rare_mult, 10_000) as u16
    } else {
        entry.chance_bps
    }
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
    let act_title = data
        .activity(activity_id)
        .map(|a| a.name.as_str())
        .unwrap_or(activity_id);

    let (mut views, mut summary_lines) = (
        Vec::with_capacity(granted.len()),
        Vec::with_capacity(granted.len()),
    );
    let mut s_grade_alert = None;
    let mut p_idx = 0usize;
    let mut remain = pending
        .first()
        .map(|p| entry_span(data, &p.grant))
        .unwrap_or(0);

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
        let name = def
            .map(|d| d.name.clone())
            .unwrap_or_else(|| entry.item_def_id.clone());
        let grade = orig
            .and_then(|p| p.grant.grade_override)
            .or_else(|| def.and_then(|d| d.fixed_grade));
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
    Ok(LootDispatchOutcome {
        grants: views,
        summary_lines,
        s_grade_alert,
    })
}

fn entry_span(data: &GameData, grant: &ItemGrant) -> usize {
    match data.items.get(&grant.item_def_id) {
        Some(def) if def.storage_mode == StorageMode::UniqueInstance => grant.qty.max(1) as usize,
        _ => 1,
    }
}

fn expand_table_recursive(
    data: &GameData,
    table_id: &str,
    ctx: &LootContext<'_>,
    depth: u8,
    bonus_rolls_budget: &mut u8,
    rng: &mut DeterministicRng,
    out: &mut Vec<PendingDrop>,
) -> Result<(), DbError> {
    if depth > 8 {
        return Err(DbError::rejected(
            GameErrorCode::BadRequest,
            "掉落表嵌套过深",
        ));
    }
    let tbl = data.loot_tables.get(table_id).ok_or_else(|| {
        DbError::rejected(
            GameErrorCode::BadRequest,
            format!("未注册的掉落表 '{table_id}'"),
        )
    })?;

    let scale_ref = ctx.reward_scale.as_ref();
    for entry in &tbl.guaranteed {
        let chance = effective_entry_chance_bps(data, entry, scale_ref);
        if entry_matches_map(entry, ctx.map_id) && roll_chance(chance, rng) {
            emit_entry(data, entry, ctx, depth, bonus_rolls_budget, rng, out)?;
        }
    }
    if let Some(mid) = ctx.map_id {
        for mb in tbl.map_bonuses.iter().filter(|m| m.map_id == mid) {
            for entry in &mb.extra_entries {
                let chance = effective_entry_chance_bps(data, entry, scale_ref);
                if roll_chance(chance, rng) {
                    emit_entry(data, entry, ctx, depth, bonus_rolls_budget, rng, out)?;
                }
            }
        }
    }

    let mut draws = if depth == 0 {
        tbl.rolls.saturating_add(ctx.extra_rolls)
    } else {
        tbl.rolls
    };
    if draws == 0 || tbl.weighted.is_empty() {
        return Ok(());
    }
    // Channel 3 extra rolls apply once to an eligible non-rare weighted pool (protecting <= 2.20x rare cap).
    let table_has_rare = tbl
        .weighted
        .iter()
        .any(|e| is_rare_treasure_entry(data, e));
    if *bonus_rolls_budget > 0 && !table_has_rare {
        draws = draws.saturating_add(*bonus_rolls_budget);
        *bonus_rolls_budget = 0;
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
        let total_w: u64 = eligible
            .iter()
            .map(|e| effective_entry_weight(data, e, scale_ref))
            .sum();
        let mut cursor = rng.next_u64() % total_w;
        let mut pick_idx = 0usize;
        for (i, e) in eligible.iter().enumerate() {
            let w = effective_entry_weight(data, e, scale_ref);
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
        let chance = effective_entry_chance_bps(data, picked, scale_ref);
        if roll_chance(chance, rng) {
            emit_entry(data, picked, ctx, depth, bonus_rolls_budget, rng, out)?;
        }
    }
    Ok(())
}

fn emit_entry(
    data: &GameData,
    entry: &LootEntrySpec,
    ctx: &LootContext<'_>,
    depth: u8,
    bonus_rolls_budget: &mut u8,
    rng: &mut DeterministicRng,
    out: &mut Vec<PendingDrop>,
) -> Result<(), DbError> {
    if let Some(sub_id) = entry.sub_table_id.as_deref() {
        return expand_table_recursive(
            data,
            sub_id,
            ctx,
            depth + 1,
            bonus_rolls_budget,
            rng,
            out,
        );
    }
    let Some(item_id) = entry.item_def_id.as_deref() else {
        return Ok(());
    };
    let item_def = data.items.get(item_id);
    if item_def.is_some_and(|d| matches!(d.domain_ref, ItemDomainRef::Equipment { .. })) {
        return Err(DbError::rejected(
            GameErrorCode::BadRequest,
            format!("掉落表严禁直接产出成品装备 '{item_id}'"),
        ));
    }

    let mut qty = if entry.max_qty <= entry.min_qty {
        entry.min_qty
    } else {
        entry.min_qty
            + (rng.next_u64() % (u64::from(entry.max_qty - entry.min_qty) + 1)) as u32
    };
    if item_id == "cur_silver" {
        if let Some(ov) = ctx.silver_override {
            qty = ov;
        }
        if let Some(sc) = ctx.reward_scale.as_ref() {
            qty = scale_silver(qty, sc);
        }
        if ctx.is_map_owner {
            qty = ((u64::from(qty)
                * (100 + u64::from(data.economy.guild_owner_daily_bonus_pct)))
                / 100) as u32;
        }
        if qty == 0 {
            return Ok(());
        }
    } else if let Some(sc) = ctx.reward_scale.as_ref() {
        let is_rare = is_rare_treasure_entry(data, entry) || entry.grade == Some(Grade::Jia);
        let is_stackable = item_def.is_some_and(|d| d.storage_mode == StorageMode::Stackable);
        if is_stackable && !is_rare {
            let qty_seed = rng.next_u64() ^ fnv1a_hash(item_id);
            qty = scale_quantity_deterministic(qty, sc.material_qty_mult_bps, qty_seed);
            if qty == 0 {
                return Ok(());
            }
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

fn clamp_rare_cap(mut scale: RewardScaleSpec) -> RewardScaleSpec {
    scale.rare_treasure_mult_bps = scale
        .rare_treasure_mult_bps
        .min(MAX_RARE_TREASURE_MULT_BPS_CAP);
    scale
}

fn is_rare_treasure_entry(data: &GameData, entry: &LootEntrySpec) -> bool {
    if entry.s_grade_alert {
        return true;
    }
    let Some(item_id) = entry.item_def_id.as_deref() else {
        return false;
    };
    if item_id == "treasure_taixu_spirit_anchor_jade" {
        return true;
    }
    data.items
        .get(item_id)
        .is_some_and(|d| matches!(d.domain_ref, ItemDomainRef::SpiritAnchorJade))
}

fn effective_entry_weight(
    data: &GameData,
    entry: &LootEntrySpec,
    scale: Option<&RewardScaleSpec>,
) -> u64 {
    let base = entry.weight.max(1);
    let Some(sc) = scale else {
        return u64::from(base);
    };
    if sc.high_grade_weight_shift_bps == 0 {
        return u64::from(base);
    }
    let eff_grade = entry.grade.or_else(|| {
        entry
            .item_def_id
            .as_deref()
            .and_then(|id| data.items.get(id))
            .and_then(|d| d.fixed_grade)
    });
    u64::from(shift_grade_weight(base, eff_grade, sc.high_grade_weight_shift_bps).max(1))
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
    entry.map_filter.is_empty()
        || map_id.is_some_and(|mid| entry.map_filter.iter().any(|m| m == mid))
}

fn roll_chance(chance_bps: u16, rng: &mut DeterministicRng) -> bool {
    chance_bps >= 10_000 || (rng.next_u64() % 10_000) < u64::from(chance_bps)
}

fn fnv1a_hash(s: &str) -> u64 {
    s.as_bytes().iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}
