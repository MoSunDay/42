//! Pure, deterministic, zero-IO Item Domain Engine for 《仙盟斩道》 (XianItem).
//!
//! Shared identically across `game-server`, `game-client` (Native + WASM), `xianmeng-cli`,
//! `game-ai`, and `xianarena` to guarantee zero rule divergence:
//! - Authoritative Bing+ trade redline & bind evaluation (`evaluate_tradable`)
//! - Salvage dust recycling yield calculation (`compute_salvage_dust_yield`)
//! - Stack merge, split, and bound-first consumption planning
//! - Deterministic bag/warehouse sort key (`compute_bag_sort_key`)
//! - Single-entry canonical `ItemDefId` resolution & legacy composite-key bridge

use game_data::{
    BindPolicy, EnlightenmentSchool, GameData, GemKind, Grade, ItemCatalog, ItemDef, ItemDefId,
    ItemDomainRef, SalvageRule, StorageMode, TradePolicy, UsableContext,
};
use shared_proto::GameErrorCode;
use thiserror::Error;

use crate::error::CoreError;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ItemRuleError {
    #[error("unknown item identifier: '{0}'")]
    UnknownItem(String),
    #[error("item '{0}' is bound and cannot be traded")]
    BoundItemForbidden(String),
    #[error("grade {} is bound and non-tradable (Bing/Yi/Jia required)", grade.zh_title())]
    GradeBelowBingForbidden { grade: Grade },
    #[error("gem level {level} is below tradable minimum level {min_level}")]
    GemLevelBelowMin { level: u8, min_level: u8 },
    #[error("unidentified item cannot be traded or equipped")]
    UnidentifiedLocked,
    #[error("burned/ignited item is locked until war epoch settlement")]
    BurnActiveLocked,
    #[error("invalid stack quantity: requested {requested}, available {available}")]
    InvalidStackQuantity { requested: u32, available: u32 },
    #[error("item '{0}' is not stackable")]
    NonStackableItem(String),
    #[error("item '{0}' cannot be salvaged")]
    NotSalvageable(String),
    #[error("item cannot be used in context {actual:?} (allowed: {expected:?})")]
    InvalidUseContext {
        expected: UsableContext,
        actual: UsableContext,
    },
}

impl ItemRuleError {
    pub const fn error_code(&self) -> GameErrorCode {
        match self {
            Self::UnknownItem(_) => GameErrorCode::ItemNotFound,
            Self::BoundItemForbidden(_)
            | Self::GradeBelowBingForbidden { .. }
            | Self::GemLevelBelowMin { .. } => GameErrorCode::GradeBelowATradeForbidden,
            Self::UnidentifiedLocked | Self::BurnActiveLocked => GameErrorCode::ItemLockedInTrade,
            Self::InvalidStackQuantity { .. }
            | Self::NonStackableItem(_)
            | Self::NotSalvageable(_)
            | Self::InvalidUseContext { .. } => GameErrorCode::BadRequest,
        }
    }
}

impl From<ItemRuleError> for CoreError {
    fn from(err: ItemRuleError) -> Self {
        CoreError::rejected(err.error_code(), err.to_string())
    }
}

/// Runtime state flags evaluated alongside static [`ItemDef`] when checking trade eligibility.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TradeCheckInput {
    pub runtime_grade: Option<Grade>,
    pub bound: bool,
    pub burn_active: bool,
    pub identified: bool,
}

impl TradeCheckInput {
    pub const fn stack(bound: bool) -> Self {
        Self { runtime_grade: None, bound, burn_active: false, identified: true }
    }

    pub const fn instance(grade: Grade, bound: bool, burn_active: bool, identified: bool) -> Self {
        Self { runtime_grade: Some(grade), bound, burn_active, identified }
    }
}

/// Single authoritative trade-gate predicate for Market, M01 Stalls, and P2P Trading.
/// Returns the normalized market [`Grade`] (`Bing | Yi | Jia`) if tradable.
pub fn evaluate_tradable(def: &ItemDef, input: TradeCheckInput) -> Result<Grade, ItemRuleError> {
    if !input.identified {
        return Err(ItemRuleError::UnidentifiedLocked);
    }
    if input.burn_active {
        return Err(ItemRuleError::BurnActiveLocked);
    }
    if input.bound {
        return Err(ItemRuleError::BoundItemForbidden(def.id.to_string()));
    }

    let effective_grade = input.runtime_grade.or(def.fixed_grade);
    match def.trade_policy {
        TradePolicy::AlwaysBound => Err(ItemRuleError::BoundItemForbidden(def.id.to_string())),
        TradePolicy::AlwaysTradable => Ok(effective_grade.unwrap_or(Grade::Bing)),
        TradePolicy::ByGradeBingPlus => {
            let g = effective_grade.unwrap_or(Grade::Wu);
            if g.is_tradable() {
                Ok(g)
            } else {
                Err(ItemRuleError::GradeBelowBingForbidden { grade: g })
            }
        }
        TradePolicy::ByGemLevelMin { min_level } => {
            let level = match def.domain_ref {
                ItemDomainRef::Gem { level, .. } => level,
                _ => 0,
            };
            if level < min_level {
                Err(ItemRuleError::GemLevelBelowMin { level, min_level })
            } else if level >= 7 {
                Ok(Grade::Jia)
            } else {
                Ok(Grade::Yi)
            }
        }
    }
}

