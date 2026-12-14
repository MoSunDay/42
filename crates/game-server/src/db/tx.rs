//! Anti-duplication ACID transaction methods (optimistic CAS locking + audit logging)
//! for accounts, characters, equipment/gems/potential/jade, artifacts, A+ market, and war settlement.

use game_data::{GameData, Grade};
use shared_proto::GameErrorCode;

use crate::db::{
    now_unix_ms, params, Database, DbError, OptionalExtension, TursoTx as Transaction,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharacterRow {
    pub char_id: i64,
    pub account_id: i64,
    pub name: String,
    pub class_id: String,
    pub sect_chosen: bool,
    pub appearance_json: String,
    pub talents_json: String,
    pub map_id: String,
    pub pos_x: i64,
    pub pos_y: i64,
    pub silver: i64,
    pub salvage_dust: i64,
    pub spirit_anchor_jades: i64,
    pub burn_renewal_elixirs: i64,
    pub wash_pills: i64,
    pub guild_id: Option<i64>,
    pub version: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EquipmentRow {
    pub item_id: i64,
    pub owner_char_id: i64,
    pub slot: String,
    pub name: String,
    pub grade: String,
    pub appearance_id: String,
    pub identified: bool,
    pub primary_value: i64,
    pub secondary_value: i64,
    pub affixes_json: String,
    pub gem_kind: Option<String>,
    pub gem_level: i64,
    pub potential_active: bool,
    pub activated_war_epoch: Option<i64>,
    pub extension_charges: i64,
    pub burn_active: bool,
    pub burn_war_epoch: Option<i64>,
    pub burn_renewal_charges: i64,
    pub burn_withered_epoch: Option<i64>,
    pub enlightenment_json: Option<String>,
    pub tradable: bool,
    pub location: String,
    pub destroyed_epoch: Option<i64>,
    pub version: i64,
    pub crafter_name: Option<String>,
    pub crafter_badge: Option<String>,
    pub guaranteed_min_grade: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtifactRow {
    pub item_id: i64,
    pub owner_char_id: i64,
    pub artifact_id: String,
    pub grade: String,
    pub charges: i64,
    pub max_charges: i64,
    pub equipped_slot: Option<i64>,
    pub locked_for_listing: bool,
    pub consumed: bool,
    pub tradable: bool,
    pub version: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarketListingRow {
    pub listing_id: i64,
    pub seller_char_id: i64,
    pub item_type: String,
    pub item_ref_id: i64,
    pub item_payload_json: String,
    pub grade: String,
    pub price_silver: i64,
    pub status: String,
    pub buyer_char_id: Option<i64>,
    pub version: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WarPotentialSettlementSummary {
    pub war_epoch: u32,
    pub already_settled: bool,
    pub destroyed_count: usize,
    pub extended_count: usize,
}

pub fn parse_grade(s: &str) -> Result<Grade, DbError> {
    Grade::parse_flex(s).ok_or_else(|| {
        DbError::rejected(
            GameErrorCode::BadRequest,
            format!("invalid grade '{s}'"),
        )
    })
}

pub fn grade_str(g: Grade) -> &'static str {
    match g {
        Grade::Wu => "Wu",
        Grade::Ding => "Ding",
        Grade::Bing => "Bing",
        Grade::Yi => "Yi",
        Grade::Jia => "Jia",
    }
}

fn write_audit(
    tx: &Transaction<'_>,
    action_type: &str,
    actor_char_id: Option<i64>,
    target_char_id: Option<i64>,
    entity_id: Option<i64>,
    detail_json: &str,
) -> Result<(), DbError> {
    tx.execute(
        "INSERT INTO audit_logs (action_type, actor_char_id, target_char_id, entity_id, detail_json, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            action_type,
            actor_char_id,
            target_char_id,
            entity_id,
            detail_json,
            now_unix_ms()
        ],
    )?;
    Ok(())
}

impl Database {
    /// Atomically register an account + create its initial character on `M01`.
    pub fn tx_create_account_and_character(
        &self,
        username: &str,
        password_hash: &str,
        char_name: &str,
        class_id: &str,
        initial_silver: i64,
    ) -> Result<(i64, i64), DbError> {
        self.with_immediate_tx(|tx| {
            let now = now_unix_ms();
            tx.execute(
                "INSERT INTO accounts (username, password_hash, created_at) VALUES (?1, ?2, ?3)",
                params![username, password_hash, now],
            )
            .map_err(|_| {
                DbError::rejected(
                    GameErrorCode::CharacterAlreadyExists,
                    format!("username '{username}' already exists"),
                )
            })?;
            let account_id = tx.last_insert_rowid();

            tx.execute(
                "INSERT INTO characters (account_id, name, class_id, silver, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![account_id, char_name, class_id, initial_silver, now],
            )
            .map_err(|_| {
                DbError::rejected(
                    GameErrorCode::CharacterAlreadyExists,
                    format!("character name '{char_name}' already exists"),
                )
            })?;
            let char_id = tx.last_insert_rowid();

            write_audit(
                tx,
                "char_created",
                Some(char_id),
                None,
                Some(char_id),
                &format!(r#"{{"class_id":"{class_id}","silver":{initial_silver}}}"#),
            )?;
            Ok((account_id, char_id))
        })
    }

    pub fn get_character(&self, char_id: i64) -> Result<Option<CharacterRow>, DbError> {
        self.with_conn(|conn| {
            let row = conn
                .query_row(
                    "SELECT char_id, account_id, name, class_id, sect_chosen, appearance_json, talents_json, map_id, pos_x, pos_y,
                            silver, salvage_dust, spirit_anchor_jades, burn_renewal_elixirs, wash_pills, guild_id, version
                     FROM characters WHERE char_id = ?1",
                    [char_id],
                    |r| {
                        Ok(CharacterRow {
                            char_id: r.get(0)?,
                            account_id: r.get(1)?,
                            name: r.get(2)?,
                            class_id: r.get(3)?,
                            sect_chosen: r.get::<_, i64>(4)? != 0,
                            appearance_json: r.get(5)?,
                            talents_json: r.get(6)?,
                            map_id: r.get(7)?,
                            pos_x: r.get(8)?,
                            pos_y: r.get(9)?,
                            silver: r.get(10)?,
                            salvage_dust: r.get(11)?,
                            spirit_anchor_jades: r.get(12)?,
                            burn_renewal_elixirs: r.get(13)?,
                            wash_pills: r.get(14)?,
                            guild_id: r.get(15)?,
                            version: r.get(16)?,
                        })
                    },
                )
                .optional()?;
            Ok(row)
        })
    }

    pub fn tx_grant_spirit_anchor_jades(&self, char_id: i64, count: i64) -> Result<i64, DbError> {
        self.with_immediate_tx(|tx| {
            let updated = tx.execute(
                "UPDATE characters SET spirit_anchor_jades = spirit_anchor_jades + ?1, version = version + 1
                 WHERE char_id = ?2",
                params![count, char_id],
            )?;
            if updated != 1 {
                return Err(DbError::rejected(
                    GameErrorCode::CharacterNotFound,
                    format!("character {char_id} not found"),
                ));
            }
            let total: i64 = tx.query_row(
                "SELECT spirit_anchor_jades FROM characters WHERE char_id = ?1",
                [char_id],
                |r| r.get(0),
            )?;
            Ok(total)
        })
    }

    /// Insert a newly generated equipment piece inside an ACID transaction.
    pub fn tx_insert_equipment(&self, row: &EquipmentRow) -> Result<(), DbError> {
        let appearance_id = if row.appearance_id.trim().is_empty() {
            crate::db::default_appearance_id_for_slot(&row.slot)
        } else {
            row.appearance_id.as_str()
        };
        self.with_immediate_tx(|tx| {
            tx.execute(
                "INSERT INTO items_equipment (
                    item_id, owner_char_id, slot, name, grade, appearance_id, identified,
                    primary_value, secondary_value, affixes_json, gem_kind, gem_level,
                    potential_active, activated_war_epoch, extension_charges,
                    burn_active, burn_war_epoch, burn_renewal_charges, burn_withered_epoch,
                    enlightenment_json, tradable, location, destroyed_epoch, version, updated_at,
                    guaranteed_min_grade
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, 1, ?24, ?25)",
                params![
                    row.item_id,
                    row.owner_char_id,
                    row.slot,
                    row.name,
                    row.grade,
                    appearance_id,
                    if row.identified { 1 } else { 0 },
                    row.primary_value,
                    row.secondary_value,
                    row.affixes_json,
                    row.gem_kind,
                    row.gem_level,
                    if row.potential_active { 1 } else { 0 },
                    row.activated_war_epoch,
                    row.extension_charges,
                    if row.burn_active { 1 } else { 0 },
                    row.burn_war_epoch,
                    row.burn_renewal_charges,
                    row.burn_withered_epoch,
                    row.enlightenment_json,
                    if row.tradable { 1 } else { 0 },
                    row.location,
                    row.destroyed_epoch,
                    now_unix_ms(),
                    row.guaranteed_min_grade
                ],
            )?;
            Ok(())
        })
    }

    pub fn get_equipment(&self, item_id: i64) -> Result<Option<EquipmentRow>, DbError> {
        self.with_conn(|conn| {
            let sql = format!(
                "SELECT {} FROM items_equipment WHERE item_id = ?1",
                crate::db::EQUIPMENT_SELECT_COLS
            );
            let row = conn
                .query_row(&sql, [item_id], crate::db::equipment_row_from_sql)
                .optional()?;
            Ok(row)
        })
    }

    /// Insert a newly acquired artifact inside an ACID transaction.
    pub fn tx_insert_artifact(&self, row: &ArtifactRow) -> Result<(), DbError> {
        self.with_immediate_tx(|tx| {
            tx.execute(
                "INSERT INTO character_artifacts (
                    item_id, owner_char_id, artifact_id, grade, charges, max_charges,
                    equipped_slot, locked_for_listing, consumed, tradable, version, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 1, ?11)",
                params![
                    row.item_id,
                    row.owner_char_id,
                    row.artifact_id,
                    row.grade,
                    row.charges,
                    row.max_charges,
                    row.equipped_slot,
                    if row.locked_for_listing { 1 } else { 0 },
                    if row.consumed { 1 } else { 0 },
                    if row.tradable { 1 } else { 0 },
                    now_unix_ms()
                ],
            )?;
            Ok(())
        })
    }

    pub fn get_artifact(&self, item_id: i64) -> Result<Option<ArtifactRow>, DbError> {
        self.with_conn(|conn| {
            let row = conn
                .query_row(
                    "SELECT item_id, owner_char_id, artifact_id, grade, charges, max_charges,
                            equipped_slot, locked_for_listing, consumed, tradable, version
                     FROM character_artifacts WHERE item_id = ?1",
                    [item_id],
                    |r| {
                        Ok(ArtifactRow {
                            item_id: r.get(0)?,
                            owner_char_id: r.get(1)?,
                            artifact_id: r.get(2)?,
                            grade: r.get(3)?,
                            charges: r.get(4)?,
                            max_charges: r.get(5)?,
                            equipped_slot: r.get(6)?,
                            locked_for_listing: r.get::<_, i64>(7)? != 0,
                            consumed: r.get::<_, i64>(8)? != 0,
                            tradable: r.get::<_, i64>(9)? != 0,
                            version: r.get(10)?,
                        })
                    },
                )
                .optional()?;
            Ok(row)
        })
    }

    /// ACID transaction: List an owned unequipped Grade A/S equipment onto the market.
    /// Locks `location = 'market_listing'` with optimistic version CAS.
    pub fn tx_list_equipment_on_market(
        &self,
        seller_char_id: i64,
        equip_id: i64,
        price_silver: i64,
    ) -> Result<i64, DbError> {
        if price_silver <= 0 {
            return Err(DbError::rejected(
                GameErrorCode::BadRequest,
                "listing price must be positive",
            ));
        }
        self.with_immediate_tx(|tx| {
            #[allow(clippy::type_complexity)]
            let row: Option<(i64, String, String, i64, String, i64, i64, i64, String, String)> = tx
                .query_row(
                    "SELECT owner_char_id, name, grade, tradable, location, version, identified, burn_active, slot, item_def_id
                     FROM items_equipment WHERE item_id = ?1",
                    [equip_id],
                    |r| {
                        Ok((
                            r.get(0)?,
                            r.get(1)?,
                            r.get(2)?,
                            r.get(3)?,
                            r.get(4)?,
                            r.get(5)?,
                            r.get(6)?,
                            r.get(7)?,
                            r.get(8)?,
                            r.get(9)?,
                        ))
                    },
                )
                .optional()?;
            let Some((owner, name, grade, tradable, location, ver, identified, burn_active, slot, item_def_id)) = row
            else {
                return Err(DbError::rejected(
                    GameErrorCode::ItemNotFound,
                    format!("equipment {equip_id} not found"),
                ));
            };
            if owner != seller_char_id {
                return Err(DbError::rejected(
                    GameErrorCode::ItemNotFound,
                    "seller does not own this equipment",
                ));
            }
            if identified == 0 {
                return Err(DbError::rejected(
                    GameErrorCode::ItemLockedInTrade,
                    format!("equipment '{name}' must be identified before trading"),
                ));
            }
            if burn_active != 0 {
                return Err(DbError::rejected(
                    GameErrorCode::ItemLockedInTrade,
                    format!("burning equipment '{name}' cannot be listed on market"),
                ));
            }
            let parsed_grade = parse_grade(&grade)?;
            if !parsed_grade.is_tradable() || tradable == 0 {
                return Err(DbError::rejected(
                    GameErrorCode::GradeBelowATradeForbidden,
                    format!("equipment '{name}' is Grade {grade}; only Grade Bing+ (丙/乙/甲) is tradable"),
                ));
            }
            let grade = grade_str(parsed_grade);
            if location != "bag" && location != "warehouse" {
                return Err(DbError::rejected(
                    GameErrorCode::ItemLockedInTrade,
                    format!("equipment cannot be listed from location '{location}'"),
                ));
            }

            let now = now_unix_ms();
            let updated = tx.execute(
                "UPDATE items_equipment
                 SET location = 'market_listing', version = version + 1, updated_at = ?1
                 WHERE item_id = ?2 AND owner_char_id = ?3 AND location IN ('bag', 'warehouse') AND version = ?4",
                params![now, equip_id, seller_char_id, ver],
            )?;
            if updated != 1 {
                return Err(DbError::rejected(
                    GameErrorCode::ItemLockedInTrade,
                    "concurrent modification detected while listing equipment",
                ));
            }

            let payload = format!(r#"{{"item_id":{equip_id},"name":"{name}","grade":"{grade}"}}"#);
            tx.execute(
                "INSERT INTO market_listings (seller_char_id, item_type, item_ref_id, item_payload_json, grade, price_silver, status, version, created_at, item_def_id, category, sub_category)
                 VALUES (?1, 'equipment', ?2, ?3, ?4, ?5, 'active', 1, ?6, ?7, 'equipment', ?8)",
                params![seller_char_id, equip_id, payload, grade, price_silver, now, item_def_id, slot],
            )?;
            let listing_id = tx.last_insert_rowid();
            write_audit(
                tx,
                "market_list_equipment",
                Some(seller_char_id),
                None,
                Some(equip_id),
                &format!(r#"{{"listing_id":{listing_id},"price":{price_silver}}}"#),
            )?;
            Ok(listing_id)
        })
    }

    /// ACID transaction: List an owned unequipped Grade A/S artifact onto the market.
    /// Mutually exclusive with `tx_recharge_artifact` on the same `item_id` via `BEGIN IMMEDIATE` + CAS!
    pub fn tx_list_artifact_on_market(
        &self,
        seller_char_id: i64,
        item_id: i64,
        price_silver: i64,
    ) -> Result<i64, DbError> {
        if price_silver <= 0 {
            return Err(DbError::rejected(
                GameErrorCode::BadRequest,
                "listing price must be positive",
            ));
        }
        self.with_immediate_tx(|tx| {
            #[allow(clippy::type_complexity)]
            let row: Option<(i64, String, String, Option<i64>, i64, i64, i64, i64, String)> = tx
                .query_row(
                    "SELECT owner_char_id, artifact_id, grade, equipped_slot, locked_for_listing, consumed, tradable, version, item_def_id
                     FROM character_artifacts WHERE item_id = ?1",
                    [item_id],
                    |r| {
                        Ok((
                            r.get(0)?,
                            r.get(1)?,
                            r.get(2)?,
                            r.get(3)?,
                            r.get(4)?,
                            r.get(5)?,
                            r.get(6)?,
                            r.get(7)?,
                            r.get(8)?,
                        ))
                    },
                )
                .optional()?;
            let Some((owner, art_id, grade, equipped_slot, locked, consumed, tradable, ver, raw_def_id)) = row
            else {
                return Err(DbError::rejected(
                    GameErrorCode::ItemNotFound,
                    format!("artifact {item_id} not found"),
                ));
            };
            if owner != seller_char_id {
                return Err(DbError::rejected(
                    GameErrorCode::ItemNotFound,
                    "seller does not own this artifact",
                ));
            }
            if consumed != 0 {
                return Err(DbError::rejected(
                    GameErrorCode::ItemNotFound,
                    "artifact was already consumed for recharge",
                ));
            }
            if locked != 0 || equipped_slot.is_some() {
                return Err(DbError::rejected(
                    GameErrorCode::ItemLockedInTrade,
                    "artifact is locked or currently equipped",
                ));
            }
            let parsed_grade = parse_grade(&grade)?;
            if !parsed_grade.is_tradable() || tradable == 0 {
                return Err(DbError::rejected(
                    GameErrorCode::GradeBelowATradeForbidden,
                    format!(
                        "artifact '{art_id}' is {}; only 丙/乙/甲 is tradable",
                        parsed_grade.zh_title()
                    ),
                ));
            }
            let grade = grade_str(parsed_grade);

            let now = now_unix_ms();
            let updated = tx.execute(
                "UPDATE character_artifacts
                 SET locked_for_listing = 1, version = version + 1, updated_at = ?1
                 WHERE item_id = ?2 AND owner_char_id = ?3 AND consumed = 0 AND locked_for_listing = 0 AND equipped_slot IS NULL AND version = ?4",
                params![now, item_id, seller_char_id, ver],
            )?;
            if updated != 1 {
                return Err(DbError::rejected(
                    GameErrorCode::ItemLockedInTrade,
                    "concurrent modification detected while listing artifact",
                ));
            }

            let resolved_def = if raw_def_id.is_empty() { art_id.as_str() } else { raw_def_id.as_str() };
            let payload = format!(r#"{{"item_id":{item_id},"artifact_id":"{art_id}","grade":"{grade}"}}"#);
            tx.execute(
                "INSERT INTO market_listings (seller_char_id, item_type, item_ref_id, item_payload_json, grade, price_silver, status, version, created_at, item_def_id, category, sub_category)
                 VALUES (?1, 'artifact', ?2, ?3, ?4, ?5, 'active', 1, ?6, ?7, 'artifact', '')",
                params![seller_char_id, item_id, payload, grade, price_silver, now, resolved_def],
            )?;
            let listing_id = tx.last_insert_rowid();
            write_audit(
                tx,
                "market_list_artifact",
                Some(seller_char_id),
                None,
                Some(item_id),
                &format!(r#"{{"listing_id":{listing_id},"price":{price_silver}}}"#),
            )?;
            Ok(listing_id)
        })
    }

    /// ACID transaction: Recharge `target_item_id` by consuming matching same-template `sacrifice_item_id`.
    /// Mutually exclusive with `tx_list_artifact_on_market(sacrifice_item_id)` via `BEGIN IMMEDIATE` + CAS!
    pub fn tx_recharge_artifact(
        &self,
        data: &GameData,
        char_id: i64,
        target_item_id: i64,
        sacrifice_item_id: i64,
    ) -> Result<i64, DbError> {
        if target_item_id == sacrifice_item_id {
            return Err(DbError::rejected(
                GameErrorCode::BadRequest,
                "cannot sacrifice an artifact into itself",
            ));
        }
        self.with_immediate_tx(|tx| {
            let load = |id: i64| -> Result<Option<ArtifactRow>, DbError> {
                Ok(tx
                    .query_row(
                        "SELECT item_id, owner_char_id, artifact_id, grade, charges, max_charges,
                                equipped_slot, locked_for_listing, consumed, tradable, version
                         FROM character_artifacts WHERE item_id = ?1",
                        [id],
                        |r| {
                            Ok(ArtifactRow {
                                item_id: r.get(0)?,
                                owner_char_id: r.get(1)?,
                                artifact_id: r.get(2)?,
                                grade: r.get(3)?,
                                charges: r.get(4)?,
                                max_charges: r.get(5)?,
                                equipped_slot: r.get(6)?,
                                locked_for_listing: r.get::<_, i64>(7)? != 0,
                                consumed: r.get::<_, i64>(8)? != 0,
                                tradable: r.get::<_, i64>(9)? != 0,
                                version: r.get(10)?,
                            })
                        },
                    )
                    .optional()?)
            };

            let target = load(target_item_id)?.ok_or_else(|| {
                DbError::rejected(GameErrorCode::ItemNotFound, "target artifact not found")
            })?;
            let sacrifice = load(sacrifice_item_id)?.ok_or_else(|| {
                DbError::rejected(GameErrorCode::ItemNotFound, "sacrifice artifact not found")
            })?;

            if target.owner_char_id != char_id || sacrifice.owner_char_id != char_id {
                return Err(DbError::rejected(
                    GameErrorCode::ItemNotFound,
                    "both artifacts must belong to actor",
                ));
            }
            if target.consumed || target.locked_for_listing {
                return Err(DbError::rejected(
                    GameErrorCode::ItemLockedInTrade,
                    "target artifact is locked or consumed",
                ));
            }
            if sacrifice.consumed {
                return Err(DbError::rejected(
                    GameErrorCode::ItemNotFound,
                    "sacrifice artifact already consumed",
                ));
            }
            if sacrifice.locked_for_listing || sacrifice.equipped_slot.is_some() {
                return Err(DbError::rejected(
                    GameErrorCode::ItemLockedInTrade,
                    "sacrifice artifact is locked in trade or equipped",
                ));
            }
            if target.artifact_id != sacrifice.artifact_id {
                return Err(DbError::rejected(
                    GameErrorCode::ArtifactMismatchForRecharge,
                    "sacrifice artifact template mismatch",
                ));
            }
            if target.charges >= target.max_charges {
                return Err(DbError::rejected(
                    GameErrorCode::ArtifactChargeFull,
                    "target artifact charges already full",
                ));
            }

            let gain = data
                .artifacts
                .recharge_by_grade
                .for_grade(parse_grade(&sacrifice.grade)?) as i64;
            let new_charges = (target.charges + gain).min(target.max_charges);
            let now = now_unix_ms();

            let consumed_rows = tx.execute(
                "UPDATE character_artifacts
                 SET consumed = 1, version = version + 1, updated_at = ?1
                 WHERE item_id = ?2 AND owner_char_id = ?3 AND consumed = 0 AND locked_for_listing = 0 AND version = ?4",
                params![now, sacrifice.item_id, char_id, sacrifice.version],
            )?;
            if consumed_rows != 1 {
                return Err(DbError::rejected(
                    GameErrorCode::ItemLockedInTrade,
                    "concurrent lock while consuming sacrifice artifact",
                ));
            }

            let target_rows = tx.execute(
                "UPDATE character_artifacts
                 SET charges = ?1, version = version + 1, updated_at = ?2
                 WHERE item_id = ?3 AND owner_char_id = ?4 AND consumed = 0 AND locked_for_listing = 0 AND version = ?5",
                params![new_charges, now, target.item_id, char_id, target.version],
            )?;
            if target_rows != 1 {
                return Err(DbError::rejected(
                    GameErrorCode::ItemLockedInTrade,
                    "concurrent lock while updating target artifact",
                ));
            }

            write_audit(
                tx,
                "artifact_recharged",
                Some(char_id),
                None,
                Some(target.item_id),
                &format!(
                    r#"{{"sacrifice_id":{},"gain":{},"new_charges":{}}}"#,
                    sacrifice.item_id, gain, new_charges
                ),
            )?;
            Ok(new_charges)
        })
    }

    /// ACID transaction: Atomically purchase an active Grade A/S market listing.
    /// Guarantees under arbitrary concurrent buyer contention that AT MOST 1 buyer succeeds,
    /// silver is strictly conserved (`buyer - price`, `seller + (price - tax)`), and ownership transfers once!
    pub fn tx_buy_market_listing(
        &self,
        buyer_char_id: i64,
        listing_id: i64,
        tax_pct: u8,
    ) -> Result<(i64, i64), DbError> {
        self.with_immediate_tx(|tx| {
            let listing: Option<MarketListingRow> = tx
                .query_row(
                    "SELECT listing_id, seller_char_id, item_type, item_ref_id, item_payload_json,
                            grade, price_silver, status, buyer_char_id, version
                     FROM market_listings WHERE listing_id = ?1",
                    [listing_id],
                    |r| {
                        Ok(MarketListingRow {
                            listing_id: r.get(0)?,
                            seller_char_id: r.get(1)?,
                            item_type: r.get(2)?,
                            item_ref_id: r.get(3)?,
                            item_payload_json: r.get(4)?,
                            grade: r.get(5)?,
                            price_silver: r.get(6)?,
                            status: r.get(7)?,
                            buyer_char_id: r.get(8)?,
                            version: r.get(9)?,
                        })
                    },
                )
                .optional()?;

            let Some(listing) = listing else {
                return Err(DbError::rejected(
                    GameErrorCode::ListingNotFound,
                    format!("listing {listing_id} not found"),
                ));
            };
            if listing.status != "active" {
                return Err(DbError::rejected(
                    GameErrorCode::ListingAlreadySold,
                    format!("listing {listing_id} is no longer active ({})", listing.status),
                ));
            }
            if listing.seller_char_id == buyer_char_id {
                return Err(DbError::rejected(
                    GameErrorCode::BadRequest,
                    "cannot purchase your own listing",
                ));
            }

            let now = now_unix_ms();
            // 1. Optimistic CAS claim on market_listings
            let claimed = tx.execute(
                "UPDATE market_listings
                 SET status = 'sold', buyer_char_id = ?1, version = version + 1, settled_at = ?2
                 WHERE listing_id = ?3 AND status = 'active' AND version = ?4",
                params![buyer_char_id, now, listing.listing_id, listing.version],
            )?;
            if claimed != 1 {
                return Err(DbError::rejected(
                    GameErrorCode::ListingAlreadySold,
                    "listing was already bought concurrently",
                ));
            }

            // 2. Atomic buyer silver deduction with balance check
            let debited = tx.execute(
                "UPDATE characters
                 SET silver = silver - ?1, version = version + 1
                 WHERE char_id = ?2 AND silver >= ?1",
                params![listing.price_silver, buyer_char_id],
            )?;
            if debited != 1 {
                return Err(DbError::rejected(
                    GameErrorCode::InsufficientCurrency,
                    "insufficient silver to purchase listing",
                ));
            }

            // 3. Seller credit (minus market tax)
            let tax = (listing.price_silver * tax_pct as i64) / 100;
            let seller_net = listing.price_silver - tax;
            tx.execute(
                "UPDATE characters SET silver = silver + ?1, version = version + 1 WHERE char_id = ?2",
                params![seller_net, listing.seller_char_id],
            )?;

            // 4. Transfer underlying asset ownership atomically
            match listing.item_type.as_str() {
                "equipment" => {
                    let moved = tx.execute(
                        "UPDATE items_equipment
                         SET owner_char_id = ?1, location = 'bag', version = version + 1, updated_at = ?2
                         WHERE item_id = ?3 AND owner_char_id = ?4 AND location = 'market_listing'",
                        params![buyer_char_id, now, listing.item_ref_id, listing.seller_char_id],
                    )?;
                    if moved != 1 {
                        return Err(DbError::rejected(
                            GameErrorCode::InternalError,
                            "equipment ownership transfer invariant violated",
                        ));
                    }
                }
                "artifact" => {
                    let moved = tx.execute(
                        "UPDATE character_artifacts
                         SET owner_char_id = ?1, locked_for_listing = 0, version = version + 1, updated_at = ?2
                         WHERE item_id = ?3 AND owner_char_id = ?4 AND locked_for_listing = 1 AND consumed = 0",
                        params![buyer_char_id, now, listing.item_ref_id, listing.seller_char_id],
                    )?;
                    if moved != 1 {
                        return Err(DbError::rejected(
                            GameErrorCode::InternalError,
                            "artifact ownership transfer invariant violated",
                        ));
                    }
                }
                "pet" => {
                    let moved = tx.execute(
                        "UPDATE character_pets
                         SET owner_char_id = ?1, loadout_slot = NULL, locked_for_listing = 0, version = version + 1, updated_at = ?2
                         WHERE pet_id = ?3 AND owner_char_id = ?4 AND locked_for_listing = 1",
                        params![buyer_char_id, now, listing.item_ref_id, listing.seller_char_id],
                    )?;
                    if moved != 1 {
                        return Err(DbError::rejected(
                            GameErrorCode::InternalError,
                            "pet ownership transfer invariant violated",
                        ));
                    }
                }
                "stack" => {
                    let v: serde_json::Value = serde_json::from_str(&listing.item_payload_json)?;
                    let item_kind = v["item_kind"].as_str().ok_or_else(|| {
                        DbError::rejected(GameErrorCode::InternalError, "missing stack item_kind")
                    })?;
                    let item_key = v["item_key"].as_str().ok_or_else(|| {
                        DbError::rejected(GameErrorCode::InternalError, "missing stack item_key")
                    })?;
                    let gol = v["grade_or_level"].as_str().ok_or_else(|| {
                        DbError::rejected(
                            GameErrorCode::InternalError,
                            "missing stack grade_or_level",
                        )
                    })?;
                    let count = v["count"].as_i64().unwrap_or(0);
                    if count <= 0 {
                        return Err(DbError::rejected(
                            GameErrorCode::InternalError,
                            "invalid stack count",
                        ));
                    }
                    tx.execute(
                        "INSERT INTO inventory_stacks (owner_char_id, item_kind, item_key, grade_or_level, count, tradable)
                         VALUES (?1, ?2, ?3, ?4, ?5, 1)
                         ON CONFLICT(owner_char_id, item_kind, item_key, grade_or_level)
                         DO UPDATE SET count = count + excluded.count",
                        params![buyer_char_id, item_kind, item_key, gol, count],
                    )?;
                }
                "jade" => {
                    let v: serde_json::Value = serde_json::from_str(&listing.item_payload_json)?;
                    let count = v["count"].as_i64().unwrap_or(1);
                    tx.execute(
                        "UPDATE characters
                         SET spirit_anchor_jades = spirit_anchor_jades + ?1, version = version + 1
                         WHERE char_id = ?2",
                        params![count, buyer_char_id],
                    )?;
                }
                other => {
                    return Err(DbError::rejected(
                        GameErrorCode::BadRequest,
                        format!("unsupported listing item_type '{other}'"),
                    ));
                }
            }

            write_audit(
                tx,
                "market_trade_settled",
                Some(buyer_char_id),
                Some(listing.seller_char_id),
                Some(listing.item_ref_id),
                &format!(
                    r#"{{"listing_id":{},"price":{},"tax":{},"net":{}}}"#,
                    listing.listing_id, listing.price_silver, tax, seller_net
                ),
            )?;
            Ok((seller_net, tax))
        })
    }

    /// ACID transaction: Consume 1 S-grade 「太虚定灵玉」 to extend a potential-activated gear by +1 war epoch
    /// (supports unlimited stacked renewals).
    pub fn tx_apply_spirit_anchor_jade(
        &self,
        char_id: i64,
        equip_id: i64,
    ) -> Result<i64, DbError> {
        self.with_immediate_tx(|tx| {
            let eq: Option<(i64, i64, String, i64, i64)> = tx
                .query_row(
                    "SELECT owner_char_id, potential_active, location, extension_charges, version
                     FROM items_equipment WHERE item_id = ?1",
                    [equip_id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
                )
                .optional()?;
            let Some((owner, pot_active, location, ext, ver)) = eq else {
                return Err(DbError::rejected(
                    GameErrorCode::ItemNotFound,
                    format!("equipment {equip_id} not found"),
                ));
            };
            if owner != char_id {
                return Err(DbError::rejected(
                    GameErrorCode::ItemNotFound,
                    "character does not own equipment",
                ));
            }
            if pot_active == 0 || location == "destroyed" {
                return Err(DbError::rejected(
                    GameErrorCode::NotPotentialEquipment,
                    "equipment is not potential-activated or already destroyed",
                ));
            }

            let dec = tx.execute(
                "UPDATE characters
                 SET spirit_anchor_jades = spirit_anchor_jades - 1, version = version + 1
                 WHERE char_id = ?1 AND spirit_anchor_jades >= 1",
                [char_id],
            )?;
            if dec != 1 {
                return Err(DbError::rejected(
                    GameErrorCode::InsufficientSpiritAnchorJade,
                    "no 太虚定灵玉 available",
                ));
            }

            let new_ext = ext + 1;
            let now = now_unix_ms();
            let upd = tx.execute(
                "UPDATE items_equipment
                 SET extension_charges = ?1, version = version + 1, updated_at = ?2
                 WHERE item_id = ?3 AND version = ?4",
                params![new_ext, now, equip_id, ver],
            )?;
            if upd != 1 {
                return Err(DbError::rejected(
                    GameErrorCode::ItemLockedInTrade,
                    "concurrent equipment modification during jade renewal",
                ));
            }

            write_audit(
                tx,
                "spirit_anchor_jade_applied",
                Some(char_id),
                None,
                Some(equip_id),
                &format!(r#"{{"extension_charges":{new_ext}}}"#),
            )?;
            Ok(new_ext)
        })
    }

    /// ACID & Idempotent post-guild-war settlement scanning ALL potential equipment across
    /// `equipped`, `bag`, `warehouse`, and `market_listing` (zero evasion!).
    pub fn tx_settle_war_epoch_potential(
        &self,
        war_epoch: u32,
    ) -> Result<WarPotentialSettlementSummary, DbError> {
        self.with_immediate_tx(|tx| {
            let existing_stage: Option<String> = tx
                .query_row(
                    "SELECT stage FROM war_epochs WHERE war_epoch = ?1",
                    [war_epoch as i64],
                    |r| r.get(0),
                )
                .optional()?;
            if existing_stage.as_deref() == Some("settled") {
                return Ok(WarPotentialSettlementSummary {
                    war_epoch,
                    already_settled: true,
                    destroyed_count: 0,
                    extended_count: 0,
                });
            }

            let mut stmt = tx.prepare(
                "SELECT item_id, owner_char_id, extension_charges, location, version
                 FROM items_equipment
                 WHERE potential_active = 1
                   AND location != 'destroyed'
                   AND COALESCE(activated_war_epoch, 0) <= ?1
                 ORDER BY item_id ASC",
            )?;
            let candidates: Vec<(i64, i64, i64, String, i64)> = stmt
                .query_map([war_epoch as i64], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            drop(stmt);

            let now = now_unix_ms();
            let mut destroyed_count = 0usize;
            let mut extended_count = 0usize;

            for (item_id, owner_char_id, ext, location, ver) in candidates {
                if ext > 0 {
                    tx.execute(
                        "UPDATE items_equipment
                         SET extension_charges = extension_charges - 1, version = version + 1, updated_at = ?1
                         WHERE item_id = ?2 AND version = ?3",
                        params![now, item_id, ver],
                    )?;
                    write_audit(
                        tx,
                        "war_potential_extended",
                        Some(owner_char_id),
                        None,
                        Some(item_id),
                        &format!(r#"{{"war_epoch":{war_epoch},"remaining_extensions":{}}}"#, ext - 1),
                    )?;
                    extended_count += 1;
                } else {
                    tx.execute(
                        "UPDATE items_equipment
                         SET location = 'destroyed', destroyed_epoch = ?1, enlightenment_json = NULL,
                             version = version + 1, updated_at = ?2
                         WHERE item_id = ?3 AND version = ?4",
                        params![war_epoch as i64, now, item_id, ver],
                    )?;
                    if location == "market_listing" {
                        tx.execute(
                            "UPDATE market_listings
                             SET status = 'destroyed', version = version + 1, settled_at = ?1
                             WHERE item_type = 'equipment' AND item_ref_id = ?2 AND status = 'active'",
                            params![now, item_id],
                        )?;
                    }
                    write_audit(
                        tx,
                        "war_potential_destroyed",
                        Some(owner_char_id),
                        None,
                        Some(item_id),
                        &format!(r#"{{"war_epoch":{war_epoch},"prev_location":"{location}"}}"#),
                    )?;
                    destroyed_count += 1;
                }
            }

            let _ = crate::equip_forge::settle_war_epoch_burned_equipment_in_tx(tx, war_epoch, now)?;

            tx.execute(
                "INSERT INTO war_epochs (war_epoch, stage, started_at, settled_at)
                 VALUES (?1, 'settled', ?2, ?2)
                 ON CONFLICT(war_epoch) DO UPDATE SET stage = 'settled', settled_at = ?2",
                params![war_epoch as i64, now],
            )?;

            Ok(WarPotentialSettlementSummary {
                war_epoch,
                already_settled: false,
                destroyed_count,
                extended_count,
            })
        })
    }

    pub fn count_audit_logs(&self, action_type: Option<&str>) -> Result<i64, DbError> {
        self.with_conn(|conn| {
            let count = match action_type {
                Some(act) => conn.query_row(
                    "SELECT COUNT(1) FROM audit_logs WHERE action_type = ?1",
                    [act],
                    |r| r.get(0),
                )?,
                None => conn.query_row("SELECT COUNT(1) FROM audit_logs", [], |r| r.get(0))?,
            };
            Ok(count)
        })
    }
}
