//! ACID battle-to-persistence bridge for `L01` Pet Progression Realm:
//! - Pre-submit checks (`< MAX_PET_LOADOUT_SLOTS` roster cap + bag tool balance)
//! - Per-turn atomic capture tool deduction via `InventoryService::tx_consume_items`
//! - Battle-end escrow settlement, `EntityDomainTag::Pet` UID allocation, `insert_pet_in_tx`,
//!   `pet_realm_capture_logs` + `audit_logs`, and `tx_dispatch_loot_table` with daily fatigue pacing.

use std::collections::HashMap;

use game_core::{CapturedBattlePet, DeterministicRng, PetInstance, MAX_PET_LOADOUT_SLOTS};
use game_data::{ChallengeStar, DialogueChallengeKind, GameData, HiddenEncounterConfig};
use shared_proto::{BattleSide, CombatStats, GameErrorCode, PetSnapshot, ServerMsg, TurnCommand, UnitRef};

use crate::db::{now_unix_ms, params, Database, DbError, EntityDomainTag, OptionalExtension, TursoTx};
use crate::inventory::{read_stacks_in_conn, tx_consume_items, ContainerKind, ItemCost};
use crate::loot::{tx_dispatch_loot_table, LootContext};
use crate::pet_realm::hourly_broadcast::{grade_cn_label, pet_realm_grade_lower};
use crate::pet_service::insert_pet_in_tx;

const BPS_TOTAL: u32 = 10_000;

/// Pure daily hidden-encounter bonus-loot yield modifier in bps (`[floor, 10000]`).
/// Catching wild summons is NEVER subject to daily fatigue.
pub const fn compute_daily_hidden_yield_bps(
    cfg: &HiddenEncounterConfig,
    encounters_done_before: u32,
) -> u16 {
    if encounters_done_before < cfg.full_yield_daily_encounters {
        10_000
    } else if encounters_done_before < cfg.reduced_yield_daily_encounters {
        cfg.reduced_yield_bps
    } else {
        cfg.floor_yield_bps
    }
}

/// Pure conversion from a core `PetInstance` to wire `PetSnapshot`.
pub fn pet_instance_to_snapshot(data: &GameData, pet: &PetInstance) -> PetSnapshot {
    let stats = pet.compute_stats(data).unwrap_or(CombatStats {
        hp: 500, mp: 200, patk: 100, pdef: 100, matk: 100, mdef: 100, spd: 100,
        crit_pct: 5, seal_hit_pct: 0, seal_resist_pct: 0, heal_pct: 0,
    });
    PetSnapshot {
        pet_id: pet.pet_id,
        archetype_id: pet.archetype_id.clone(),
        name: pet.name.clone(),
        role: pet.role,
        grade: pet.grade,
        aptitude: pet.aptitude,
        traits: pet.traits.clone(),
        skills: pet.skills.clone(),
        rating_score: pet.rating_score,
        rating_breakdown: pet.rating_breakdown,
        generation: pet.generation.max(1),
        burn_active: pet.burn_active,
        burn_war_epoch: pet.burn_war_epoch,
        stats,
        loadout_slot: None,
        tradable: pet.tradable && !pet.burn_active,
    }
}

/// Read current owned pet count for `char_id`.
pub fn count_owned_pets(db: &Database, char_id: u64) -> Result<usize, DbError> {
    db.with_conn(|c| {
        let cnt: i64 = c.query_row(
            "SELECT COUNT(1) FROM character_pets WHERE owner_char_id = ?1",
            params![char_id as i64],
            |r| r.get(0),
        )?;
        Ok(cnt.max(0) as usize)
    })
}

