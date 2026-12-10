//! Salted SHA-256 account authentication, class-selection character creation (6 base-1 core skills +
//! 6 tactical build points + C-grade starter gear/artifacts/pet), and live authoritative `CharSnapshot`
//! recalculation & persistence.

use std::sync::atomic::{AtomicU64, Ordering};

use game_core::battle::replay::bytes_to_hex;
use game_core::{
    activate_potential, compute_character_stats, generate_equipment, generate_pet,
    resolve_enlightenment_preview, roll_enlightenment_preview, sha256, socket_gem,
    wash_pet_aptitude, ArtifactInstance, DeterministicRng, EnlightenmentStoneInventory,
    EquipmentInstance, GemInventory, GradeWeights, PetInstance, SkillBuild,
};
use game_data::{
    ClassId, EnlightenmentSchool, EquipSlot, GameData, GemKind, Grade, MedicineCategory,
};
use rusqlite::{params, OptionalExtension};
use shared_proto::{
    ArtifactSlotSnapshot, CharSnapshot, DailyQuotaEntry, EquipSnapshot, GameErrorCode, GemStack,
    MedicineStack, PetSnapshot, TalentAllocation,
};

use crate::db::{grade_str, now_unix_ms, parse_grade, Database, DbError};

static NEXT_GENERATED_ID: AtomicU64 = AtomicU64::new(100_000);

fn next_entity_id() -> u64 {
    NEXT_GENERATED_ID.fetch_add(1, Ordering::Relaxed)
}

pub fn class_id_to_str(cid: ClassId) -> &'static str {
    match cid {
        ClassId::Lingxu => "lingxu",
        ClassId::Tianjian => "tianjian",
        ClassId::Xuanlei => "xuanlei",
        ClassId::Jishi => "jishi",
    }
}

pub fn parse_class_id(s: &str) -> Result<ClassId, DbError> {
    match s {
        "lingxu" => Ok(ClassId::Lingxu),
        "tianjian" => Ok(ClassId::Tianjian),
        "xuanlei" => Ok(ClassId::Xuanlei),
        "jishi" => Ok(ClassId::Jishi),
        other => Err(DbError::rejected(
            GameErrorCode::BadRequest,
            format!("unknown class_id '{other}'"),
        )),
    }
}

pub fn equip_slot_to_str(slot: EquipSlot) -> &'static str {
    match slot {
        EquipSlot::Weapon => "weapon",
        EquipSlot::Helmet => "helmet",
        EquipSlot::Armor => "armor",
        EquipSlot::Necklace => "necklace",
        EquipSlot::Belt => "belt",
        EquipSlot::Boots => "boots",
    }
}

pub fn parse_equip_slot(s: &str) -> Result<EquipSlot, DbError> {
    match s {
        "weapon" => Ok(EquipSlot::Weapon),
        "helmet" => Ok(EquipSlot::Helmet),
        "armor" => Ok(EquipSlot::Armor),
        "necklace" => Ok(EquipSlot::Necklace),
        "belt" => Ok(EquipSlot::Belt),
        "boots" => Ok(EquipSlot::Boots),
        other => Err(DbError::rejected(
            GameErrorCode::BadRequest,
            format!("unknown equip slot '{other}'"),
        )),
    }
}

pub fn gem_kind_to_str(kind: GemKind) -> &'static str {
    match kind {
        GemKind::Chiyang => "chiyang",
        GemKind::Xuanling => "xuanling",
        GemKind::Xuantie => "xuantie",
        GemKind::Biyu => "biyu",
        GemKind::Liufeng => "liufeng",
        GemKind::Changsheng => "changsheng",
    }
}

pub fn enlightenment_school_to_str(school: EnlightenmentSchool) -> &'static str {
    match school {
        EnlightenmentSchool::Yanyang => "yanyang",
        EnlightenmentSchool::Jifeng => "jifeng",
        EnlightenmentSchool::Qinglian => "qinglian",
        EnlightenmentSchool::Youming => "youming",
    }
}

pub fn parse_gem_kind(s: &str) -> Result<GemKind, DbError> {
    match s {
        "chiyang" => Ok(GemKind::Chiyang),
        "xuanling" => Ok(GemKind::Xuanling),
        "xuantie" => Ok(GemKind::Xuantie),
        "biyu" => Ok(GemKind::Biyu),
        "liufeng" => Ok(GemKind::Liufeng),
        "changsheng" => Ok(GemKind::Changsheng),
        other => Err(DbError::rejected(
            GameErrorCode::BadRequest,
            format!("unknown gem kind '{other}'"),
        )),
    }
}

/// Stretched salted SHA-256 password hash (`salt_hex$digest_hex`, 2048 rounds, zero extra deps).
pub fn hash_password(username: &str, password: &str) -> String {
    let salt_seed = format!("xianmeng_salt:{username}:{}", now_unix_ms());
    let salt_bytes = sha256(salt_seed.as_bytes());
    let salt_hex = bytes_to_hex(&salt_bytes[..12]);
    let digest = stretch_password_hash(&salt_hex, password);
    format!("{salt_hex}${digest}")
}

pub fn verify_password(stored: &str, password: &str) -> bool {
    let Some((salt_hex, expected_hex)) = stored.split_once('$') else {
        return false;
    };
    let actual = stretch_password_hash(salt_hex, password);
    constant_time_eq(actual.as_bytes(), expected_hex.as_bytes())
}

