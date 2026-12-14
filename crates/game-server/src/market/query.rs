//! Indexed Market query engine supporting 1st/2nd-level `ItemCategory`/`ItemSubCategory`,
//! exact `item_def_id`, Tiangan `Grade`, price range, and keyword search.

use game_data::{GameData, Grade, ItemCategory, ItemSubCategory};
use shared_proto::{
    ArtifactSlotSnapshot, EquipSnapshot, GameErrorCode, ItemContainer, MarketItemPayload,
    MarketListingView, PetSnapshot,
};

use crate::auth::{parse_equip_slot, parse_gem_kind};
use crate::db::{grade_str, params, parse_grade, Database, DbError, TursoConn};

use super::gate::parse_school;
use super::listing::MarketService;

/// Legacy high-level category filter (retained for backward compatibility with existing callers).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarketCategory {
    Equipment,
    Artifact,
    Pet,
    Gem,
    EnlightenmentStone,
    Medicine,
    Jade,
}

/// Rich SQL-indexed query descriptor backed by `idx_market_listings_cat_sub_grade` & `idx_market_listings_item_def`.
#[derive(Debug, Clone, Default)]
pub struct MarketQueryFilter<'a> {
    pub category: Option<ItemCategory>,
    pub sub_category: Option<ItemSubCategory>,
    pub item_def_id: Option<&'a str>,
    pub grade: Option<Grade>,
    pub min_price: Option<u64>,
    pub max_price: Option<u64>,
    pub keyword: Option<&'a str>,
    /// Optional explicit `"pet"` category filter (summon pets sit outside static `ItemCategory`).
    pub pets_only: bool,
}

impl MarketService {
    /// Indexed market query supporting 1st/2nd-level taxonomy, exact `item_def_id`, grade,
    /// price range (`min_price..=max_price`), and keyword search sorted ascending by price.
    pub fn query_listings_filtered(
        db: &Database,
        data: &GameData,
        filter: MarketQueryFilter<'_>,
    ) -> Result<Vec<MarketListingView>, DbError> {
        if let Some(g) = filter.grade {
            if !g.is_tradable() {
                return Ok(vec![]);
            }
        }
        let cat_str: Option<&str> = if filter.pets_only {
            Some("pet")
        } else {
            filter.category.map(ItemCategory::code)
        };
        let sub_str: Option<&str> = filter.sub_category.map(ItemSubCategory::code);
        let grade_s: Option<&str> = filter.grade.map(grade_str);
        let kw = filter.keyword.map(|s| s.trim().to_ascii_lowercase());

        db.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT m.listing_id, m.seller_char_id, c.name, m.item_type, m.item_ref_id,
                        m.item_payload_json, m.grade, m.price_silver,
                        m.item_def_id, m.category, m.sub_category
                 FROM market_listings m
                 JOIN characters c ON c.char_id = m.seller_char_id
                 WHERE m.status = 'active'
                   AND (?1 IS NULL OR m.category = ?1)
                   AND (?2 IS NULL OR m.sub_category = ?2)
                   AND (?3 IS NULL OR m.item_def_id = ?3)
                   AND (?4 IS NULL OR m.grade = ?4)
                   AND (?5 IS NULL OR m.price_silver >= ?5)
                   AND (?6 IS NULL OR m.price_silver <= ?6)
                 ORDER BY m.price_silver ASC, m.listing_id ASC",
            )?;
            let raw = stmt
                .query_map(
                    params![
                        cat_str,
                        sub_str,
                        filter.item_def_id,
                        grade_s,
                        filter.min_price.map(|v| v as i64),
                        filter.max_price.map(|v| v as i64)
                    ],
                    |r| {
                        Ok((
                            r.get::<_, i64>(0)? as u64,
                            r.get::<_, i64>(1)? as u64,
                            r.get::<_, String>(2)?,
                            r.get::<_, String>(3)?,
                            r.get::<_, i64>(4)? as u64,
                            r.get::<_, String>(5)?,
                            r.get::<_, String>(6)?,
                            r.get::<_, i64>(7)? as u64,
                            r.get::<_, String>(8)?,
                            r.get::<_, String>(9)?,
                            r.get::<_, String>(10)?,
                        ))
                    },
                )?
                .collect::<Result<Vec<_>, _>>()?;

