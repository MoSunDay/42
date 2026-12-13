//! Data-driven market trade gate & O(1) `ItemUid` domain-tag router.
//!
//! Eliminates legacy 7-way `TradeAssetKind` branching and 3-table blind UID lookups:
//! - Every item tradability decision delegates directly to `game_core::evaluate_tradable`.
//! - Every `ItemUid`-minted unique instance routes in O(1) via `ItemUid::domain(uid)`
//!   and strictly blocks cross-table domain spoofing.

use game_core::{evaluate_tradable, ItemRuleError, TradeCheckInput};
use game_data::{EnlightenmentSchool, GameData, GemKind, Grade, ItemDef, ItemDomainRef};
use shared_proto::GameErrorCode;

use crate::auth::gem_kind_to_str;
use crate::db::{grade_str, params, DbError, EntityDomainTag, ItemUid, TursoTx, DOMAIN_SHIFT};

/// Explicit, unambiguous listing target for Free Market & M01 Stalls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarketListTarget {
    /// Unique instance (Equipment / Artifact / Pet) routed in O(1) via `ItemUid::domain(uid)`.
    UniqueInstance { uid: u64 },
    /// Canonical stackable item in `character_inventory_stacks (container = 'bag', bound = 0)`.
    Stack { item_def_id: String, count: u32 },
}

/// Authoritative server-wide trade gate backed directly by `game_core::evaluate_tradable`.
/// Returns `(canonical_item_def, normalized_market_grade)` or rejects with exact `GameErrorCode`.
pub fn assert_item_tradeable<'a>(
    data: &'a GameData,
    item_def_id: &str,
    input: TradeCheckInput,
) -> Result<(&'a ItemDef, Grade), DbError> {
    let def = data.items.resolve(item_def_id).ok_or_else(|| {
        DbError::rejected(
            GameErrorCode::BadRequest,
            format!("未知物品主字典编号 '{item_def_id}'"),
        )
    })?;
    let grade = evaluate_tradable(def, input).map_err(map_rule_err)?;
    Ok((def, grade))
}

/// Authoritative pet tradability gate (Bing+ & non-burning).
pub fn assert_pet_tradeable(grade: Grade, burn_active: bool) -> Result<Grade, DbError> {
    if burn_active {
        return Err(DbError::rejected(
            GameErrorCode::GradeBelowATradeForbidden,
            "已开启燃魂燃烧的灵兽绑定锁定，严禁上架或交易",
        ));
    }
    if !grade.is_tradable() {
        return Err(DbError::rejected(
            GameErrorCode::GradeBelowATradeForbidden,
            format!("灵兽品阶 {} 绑定不可交易（仅丙/乙/甲品可交易）", grade.zh_title()),
        ));
    }
    Ok(grade)
}

/// Verify that a domain-tagged `ItemUid` matches `expected` domain tag, rejecting cross-table
/// misrouting (e.g., passing an Artifact UID to `list_equipment` or a Pet UID to `list_artifact`).
/// Pre-v7 legacy raw IDs with zero domain tag bits (`uid >> DOMAIN_SHIFT == 0`) are permitted
/// only on explicit typed callsites for backward test compatibility.
pub fn verify_uid_domain(uid: u64, expected: EntityDomainTag) -> Result<(), DbError> {
    let raw_tag = uid >> DOMAIN_SHIFT;
    if raw_tag == 0 {
        return Ok(());
    }
    match ItemUid::domain(uid) {
        Some(actual) if actual == expected => Ok(()),
        Some(actual) => Err(DbError::rejected(
            GameErrorCode::BadRequest,
            format!(
                "ItemUid #{uid} 域标签为 {:?}，禁止跨表错指为 {:?}",
                actual, expected
            ),
        )),
        None => Err(DbError::rejected(
            GameErrorCode::BadRequest,
            format!("ItemUid #{uid} 含有非法域标签 0x{raw_tag:02x}"),
        )),
    }
}

/// O(1) domain extraction for `MarketListTarget::UniqueInstance`:
/// - Returns `Ok(Some(tag))` for every `ItemUidAllocator`-minted UID.
/// - Returns `Err(BadRequest)` for any corrupted/forged non-zero domain tag.
/// - Returns `Ok(None)` strictly for legacy pre-v7 untagged raw IDs (`uid >> DOMAIN_SHIFT == 0`).
pub fn resolve_uid_domain_o1(uid: u64) -> Result<Option<EntityDomainTag>, DbError> {
    let raw_tag = uid >> DOMAIN_SHIFT;
    if raw_tag == 0 {
        return Ok(None);
    }
    ItemUid::domain(uid).map(Some).ok_or_else(|| {
        DbError::rejected(
            GameErrorCode::BadRequest,
            format!("ItemUid #{uid} 含有非法域标签 0x{raw_tag:02x}"),
        )
    })
}

pub(crate) fn canonical_gem_def_id(kind: GemKind, level: u8) -> String {
    format!("gem_{}_lv{level:02}", gem_kind_to_str(kind))
}

pub(crate) fn canonical_stone_def_id(school: EnlightenmentSchool, grade: Grade) -> String {
    let g_low = match grade {
        Grade::Wu => "wu",
        Grade::Ding => "ding",
        Grade::Bing => "bing",
        Grade::Yi => "yi",
        Grade::Jia => "jia",
    };
    format!("stone_enlighten_{}_{g_low}", school_to_key(school))
}

