//! Pure Turso persistence helpers for XianGuide (`character_guide_progress` & `character_guide_step_logs`).

use std::collections::BTreeSet;

use game_data::GameData;
use xianguide::{
    bootstrap_guide_state_for_character, error_code, CharacterOnboardingFacts, GuideError,
    GuideMode, GuideProgressState,
};

use crate::db::{params, DbError, OptionalExtension, TursoTx};

/// Deterministic mapping from pure `xianguide::GuideError` to server `DbError::Rejected`.
pub fn guide_err_to_db(err: GuideError) -> DbError {
    let code = error_code(&err);
    DbError::rejected(code, err.to_string())
}

pub fn mode_to_db_str(mode: GuideMode) -> &'static str {
    match mode {
        GuideMode::Active => "active",
        GuideMode::OptionalBanner => "optional_banner",
        GuideMode::Skipped => "skipped",
        GuideMode::Graduated => "graduated",
    }
}

pub fn db_str_to_mode(raw: &str) -> GuideMode {
    match raw {
        "active" => GuideMode::Active,
        "optional_banner" => GuideMode::OptionalBanner,
        "skipped" => GuideMode::Skipped,
        "graduated" => GuideMode::Graduated,
        _ => GuideMode::Active,
    }
}

/// Load persisted [`GuideProgressState`] for `char_id` if a row exists.
pub fn load_guide_state_in_tx(
    tx: &TursoTx<'_>,
    char_id: u64,
) -> Result<Option<GuideProgressState>, DbError> {
    let row = tx
        .query_row(
            "SELECT mode, current_step_id, replay_chapter_id,
                    satisfied_predicates_json, pre_satisfied_steps_json,
                    completed_steps_json, claimed_steps_json, claimed_kits_json,
                    passed_quizzes_json, guide_schema_version,
                    started_at, updated_at, graduated_at
             FROM character_guide_progress
             WHERE char_id = ?1",
            params![char_id as i64],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, String>(7)?,
                    r.get::<_, String>(8)?,
                    r.get::<_, i64>(9)?,
                    r.get::<_, i64>(10)?,
                    r.get::<_, i64>(11)?,
                    r.get::<_, Option<i64>>(12)?,
                ))
            },
        )
        .optional()?;

    let Some((
        mode_str,
        current_step_id,
        replay_chapter_id,
        sat_json,
        pre_json,
        comp_json,
        claim_json,
        kit_json,
        quiz_json,
        schema_ver,
        started_at_ms,
        updated_at_ms,
        graduated_at_ms,
    )) = row
    else {
        return Ok(None);
    };

    Ok(Some(GuideProgressState {
        guide_schema_version: schema_ver.max(1) as u32,
        mode: db_str_to_mode(&mode_str),
        current_step_id,
        replay_chapter_id,
        satisfied_predicates: parse_string_set(&sat_json),
        pre_satisfied_steps: parse_string_set(&pre_json),
        completed_steps: parse_string_set(&comp_json),
        claimed_steps: parse_string_set(&claim_json),
        claimed_kits: parse_string_set(&kit_json),
        passed_quizzes: parse_string_set(&quiz_json),
        started_at_ms,
        updated_at_ms,
        graduated_at_ms,
    }))
}

/// Upsert [`GuideProgressState`] inside an open ACID transaction.
pub fn save_guide_state_in_tx(
    tx: &TursoTx<'_>,
    char_id: u64,
    state: &GuideProgressState,
) -> Result<(), DbError> {
    let sat_json = serialize_string_set(&state.satisfied_predicates)?;
    let pre_json = serialize_string_set(&state.pre_satisfied_steps)?;
    let comp_json = serialize_string_set(&state.completed_steps)?;
    let claim_json = serialize_string_set(&state.claimed_steps)?;
    let kit_json = serialize_string_set(&state.claimed_kits)?;
    let quiz_json = serialize_string_set(&state.passed_quizzes)?;

    tx.execute(
        "INSERT INTO character_guide_progress (
            char_id, mode, current_step_id, replay_chapter_id,
            satisfied_predicates_json, pre_satisfied_steps_json,
            completed_steps_json, claimed_steps_json, claimed_kits_json,
            passed_quizzes_json, guide_schema_version,
            started_at, updated_at, graduated_at, version
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, 1)
         ON CONFLICT(char_id) DO UPDATE SET
            mode = excluded.mode,
            current_step_id = excluded.current_step_id,
            replay_chapter_id = excluded.replay_chapter_id,
            satisfied_predicates_json = excluded.satisfied_predicates_json,
            pre_satisfied_steps_json = excluded.pre_satisfied_steps_json,
            completed_steps_json = excluded.completed_steps_json,
            claimed_steps_json = excluded.claimed_steps_json,
            claimed_kits_json = excluded.claimed_kits_json,
            passed_quizzes_json = excluded.passed_quizzes_json,
            guide_schema_version = excluded.guide_schema_version,
            updated_at = excluded.updated_at,
            graduated_at = excluded.graduated_at,
            version = character_guide_progress.version + 1",
        params![
            char_id as i64,
            mode_to_db_str(state.mode),
            state.current_step_id.as_deref(),
            state.replay_chapter_id.as_deref(),
            sat_json,
            pre_json,
            comp_json,
            claim_json,
            kit_json,
            quiz_json,
            state.guide_schema_version as i64,
            state.started_at_ms,
            state.updated_at_ms,
            state.graduated_at_ms,
        ],
    )?;
    Ok(())
}