            let mut out = Vec::new();
            for (listing_id, seller_char_id, seller_name, item_type, ref_id, payload_json, g_str, price_silver, item_def_id, category, sub_category) in raw {
                let grade = parse_grade(&g_str)?;
                let (resolved_def, payload, haystack) =
                    hydrate_market_payload(conn, data, &item_type, ref_id, &item_def_id, &payload_json, grade)?;
                if let Some(ref k) = kw {
                    if !k.is_empty() && !haystack.to_ascii_lowercase().contains(k) {
                        continue;
                    }
                }
                out.push(MarketListingView {
                    listing_id,
                    seller_char_id,
                    seller_name,
                    grade,
                    price_silver,
                    item_def_id: resolved_def,
                    category,
                    sub_category,
                    item: payload,
                });
            }
            Ok(out)
        })
    }

    /// Backward-compatible listing query adapter delegating to `query_listings_filtered`.
    pub fn query_listings(
        db: &Database,
        data: &GameData,
        grade_filter: Option<Grade>,
        category_filter: Option<MarketCategory>,
        keyword: Option<&str>,
    ) -> Result<Vec<MarketListingView>, DbError> {
        let mut filter = MarketQueryFilter {
            grade: grade_filter,
            keyword,
            ..Default::default()
        };
        match category_filter {
            Some(MarketCategory::Equipment) => filter.category = Some(ItemCategory::Equipment),
            Some(MarketCategory::Artifact) => filter.category = Some(ItemCategory::Artifact),
            Some(MarketCategory::Pet) => filter.pets_only = true,
            Some(MarketCategory::Gem) => filter.category = Some(ItemCategory::Gem),
            Some(MarketCategory::EnlightenmentStone) => filter.category = Some(ItemCategory::Enlightenment),
            Some(MarketCategory::Medicine) => filter.category = Some(ItemCategory::Medicine),
            Some(MarketCategory::Jade) => filter.item_def_id = Some("treasure_taixu_spirit_anchor_jade"),
            None => {}
        }
        Self::query_listings_filtered(db, data, filter)
    }
}