pub(crate) fn school_to_key(s: EnlightenmentSchool) -> &'static str {
    match s {
        EnlightenmentSchool::Yanyang => "yanyang",
        EnlightenmentSchool::Youming => "youming",
        EnlightenmentSchool::Jifeng => "jifeng",
        EnlightenmentSchool::Qinglian => "qinglian",
    }
}

pub(crate) fn parse_school(s: &str) -> Result<EnlightenmentSchool, DbError> {
    match s {
        "yanyang" => Ok(EnlightenmentSchool::Yanyang),
        "youming" => Ok(EnlightenmentSchool::Youming),
        "jifeng" => Ok(EnlightenmentSchool::Jifeng),
        "qinglian" => Ok(EnlightenmentSchool::Qinglian),
        other => Err(DbError::rejected(
            GameErrorCode::BadRequest,
            format!("unknown enlightenment school '{other}'"),
        )),
    }
}

fn map_rule_err(err: ItemRuleError) -> DbError {
    let code = match err {
        ItemRuleError::UnidentifiedLocked | ItemRuleError::BurnActiveLocked => {
            GameErrorCode::ItemLockedInTrade
        }
        ItemRuleError::BoundItemForbidden(_)
        | ItemRuleError::GradeBelowBingForbidden { .. }
        | ItemRuleError::GemLevelBelowMin { .. } => GameErrorCode::GradeBelowATradeForbidden,
        _ => err.error_code(),
    };
    DbError::rejected(code, err.to_string())
}

pub(crate) fn debit_legacy_unbound_fallback(
    tx: &TursoTx<'_>,
    seller_char_id: u64,
    def: &ItemDef,
    count: u32,
) -> Result<bool, DbError> {
    match &def.domain_ref {
        ItemDomainRef::SpiritAnchorJade => Ok(tx.execute(
            "UPDATE characters SET spirit_anchor_jades = spirit_anchor_jades - ?1, version = version + 1
             WHERE char_id = ?2 AND spirit_anchor_jades >= ?1",
            params![count as i64, seller_char_id as i64],
        )? == 1),
        ItemDomainRef::Gem { gem_kind, level } => Ok(tx.execute(
            "UPDATE inventory_stacks SET count = count - ?1
             WHERE owner_char_id = ?2 AND item_kind = 'gem' AND item_key = ?3 AND grade_or_level = ?4 AND tradable = 1 AND count >= ?1",
            params![count as i64, seller_char_id as i64, gem_kind_to_str(*gem_kind), level.to_string()],
        )? == 1),
        ItemDomainRef::EnlightenmentStone { school, grade } => Ok(tx.execute(
            "UPDATE inventory_stacks SET count = count - ?1
             WHERE owner_char_id = ?2 AND item_kind = 'enlightenment_stone' AND item_key = ?3 AND grade_or_level = ?4 AND tradable = 1 AND count >= ?1",
            params![count as i64, seller_char_id as i64, school_to_key(*school), grade_str(*grade)],
        )? == 1),
        ItemDomainRef::Medicine { medicine_id, .. } => Ok(tx.execute(
            "UPDATE inventory_stacks SET count = count - ?1
             WHERE owner_char_id = ?2 AND item_kind = 'medicine' AND item_key = ?3 AND tradable = 1 AND count >= ?1",
            params![count as i64, seller_char_id as i64, medicine_id.as_str()],
        )? == 1),
        _ => Ok(false),
    }
}

pub(crate) fn build_stack_listing_payload(
    def: &ItemDef,
    count: u32,
    total_price: u64,
) -> (&'static str, String) {
    let unit_price = if count > 0 && total_price.is_multiple_of(u64::from(count)) {
        Some(total_price / u64::from(count))
    } else {
        None
    };
    let mut obj = match &def.domain_ref {
        ItemDomainRef::SpiritAnchorJade => serde_json::json!({ "item_def_id": def.id.as_str(), "count": count }),
        ItemDomainRef::Gem { gem_kind, level } => serde_json::json!({
            "item_def_id": def.id.as_str(), "item_kind": "gem", "item_key": gem_kind_to_str(*gem_kind),
            "grade_or_level": level.to_string(), "count": count
        }),
        ItemDomainRef::EnlightenmentStone { school, grade } => serde_json::json!({
            "item_def_id": def.id.as_str(), "item_kind": "enlightenment_stone", "item_key": school_to_key(*school),
            "grade_or_level": grade_str(*grade), "count": count
        }),
        ItemDomainRef::Medicine { medicine_id, .. } => serde_json::json!({
            "item_def_id": def.id.as_str(), "item_kind": "medicine", "item_key": medicine_id.as_str(),
            "grade_or_level": grade_str(def.fixed_grade.unwrap_or(Grade::Bing)), "count": count
        }),
        _ => serde_json::json!({ "item_def_id": def.id.as_str(), "count": count }),
    };
    if let (Some(up), Some(map)) = (unit_price, obj.as_object_mut()) {
        map.insert("unit_price".into(), serde_json::json!(up));
    }
    let kind = if matches!(def.domain_ref, ItemDomainRef::SpiritAnchorJade) { "jade" } else { "stack" };
    (kind, obj.to_string())
}