/// Determine initial `bound` state upon granting/dropping an item.
pub fn default_bound_on_grant(def: &ItemDef, runtime_grade: Option<Grade>) -> bool {
    if def.bind_policy == BindPolicy::BindOnPickup {
        return true;
    }
    evaluate_tradable(
        def,
        TradeCheckInput {
            runtime_grade,
            bound: false,
            burn_active: false,
            identified: true,
        },
    )
    .is_err()
}

/// Compute exact `mat_salvage_dust` yield for salvaging `count` units/instances of an item.
/// Strictly protects tradable Bing/Yi/Jia equipment and enlightenment stones from accidental salvage.
pub fn compute_salvage_dust_yield(
    data: &GameData,
    def: &ItemDef,
    runtime_grade: Option<Grade>,
    count: u32,
) -> Result<u32, ItemRuleError> {
    if count == 0 {
        return Err(ItemRuleError::InvalidStackQuantity {
            requested: 0,
            available: 0,
        });
    }
    let sc = &data.economy.salvage_and_craft;
    let per_unit = match def.salvage_rule {
        SalvageRule::None => return Err(ItemRuleError::NotSalvageable(def.id.to_string())),
        SalvageRule::Salvageable { dust_yield } => dust_yield,
        SalvageRule::ByGradeEquipment => match runtime_grade.or(def.fixed_grade) {
            Some(Grade::Wu) => sc.salvage_wu_dust,
            Some(Grade::Ding) => sc.salvage_ding_dust,
            _ => return Err(ItemRuleError::NotSalvageable(def.id.to_string())),
        },
        SalvageRule::ByGradeEnlightenment => match runtime_grade.or(def.fixed_grade) {
            Some(Grade::Wu) => (sc.salvage_wu_dust / 2).max(1),
            Some(Grade::Ding) => (sc.salvage_ding_dust / 2).max(1),
            _ => return Err(ItemRuleError::NotSalvageable(def.id.to_string())),
        },
    };
    Ok(per_unit.saturating_mul(count))
}

/// Deterministic output of merging incoming stackable items into existing slots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StackMergePlan {
    pub slot_counts: Vec<u32>,
    pub overflow: u32,
}

/// Pure stack merge planner respecting `def.max_stack` and optional `max_slots` cap.
pub fn plan_stack_merge(
    def: &ItemDef,
    existing_counts: &[u32],
    incoming: u32,
    max_slots: Option<usize>,
) -> Result<StackMergePlan, ItemRuleError> {
    if def.storage_mode != StorageMode::Stackable {
        return Err(ItemRuleError::NonStackableItem(def.id.to_string()));
    }
    let cap = def.max_stack.max(1);
    let mut slots: Vec<u32> = existing_counts.iter().copied().filter(|&c| c > 0).collect();
    let mut rem = incoming;
    for s in &mut slots {
        if rem == 0 {
            break;
        }
        let room = cap.saturating_sub(*s);
        let add = rem.min(room);
        *s += add;
        rem -= add;
    }
    while rem > 0 {
        if let Some(limit) = max_slots {
            if slots.len() >= limit {
                break;
            }
        }
        let add = rem.min(cap);
        slots.push(add);
        rem -= add;
    }
    Ok(StackMergePlan { slot_counts: slots, overflow: rem })
}

/// Pure stack splitter returning `(remaining, split_out)`.
pub fn split_stack(def: &ItemDef, current: u32, split_qty: u32) -> Result<(u32, u32), ItemRuleError> {
    if def.storage_mode != StorageMode::Stackable {
        return Err(ItemRuleError::NonStackableItem(def.id.to_string()));
    }
    if split_qty == 0 || split_qty >= current {
        return Err(ItemRuleError::InvalidStackQuantity { requested: split_qty, available: current });
    }
    Ok((current - split_qty, split_qty))
}

/// Pure bound-first consumption split: always deducts bound items before unbound tradable items.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConsumeSplitPlan {
    pub from_bound: u32,
    pub from_unbound: u32,
}

pub fn plan_bound_first_consume(
    bound_avail: u32,
    unbound_avail: u32,
    need: u32,
) -> Result<ConsumeSplitPlan, ItemRuleError> {
    let total = bound_avail.saturating_add(unbound_avail);
    if need == 0 || need > total {
        return Err(ItemRuleError::InvalidStackQuantity { requested: need, available: total });
    }
    let from_bound = bound_avail.min(need);
    Ok(ConsumeSplitPlan { from_bound, from_unbound: need - from_bound })
}

/// Check whether an item may be invoked in `actual` runtime context.
pub fn check_usable_in_context(def: &ItemDef, actual: UsableContext) -> Result<(), ItemRuleError> {
    let allowed = match (def.usable_context, actual) {
        (UsableContext::Both, UsableContext::WorldOnly | UsableContext::BattleOnly | UsableContext::Both) => true,
        (expected, act) if expected != UsableContext::None && expected == act => true,
        _ => false,
    };
    if allowed {
        Ok(())
    } else {
        Err(ItemRuleError::InvalidUseContext {
            expected: def.usable_context,
            actual,
        })
    }
}

