//! ACID transactions for single-profession learning (`ChooseProfession`)
//! and 7-day / 100k-silver / score-wipe switching (`RespecProfession`).

use game_data::GameData;
use shared_proto::{GameErrorCode, LifeProfileView, WireLifeSkillKind};
use xianlife::ports::life_skill_key;
use xianlife::profession::{learn_profession, respec_profession};

use crate::db::{now_unix_ms, params, Database, DbError};
use crate::life_adapter::profile::build_life_profile_view_in_tx;
use crate::life_adapter::{
    cached_life_spec, load_full_life_profile_in_tx, map_life_err, save_life_profile_in_tx,
    wire_skill_to_domain,
};

/// Atomically learn a character's single life-skill specialization (rejects if any already learned).
pub fn choose_profession_tx(
    db: &Database,
    data: &GameData,
    char_id: u64,
    kind: WireLifeSkillKind,
) -> Result<LifeProfileView, DbError> {
    let spec = cached_life_spec(data);
    let target = wire_skill_to_domain(kind);
    let now_ms = now_unix_ms();

    db.with_immediate_tx(|tx| {
        let (profile, _, version) = load_full_life_profile_in_tx(tx, spec, char_id, now_ms)?;
        let next_profile = learn_profession(&profile, target, now_ms).map_err(map_life_err)?;
        save_life_profile_in_tx(tx, &next_profile, version, now_ms)?;

        tx.execute(
            "INSERT INTO audit_logs (action_type, actor_char_id, entity_id, detail_json, created_at)
             VALUES ('life_choose_profession', ?1, ?1, ?2, ?3)",
            params![
                char_id as i64,
                format!(r#"{{"profession":"{}"}}"#, life_skill_key(target)),
                now_ms
            ],
        )?;
        build_life_profile_view_in_tx(tx, data, char_id, now_ms)
    })
}

/// Atomically switch profession under 7-day cooldown, 100,000 silver fee, double-confirm, and score wipe.
pub fn respec_profession_tx(
    db: &Database,
    data: &GameData,
    char_id: u64,
    target_wire: WireLifeSkillKind,
    confirmed: bool,
) -> Result<LifeProfileView, DbError> {
    respec_profession_tx_at(db, data, char_id, target_wire, confirmed, now_unix_ms())
}

/// Time-injectable variant for deterministic cooldown verification in tests.
pub fn respec_profession_tx_at(
    db: &Database,
    data: &GameData,
    char_id: u64,
    target_wire: WireLifeSkillKind,
    confirmed: bool,
    now_ms: i64,
) -> Result<LifeProfileView, DbError> {
    let spec = cached_life_spec(data);
    let target = wire_skill_to_domain(target_wire);

    db.with_immediate_tx(|tx| {
        let (profile, _, version) = load_full_life_profile_in_tx(tx, spec, char_id, now_ms)?;
        let available_silver: i64 = tx.query_row(
            "SELECT silver FROM characters WHERE char_id = ?1",
            params![char_id as i64],
            |r| r.get(0),
        )?;
        let outcome = respec_profession(
            spec,
            &profile,
            target,
            available_silver.max(0) as u64,
            confirmed,
            now_ms,
        )
        .map_err(map_life_err)?;

        if outcome.silver_spent > 0 {
            let upd = tx.execute(
                "UPDATE characters SET silver = silver - ?1, version = version + 1
                 WHERE char_id = ?2 AND silver >= ?1",
                params![outcome.silver_spent as i64, char_id as i64],
            )?;
            if upd != 1 {
                return Err(DbError::rejected(
                    GameErrorCode::InsufficientCurrency,
                    "转修银两扣款冲突",
                ));
            }
        }
        save_life_profile_in_tx(tx, &outcome.next_profile, version, now_ms)?;

        tx.execute(
            "INSERT INTO audit_logs (action_type, actor_char_id, entity_id, detail_json, created_at)
             VALUES ('life_respec_profession', ?1, ?1, ?2, ?3)",
            params![
                char_id as i64,
                format!(
                    r#"{{"from":"{}","to":"{}","silver_spent":{},"wiped_season_score":{}}}"#,
                    life_skill_key(outcome.previous_profession),
                    life_skill_key(outcome.new_profession),
                    outcome.silver_spent,
                    outcome.wiped_season_score
                ),
                now_ms
            ],
        )?;
        build_life_profile_view_in_tx(tx, data, char_id, now_ms)
    })
}