/// Pre-validate any `TurnCommand::CapturePet` commands submitted by `char_id`:
/// - Enforces `owned_pets + in_battle_captures_for_char < MAX_PET_LOADOUT_SLOTS` (`PetRosterFull`)
/// - Enforces valid capture tool ID and sufficient bag stack (`InsufficientItems`)
pub fn validate_capture_commands_before_submit(
    db: &Database,
    data: &GameData,
    char_id: u64,
    in_battle_captures_for_char: usize,
    commands: &[(UnitRef, TurnCommand)],
) -> Result<(), GameErrorCode> {
    let mut tool_reqs: HashMap<&str, u32> = HashMap::new();
    let mut capture_cmds = 0usize;
    for (_, cmd) in commands {
        if let TurnCommand::CapturePet { tool_item_def_id, .. } = cmd {
            capture_cmds += 1;
            if let Some(tid) = tool_item_def_id.as_deref() {
                if data.pet_realm.capture_rules.find_tool(tid).is_none() {
                    return Err(GameErrorCode::InvalidTarget);
                }
                *tool_reqs.entry(tid).or_insert(0) += 1;
            }
        }
    }
    if capture_cmds == 0 {
        return Ok(());
    }
    let owned = count_owned_pets(db, char_id).map_err(|_| GameErrorCode::InternalError)?;
    if owned.saturating_add(in_battle_captures_for_char) >= MAX_PET_LOADOUT_SLOTS {
        return Err(GameErrorCode::PetRosterFull);
    }
    if !tool_reqs.is_empty() {
        let stacks = db
            .with_conn(|c| read_stacks_in_conn(c, char_id, Some(ContainerKind::Bag)))
            .map_err(|_| GameErrorCode::InternalError)?;
        for (tid, needed) in tool_reqs {
            let avail: u32 = stacks.iter().filter(|s| s.item_def_id == tid).map(|s| s.count.max(0) as u32).sum();
            if avail < needed {
                return Err(GameErrorCode::InsufficientCurrency);
            }
        }
    }
    Ok(())
}

/// Atomically consume capture tools actually spent during a resolved turn via `InventoryService`.
/// Returns the deduplicated list of `char_id`s whose bag changed.
pub fn consume_turn_capture_tools(
    db: &Database,
    data: &GameData,
    spent: &[(u64, String)],
) -> Vec<u64> {
    if spent.is_empty() {
        return Vec::new();
    }
    let mut by_char: HashMap<u64, HashMap<&str, u32>> = HashMap::new();
    for (cid, tid) in spent {
        *by_char.entry(*cid).or_default().entry(tid.as_str()).or_insert(0) += 1;
    }
    let mut changed = Vec::new();
    for (cid, map) in by_char {
        let costs: Vec<ItemCost> = map.into_iter().map(|(tid, qty)| ItemCost::bag(tid, qty)).collect();
        let ok = db
            .with_immediate_tx(|tx| {
                tx_consume_items(tx, data, cid, &costs, "pet_realm_capture_attempt")?;
                Ok(())
            })
            .is_ok();
        if ok {
            changed.push(cid);
        }
    }
    changed
}

/// Snapshot of battle-end Pet Realm state passed outside the battle mutex for ACID persistence.
#[derive(Debug, Clone)]
pub struct PetRealmSettlementRequest {
    pub battle_id: u64,
    pub map_id: String,
    pub is_hourly_boss: bool,
    pub spawn_id: Option<u64>,
    pub seed: u64,
    pub today: i64,
    pub winner: Option<BattleSide>,
    pub retreated_side: Option<BattleSide>,
    pub team_a_humans: Vec<u64>,
    pub effective_captures: Vec<(u64, CapturedBattlePet)>,
    pub forfeited_escrow_count: usize,
}

/// Persisted settlement outcome ready to emit to WebSocket clients.
#[derive(Debug, Default)]
pub struct PetRealmSettlementResult {
    pub per_char_summaries: HashMap<u64, Vec<String>>,
    pub capture_notices: Vec<(u64, ServerMsg)>,
}

