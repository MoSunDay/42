//! Authoritative NPC dialogue challenge offer assembly (`ChallengeDialogueOfferView`) & star record queries.

use game_data::{ChallengeStar, DialogueChallengeKind, GameData};
use shared_proto::{
    ChallengeDialogueOfferView, ChallengeStarOptionView, ChallengeStarRecordView, GameErrorCode,
};
use xiantier::{
    build_tier_preview_card, compute_reward_scale, error_code, recommend_star_for_score,
    resolve_dialogue_binding, score_character_loadout,
};

use crate::auth::AuthCharService;
use crate::daily::DailyQuotaService;
use crate::db::{params, Database, OptionalExtension};
use crate::party::PartyManager;

use super::guard::{map_display_name, validate_dialogue_entry, DialogueGuardError};

/// Immutable input bundle for constructing an authoritative NPC dialogue challenge offer.
#[derive(Debug, Clone, Copy)]
pub struct DialogueOfferInput<'a> {
    pub char_id: u64,
    pub kind: DialogueChallengeKind,
    pub map_id: &'a str,
    pub spawn_id: Option<u64>,
    pub floor: Option<u8>,
    pub today: i64,
}

/// Build the authoritative `ChallengeDialogueOfferView` for any of the 7 registered dialogue challenges.
pub fn build_dialogue_offer(
    db: &Database,
    data: &GameData,
    daily: &DailyQuotaService,
    parties: &PartyManager,
    input: DialogueOfferInput<'_>,
) -> Result<ChallengeDialogueOfferView, DialogueGuardError> {
    validate_dialogue_entry(
        data,
        parties,
        input.char_id,
        input.kind,
        input.map_id,
        input.floor,
    )?;

    let binding =
        resolve_dialogue_binding(data, input.kind).map_err(|e| (error_code(&e), e.to_string()))?;
    let char_snap = AuthCharService::build_char_snapshot_at_day(db, data, input.char_id, input.today)
        .map_err(|e| (e.error_code(), e.to_string()))?;
    let loadout = score_character_loadout(&char_snap.equipment, &char_snap.pets);
    let recommended_star = recommend_star_for_score(loadout)
        .max(binding.min_star)
        .min(binding.max_star);

    let record = query_star_record(db, input.char_id, input.kind)?;
    let (remaining_daily_quota, daily_limit) =
        query_remaining_quota(db, data, daily, input.char_id, &binding.activity_id, input.today);

    let mut options = Vec::with_capacity(ChallengeStar::all().len());
    for star in ChallengeStar::all() {
        let card = build_tier_preview_card(data, star, loadout)
            .map_err(|e| (error_code(&e), e.to_string()))?;
        let unlocked = star >= binding.min_star && star <= binding.max_star;
        let scale = if unlocked {
            compute_reward_scale(data, input.kind, star).ok()
        } else {
            None
        };
        let cleared_before =
            (record.first_clear_stars_mask & star.bit_mask()) != 0;

        options.push(ChallengeStarOptionView {
            star,
            tiangan_label: card.tiangan_badge,
            label: card.label,
            equip_summary: card.equip_summary,
            gem_level: card.gem_level,
            gem_summary: card.gem_summary,
            burn_active: card.burn_active,
            potential_active: card.potential_active,
            pet_summary: card.pet_summary,
            artifact_slots: card.artifact_slots,
            silver_mult_bps: scale.map_or(card.silver_mult_bps, |s| s.silver_mult_bps),
            material_qty_mult_bps: scale
                .map_or(card.material_qty_mult_bps, |s| s.material_qty_mult_bps),
            extra_roll_summary: card.extra_roll_summary,
            rare_treasure_mult_bps: scale
                .map_or(card.rare_treasure_mult_bps, |s| s.rare_treasure_mult_bps),
            vigor_mult_bps: scale.map_or(card.vigor_mult_bps, |s| s.vigor_mult_bps),
            recommended_power_hint: card.readiness.zh_label().to_string(),
            unlocked,
            cleared_before,
        });
    }

    let npc_name = resolve_npc_title(input.kind, input.floor);
    let map_name = map_display_name(data, input.map_id);
    let dialogue_greeting = build_contextual_greeting(
        input.kind,
        &binding.npc_greeting,
        map_name,
        input.spawn_id,
        input.floor,
    );

    Ok(ChallengeDialogueOfferView {
        kind: input.kind,
        npc_name,
        dialogue_greeting,
        map_id: input.map_id.to_string(),
        spawn_id: input.spawn_id,
        floor: input.floor,
        default_star: binding.default_star,
        recommended_star,
        highest_cleared_star: record.highest_cleared_star,
        first_clear_stars_mask: record.first_clear_stars_mask,
        remaining_daily_quota,
        daily_limit,
        multi_stage_lock: binding.multi_stage_lock,
        options,
    })
}

