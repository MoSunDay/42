//! Real-time Tiangan 5-tier & per-`ItemCategory` Global Economy Observability (`GET /metrics`).
//!
//! Replaces legacy English `c/b/a/s` grade counters with Tiangan `wu/ding/bing/yi/jia` and tracks
//! stock, active listings, settled volume, and 5% silver tax burn across every `ItemCategory`.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use game_data::{GameData, Grade, ItemCategory};
use serde::{Deserialize, Serialize};

use crate::db::{Database, DbError, OptionalExtension, TursoConn};

/// Tiangan 5-tier stock/listing distribution (`戊/丁/丙/乙/甲`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GradeCounts {
    pub wu: u64,
    pub ding: u64,
    pub bing: u64,
    pub yi: u64,
    pub jia: u64,
}

impl GradeCounts {
    pub fn add_grade(&mut self, grade: Grade, count: u64) {
        match grade {
            Grade::Wu => self.wu += count,
            Grade::Ding => self.ding += count,
            Grade::Bing => self.bing += count,
            Grade::Yi => self.yi += count,
            Grade::Jia => self.jia += count,
        }
    }
}

/// Real-time stock & market circulation breakdown for a single `ItemCategory` (or `"pet"`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CategoryEconomyMetrics {
    pub stock_units: u64,
    pub bound_stock_units: u64,
    pub unbound_stock_units: u64,
    pub active_listings: u64,
    pub sold_count: u64,
    pub sold_volume_silver: u64,
    pub tax_burned_silver: u64,
}

/// Authoritative server-wide economic health & guild-war consumption snapshot (`GET /metrics`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GlobalEconomyMetrics {
    pub total_characters: u64,
    pub total_silver_supply: u64,
    pub total_salvage_dust_supply: u64,
    pub equipment_stock_by_grade: GradeCounts,
    pub artifact_stock_by_grade: GradeCounts,
    pub pet_stock_by_grade: GradeCounts,
    pub active_potential_equipment_count: u64,
    pub potential_destroyed_total: u64,
    pub last_war_epoch_settled: Option<u32>,
    pub last_war_destroyed_count: u64,
    pub spirit_anchor_jade_stock: u64,
    pub spirit_anchor_jade_consumed_total: u64,
    pub market_active_listings_by_grade: GradeCounts,
    pub market_sold_count: u64,
    pub market_sold_volume_silver: u64,
    pub market_tax_burned_silver: u64,
    pub bound_items_salvaged_total: u64,
    pub crafted_equipment_total: u64,
    pub metrics_by_category: BTreeMap<String, CategoryEconomyMetrics>,
}

fn embedded_data() -> Option<&'static GameData> {
    static DATA: OnceLock<Option<GameData>> = OnceLock::new();
    DATA.get_or_init(|| GameData::load_embedded().ok()).as_ref()
}

