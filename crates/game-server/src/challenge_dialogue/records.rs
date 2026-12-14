//! Atomic Turso persistence for per-character star difficulty clear records & one-time `6★ 甲`/`7★ 甲+` milestones.

use std::collections::BTreeMap;

use game_data::{ChallengeStar, DialogueChallengeKind, GameData};
use shared_proto::{ChallengeStarRecordView, ChallengeTierServerEvent};

use crate::db::{now_unix_ms, params, Database, DbError, OptionalExtension, TursoTx};
use crate::inventory::ItemGrant;
use crate::loot::tx_grant_structured_rewards;

/// Structured result of recording one dialogue-challenge star clear inside Turso.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StarClearOutcome {
    pub record: ChallengeStarRecordView,
    pub first_clear_milestone: Option<ChallengeTierServerEvent>,
    pub milestone_summary_lines: Vec<String>,
    pub world_broadcast: Option<String>,
}

/// Atomically persist a star clear inside an existing `BEGIN IMMEDIATE` transaction.
///
/// Guarantees:
/// - `highest_cleared_star` never regresses;
/// - `first_clear_stars_mask` atomically ORs `star.bit_mask()`;
/// - `6★ 甲` and `7★ 甲+` first-clear honor rewards & `audit_logs` fire strictly ONCE per `(char_id, kind, star)`.
pub fn record_challenge_star_clear_in_tx(
    tx: &TursoTx<'_>,
    data: &GameData,
    char_id: u64,
    kind: DialogueChallengeKind,
    star: ChallengeStar,
    turns_played: u16,
) -> Result<StarClearOutcome, DbError> {
    let kind_key = kind.code();
    let now_ms = now_unix_ms();

    let prev: Option<(i64, i64, i64, String, Option<i64>)> = tx
        .query_row(
            "SELECT highest_cleared_star, first_clear_stars_mask, total_clears, clears_by_star_json, fastest_turns_highest
             FROM character_challenge_star_records
             WHERE char_id = ?1 AND challenge_kind = ?2",
            params![char_id as i64, kind_key],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;

    let (prev_highest, prev_mask, prev_total, prev_json, prev_fastest) = prev.unwrap_or((
        0,
        0,
        0,
        "{}".to_string(),
        None,
    ));

    let prev_highest_u8 = prev_highest.clamp(0, 7) as u8;
    let prev_mask_u8 = prev_mask.clamp(0, 127) as u8;
    let prev_total_u32 = prev_total.max(0) as u32;
    let prev_fastest_u16 = prev_fastest.map(|v| v.clamp(0, i64::from(u16::MAX)) as u16);

    let star_u8 = star.as_u8();
    let bit = star.bit_mask();
    let is_first_clear_of_star = (prev_mask_u8 & bit) == 0;
    let next_mask = prev_mask_u8 | bit;
    let next_total = prev_total_u32.saturating_add(1);
    let next_highest = prev_highest_u8.max(star_u8);
    let turns = turns_played.max(1);
    let next_fastest = if star_u8 > prev_highest_u8 {
        Some(turns)
    } else if star_u8 == prev_highest_u8 {
        Some(prev_fastest_u16.map_or(turns, |old| old.min(turns)))
    } else {
        prev_fastest_u16
    };

    let mut by_star: BTreeMap<String, u32> =
        serde_json::from_str(&prev_json).unwrap_or_default();
    *by_star.entry(star.code().to_string()).or_insert(0) += 1;
    let next_json = serde_json::to_string(&by_star).unwrap_or_else(|_| "{}".into());

    tx.execute(
        "INSERT INTO character_challenge_star_records (
            char_id, challenge_kind, highest_cleared_star, first_clear_stars_mask,
            total_clears, clears_by_star_json, fastest_turns_highest, updated_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(char_id, challenge_kind) DO UPDATE SET
            highest_cleared_star = excluded.highest_cleared_star,
            first_clear_stars_mask = excluded.first_clear_stars_mask,
            total_clears = excluded.total_clears,
            clears_by_star_json = excluded.clears_by_star_json,
            fastest_turns_highest = excluded.fastest_turns_highest,
            updated_at = excluded.updated_at",
        params![
            char_id as i64,
            kind_key,
            i64::from(next_highest),
            i64::from(next_mask),
            i64::from(next_total),
            next_json,
            next_fastest.map(i64::from),
            now_ms
        ],
    )?;

    let mut first_clear_milestone = None;
    let mut milestone_summary_lines = Vec::new();
    let mut world_broadcast = None;

    if is_first_clear_of_star
        && matches!(star, ChallengeStar::Star6Jia | ChallengeStar::Star7JiaPlus)
    {
        let (grants, title_banner, broadcast_opt) = build_first_clear_milestone_bundle(kind, star);
        let loot_out = tx_grant_structured_rewards(
            tx,
            data,
            char_id,
            &format!("star_first_clear_{}", kind_key),
            &grants,
        )?;
        let bonus_summary = loot_out.summary_lines;
        milestone_summary_lines.push(title_banner.clone());
        milestone_summary_lines.extend(bonus_summary.iter().cloned());

        tx.execute(
            "INSERT INTO audit_logs (action_type, actor_char_id, entity_id, detail_json, created_at)
             VALUES ('challenge_star_first_clear', ?1, ?2, ?3, ?4)",
            params![
                char_id as i64,
                i64::from(star_u8),
                format!(
                    r#"{{"challenge_kind":"{}","star":{},"star_code":"{}","turns":{}}}"#,
                    kind_key,
                    star_u8,
                    star.code(),
                    turns
                ),
                now_ms
            ],
        )?;

        first_clear_milestone = Some(ChallengeTierServerEvent::FirstClearMilestone {
            kind,
            star,
            title_banner,
            bonus_summary,
        });
        world_broadcast = broadcast_opt;
    }

    Ok(StarClearOutcome {
        record: ChallengeStarRecordView {
            kind,
            highest_cleared_star: ChallengeStar::from_u8(next_highest),
            first_clear_stars_mask: next_mask,
            total_clears: next_total,
            fastest_turns_highest: next_fastest,
        },
        first_clear_milestone,
        milestone_summary_lines,
        world_broadcast,
    })
}

/// Convenience wrapper opening an atomic `BEGIN IMMEDIATE` transaction for `record_challenge_star_clear_in_tx`.
pub fn record_challenge_star_clear(
    db: &Database,
    data: &GameData,
    char_id: u64,
    kind: DialogueChallengeKind,
    star: ChallengeStar,
    turns_played: u16,
) -> Result<StarClearOutcome, DbError> {
    db.with_immediate_tx(|tx| {
        record_challenge_star_clear_in_tx(tx, data, char_id, kind, star, turns_played)
    })
}

fn build_first_clear_milestone_bundle(
    kind: DialogueChallengeKind,
    star: ChallengeStar,
) -> (Vec<ItemGrant>, String, Option<String>) {
    match star {
        ChallengeStar::Star7JiaPlus => (
            vec![
                ItemGrant::new("cur_silver", 60_000),
                ItemGrant::bound("elixir_burn_renewal", 1),
                ItemGrant::bound("elixir_pet_upgrade", 2),
            ],
            format!(
                "【首通荣誉 · {} · 7★ 甲+（燃烧满宝石）】破境留名！",
                kind.zh_title()
            ),
            Some(format!(
                "【全服捷报】有道友首次斩破「{} · 7★ 甲+（燃烧满宝石）」极境试炼！",
                kind.zh_title()
            )),
        ),
        _ => (
            vec![
                ItemGrant::new("cur_silver", 30_000),
                ItemGrant::bound("elixir_pet_upgrade", 1),
            ],
            format!("【首通荣誉 · {} · 6★ 甲】功参造化！", kind.zh_title()),
            None,
        ),
    }
}