fn upsert_daily_counters_in_tx(
    tx: &TursoTx<'_>,
    char_id: u64,
    today: i64,
    add_enc: u32,
    add_hcap: u32,
    add_bcap: u32,
    now_ms: i64,
) -> Result<u32, DbError> {
    let existing: Option<(i64, i64, i64, i64)> = tx
        .query_row(
            "SELECT daily_day, hidden_encounters_today, hidden_captures_today, hourly_captures_today
             FROM character_pet_realm_state WHERE char_id = ?1",
            params![char_id as i64],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let (prev_enc, prev_hcap, prev_bcap) = match existing {
        Some((day, enc, hcap, bcap)) if day == today => (
            enc.max(0) as u32,
            hcap.max(0) as u32,
            bcap.max(0) as u32,
        ),
        _ => (0, 0, 0),
    };
    tx.execute(
        "INSERT INTO character_pet_realm_state
         (char_id, daily_day, hidden_encounters_today, hidden_captures_today, hourly_captures_today, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(char_id) DO UPDATE SET
           daily_day = excluded.daily_day,
           hidden_encounters_today = excluded.hidden_encounters_today,
           hidden_captures_today = excluded.hidden_captures_today,
           hourly_captures_today = excluded.hourly_captures_today,
           updated_at = excluded.updated_at",
        params![
            char_id as i64,
            today,
            i64::from(prev_enc.saturating_add(add_enc)),
            i64::from(prev_hcap.saturating_add(add_hcap)),
            i64::from(prev_bcap.saturating_add(add_bcap)),
            now_ms
        ],
    )?;
    Ok(prev_enc)
}

fn persist_captured_pet_in_tx(
    tx: &TursoTx<'_>,
    data: &GameData,
    req: &PetRealmSettlementRequest,
    capturer_cid: u64,
    cap: &CapturedBattlePet,
    now_ms: i64,
    out: &mut PetRealmSettlementResult,
) -> Result<(), DbError> {
    let owned_now: i64 = tx.query_row(
        "SELECT COUNT(1) FROM character_pets WHERE owner_char_id = ?1",
        params![capturer_cid as i64],
        |r| r.get(0),
    )?;
    if owned_now.max(0) as usize >= MAX_PET_LOADOUT_SLOTS {
        out.per_char_summaries
            .entry(capturer_cid)
            .or_default()
            .push("灵兽栏位已满（20/20），该次捕获灵兽未能入栏".into());
        return Ok(());
    }
    let new_pet_uid = tx.next_item_uid(EntityDomainTag::Pet)?.raw();
    let mut persisted = cap.pet.clone();
    persisted.pet_id = new_pet_uid;
    persisted.tradable = persisted.grade.is_tradable() && !persisted.burn_active;
    insert_pet_in_tx(tx, capturer_cid, &persisted, None, None)?;

    let g_low = pet_realm_grade_lower(persisted.grade);
    tx.execute(
        "INSERT INTO pet_realm_capture_logs
         (battle_id, spawn_id, char_id, pet_id, archetype_id, grade, rating_score,
          is_hourly_boss, tool_item_def_id, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            req.battle_id as i64,
            req.spawn_id.map(|v| v as i64),
            capturer_cid as i64,
            new_pet_uid as i64,
            persisted.archetype_id.as_str(),
            g_low,
            i64::from(persisted.rating_score),
            if req.is_hourly_boss { 1i64 } else { 0i64 },
            cap.tool_item_def_id.as_deref(),
            now_ms
        ],
    )?;
    let audit_json = serde_json::json!({
        "battle_id": req.battle_id,
        "spawn_id": req.spawn_id,
        "is_hourly_boss": req.is_hourly_boss,
        "archetype_id": persisted.archetype_id,
        "grade": g_low,
        "rating_score": persisted.rating_score,
        "aptitude": persisted.aptitude,
        "skill_count": persisted.skills.len(),
        "tradable": persisted.tradable,
        "tool_item_def_id": cap.tool_item_def_id,
    })
    .to_string();
    tx.execute(
        "INSERT INTO audit_logs (action_type, actor_char_id, entity_id, detail_json, created_at)
         VALUES ('pet_realm_capture', ?1, ?2, ?3, ?4)",
        params![capturer_cid as i64, new_pet_uid as i64, audit_json, now_ms],
    )?;

    let (add_h, add_b) = if req.is_hourly_boss { (0, 1) } else { (1, 0) };
    let _ = upsert_daily_counters_in_tx(tx, capturer_cid, req.today, 0, add_h, add_b, now_ms)?;

    let source = if req.is_hourly_boss { "hourly_boss" } else { "hidden_encounter" };
    out.capture_notices.push((
        capturer_cid,
        ServerMsg::PetCapturedNotice {
            pet: pet_instance_to_snapshot(data, &persisted),
            source: source.to_string(),
            escrowed: false,
        },
    ));
    out.per_char_summaries.entry(capturer_cid).or_default().push(format!(
        "成功捕获【{}品】{}（评分{} / 天资{} / {}技{}）",
        grade_cn_label(persisted.grade),
        persisted.name,
        persisted.rating_score,
        persisted.aptitude,
        persisted.skills.len(),
        if persisted.tradable { " · 可交易" } else { "" }
    ));
    Ok(())
}

/// Atomically persist effective captured wild summons and dispatch Pet Realm victory loot tables.
pub fn settle_pet_realm_battle(
    db: &Database,
    data: &GameData,
    req: &PetRealmSettlementRequest,
) -> Result<PetRealmSettlementResult, DbError> {
    settle_pet_realm_battle_with_star(db, data, req, None)
}

/// Star-aware `L01` battle settlement scaling `lt_pet_realm_hourly_boss` via `crates/xiantier`
/// while preserving wild Bing+ pet capture persistence verbatim.
pub fn settle_pet_realm_battle_with_star(
    db: &Database,
    data: &GameData,
    req: &PetRealmSettlementRequest,
    challenge_star: Option<ChallengeStar>,
) -> Result<PetRealmSettlementResult, DbError> {
    let now_ms = now_unix_ms();
    let team_a_won = req.winner == Some(BattleSide::TeamA);
    let out = db.with_immediate_tx(|tx| {
        let mut out = PetRealmSettlementResult::default();
        for &cid in &req.team_a_humans {
            out.per_char_summaries.entry(cid).or_default();
        }
        for (capturer_cid, cap) in &req.effective_captures {
            persist_captured_pet_in_tx(tx, data, req, *capturer_cid, cap, now_ms, &mut out)?;
        }
        if team_a_won {
            for (idx, &cid) in req.team_a_humans.iter().enumerate() {
                let char_seed = req.seed
                    ^ (idx as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
                    ^ cid.wrapping_mul(0xBF58_476D);
                let summaries = out.per_char_summaries.entry(cid).or_default();
                if req.is_hourly_boss {
                    let mut lctx = LootContext::new("pet_realm_hourly_boss", char_seed).with_map(&req.map_id, false);
                    if let Some(star) = challenge_star {
                        lctx = lctx.with_challenge_star(data, DialogueChallengeKind::PetRealmHourlyBoss, star);
                    }
                    let loot_res = tx_dispatch_loot_table(
                        tx, data, cid, &data.pet_realm.hourly_boss_loot_table_id, lctx,
                    )?;
                    summaries.extend(loot_res.summary_lines);
                    if let Some(star) = challenge_star {
                        if let Ok(rec) = crate::challenge_dialogue::record_challenge_star_clear_in_tx(
                            tx, data, cid, DialogueChallengeKind::PetRealmHourlyBoss, star, 5,
                        ) {
                            summaries.extend(rec.milestone_summary_lines);
                        }
                    }
                } else {
                    let prev_enc = upsert_daily_counters_in_tx(tx, cid, req.today, 1, 0, 0, now_ms)?;
                    let yield_bps = compute_daily_hidden_yield_bps(&data.pet_realm.hidden_encounter, prev_enc);
                    let mut rng = DeterministicRng::new(char_seed ^ 0x4F1B_BCDC_BFA5_3E0B);
                    let eligible = yield_bps >= 10_000
                        || rng.gen_range_u32(0, BPS_TOTAL - 1) < u32::from(yield_bps);
                    if eligible {
                        let loot_res = tx_dispatch_loot_table(
                            tx, data, cid, &data.pet_realm.hidden_loot_table_id,
                            LootContext::new("pet_realm_hidden", char_seed).with_map(&req.map_id, false),
                        )?;
                        summaries.extend(loot_res.summary_lines);
                    } else {
                        summaries.push("秘境暗雷胜利（今日高收益掉落衰减生效，灵兽捕捉不受限）".into());
                    }
                }
            }
        } else {
            for &cid in &req.team_a_humans {
                let summaries = out.per_char_summaries.entry(cid).or_default();
                if req.forfeited_escrow_count > 0 {
                    summaries.push("未击败护灵使团，托管中的整点丙+灵兽已挣脱重返万灵栖境！".into());
                } else if req.retreated_side == Some(BattleSide::TeamA) {
                    summaries.push("已从万灵栖境战斗撤退".into());
                } else {
                    summaries.push("秘境战败退回御灵驿站（无装备损耗）".into());
                }
            }
        }
        Ok(out)
    })?;
    for (capturer_cid, notice) in &out.capture_notices {
        if let ServerMsg::PetCapturedNotice { pet, .. } = notice {
            let _ = crate::guide_adapter::record_domain_event(
                db,
                data,
                *capturer_cid,
                &xianguide::GuideDomainEvent::WildPetCaptured {
                    map_id: req.map_id.clone(),
                    grade: format!("{:?}", pet.grade),
                },
                now_ms,
            );
        }
    }
    Ok(out)
}