/// Insert an audit log row; when `strict_unique == true` (e.g. `reward_claimed`),
/// duplicate `(char_id, step_id, event_kind)` raises a DB constraint error atomically.
#[allow(clippy::too_many_arguments)]
pub fn insert_step_log_in_tx(
    tx: &TursoTx<'_>,
    char_id: u64,
    step_id: &str,
    event_kind: &str,
    dwell_ms: u64,
    hint_opened: bool,
    payload_json: &str,
    created_at: i64,
    strict_unique: bool,
) -> Result<(), DbError> {
    let sql = if strict_unique {
        "INSERT INTO character_guide_step_logs
         (char_id, step_id, event_kind, dwell_ms, hint_opened, payload_json, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)"
    } else {
        "INSERT OR IGNORE INTO character_guide_step_logs
         (char_id, step_id, event_kind, dwell_ms, hint_opened, payload_json, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)"
    };
    tx.execute(
        sql,
        params![
            char_id as i64,
            step_id,
            event_kind,
            dwell_ms as i64,
            if hint_opened { 1i64 } else { 0i64 },
            payload_json,
            created_at,
        ],
    )?;
    Ok(())
}

/// Load or lazily bootstrap a character's XianGuide progress row inside an open transaction.
/// Returns `Ok(None)` if `char_id` does not exist in `characters`.
pub fn ensure_guide_state_in_tx(
    tx: &TursoTx<'_>,
    data: &GameData,
    char_id: u64,
    now_ms: i64,
) -> Result<Option<GuideProgressState>, DbError> {
    if char_id == 0 {
        return Ok(None);
    }
    if let Some(existing) = load_guide_state_in_tx(tx, char_id)? {
        return Ok(Some(existing));
    }
    let Some(facts) = load_onboarding_facts_in_tx(tx, char_id)? else {
        return Ok(None);
    };
    let state = bootstrap_guide_state_for_character(&data.newbie_guide, &facts, now_ms)
        .map_err(guide_err_to_db)?;
    save_guide_state_in_tx(tx, char_id, &state)?;
    Ok(Some(state))
}

fn load_onboarding_facts_in_tx(
    tx: &TursoTx<'_>,
    char_id: u64,
) -> Result<Option<CharacterOnboardingFacts>, DbError> {
    let base: Option<(String, i64, String, Option<i64>)> = tx
        .query_row(
            "SELECT class_id, sect_chosen, talents_json, guild_id
             FROM characters WHERE char_id = ?1",
            params![char_id as i64],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let Some((class_id_key, sect_chosen_i, talents_json, guild_id)) = base else {
        return Ok(None);
    };

    let talents: Vec<shared_proto::TalentAllocation> =
        serde_json::from_str(&talents_json).unwrap_or_default();
    let talent_points_spent = talents
        .iter()
        .fold(0u8, |acc, t| acc.saturating_add(t.rank));

    let life_skill_learned: i64 = tx
        .query_row(
            "SELECT COUNT(1) FROM character_life_profiles
             WHERE char_id = ?1 AND profession IS NOT NULL",
            params![char_id as i64],
            |r| r.get(0),
        )
        .unwrap_or(0);

    let (ident_cnt, eq_cnt, gem_cnt, enl_cnt): (i64, i64, i64, i64) = tx.query_row(
        "SELECT
            COALESCE(SUM(CASE WHEN identified = 1 THEN 1 ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN location = 'equipped' THEN 1 ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN gem_kind IS NOT NULL AND gem_level > 0 THEN 1 ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN enlightenment_json IS NOT NULL THEN 1 ELSE 0 END), 0)
         FROM items_equipment WHERE owner_char_id = ?1 AND location != 'destroyed'",
        params![char_id as i64],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;

    let (pet_cnt, loadout_cnt): (i64, i64) = tx.query_row(
        "SELECT COUNT(1), COALESCE(SUM(CASE WHEN loadout_slot IS NOT NULL THEN 1 ELSE 0 END), 0)
         FROM character_pets WHERE owner_char_id = ?1",
        params![char_id as i64],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;

    let art_cnt: i64 = tx.query_row(
        "SELECT COUNT(1) FROM character_artifacts
         WHERE owner_char_id = ?1 AND consumed = 0 AND equipped_slot IS NOT NULL",
        params![char_id as i64],
        |r| r.get(0),
    )?;

    let (npc_talk_cnt, npc_gift_cnt): (i64, i64) = tx
        .query_row(
            "SELECT
                COALESCE(SUM(CASE WHEN talk_count_total > 0 THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN last_gift_day > 0 THEN 1 ELSE 0 END), 0)
             FROM npc_bonds WHERE char_id = ?1",
            params![char_id as i64],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap_or((0, 0));

    Ok(Some(CharacterOnboardingFacts {
        sect_chosen: sect_chosen_i != 0,
        class_id_key,
        talent_points_spent,
        life_skill_learned: life_skill_learned > 0,
        has_identified_equip: ident_cnt > 0,
        has_equipped_item: eq_cnt > 0,
        has_socketed_gem: gem_cnt > 0,
        has_enlightened_equip: enl_cnt > 0,
        has_pet: pet_cnt > 0,
        has_pet_loadout: loadout_cnt > 0,
        has_equipped_artifact: art_cnt > 0,
        has_npc_bond_talk: npc_talk_cnt > 0,
        has_npc_gift: npc_gift_cnt > 0,
        guild_id: guild_id.and_then(|g| (g > 0).then_some(g as u64)),
    }))
}

fn parse_string_set(raw: &str) -> BTreeSet<String> {
    serde_json::from_str::<Vec<String>>(raw)
        .unwrap_or_default()
        .into_iter()
        .collect()
}

fn serialize_string_set(set: &BTreeSet<String>) -> Result<String, DbError> {
    let vec: Vec<&str> = set.iter().map(String::as_str).collect();
    serde_json::to_string(&vec).map_err(DbError::from)
}