/// Query a character's persisted star clear record for one challenge kind (gracefully empty before migration).
pub fn query_star_record(
    db: &Database,
    char_id: u64,
    kind: DialogueChallengeKind,
) -> Result<ChallengeStarRecordView, DialogueGuardError> {
    let kind_key = kind.code();
    let row = db.with_conn(|conn| {
        let res = conn
            .query_row(
                "SELECT highest_cleared_star, first_clear_stars_mask, total_clears, fastest_turns_highest
                 FROM character_challenge_star_records
                 WHERE char_id = ?1 AND challenge_kind = ?2",
                params![char_id as i64, kind_key],
                |r| {
                    Ok((
                        r.get::<_, Option<i64>>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, Option<i64>>(3)?,
                    ))
                },
            )
            .optional();
        match res {
            Ok(opt) => Ok(opt),
            // Gracefully handle environments before `character_challenge_star_records` table exists
            Err(err) if err.to_string().contains("no such table") => Ok(None),
            Err(err) => Err(err.into()),
        }
    });

    match row {
        Ok(Some((highest_raw, mask, total_clears, fastest))) => Ok(ChallengeStarRecordView {
            kind,
            highest_cleared_star: highest_raw.and_then(|v| ChallengeStar::from_u8(v as u8)),
            first_clear_stars_mask: mask.clamp(0, 127) as u8,
            total_clears: total_clears.max(0) as u32,
            fastest_turns_highest: fastest.map(|t| t.clamp(0, i64::from(u16::MAX)) as u16),
        }),
        Ok(None) => Ok(ChallengeStarRecordView {
            kind,
            highest_cleared_star: None,
            first_clear_stars_mask: 0,
            total_clears: 0,
            fastest_turns_highest: None,
        }),
        Err(e) => Err((GameErrorCode::InternalError, e.to_string())),
    }
}

/// Query persisted star records across all 7 dialogue challenge kinds in canonical order.
pub fn query_all_star_records(
    db: &Database,
    char_id: u64,
) -> Result<Vec<ChallengeStarRecordView>, DialogueGuardError> {
    DialogueChallengeKind::all()
        .into_iter()
        .map(|kind| query_star_record(db, char_id, kind))
        .collect()
}

fn query_remaining_quota(
    db: &Database,
    data: &GameData,
    daily: &DailyQuotaService,
    char_id: u64,
    activity_id: &str,
    today: i64,
) -> (u16, u16) {
    match daily.query_activity_quota(db, data, char_id, activity_id, today) {
        Ok(q) => (q.banked_charges, q.daily_limit),
        // Spawn-gated challenges without a daily quota row (e.g. `pet_realm_hourly_boss`)
        Err(_) => (99, 99),
    }
}

fn resolve_npc_title(kind: DialogueChallengeKind, floor: Option<u8>) -> String {
    match kind {
        DialogueChallengeKind::StarMansion => "二十八宿·星官法身".into(),
        DialogueChallengeKind::HexagramTrial => "六十四卦·太极卦主".into(),
        DialogueChallengeKind::FivePeaksPurge => "五岳镇厄·接引真君".into(),
        DialogueChallengeKind::TaixuLabyrinth => "太虚秘境·守镜灵尊".into(),
        DialogueChallengeKind::NineHeavensTower => match floor {
            Some(f) => format!("九重问道塔·第{f}层守塔道人"),
            None => "九重问道塔·守塔道人".into(),
        },
        DialogueChallengeKind::DaoSparring => "天京演武场·论道执事".into(),
        DialogueChallengeKind::PetRealmHourlyBoss => "万灵栖境·整点护灵使".into(),
    }
}

fn build_contextual_greeting(
    kind: DialogueChallengeKind,
    base_greeting: &str,
    map_name: &str,
    spawn_id: Option<u64>,
    floor: Option<u8>,
) -> String {
    match (kind, spawn_id, floor) {
        (DialogueChallengeKind::NineHeavensTower, _, Some(f)) => {
            format!("【{map_name} · 第{f}层】{base_greeting}")
        }
        (_, Some(sid), _) => format!("【{map_name} · 降临编号#{sid}】{base_greeting}"),
        _ => format!("【{map_name}】{base_greeting}"),
    }
}