fn hydrate_market_payload(
    conn: &TursoConn,
    data: &GameData,
    item_type: &str,
    ref_id: u64,
    col_def_id: &str,
    payload_json: &str,
    grade: Grade,
) -> Result<(String, MarketItemPayload, String), DbError> {
    match item_type {
        "equipment" => {
            let sql = format!("SELECT {} FROM items_equipment WHERE item_id = ?1", crate::db::EQUIPMENT_SELECT_COLS);
            let eq = conn.query_row(&sql, [ref_id as i64], crate::db::equipment_row_from_sql)?;
            let slot = parse_equip_slot(&eq.slot)?;
            let affixes = serde_json::from_str(&eq.affixes_json).unwrap_or_default();
            let gem_kind = eq.gem_kind.as_deref().and_then(|s| parse_gem_kind(s).ok());
            let enlightenment = eq.enlightenment_json.as_deref().and_then(|j| serde_json::from_str(j).ok());
            let appearance_id = if eq.appearance_id.trim().is_empty() {
                data.default_appearance_for_slot(slot).map(|a| a.id.clone()).unwrap_or_default()
            } else {
                eq.appearance_id
            };
            let def_id = if !col_def_id.is_empty() {
                col_def_id.to_string()
            } else {
                data.items.for_equipment_appearance(&appearance_id).map(|d| d.id.as_str().to_string()).unwrap_or_default()
            };
            let hay = format!("{} {} {} {:?} {}", eq.name, def_id, appearance_id, slot, eq.crafter_name.as_deref().unwrap_or(""));
            Ok((
                def_id.clone(),
                MarketItemPayload::Equipment(EquipSnapshot {
                    item_id: ref_id,
                    item_def_id: def_id,
                    slot,
                    name: eq.name,
                    grade,
                    appearance_id,
                    identified: eq.identified,
                    primary_value: eq.primary_value as u32,
                    secondary_value: eq.secondary_value as u32,
                    affixes,
                    gem_kind,
                    gem_level: eq.gem_level as u8,
                    potential_active: eq.potential_active,
                    activated_war_epoch: eq.activated_war_epoch.map(|v| v as u32),
                    extension_charges: eq.extension_charges as u32,
                    burn_active: eq.burn_active,
                    burn_war_epoch: eq.burn_war_epoch.map(|v| v as u32),
                    burn_renewal_charges: eq.burn_renewal_charges as u32,
                    burn_withered_epoch: eq.burn_withered_epoch.map(|v| v as u32),
                    enlightenment,
                    tradable: eq.tradable,
                    equipped: false,
                    container: ItemContainer::MarketListing,
                    crafter_name: eq.crafter_name,
                    crafter_badge: eq.crafter_badge,
                    guaranteed_min_grade: None,
                }),
                hay,
            ))
        }
        "artifact" => {
            let row = conn.query_row(
                "SELECT artifact_id, charges, max_charges FROM character_artifacts WHERE item_id = ?1",
                [ref_id as i64],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as u16, r.get::<_, i64>(2)? as u16)),
            )?;
            let name = data.artifact(&row.0).map(|a| a.name.as_str()).unwrap_or(&row.0);
            let def_id = if !col_def_id.is_empty() {
                col_def_id.to_string()
            } else {
                data.items.for_artifact(&row.0).map(|d| d.id.as_str().to_string()).unwrap_or_else(|| row.0.clone())
            };
            let hay = format!("{} {} {}", row.0, def_id, name);
            Ok((
                def_id.clone(),
                MarketItemPayload::Artifact(ArtifactSlotSnapshot {
                    item_id: ref_id,
                    item_def_id: def_id,
                    artifact_id: row.0,
                    grade,
                    charges: row.1,
                    max_charges: row.2,
                    equipped_slot: None,
                    tradable: true,
                    container: ItemContainer::MarketListing,
                }),
                hay,
            ))
        }
        "pet" => {
            let row = conn.query_row(
                "SELECT archetype_id, name, aptitude, traits_json FROM character_pets WHERE pet_id = ?1",
                [ref_id as i64],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)? as u16, r.get::<_, String>(3)?)),
            )?;
            let arch = data.pet(&row.0).ok_or_else(|| DbError::rejected(GameErrorCode::InternalError, "unknown pet"))?;
            let traits: Vec<String> = serde_json::from_str(&row.3).unwrap_or_default();
            let skills = game_core::migrate_legacy_traits_to_skills(data, &traits, arch.innate_special_skill.as_deref());
            let (rating_breakdown, _) = game_core::evaluate_pet_rating(data, row.2, &skills);
            let stats = game_core::compute_pet_stats_full(data, &row.0, row.2, &skills, false).unwrap_or_default();
            let hay = format!("{} {}", row.0, row.1);
            let arch_id = row.0.clone();
            Ok((
                arch_id,
                MarketItemPayload::Pet(PetSnapshot {
                    pet_id: ref_id,
                    archetype_id: row.0,
                    name: row.1,
                    role: arch.role,
                    grade,
                    aptitude: row.2,
                    traits,
                    skills,
                    rating_score: rating_breakdown.total_score,
                    rating_breakdown,
                    generation: 1,
                    burn_active: false,
                    burn_war_epoch: None,
                    stats,
                    loadout_slot: None,
                    tradable: true,
                }),
                hay,
            ))
        }
        "jade" => {
            let v: serde_json::Value = serde_json::from_str(payload_json).unwrap_or_default();
            let count = v["count"].as_u64().unwrap_or(1) as u32;
            Ok((
                "treasure_taixu_spirit_anchor_jade".into(),
                MarketItemPayload::SpiritAnchorJade { count },
                "太虚定灵玉 treasure_taixu_spirit_anchor_jade".into(),
            ))
        }
        _ => {
            let v: serde_json::Value = serde_json::from_str(payload_json)?;
            let count = v["count"].as_u64().unwrap_or(1) as u32;
            let def_id = if !col_def_id.is_empty() {
                col_def_id.to_string()
            } else {
                v["item_def_id"].as_str().unwrap_or("").to_string()
            };
            let item_name = data.items.get(&def_id).map(|d| d.name.as_str()).unwrap_or(&def_id);
            match v["item_kind"].as_str() {
                Some("gem") => {
                    let key = v["item_key"].as_str().unwrap_or("chiyang");
                    let level = v["grade_or_level"].as_str().and_then(|s| s.parse().ok()).unwrap_or(5);
                    Ok((def_id.clone(), MarketItemPayload::Gem { gem_kind: parse_gem_kind(key)?, level, count }, format!("{item_name} {def_id} gem {key} lv{level}")))
                }
                Some("enlightenment_stone") => {
                    let key = v["item_key"].as_str().unwrap_or("yanyang");
                    let g = parse_grade(v["grade_or_level"].as_str().unwrap_or("Bing"))?;
                    Ok((def_id.clone(), MarketItemPayload::EnlightenmentStone { school: parse_school(key)?, grade: g, count }, format!("{item_name} {def_id} enlightenment {key}")))
                }
                Some("medicine") => {
                    let key = v["item_key"].as_str().unwrap_or(&def_id);
                    let g = v["grade_or_level"].as_str().and_then(|s| parse_grade(s).ok()).unwrap_or(grade);
                    Ok((def_id.clone(), MarketItemPayload::Medicine { medicine_id: key.to_string(), grade: g, count }, format!("{item_name} {def_id} medicine {key}")))
                }
                _ => Ok((def_id.clone(), MarketItemPayload::Stack { item_def_id: def_id.clone(), count }, format!("{item_name} {def_id}"))),
            }
        }
    }
}