fn stretch_password_hash(salt_hex: &str, password: &str) -> String {
    let mut buf = Vec::with_capacity(salt_hex.len() + password.len() + 32);
    buf.extend_from_slice(salt_hex.as_bytes());
    buf.push(b':');
    buf.extend_from_slice(password.as_bytes());
    let mut state = sha256(&buf);
    for _ in 0..2048 {
        let mut next = [0u8; 64];
        next[..32].copy_from_slice(&state);
        let pbytes = password.as_bytes();
        let copy_len = pbytes.len().min(32);
        next[32..32 + copy_len].copy_from_slice(&pbytes[..copy_len]);
        state = sha256(&next);
    }
    bytes_to_hex(&state)
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Authoritative account & character service backed by SQLite WAL + `game-core`.
pub struct AuthCharService;

impl AuthCharService {
    /// Register a new account with salted stretched SHA-256 password hash.
    pub fn register(db: &Database, username: &str, password: &str) -> Result<u64, DbError> {
        let username = username.trim();
        if username.is_empty() || username.len() > 32 || password.is_empty() {
            return Err(DbError::rejected(
                GameErrorCode::AuthFailed,
                "invalid username or empty password",
            ));
        }
        let pw_hash = hash_password(username, password);
        db.with_immediate_tx(|tx| {
            let exists: i64 = tx.query_row(
                "SELECT COUNT(1) FROM accounts WHERE username = ?1",
                [username],
                |r| r.get(0),
            )?;
            if exists > 0 {
                return Err(DbError::rejected(
                    GameErrorCode::CharacterAlreadyExists,
                    format!("username '{username}' already registered"),
                ));
            }
            tx.execute(
                "INSERT INTO accounts (username, password_hash, created_at) VALUES (?1, ?2, ?3)",
                params![username, pw_hash, now_unix_ms()],
            )?;
            Ok(tx.last_insert_rowid() as u64)
        })
    }

    /// Authenticate an account. When `allow_auto_register` is true (dev/fleet testing), unknown
    /// usernames with non-empty passwords are registered on first login.
    pub fn login(
        db: &Database,
        username: &str,
        password: &str,
        allow_auto_register: bool,
    ) -> Result<(u64, Option<u64>), DbError> {
        let username = username.trim();
        if username.is_empty() || password.is_empty() {
            return Err(DbError::rejected(
                GameErrorCode::AuthFailed,
                "empty username or password",
            ));
        }
        let row: Option<(i64, String)> = db.with_conn(|conn| {
            Ok(conn
                .query_row(
                    "SELECT account_id, password_hash FROM accounts WHERE username = ?1",
                    [username],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?)
        })?;

        let account_id = match row {
            Some((acc_id, stored_hash)) => {
                if !verify_password(&stored_hash, password) {
                    return Err(DbError::rejected(
                        GameErrorCode::AuthFailed,
                        "invalid password",
                    ));
                }
                acc_id as u64
            }
            None if allow_auto_register => Self::register(db, username, password)?,
            None => {
                return Err(DbError::rejected(
                    GameErrorCode::AuthFailed,
                    "account not found",
                ));
            }
        };

        let char_id: Option<i64> = db.with_conn(|conn| {
            Ok(conn
                .query_row(
                    "SELECT char_id FROM characters WHERE account_id = ?1",
                    [account_id as i64],
                    |r| r.get(0),
                )
                .optional()?)
        })?;
        Ok((account_id, char_id.map(|c| c as u64)))
    }

    /// Create a character for `account_id`, choosing one of the 4 classes (6 base-1 core skills +
    /// 6 tactical build points) and granting a bound C-grade starter kit (6-slot gear + 2 C artifacts
    /// + 1 starter `云灵团` pet + starter C medicines).
    pub fn create_character(
        db: &Database,
        data: &GameData,
        account_id: u64,
        char_name: &str,
        class_id: ClassId,
    ) -> Result<(u64, CharSnapshot), DbError> {
        let char_name = char_name.trim();
        if char_name.is_empty() || char_name.len() > 32 {
            return Err(DbError::rejected(
                GameErrorCode::BadRequest,
                "character name must be 1..=32 bytes",
            ));
        }

        let char_id = db.with_immediate_tx(|tx| {
            let existing: i64 = tx.query_row(
                "SELECT COUNT(1) FROM characters WHERE account_id = ?1",
                [account_id as i64],
                |r| r.get(0),
            )?;
            if existing > 0 {
                return Err(DbError::rejected(
                    GameErrorCode::CharacterAlreadyExists,
                    "account already has a character",
                ));
            }

            let now = now_unix_ms();
            tx.execute(
                "INSERT INTO characters (account_id, name, class_id, talents_json, map_id, pos_x, pos_y, silver, created_at)
                 VALUES (?1, ?2, ?3, '[]', 'M01', 10, 10, 100000, ?4)",
                params![account_id as i64, char_name, class_id_to_str(class_id), now],
            )
            .map_err(|_| {
                DbError::rejected(
                    GameErrorCode::CharacterAlreadyExists,
                    format!("character name '{char_name}' is already taken"),
                )
            })?;
            let cid = tx.last_insert_rowid();

            // Deterministic starter kit RNG seeded by char_id
            let mut rng = DeterministicRng::new((cid as u64).wrapping_mul(0x9E37_79B9) ^ 0x51A7);

            // 1. Grant & auto-equip full 6-slot C-grade bound starter gear
            for slot in EquipSlot::all() {
                let item_id = next_entity_id();
                let mut eq = generate_equipment(data, item_id, slot, Grade::C, &mut rng)
                    .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;
                eq.equipped = true;
                let affixes_json = serde_json::to_string(&eq.affixes)?;
                tx.execute(
                    "INSERT INTO items_equipment (
                        item_id, owner_char_id, slot, name, grade, primary_value, secondary_value,
                        affixes_json, gem_kind, gem_level, potential_active, activated_war_epoch,
                        extension_charges, enlightenment_json, tradable, location, version, updated_at
                     ) VALUES (?1, ?2, ?3, ?4, 'C', ?5, ?6, ?7, NULL, 0, 0, NULL, 0, NULL, 0, 'equipped', 1, ?8)",
                    params![
                        item_id as i64,
                        cid,
                        equip_slot_to_str(slot),
                        eq.name,
                        eq.primary_value as i64,
                        eq.secondary_value as i64,
                        affixes_json,
                        now
                    ],
                )?;
            }

            // 2. Grant 2 starter C-grade tactical artifacts (equipped in slots 0 & 1 with initial charges)
            for (slot_idx, art_id) in ["art_chengfeng_seal", "art_hanyu_pendant"]
                .into_iter()
                .enumerate()
            {
                let item_id = next_entity_id();
                let inst = ArtifactInstance::new(data, item_id, art_id, Grade::C, 4)
                    .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;
                tx.execute(
                    "INSERT INTO character_artifacts (
                        item_id, owner_char_id, artifact_id, grade, charges, max_charges,
                        equipped_slot, locked_for_listing, consumed, tradable, version, updated_at
                     ) VALUES (?1, ?2, ?3, 'C', ?4, ?5, ?6, 0, 0, 0, 1, ?7)",
                    params![
                        item_id as i64,
                        cid,
                        inst.artifact_id,
                        inst.charges as i64,
                        inst.max_charges as i64,
                        slot_idx as i64,
                        now
                    ],
                )?;
            }

            // 3. Grant 1 starter C-grade 云灵团 pet in loadout slot 0
            let pet_id = next_entity_id();
            let pet = generate_pet(data, pet_id, "pet_yunling", Grade::C, &mut rng)
                .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;
            let traits_json = serde_json::to_string(&pet.traits)?;
            tx.execute(
                "INSERT INTO character_pets (
                    pet_id, owner_char_id, archetype_id, name, role, grade, aptitude,
                    traits_json, loadout_slot, locked_for_listing, tradable, version, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, 'speed_support', 'C', ?5, ?6, 0, 0, 0, 1, ?7)",
                params![
                    pet_id as i64,
                    cid,
                    pet.archetype_id,
                    pet.name,
                    pet.aptitude as i64,
                    traits_json,
                    now
                ],
            )?;

            // 4. Grant starter C-grade medicines (回血 + 回蓝)
            for med_id in ["med_heal_c", "med_mp_c"] {
                tx.execute(
                    "INSERT INTO inventory_stacks (owner_char_id, item_kind, item_key, grade_or_level, count, tradable)
                     VALUES (?1, 'medicine', ?2, 'C', 10, 0)",
                    params![cid, med_id],
                )?;
            }

            tx.execute(
                "INSERT INTO audit_logs (action_type, actor_char_id, entity_id, detail_json, created_at)
                 VALUES ('char_created_with_starter', ?1, ?1, ?2, ?3)",
                params![cid, format!(r#"{{"class":"{}"}}"#, class_id_to_str(class_id)), now],
            )?;

            Ok(cid as u64)
        })?;

        let snap = Self::build_char_snapshot(db, data, char_id)?;
        Ok((char_id, snap))
    }

    /// Validate and persist a player's 6-point tactical specialization build (`SkillBuild`),
    /// returning the immediately recalculated `CharSnapshot` (including newly unlocked branch skills!).
    pub fn allocate_talents(
        db: &Database,
        data: &GameData,
        char_id: u64,
        allocations: &[TalentAllocation],
    ) -> Result<CharSnapshot, DbError> {
        let ch = db
            .get_character(char_id as i64)?
            .ok_or_else(|| DbError::rejected(GameErrorCode::CharacterNotFound, "character not found"))?;
        let class_id = parse_class_id(&ch.class_id)?;
        let build = SkillBuild::validate_and_create(data, class_id, allocations)
            .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;
        let talents_json = serde_json::to_string(&build.to_allocations())?;

        db.with_immediate_tx(|tx| {
            tx.execute(
                "UPDATE characters SET talents_json = ?1, version = version + 1 WHERE char_id = ?2",
                params![talents_json, char_id as i64],
            )?;
            Ok(())
        })?;

        Self::build_char_snapshot(db, data, char_id)
    }

    /// Socket a gem into an owned equipment piece via `game_core::socket_gem` (enforcing the strict
    /// 6-level safe gate!), persist to SQLite, and return the immediately recalculated `CharSnapshot`.
    pub fn socket_gem_and_sync(
        db: &Database,
        data: &GameData,
        char_id: u64,
        equip_id: u64,
        gem_kind: GemKind,
        target_level: u8,
    ) -> Result<CharSnapshot, DbError> {
        db.with_immediate_tx(|tx| {
            let eq_row = load_equipment_in_tx(tx, equip_id as i64)?.ok_or_else(|| {
                DbError::rejected(GameErrorCode::ItemNotFound, "equipment not found")
            })?;
            if eq_row.owner_char_id != char_id as i64 || eq_row.location == "destroyed" {
                return Err(DbError::rejected(
                    GameErrorCode::ItemNotFound,
                    "equipment not owned or destroyed",
                ));
            }
            let mut inst = row_to_equip_instance(&eq_row)?;
            let kind_str = gem_kind_to_str(gem_kind);
            let lvl_str = target_level.to_string();
            let stock: i64 = tx
                .query_row(
                    "SELECT count FROM inventory_stacks
                     WHERE owner_char_id = ?1 AND item_kind = 'gem' AND item_key = ?2 AND grade_or_level = ?3",
                    params![char_id as i64, kind_str, lvl_str],
                    |r| r.get(0),
                )
                .optional()?
                .unwrap_or(0);

            let mut inv = GemInventory::new();
            if stock > 0 {
                inv.add(gem_kind, target_level, stock as u32);
            }
            socket_gem(data, &mut inst, &mut inv, gem_kind, target_level)
                .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;

            // Persist decremented gem stack and updated equipment gem
            let remaining = inv.count(gem_kind, target_level) as i64;
            tx.execute(
                "UPDATE inventory_stacks SET count = ?1
                 WHERE owner_char_id = ?2 AND item_kind = 'gem' AND item_key = ?3 AND grade_or_level = ?4",
                params![remaining, char_id as i64, kind_str, lvl_str],
            )?;
            tx.execute(
                "UPDATE items_equipment SET gem_kind = ?1, gem_level = ?2, version = version + 1, updated_at = ?3
                 WHERE item_id = ?4 AND version = ?5",
                params![
                    inst.gem_kind.map(gem_kind_to_str),
                    inst.gem_level as i64,
                    now_unix_ms(),
                    equip_id as i64,
                    eq_row.version
                ],
            )?;
            Ok(())
        })?;

        Self::build_char_snapshot(db, data, char_id)
    }

    /// Irreversibly activate Potential on an owned equipment piece (`confirmed = true`), persist,
    /// and return recalculated `CharSnapshot`.
    pub fn activate_potential_and_sync(
        db: &Database,
        data: &GameData,
        char_id: u64,
        equip_id: u64,
        confirmed: bool,
        current_war_epoch: u32,
    ) -> Result<CharSnapshot, DbError> {
        db.with_immediate_tx(|tx| {
            let eq_row = load_equipment_in_tx(tx, equip_id as i64)?.ok_or_else(|| {
                DbError::rejected(GameErrorCode::ItemNotFound, "equipment not found")
            })?;
            if eq_row.owner_char_id != char_id as i64 || eq_row.location == "destroyed" {
                return Err(DbError::rejected(
                    GameErrorCode::ItemNotFound,
                    "equipment not owned or destroyed",
                ));
            }
            let mut inst = row_to_equip_instance(&eq_row)?;
            activate_potential(data, &mut inst, current_war_epoch, confirmed)
                .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;

            tx.execute(
                "UPDATE items_equipment
                 SET potential_active = 1, activated_war_epoch = ?1, version = version + 1, updated_at = ?2
                 WHERE item_id = ?3 AND version = ?4",
                params![
                    current_war_epoch as i64,
                    now_unix_ms(),
                    equip_id as i64,
                    eq_row.version
                ],
            )?;
            Ok(())
        })?;

        Self::build_char_snapshot(db, data, char_id)
    }

    /// Equip an owned equipment piece from bag (swapping any currently equipped piece in the same slot
    /// back to bag) and return the immediately recalculated `CharSnapshot`.
    pub fn equip_item_and_sync(
        db: &Database,
        data: &GameData,
        char_id: u64,
        item_id: u64,
    ) -> Result<CharSnapshot, DbError> {
        db.with_immediate_tx(|tx| {
            let eq_row = load_equipment_in_tx(tx, item_id as i64)?.ok_or_else(|| {
                DbError::rejected(GameErrorCode::ItemNotFound, "equipment not found")
            })?;
            if eq_row.owner_char_id != char_id as i64 || eq_row.location == "destroyed" {
                return Err(DbError::rejected(
                    GameErrorCode::ItemNotFound,
                    "equipment not owned or destroyed",
                ));
            }
            if eq_row.location == "market_listing" {
                return Err(DbError::rejected(
                    GameErrorCode::ItemLockedInTrade,
                    "equipment is locked in market listing",
                ));
            }
            let now = now_unix_ms();
            tx.execute(
                "UPDATE items_equipment
                 SET location = 'bag', version = version + 1, updated_at = ?1
                 WHERE owner_char_id = ?2 AND slot = ?3 AND location = 'equipped' AND item_id != ?4",
                params![now, char_id as i64, eq_row.slot, item_id as i64],
            )?;
            tx.execute(
                "UPDATE items_equipment
                 SET location = 'equipped', version = version + 1, updated_at = ?1
                 WHERE item_id = ?2 AND version = ?3",
                params![now, item_id as i64, eq_row.version],
            )?;
            Ok(())
        })?;

        Self::build_char_snapshot(db, data, char_id)
    }

    /// Grant enlightenment stone stack to a character (`item_kind = 'enlightenment_stone'`).
    pub fn grant_enlightenment_stones(
        db: &Database,
        char_id: u64,
        school: EnlightenmentSchool,
        grade: Grade,
        count: u32,
    ) -> Result<(), DbError> {
        let tradable = if grade.is_tradable() { 1 } else { 0 };
        let key = enlightenment_school_to_str(school);
        let gstr = grade_str(grade);
        db.with_immediate_tx(|tx| {
            tx.execute(
                "INSERT INTO inventory_stacks (owner_char_id, item_kind, item_key, grade_or_level, count, tradable)
                 VALUES (?1, 'enlightenment_stone', ?2, ?3, ?4, ?5)
                 ON CONFLICT(owner_char_id, item_kind, item_key, grade_or_level)
                 DO UPDATE SET count = count + excluded.count",
                params![char_id as i64, key, gstr, count as i64, tradable],
            )?;
            Ok(())
        })
    }

    /// Consume 1 enlightenment stone, roll & apply enlightenment on `equip_id`, and return fresh `CharSnapshot`.
    pub fn enlighten_equip_and_sync(
        db: &Database,
        data: &GameData,
        char_id: u64,
        equip_id: u64,
        school: EnlightenmentSchool,
        stone_grade: Grade,
    ) -> Result<CharSnapshot, DbError> {
        let key = enlightenment_school_to_str(school);
        let gstr = grade_str(stone_grade);
        db.with_immediate_tx(|tx| {
            let eq_row = load_equipment_in_tx(tx, equip_id as i64)?.ok_or_else(|| {
                DbError::rejected(GameErrorCode::ItemNotFound, "equipment not found")
            })?;
            if eq_row.owner_char_id != char_id as i64 || eq_row.location == "destroyed" {
                return Err(DbError::rejected(
                    GameErrorCode::ItemNotFound,
                    "equipment not owned or destroyed",
                ));
            }
            let stock: i64 = tx
                .query_row(
                    "SELECT count FROM inventory_stacks
                     WHERE owner_char_id = ?1 AND item_kind = 'enlightenment_stone'
                       AND item_key = ?2 AND grade_or_level = ?3",
                    params![char_id as i64, key, gstr],
                    |r| r.get(0),
                )
                .optional()?
                .unwrap_or(0);
            if stock <= 0 {
                return Err(DbError::rejected(
                    GameErrorCode::InsufficientEnlightenmentStone,
                    format!("点化灵石不足：缺少 {gstr} 级 {key} 点化灵石"),
                ));
            }
            let mut inst = row_to_equip_instance(&eq_row)?;
            let mut inv = EnlightenmentStoneInventory::new();
            inv.add(school, stone_grade, stock as u32);
            let mut rng = DeterministicRng::new(
                (now_unix_ms() as u64) ^ equip_id.wrapping_mul(0x9e37_79b9),
            );
            let roll = roll_enlightenment_preview(data, &inst, &mut inv, school, stone_grade, &mut rng)
                .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;
            resolve_enlightenment_preview(&mut inst, roll, true)
                .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;

            tx.execute(
                "UPDATE inventory_stacks SET count = count - 1
                 WHERE owner_char_id = ?1 AND item_kind = 'enlightenment_stone'
                   AND item_key = ?2 AND grade_or_level = ?3",
                params![char_id as i64, key, gstr],
            )?;
            let enl_json = serde_json::to_string(&inst.enlightenment)?;
            tx.execute(
                "UPDATE items_equipment
                 SET enlightenment_json = ?1, version = version + 1, updated_at = ?2
                 WHERE item_id = ?3 AND version = ?4",
                params![enl_json, now_unix_ms(), equip_id as i64, eq_row.version],
            )?;
            Ok(())
        })?;
        Self::build_char_snapshot(db, data, char_id)
    }

    /// Equip an owned artifact into slot `0..10` (enforcing max 10 slots & unique `artifact_id` equipped).
    pub fn equip_artifact_and_sync(
        db: &Database,
        data: &GameData,
        char_id: u64,
        item_id: u64,
        slot_idx: u8,
    ) -> Result<CharSnapshot, DbError> {
        if usize::from(slot_idx) >= data.artifacts.max_equipped {
            return Err(DbError::rejected(
                GameErrorCode::ArtifactSlotLimitReached,
                format!("法器槽位须为 0..{}", data.artifacts.max_equipped),
            ));
        }
        db.with_immediate_tx(|tx| {
            let (owner, art_id, consumed, locked, version): (i64, String, i64, i64, i64) = tx
                .query_row(
                    "SELECT owner_char_id, artifact_id, consumed, locked_for_listing, version
                     FROM character_artifacts WHERE item_id = ?1",
                    [item_id as i64],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
                )
                .optional()?
                .ok_or_else(|| DbError::rejected(GameErrorCode::ItemNotFound, "artifact not found"))?;
            if owner != char_id as i64 || consumed != 0 {
                return Err(DbError::rejected(GameErrorCode::ItemNotFound, "artifact not owned or consumed"));
            }
            if locked != 0 {
                return Err(DbError::rejected(GameErrorCode::ItemLockedInTrade, "artifact locked in market"));
            }
            // Reject duplicate template already equipped in a DIFFERENT slot
            let dup: i64 = tx.query_row(
                "SELECT COUNT(1) FROM character_artifacts
                 WHERE owner_char_id = ?1 AND artifact_id = ?2 AND consumed = 0
                   AND equipped_slot IS NOT NULL AND equipped_slot != ?3 AND item_id != ?4",
                params![char_id as i64, art_id, slot_idx as i64, item_id as i64],
                |r| r.get(0),
            )?;
            if dup > 0 {
                return Err(DbError::rejected(
                    GameErrorCode::DuplicateArtifactEquipped,
                    format!("已装备同名法器 '{art_id}'，不可重复佩戴"),
                ));
            }
            // Unequip whatever currently sits in `slot_idx`
            tx.execute(
                "UPDATE character_artifacts SET equipped_slot = NULL, version = version + 1
                 WHERE owner_char_id = ?1 AND equipped_slot = ?2 AND item_id != ?3",
                params![char_id as i64, slot_idx as i64, item_id as i64],
            )?;
            tx.execute(
                "UPDATE character_artifacts SET equipped_slot = ?1, version = version + 1
                 WHERE item_id = ?2 AND version = ?3",
                params![slot_idx as i64, item_id as i64, version],
            )?;
            Ok(())
        })?;
        Self::build_char_snapshot(db, data, char_id)
    }

    /// Unequip whichever artifact sits in `slot_idx`.
    pub fn unequip_artifact_and_sync(
        db: &Database,
        data: &GameData,
        char_id: u64,
        slot_idx: u8,
    ) -> Result<CharSnapshot, DbError> {
        db.with_immediate_tx(|tx| {
            tx.execute(
                "UPDATE character_artifacts SET equipped_slot = NULL, version = version + 1
                 WHERE owner_char_id = ?1 AND equipped_slot = ?2",
                params![char_id as i64, slot_idx as i64],
            )?;
            Ok(())
        })?;
        Self::build_char_snapshot(db, data, char_id)
    }

    /// Recharge equipped artifact at `target_slot_idx` by sacrificing matching same-template `sacrifice_item_id`.
    pub fn recharge_artifact_slot_and_sync(
        db: &Database,
        data: &GameData,
        char_id: u64,
        target_slot_idx: u8,
        sacrifice_item_id: u64,
    ) -> Result<CharSnapshot, DbError> {
        let target_item_id: i64 = db.with_conn(|conn| {
            conn.query_row(
                "SELECT item_id FROM character_artifacts
                 WHERE owner_char_id = ?1 AND equipped_slot = ?2 AND consumed = 0",
                params![char_id as i64, target_slot_idx as i64],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| {
                DbError::rejected(
                    GameErrorCode::ItemNotFound,
                    format!("法器槽位 {target_slot_idx} 为空，无法充能"),
                )
            })
        })?;
        db.tx_recharge_artifact(data, char_id as i64, target_item_id, sacrifice_item_id as i64)?;
        Self::build_char_snapshot(db, data, char_id)
    }

    /// Synthesize `synth_ratio` (2) gems of `source_level` into 1 gem of `source_level + 1` in SQLite.
    pub fn synth_gem_and_sync(
        db: &Database,
        data: &GameData,
        char_id: u64,
        gem_kind: GemKind,
        source_level: u8,
    ) -> Result<CharSnapshot, DbError> {
        if source_level == 0 || source_level >= data.gems.max_potential_level {
            return Err(DbError::rejected(
                GameErrorCode::MaxGemLevelReached,
                format!("无法合成 {source_level} 级宝石（上限 {} 级）", data.gems.max_potential_level),
            ));
        }
        let ratio = data.gems.synth_ratio as i64;
        let next_level = source_level + 1;
        let kind_str = gem_kind_to_str(gem_kind);
        let tradable = if next_level >= data.gems.tradable_min_level { 1 } else { 0 };
        db.with_immediate_tx(|tx| {
            let have: i64 = tx
                .query_row(
                    "SELECT count FROM inventory_stacks
                     WHERE owner_char_id = ?1 AND item_kind = 'gem' AND item_key = ?2 AND grade_or_level = ?3",
                    params![char_id as i64, kind_str, source_level.to_string()],
                    |r| r.get(0),
                )
                .optional()?
                .unwrap_or(0);
            if have < ratio {
                return Err(DbError::rejected(
                    GameErrorCode::InsufficientGems,
                    format!("合成需要 {ratio} 颗 {source_level} 级 {kind_str}，当前仅 {have} 颗"),
                ));
            }
            tx.execute(
                "UPDATE inventory_stacks SET count = count - ?1
                 WHERE owner_char_id = ?2 AND item_kind = 'gem' AND item_key = ?3 AND grade_or_level = ?4",
                params![ratio, char_id as i64, kind_str, source_level.to_string()],
            )?;
            tx.execute(
                "INSERT INTO inventory_stacks (owner_char_id, item_kind, item_key, grade_or_level, count, tradable)
                 VALUES (?1, 'gem', ?2, ?3, 1, ?4)
                 ON CONFLICT(owner_char_id, item_kind, item_key, grade_or_level)
                 DO UPDATE SET count = count + 1",
                params![char_id as i64, kind_str, next_level.to_string(), tradable],
            )?;
            Ok(())
        })?;
        Self::build_char_snapshot(db, data, char_id)
    }

    /// Assign an owned summon pet into battle loadout slot `0..5` (enforcing max 5 slots & unlocked status).
    pub fn set_pet_loadout_and_sync(
        db: &Database,
        data: &GameData,
        char_id: u64,
        pet_id: u64,
        loadout_slot: u8,
    ) -> Result<CharSnapshot, DbError> {
        if loadout_slot >= data.pets.max_battle_summons {
            return Err(DbError::rejected(
                GameErrorCode::PetLoadoutLimitReached,
                format!("召唤兽编队槽位须为 0..{}", data.pets.max_battle_summons),
            ));
        }
        db.with_immediate_tx(|tx| {
            let (owner, locked, version): (i64, i64, i64) = tx
                .query_row(
                    "SELECT owner_char_id, locked_for_listing, version FROM character_pets WHERE pet_id = ?1",
                    [pet_id as i64],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?
                .ok_or_else(|| DbError::rejected(GameErrorCode::PetNotFound, "召唤兽不存在"))?;
            if owner != char_id as i64 {
                return Err(DbError::rejected(GameErrorCode::PetNotFound, "非本人召唤兽"));
            }
            if locked != 0 {
                return Err(DbError::rejected(
                    GameErrorCode::ItemLockedInTrade,
                    "召唤兽正在交易行挂售中，不可编队",
                ));
            }
            tx.execute(
                "UPDATE character_pets SET loadout_slot = NULL, version = version + 1
                 WHERE owner_char_id = ?1 AND loadout_slot = ?2 AND pet_id != ?3",
                params![char_id as i64, loadout_slot as i64, pet_id as i64],
            )?;
            tx.execute(
                "UPDATE character_pets SET loadout_slot = ?1, version = version + 1, updated_at = ?2
                 WHERE pet_id = ?3 AND version = ?4",
                params![loadout_slot as i64, now_unix_ms(), pet_id as i64, version],
            )?;
            Ok(())
        })?;
        Self::build_char_snapshot(db, data, char_id)
    }

    /// Consume 1 `wash_pills` to re-roll a pet's grade and pure aptitude (`game_core::wash_pet_aptitude`).
    pub fn wash_pet_aptitude_and_sync(
        db: &Database,
        data: &GameData,
        char_id: u64,
        pet_id: u64,
    ) -> Result<CharSnapshot, DbError> {
        db.with_immediate_tx(|tx| {
            let pills: i64 = tx
                .query_row(
                    "SELECT wash_pills FROM characters WHERE char_id = ?1",
                    [char_id as i64],
                    |r| r.get(0),
                )
                .optional()?
                .ok_or_else(|| {
                    DbError::rejected(GameErrorCode::CharacterNotFound, "角色不存在")
                })?;
            let (owner, arch_id, name, g_str, apt, traits_json, locked, version): (
                i64,
                String,
                String,
                String,
                i64,
                String,
                i64,
                i64,
            ) = tx
                .query_row(
                    "SELECT owner_char_id, archetype_id, name, grade, aptitude, traits_json, locked_for_listing, version
                     FROM character_pets WHERE pet_id = ?1",
                    [pet_id as i64],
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
                        ))
                    },
                )
                .optional()?
                .ok_or_else(|| DbError::rejected(GameErrorCode::PetNotFound, "召唤兽不存在"))?;
            if owner != char_id as i64 {
                return Err(DbError::rejected(GameErrorCode::PetNotFound, "非本人召唤兽"));
            }
            if locked != 0 {
                return Err(DbError::rejected(
                    GameErrorCode::ItemLockedInTrade,
                    "召唤兽挂售中不可洗炼",
                ));
            }
            let arch = data
                .pet(&arch_id)
                .ok_or_else(|| DbError::rejected(GameErrorCode::BadRequest, "未知召唤兽原型"))?;
            let traits: Vec<String> = serde_json::from_str(&traits_json).unwrap_or_default();
            let old_grade = parse_grade(&g_str)?;
            let mut pet = PetInstance {
                pet_id,
                archetype_id: arch_id,
                name,
                role: arch.role,
                grade: old_grade,
                aptitude: apt as u16,
                traits,
                tradable: old_grade.is_tradable(),
            };
            let mut wash_u32 = pills.max(0) as u32;
            let weights = GradeWeights::from_craft_config(&data.economy.salvage_and_craft);
            let mut rng = DeterministicRng::new(
                (now_unix_ms() as u64) ^ pet_id.wrapping_mul(0x9E37_79B9) ^ (version as u64),
            );
            let (new_grade, new_apt) = wash_pet_aptitude(data, &mut pet, &mut wash_u32, weights, &mut rng)
                .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;

            tx.execute(
                "UPDATE characters SET wash_pills = ?1, version = version + 1 WHERE char_id = ?2",
                params![wash_u32 as i64, char_id as i64],
            )?;
            tx.execute(
                "UPDATE character_pets
                 SET grade = ?1, aptitude = ?2, tradable = ?3, version = version + 1, updated_at = ?4
                 WHERE pet_id = ?5 AND version = ?6",
                params![
                    grade_str(new_grade),
                    new_apt as i64,
                    if pet.tradable { 1 } else { 0 },
                    now_unix_ms(),
                    pet_id as i64,
                    version
                ],
            )?;
            Ok(())
        })?;
        Self::build_char_snapshot(db, data, char_id)
    }

    /// Grant gem stack to a character (used by activity rewards & tests).
    pub fn grant_gems(
        db: &Database,
        data: &GameData,
        char_id: u64,
        gem_kind: GemKind,
        level: u8,
        count: u32,
    ) -> Result<(), DbError> {
        let tradable = if level >= data.gems.tradable_min_level { 1 } else { 0 };
        db.with_immediate_tx(|tx| {
            tx.execute(
                "INSERT INTO inventory_stacks (owner_char_id, item_kind, item_key, grade_or_level, count, tradable)
                 VALUES (?1, 'gem', ?2, ?3, ?4, ?5)
                 ON CONFLICT(owner_char_id, item_kind, item_key, grade_or_level)
                 DO UPDATE SET count = count + excluded.count",
                params![
                    char_id as i64,
                    gem_kind_to_str(gem_kind),
                    level.to_string(),
                    count as i64,
                    tradable
                ],
            )?;
            Ok(())
        })
    }

    /// Recompute and build the authoritative `CharSnapshot` directly from SQLite state.
    pub fn build_char_snapshot(
        db: &Database,
        data: &GameData,
        char_id: u64,
    ) -> Result<CharSnapshot, DbError> {
        let today = crate::daily::server_reset_day_from_unix_ms(now_unix_ms());
        Self::build_char_snapshot_at_day(db, data, char_id, today)
    }

    /// Recompute `CharSnapshot` at an explicit logical server reset day (for deterministic rollover sync).
    pub fn build_char_snapshot_at_day(
        db: &Database,
        data: &GameData,
        char_id: u64,
        today: i64,
    ) -> Result<CharSnapshot, DbError> {
        let ch = db
            .get_character(char_id as i64)?
            .ok_or_else(|| DbError::rejected(GameErrorCode::CharacterNotFound, "character not found"))?;
        let class_id = parse_class_id(&ch.class_id)?;
        let cls = data
            .class(class_id)
            .ok_or_else(|| DbError::rejected(GameErrorCode::InternalError, "class spec missing"))?;
        let talents: Vec<TalentAllocation> = serde_json::from_str(&ch.talents_json)?;
        let build = SkillBuild::validate_and_create(data, class_id, &talents)
            .unwrap_or_else(|_| SkillBuild::base_only(class_id));
        let unlocked_skills = build
            .unlocked_skills(data)
            .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;

        let (equipment, artifacts, pets, gems, medicines, guild_name, daily_quotas) =
            db.with_conn(|conn| {
                // 1. Equipment
                let mut eq_stmt = conn.prepare(
                    "SELECT item_id, owner_char_id, slot, name, grade, primary_value, secondary_value,
                            affixes_json, gem_kind, gem_level, potential_active, activated_war_epoch,
                            extension_charges, enlightenment_json, tradable, location, destroyed_epoch, version
                     FROM items_equipment
                     WHERE owner_char_id = ?1 AND location != 'destroyed'
                     ORDER BY item_id ASC",
                )?;
                let eq_rows: Vec<crate::db::EquipmentRow> = eq_stmt
                    .query_map([char_id as i64], |r| {
                        Ok(crate::db::EquipmentRow {
                            item_id: r.get(0)?,
                            owner_char_id: r.get(1)?,
                            slot: r.get(2)?,
                            name: r.get(3)?,
                            grade: r.get(4)?,
                            primary_value: r.get(5)?,
                            secondary_value: r.get(6)?,
                            affixes_json: r.get(7)?,
                            gem_kind: r.get(8)?,
                            gem_level: r.get(9)?,
                            potential_active: r.get::<_, i64>(10)? != 0,
                            activated_war_epoch: r.get(11)?,
                            extension_charges: r.get(12)?,
                            enlightenment_json: r.get(13)?,
                            tradable: r.get::<_, i64>(14)? != 0,
                            location: r.get(15)?,
                            destroyed_epoch: r.get(16)?,
                            version: r.get(17)?,
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
                let mut equipment: Vec<EquipSnapshot> = Vec::with_capacity(eq_rows.len());
                for r in eq_rows {
                    equipment.push(row_to_equip_instance(&r)?.to_snapshot());
                }

                // 2. Artifacts
                let mut art_stmt = conn.prepare(
                    "SELECT item_id, artifact_id, grade, charges, max_charges, equipped_slot, tradable
                     FROM character_artifacts
                     WHERE owner_char_id = ?1 AND consumed = 0
                     ORDER BY item_id ASC",
                )?;
                let artifacts: Vec<ArtifactSlotSnapshot> = art_stmt
                    .query_map([char_id as i64], |r| {
                        let g_str: String = r.get(2)?;
                        Ok((
                            r.get::<_, i64>(0)? as u64,
                            r.get::<_, String>(1)?,
                            g_str,
                            r.get::<_, i64>(3)? as u16,
                            r.get::<_, i64>(4)? as u16,
                            r.get::<_, Option<i64>>(5)?.map(|v| v as u8),
                            r.get::<_, i64>(6)? != 0,
                        ))
                    })?
                    .collect::<Result<Vec<_>, _>>()?
                    .into_iter()
                    .filter_map(|(item_id, artifact_id, g_str, charges, max_charges, equipped_slot, tradable)| {
                        let grade = parse_grade(&g_str).ok()?;
                        Some(ArtifactSlotSnapshot {
                            item_id,
                            artifact_id,
                            grade,
                            charges,
                            max_charges,
                            equipped_slot,
                            tradable,
                        })
                    })
                    .collect();

                // 3. Pets
                let mut pet_stmt = conn.prepare(
                    "SELECT pet_id, archetype_id, name, grade, aptitude, traits_json, loadout_slot, tradable
                     FROM character_pets WHERE owner_char_id = ?1 ORDER BY pet_id ASC",
                )?;
                let pet_raw = pet_stmt
                    .query_map([char_id as i64], |r| {
                        Ok((
                            r.get::<_, i64>(0)? as u64,
                            r.get::<_, String>(1)?,
                            r.get::<_, String>(2)?,
                            r.get::<_, String>(3)?,
                            r.get::<_, i64>(4)? as u16,
                            r.get::<_, String>(5)?,
                            r.get::<_, Option<i64>>(6)?.map(|v| v as u8),
                            r.get::<_, i64>(7)? != 0,
                        ))
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
                let mut pets = Vec::new();
                for (pet_id, archetype_id, name, g_str, aptitude, traits_json, loadout_slot, tradable) in
                    pet_raw
                {
                    if let (Ok(grade), Some(arch)) = (parse_grade(&g_str), data.pet(&archetype_id)) {
                        let stats = game_core::compute_pet_stats(data, &archetype_id, aptitude)
                            .unwrap_or_default();
                        let traits: Vec<String> =
                            serde_json::from_str(&traits_json).unwrap_or_default();
                        pets.push(PetSnapshot {
                            pet_id,
                            archetype_id,
                            name,
                            role: arch.role,
                            grade,
                            aptitude,
                            traits,
                            stats,
                            loadout_slot,
                            tradable,
                        });
                    }
                }

                // 4. Gem & medicine stacks
                let mut stk_stmt = conn.prepare(
                    "SELECT item_kind, item_key, grade_or_level, count, tradable
                     FROM inventory_stacks WHERE owner_char_id = ?1 AND count > 0",
                )?;
                let stacks = stk_stmt
                    .query_map([char_id as i64], |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, String>(2)?,
                            r.get::<_, i64>(3)? as u32,
                            r.get::<_, i64>(4)? != 0,
                        ))
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
                let mut gems = Vec::new();
                let mut medicines = Vec::new();
                for (kind, key, gol, count, tradable) in stacks {
                    if kind == "gem" {
                        if let (Ok(gk), Ok(lvl)) = (parse_gem_kind(&key), gol.parse::<u8>()) {
                            gems.push(GemStack {
                                gem_kind: gk,
                                level: lvl,
                                count,
                                tradable,
                            });
                        }
                    } else if kind == "medicine" {
                        if let Some(ms) = data.medicine(&key) {
                            medicines.push(MedicineStack {
                                medicine_id: ms.id.clone(),
                                category: ms.category,
                                grade: ms.grade,
                                count,
                                tradable,
                            });
                        } else {
                            let _ = MedicineCategory::HealHp;
                        }
                    }
                }

                // 5. Guild name
                let guild_name: Option<String> = match ch.guild_id {
                    Some(gid) => conn
                        .query_row("SELECT name FROM guilds WHERE guild_id = ?1", [gid], |r| {
                            r.get(0)
                        })
                        .optional()?,
                    None => None,
                };

                // 6. Daily quotas (authoritative rollover computed against `today`)
                let daily_quotas: Vec<DailyQuotaEntry> = data
                    .activities
                    .activities
                    .iter()
                    .map(|act| {
                        let row: Option<(i64, i64, i64)> = conn
                            .query_row(
                                "SELECT reset_day, used_today, banked_charges FROM character_daily_quotas
                                 WHERE char_id = ?1 AND activity_id = ?2",
                                params![char_id as i64, act.id],
                                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                            )
                            .optional()
                            .ok()
                            .flatten();
                        let (used_today, banked_charges) =
                            crate::daily::compute_rolled_quota(act, row, today);
                        DailyQuotaEntry {
                            activity_id: act.id.clone(),
                            used_today,
                            daily_limit: act.daily_limit,
                            banked_charges,
                        }
                    })
                    .collect();

                Ok((
                    equipment,
                    artifacts,
                    pets,
                    gems,
                    medicines,
                    guild_name,
                    daily_quotas,
                ))
            })?;

        // Recompute live authoritative CombatStats from fixed aptitude 100 + equipped gear + talents!
        let mut stats = compute_character_stats(data, class_id, &equipment)
            .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;
        let spd_rank = build.rank("lx_speed_mastery");
        if spd_rank > 0 {
            stats.spd = (stats.spd as f32 * (1.0 + 0.03 * spd_rank as f32)).round() as u32;
            stats.seal_hit_pct = stats.seal_hit_pct.saturating_add((spd_rank as u16) * 2);
        }
        if build.rank("lx_seal_artifact") >= 2 || build.rank("lx_seal_medicine") >= 2 {
            stats.seal_hit_pct = stats.seal_hit_pct.saturating_add(5);
        }

        let _ = grade_str(Grade::A);
        Ok(CharSnapshot {
            char_id,
            name: ch.name,
            class_id,
            hero_asset_id: cls.hero_asset_id.clone(),
            unlocked_skills,
            skill_points_total: data.classes.bonus_skill_points,
            talents: build.to_allocations(),
            stats,
            map_id: ch.map_id,
            pos_x: ch.pos_x as u16,
            pos_y: ch.pos_y as u16,
            silver: ch.silver as u64,
            guild_id: ch.guild_id.map(|g| g as u64),
            guild_name,
            equipment,
            artifacts,
            pets,
            gems,
            medicines,
            spirit_anchor_jades: ch.spirit_anchor_jades as u32,
            daily_quotas,
        })
    }
}

fn load_equipment_in_tx(
    tx: &rusqlite::Transaction<'_>,
    item_id: i64,
) -> Result<Option<crate::db::EquipmentRow>, DbError> {
    Ok(tx
        .query_row(
            "SELECT item_id, owner_char_id, slot, name, grade, primary_value, secondary_value,
                    affixes_json, gem_kind, gem_level, potential_active, activated_war_epoch,
                    extension_charges, enlightenment_json, tradable, location, destroyed_epoch, version
             FROM items_equipment WHERE item_id = ?1",
            [item_id],
            |r| {
                Ok(crate::db::EquipmentRow {
                    item_id: r.get(0)?,
                    owner_char_id: r.get(1)?,
                    slot: r.get(2)?,
                    name: r.get(3)?,
                    grade: r.get(4)?,
                    primary_value: r.get(5)?,
                    secondary_value: r.get(6)?,
                    affixes_json: r.get(7)?,
                    gem_kind: r.get(8)?,
                    gem_level: r.get(9)?,
                    potential_active: r.get::<_, i64>(10)? != 0,
                    activated_war_epoch: r.get(11)?,
                    extension_charges: r.get(12)?,
                    enlightenment_json: r.get(13)?,
                    tradable: r.get::<_, i64>(14)? != 0,
                    location: r.get(15)?,
                    destroyed_epoch: r.get(16)?,
                    version: r.get(17)?,
                })
            },
        )
        .optional()?)
}

fn row_to_equip_instance(row: &crate::db::EquipmentRow) -> Result<EquipmentInstance, DbError> {
    let slot = parse_equip_slot(&row.slot)?;
    let grade = parse_grade(&row.grade)?;
    let affixes = serde_json::from_str(&row.affixes_json)?;
    let gem_kind = match &row.gem_kind {
        Some(s) => Some(parse_gem_kind(s)?),
        None => None,
    };
    let enlightenment = match &row.enlightenment_json {
        Some(j) => Some(serde_json::from_str(j)?),
        None => None,
    };
    let potential = if row.potential_active {
        game_core::PotentialState::Active {
            activated_war_epoch: row.activated_war_epoch.unwrap_or(1) as u32,
            extension_charges: row.extension_charges as u32,
        }
    } else {
        game_core::PotentialState::Inactive
    };
    Ok(EquipmentInstance {
        item_id: row.item_id as u64,
        slot,
        name: row.name.clone(),
        grade,
        primary_value: row.primary_value as u32,
        secondary_value: row.secondary_value as u32,
        affixes,
        gem_kind,
        gem_level: row.gem_level as u8,
        potential_state: potential,
        destroyed_epoch: row.destroyed_epoch.map(|e| e as u32),
        enlightenment,
        tradable: row.tradable,
        equipped: row.location == "equipped",
    })
}