pub fn collect_global_economy_metrics(db: &Database) -> Result<GlobalEconomyMetrics, DbError> {
    db.with_conn(|conn| {
        let (total_characters, total_silver, total_dust, char_jades): (i64, i64, i64, i64) =
            conn.query_row(
                "SELECT COUNT(1), COALESCE(SUM(silver), 0), COALESCE(SUM(salvage_dust), 0),
                        COALESCE(SUM(spirit_anchor_jades), 0)
                 FROM characters",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )?;

        let equipment_stock = query_grade_counts(
            conn,
            "SELECT grade, COUNT(1) FROM items_equipment WHERE location != 'destroyed' GROUP BY grade",
        )?;
        let artifact_stock = query_grade_counts(
            conn,
            "SELECT grade, COUNT(1) FROM character_artifacts WHERE consumed = 0 GROUP BY grade",
        )?;
        let pet_stock = query_grade_counts(
            conn,
            "SELECT grade, COUNT(1) FROM character_pets WHERE destroyed_epoch IS NULL GROUP BY grade",
        )?;
        let market_active_by_grade = query_grade_counts(
            conn,
            "SELECT grade, COUNT(1) FROM market_listings WHERE status = 'active' GROUP BY grade",
        )?;

        let active_potential: i64 = conn.query_row(
            "SELECT COUNT(1) FROM items_equipment WHERE potential_active = 1 AND location != 'destroyed'",
            [],
            |r| r.get(0),
        )?;
        let potential_destroyed_total: i64 = conn.query_row(
            "SELECT COUNT(1) FROM items_equipment WHERE potential_active = 1 AND location = 'destroyed'",
            [],
            |r| r.get(0),
        )?;

        let last_war_epoch_settled: Option<i64> = conn
            .query_row("SELECT MAX(war_epoch) FROM war_epochs WHERE stage = 'settled'", [], |r| r.get(0))
            .optional()?
            .flatten();
        let last_war_destroyed_count: i64 = match last_war_epoch_settled {
            Some(ep) => conn.query_row(
                "SELECT COUNT(1) FROM items_equipment WHERE destroyed_epoch = ?1",
                [ep],
                |r| r.get(0),
            )?,
            None => 0,
        };

        let mut escrowed_jades = 0i64;
        {
            let mut stmt = conn.prepare(
                "SELECT item_payload_json FROM market_listings WHERE status = 'active' AND item_type = 'jade'",
            )?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
            for payload in rows {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&payload) {
                    escrowed_jades += v["count"].as_i64().unwrap_or(1);
                }
            }
        }
        let jade_consumed_total: i64 = conn.query_row(
            "SELECT COUNT(1) FROM audit_logs WHERE action_type = 'spirit_anchor_jade_applied'",
            [],
            |r| r.get(0),
        )?;

        let mut by_cat = init_category_map();
        accumulate_instance_stock(conn, &mut by_cat)?;
        accumulate_unified_stack_stock(conn, &mut by_cat)?;
        accumulate_active_listings_by_category(conn, &mut by_cat)?;
        let (sold_count, sold_volume, tax_burned) = accumulate_settled_trades(conn, &mut by_cat)?;

        let bound_salvaged: i64 = conn.query_row(
            "SELECT COUNT(1) FROM audit_logs WHERE action_type = 'salvage_bound_item'",
            [],
            |r| r.get(0),
        )?;
        let crafted_total: i64 = conn.query_row(
            "SELECT COUNT(1) FROM audit_logs WHERE action_type = 'craft_equipment'",
            [],
            |r| r.get(0),
        )?;

        Ok(GlobalEconomyMetrics {
            total_characters: total_characters as u64,
            total_silver_supply: total_silver as u64,
            total_salvage_dust_supply: total_dust as u64,
            equipment_stock_by_grade: equipment_stock,
            artifact_stock_by_grade: artifact_stock,
            pet_stock_by_grade: pet_stock,
            active_potential_equipment_count: active_potential as u64,
            potential_destroyed_total: potential_destroyed_total as u64,
            last_war_epoch_settled: last_war_epoch_settled.map(|e| e as u32),
            last_war_destroyed_count: last_war_destroyed_count as u64,
            spirit_anchor_jade_stock: (char_jades + escrowed_jades) as u64,
            spirit_anchor_jade_consumed_total: jade_consumed_total as u64,
            market_active_listings_by_grade: market_active_by_grade,
            market_sold_count: sold_count,
            market_sold_volume_silver: sold_volume,
            market_tax_burned_silver: tax_burned,
            bound_items_salvaged_total: bound_salvaged as u64,
            crafted_equipment_total: crafted_total as u64,
            metrics_by_category: by_cat,
        })
    })
}

fn init_category_map() -> BTreeMap<String, CategoryEconomyMetrics> {
    let mut map = BTreeMap::new();
    for cat in ItemCategory::all() {
        map.insert(cat.code().to_string(), CategoryEconomyMetrics::default());
    }
    map.insert("pet".to_string(), CategoryEconomyMetrics::default());
    map
}

fn query_grade_counts(conn: &TursoConn, sql: &str) -> Result<GradeCounts, DbError> {
    let mut counts = GradeCounts::default();
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as u64)))?
        .collect::<Result<Vec<_>, _>>()?;
    for (g_str, c) in rows {
        if let Some(g) = Grade::parse_flex(&g_str) {
            counts.add_grade(g, c);
        }
    }
    Ok(counts)
}