/// Total, deterministic sort key for automatic bag & warehouse sorting.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct BagSortKey {
    pub category_tab_order: u16,
    pub sub_category_order: u16,
    pub sort_order: u32,
    pub grade_desc: u8,
    pub bound_order: u8,
    pub id: String,
}

/// Pure sort key builder: Category -> SubCategory -> `sort_order` -> Grade desc -> Unbound first -> ID.
pub fn compute_bag_sort_key(
    catalog: &ItemCatalog,
    def: &ItemDef,
    runtime_grade: Option<Grade>,
    bound: bool,
) -> BagSortKey {
    let category_tab_order = catalog
        .category_spec(def.category)
        .map(|s| s.bag_tab_order)
        .unwrap_or(u16::MAX);
    let sub_category_order = catalog
        .sub_category_spec(def.sub_category)
        .map(|s| s.sort_order)
        .unwrap_or(u16::MAX);
    let rank = runtime_grade
        .or(def.fixed_grade)
        .map(|g| g.rank_index() as u8)
        .unwrap_or(0);
    BagSortKey {
        category_tab_order,
        sub_category_order,
        sort_order: def.sort_order,
        grade_desc: u8::MAX - rank,
        bound_order: u8::from(bound),
        id: def.id.as_str().to_string(),
    }
}

/// Single-entry canonical resolver accepting either canonical `ItemDefId` or a registered legacy alias.
pub fn resolve_canonical_item_id<'a>(
    catalog: &'a ItemCatalog,
    raw_id_or_alias: &str,
) -> Result<&'a ItemDefId, ItemRuleError> {
    catalog
        .canonical_id(raw_id_or_alias)
        .ok_or_else(|| ItemRuleError::UnknownItem(raw_id_or_alias.to_string()))
}

/// Lossless migration bridge mapping historical `inventory_stacks` composite keys
/// `(item_kind, item_key, grade_or_level)` into a single canonical [`ItemDefId`].
pub fn resolve_legacy_stack_key<'a>(
    catalog: &'a ItemCatalog,
    legacy_kind: &str,
    legacy_key: &str,
    grade_or_level: &str,
) -> Result<&'a ItemDefId, ItemRuleError> {
    match legacy_kind.trim().to_ascii_lowercase().as_str() {
        "gem" => {
            let kind = parse_gem_kind(legacy_key)
                .ok_or_else(|| ItemRuleError::UnknownItem(format!("gem:{legacy_key}")))?;
            let level: u8 = grade_or_level
                .trim()
                .parse()
                .map_err(|_| ItemRuleError::UnknownItem(format!("gem:{legacy_key}:{grade_or_level}")))?;
            catalog
                .for_gem(kind, level)
                .map(|d| &d.id)
                .ok_or_else(|| ItemRuleError::UnknownItem(format!("gem:{legacy_key}:lv{level}")))
        }
        "enlightenment_stone" => {
            let school = parse_enlightenment_school(legacy_key)
                .ok_or_else(|| ItemRuleError::UnknownItem(format!("enlighten:{legacy_key}")))?;
            let grade = Grade::parse_flex(grade_or_level)
                .ok_or_else(|| ItemRuleError::UnknownItem(format!("enlighten:{legacy_key}:{grade_or_level}")))?;
            catalog
                .for_enlightenment_stone(school, grade)
                .map(|d| &d.id)
                .ok_or_else(|| ItemRuleError::UnknownItem(format!("enlighten:{legacy_key}:{grade}")))
        }
        "medicine" => catalog
            .for_medicine(legacy_key)
            .or_else(|| catalog.resolve(legacy_key))
            .map(|d| &d.id)
            .ok_or_else(|| ItemRuleError::UnknownItem(format!("medicine:{legacy_key}"))),
        _ => resolve_canonical_item_id(catalog, legacy_key),
    }
}

fn parse_gem_kind(raw: &str) -> Option<GemKind> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "chiyang" | "gem_chiyang" => Some(GemKind::Chiyang),
        "xuanling" | "gem_xuanling" => Some(GemKind::Xuanling),
        "xuantie" | "gem_xuantie" => Some(GemKind::Xuantie),
        "biyu" | "gem_biyu" => Some(GemKind::Biyu),
        "liufeng" | "gem_liufeng" => Some(GemKind::Liufeng),
        "changsheng" | "gem_changsheng" => Some(GemKind::Changsheng),
        _ => None,
    }
}

fn parse_enlightenment_school(raw: &str) -> Option<EnlightenmentSchool> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "yanyang" | "enlighten_yanyang" => Some(EnlightenmentSchool::Yanyang),
        "jifeng" | "enlighten_jifeng" => Some(EnlightenmentSchool::Jifeng),
        "qinglian" | "enlighten_qinglian" => Some(EnlightenmentSchool::Qinglian),
        "youming" | "enlighten_youming" => Some(EnlightenmentSchool::Youming),
        _ => None,
    }
}