fn accumulate_instance_stock(
    conn: &TursoConn,
    by_cat: &mut BTreeMap<String, CategoryEconomyMetrics>,
) -> Result<(), DbError> {
    for (cat_key, sql) in [
        ("equipment", "SELECT tradable, COUNT(1) FROM items_equipment WHERE location != 'destroyed' GROUP BY tradable"),
        ("artifact", "SELECT tradable, COUNT(1) FROM character_artifacts WHERE consumed = 0 GROUP BY tradable"),
        ("pet", "SELECT tradable, COUNT(1) FROM character_pets WHERE destroyed_epoch IS NULL GROUP BY tradable"),
    ] {
        let mut stmt = conn.prepare(sql)?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, i64>(0)? != 0, r.get::<_, i64>(1)? as u64)))?
            .collect::<Result<Vec<_>, _>>()?;
        let entry = by_cat.entry(cat_key.to_string()).or_default();
        for (tradable, cnt) in rows {
            entry.stock_units += cnt;
            if tradable {
                entry.unbound_stock_units += cnt;
            } else {
                entry.bound_stock_units += cnt;
            }
        }
    }
    Ok(())
}

fn accumulate_unified_stack_stock(
    conn: &TursoConn,
    by_cat: &mut BTreeMap<String, CategoryEconomyMetrics>,
) -> Result<(), DbError> {
    let Some(data) = embedded_data() else {
        return Ok(());
    };
    let mut stmt = conn.prepare(
        "SELECT item_def_id, bound, COALESCE(SUM(count), 0)
         FROM character_inventory_stacks WHERE count > 0
         GROUP BY item_def_id, bound",
    )?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? != 0, r.get::<_, i64>(2)? as u64)))?
        .collect::<Result<Vec<_>, _>>()?;
    for (def_id, bound, cnt) in rows {
        if let Some(def) = data.items.resolve(&def_id) {
            let entry = by_cat.entry(def.category.code().to_string()).or_default();
            entry.stock_units += cnt;
            if bound {
                entry.bound_stock_units += cnt;
            } else {
                entry.unbound_stock_units += cnt;
            }
        }
    }
    Ok(())
}

fn accumulate_active_listings_by_category(
    conn: &TursoConn,
    by_cat: &mut BTreeMap<String, CategoryEconomyMetrics>,
) -> Result<(), DbError> {
    let mut stmt = conn.prepare(
        "SELECT category, item_type, COUNT(1) FROM market_listings WHERE status = 'active' GROUP BY category, item_type",
    )?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)? as u64)))?
        .collect::<Result<Vec<_>, _>>()?;
    for (cat, item_type, cnt) in rows {
        let key = resolve_metric_category(&cat, &item_type);
        by_cat.entry(key.to_string()).or_default().active_listings += cnt;
    }
    Ok(())
}

fn accumulate_settled_trades(
    conn: &TursoConn,
    by_cat: &mut BTreeMap<String, CategoryEconomyMetrics>,
) -> Result<(u64, u64, u64), DbError> {
    let mut total_count = 0u64;
    let mut total_volume = 0u64;
    let mut total_tax = 0u64;
    let mut stmt = conn.prepare("SELECT detail_json FROM audit_logs WHERE action_type = 'market_trade_settled'")?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
    for d in rows {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&d) {
            let price = v["price"].as_u64().unwrap_or(0);
            let tax = v["tax"].as_u64().unwrap_or(0);
            total_count += 1;
            total_volume += price;
            total_tax += tax;
            if let Some(cat) = v["category"].as_str().filter(|s| !s.is_empty()) {
                let entry = by_cat.entry(cat.to_string()).or_default();
                entry.sold_count += 1;
                entry.sold_volume_silver += price;
                entry.tax_burned_silver += tax;
            }
        }
    }
    Ok((total_count, total_volume, total_tax))
}

fn resolve_metric_category<'a>(cat: &'a str, item_type: &'a str) -> &'a str {
    if !cat.is_empty() {
        return cat;
    }
    match item_type {
        "equipment" => "equipment",
        "artifact" => "artifact",
        "pet" => "pet",
        "jade" => "treasure",
        _ => "material",
    }
}
