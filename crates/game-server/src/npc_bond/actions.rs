//! Mutating XianBond actions: daily 10-NPC social dialogue, random event response (incl. PK),
//! affinity-based party recruitment, and spirit-tea gifting.

use game_data::GameData;
use shared_proto::{BattleSnapshot, GameErrorCode, NpcBondServerMsg, PartySnapshot};
use xianbond::{
    align_npc_rating_to_player, deterministic_roll_100, evaluate_daily_npc_talk,
    evaluate_party_invite, resolve_dialogue_event_choice, roll_dialogue_event, stage_for_affinity,
    DailyTalkCheck, NpcEventKind, GIFT_AFFINITY_GAIN, MAX_DAILY_NPC_TALKS, TALK_BASE_AFFINITY_GAIN,
};

use crate::auth::AuthCharService;
use crate::db::{now_unix_ms, Database};
use crate::net::session::SessionManager;
use crate::party::PartyManager;
use crate::pvp::PvpBattleManager;
use crate::world::WorldManager;

use super::{NpcBondManager, NPC_TEA_GIFT_SILVER_COST};

impl NpcBondManager {
    /// Execute social dialogue with `npc_id`, enforcing 10 distinct NPCs/day and rolling a random event.
    pub fn talk_npc(
        &self,
        db: &Database,
        data: &GameData,
        char_id: u64,
        npc_id: &str,
        reset_day: i64,
        seed_override: Option<u64>,
    ) -> Result<NpcBondServerMsg, GameErrorCode> {
        let npc = data.npc(npc_id).ok_or(GameErrorCode::InvalidTarget)?;
        let char_snap = AuthCharService::build_char_snapshot_at_day(db, data, char_id, reset_day)
            .map_err(|e| e.error_code())?;
        let aligned = align_npc_rating_to_player(data, &char_snap);
        let talked_ids = db
            .list_daily_talked_npcs(char_id, reset_day)
            .map_err(|_| GameErrorCode::InternalError)?;

        match evaluate_daily_npc_talk(&talked_ids, npc_id) {
            DailyTalkCheck::DailyLimitReached {
                used_count,
                limit,
                message_zh,
            } => {
                let row = db
                    .get_npc_bond(char_id, npc_id)
                    .map_err(|_| GameErrorCode::InternalError)?;
                Ok(NpcBondServerMsg::TalkOutcome {
                    npc_id: npc.id.clone(),
                    dialogue_line: message_zh,
                    affinity_delta: 0,
                    new_affinity: row.affinity,
                    stage_label: stage_for_affinity(row.affinity).zh_label().to_string(),
                    talked_today_count: used_count,
                    daily_talk_limit: limit,
                    already_talked_today: false,
                    limit_reached: true,
                    event: None,
                })
            }
            DailyTalkCheck::RepeatSameNpcToday { used_count, .. } => {
                let row = db
                    .get_npc_bond(char_id, npc_id)
                    .map_err(|_| GameErrorCode::InternalError)?;
                let line = npc
                    .chat_lines
                    .get((row.talk_count_total as usize) % npc.chat_lines.len().max(1))
                    .cloned()
                    .unwrap_or_else(|| npc.greeting.clone());
                let pending = self
                    .pending_events
                    .find_active_for(char_id, npc_id, reset_day)
                    .map(|e| e.to_wire_view());
                Ok(NpcBondServerMsg::TalkOutcome {
                    npc_id: npc.id.clone(),
                    dialogue_line: format!("（今日已结交闲谈，不重复消耗额度）{line}"),
                    affinity_delta: 0,
                    new_affinity: row.affinity,
                    stage_label: stage_for_affinity(row.affinity).zh_label().to_string(),
                    talked_today_count: used_count,
                    daily_talk_limit: MAX_DAILY_NPC_TALKS,
                    already_talked_today: true,
                    limit_reached: false,
                    event: pending,
                })
            }
            DailyTalkCheck::AllowNew { next_used_count, .. } => {
                let seed = seed_override.unwrap_or_else(|| {
                    (now_unix_ms() as u64)
                        ^ char_id.wrapping_mul(0x9E37_79B9_7F4A_7C15)
                        ^ (reset_day as u64).wrapping_mul(0xBF58_476D)
                });
                let rolled = roll_dialogue_event(npc, &aligned.rating_label, seed);
                let updated = db
                    .record_daily_npc_talk(
                        char_id,
                        reset_day,
                        npc_id,
                        event_kind_code(rolled.kind),
                        TALK_BASE_AFFINITY_GAIN as i16,
                    )
                    .map_err(|_| GameErrorCode::InternalError)?;
                let pending = self
                    .pending_events
                    .insert(char_id, npc.id.clone(), reset_day, rolled);
                let line = npc
                    .chat_lines
                    .get((updated.talk_count_total as usize) % npc.chat_lines.len().max(1))
                    .cloned()
                    .unwrap_or_else(|| npc.greeting.clone());
                Ok(NpcBondServerMsg::TalkOutcome {
                    npc_id: npc.id.clone(),
                    dialogue_line: line,
                    affinity_delta: TALK_BASE_AFFINITY_GAIN as i16,
                    new_affinity: updated.affinity,
                    stage_label: stage_for_affinity(updated.affinity).zh_label().to_string(),
                    talked_today_count: next_used_count,
                    daily_talk_limit: MAX_DAILY_NPC_TALKS,
                    already_talked_today: false,
                    limit_reached: false,
                    event: Some(pending.to_wire_view()),
                })
            }
        }
    }

    /// Resolve a player's choice on an active dialogue random event (launches live PK duel if accepted).
    #[allow(clippy::too_many_arguments)]
    pub fn respond_dialogue_event(
        &self,
        db: &Database,
        data: &GameData,
        world: &WorldManager,
        sessions: &SessionManager,
        pvp: &PvpBattleManager,
        char_id: u64,
        event_id: u64,
        choice_idx: u8,
    ) -> Result<(NpcBondServerMsg, Option<BattleSnapshot>), GameErrorCode> {
        let pending = self
            .pending_events
            .take_for_resolution(event_id, char_id)
            .ok_or(GameErrorCode::BadRequest)?;
        let res = resolve_dialogue_event_choice(&pending.rolled, choice_idx);

        if res.launch_pk_battle {
            let battle_snap = pvp.start_npc_pk_duel(
                db,
                data,
                world,
                sessions,
                char_id,
                &pending.npc_id,
                pending.event_id,
                pending.reset_day,
                pending.rolled.reward_silver,
            )?;
            let row = db
                .get_npc_bond(char_id, &pending.npc_id)
                .map_err(|_| GameErrorCode::InternalError)?;
            return Ok((
                NpcBondServerMsg::EventResolved {
                    event_id,
                    npc_id: pending.npc_id,
                    outcome_text: res.outcome_text,
                    affinity_delta: 0,
                    new_affinity: row.affinity,
                    stage_label: stage_for_affinity(row.affinity).zh_label().to_string(),
                    rewards_summary: vec!["切磋 PK 实战已开启！胜负均获友好度与礼遇！".into()],
                    battle_started: true,
                },
                Some(battle_snap),
            ));
        }

        let updated = db
            .apply_npc_event_settlement(
                char_id,
                pending.reset_day,
                &pending.npc_id,
                res.affinity_delta,
                res.silver_reward,
                None,
            )
            .map_err(|_| GameErrorCode::InternalError)?;
        let mut rewards = Vec::new();
        if res.silver_reward > 0 {
            rewards.push(format!("灵石 +{}", res.silver_reward));
        }
        if res.affinity_delta > 0 {
            rewards.push(format!("友好度 +{}", res.affinity_delta));
        }
        Ok((
            NpcBondServerMsg::EventResolved {
                event_id,
                npc_id: pending.npc_id,
                outcome_text: res.outcome_text,
                affinity_delta: res.affinity_delta,
                new_affinity: updated.affinity,
                stage_label: stage_for_affinity(updated.affinity).zh_label().to_string(),
                rewards_summary: rewards,
                battle_started: false,
            },
            None,
        ))
    }

    /// Evaluate affinity-based party invite acceptance and add the NPC to `PartyManager` if accepted.
    #[allow(clippy::too_many_arguments)]
    pub fn invite_npc_to_party(
        &self,
        db: &Database,
        data: &GameData,
        world: &WorldManager,
        parties: &PartyManager,
        char_id: u64,
        npc_id: &str,
        roll_override: Option<u8>,
    ) -> Result<(NpcBondServerMsg, Option<PartySnapshot>), GameErrorCode> {
        let npc = data.npc(npc_id).ok_or(GameErrorCode::InvalidTarget)?;
        let row = db
            .get_npc_bond(char_id, npc_id)
            .map_err(|_| GameErrorCode::InternalError)?;
        let roll = roll_override.unwrap_or_else(|| {
            deterministic_roll_100(
                (now_unix_ms() as u64)
                    ^ char_id.wrapping_mul(0xBF58_476D)
                    ^ npc.fixed_pet.signature_seed,
            )
        });
        let decision = evaluate_party_invite(row.affinity, npc.personality, roll);
        if !decision.accepted {
            return Ok((
                NpcBondServerMsg::InviteOutcome {
                    npc_id: npc.id.clone(),
                    accepted: false,
                    probability_pct: decision.probability_pct,
                    reply_line: npc.invite_decline_line.clone(),
                    hint_text: decision.hint_zh,
                    party_snapshot: None,
                },
                None,
            ));
        }

        let mutation = parties.add_npc_companion(db, data, world, char_id, npc_id)?;
        let snap = mutation
            .party_id
            .and_then(|pid| parties.snapshot_for_party(pid, db, data, world));
        Ok((
            NpcBondServerMsg::InviteOutcome {
                npc_id: npc.id.clone(),
                accepted: true,
                probability_pct: decision.probability_pct,
                reply_line: npc.invite_accept_line.clone(),
                hint_text: decision.hint_zh,
                party_snapshot: snap.clone(),
            },
            snap,
        ))
    }

    /// Offer a once-per-day spirit tea gift (100 silver -> +24 affinity).
    pub fn gift_npc(
        &self,
        db: &Database,
        data: &GameData,
        char_id: u64,
        npc_id: &str,
        reset_day: i64,
    ) -> Result<NpcBondServerMsg, GameErrorCode> {
        let npc = data.npc(npc_id).ok_or(GameErrorCode::InvalidTarget)?;
        let updated = db.gift_npc_with_silver(
            char_id,
            reset_day,
            npc_id,
            NPC_TEA_GIFT_SILVER_COST,
            GIFT_AFFINITY_GAIN as i16,
        )?;
        Ok(NpcBondServerMsg::EventResolved {
            event_id: 0,
            npc_id: npc.id.clone(),
            outcome_text: format!(
                "你向 {} 奉上一盏清茗灵茶，对方欣然受礼，友好度提升 +{}！",
                npc.name, GIFT_AFFINITY_GAIN
            ),
            affinity_delta: GIFT_AFFINITY_GAIN as i16,
            new_affinity: updated.affinity,
            stage_label: stage_for_affinity(updated.affinity).zh_label().to_string(),
            rewards_summary: vec![
                format!("消费 {} 灵石", NPC_TEA_GIFT_SILVER_COST),
                format!("友好度 +{}", GIFT_AFFINITY_GAIN),
            ],
            battle_started: false,
        })
    }
}

const fn event_kind_code(kind: NpcEventKind) -> &'static str {
    match kind {
        NpcEventKind::PkChallenge => "pk_challenge",
        NpcEventKind::DaoRiddle => "dao_riddle",
        NpcEventKind::GiftExchange => "gift_exchange",
        NpcEventKind::SecretRumor => "secret_rumor",
        NpcEventKind::QuietChat => "quiet_chat",
    }
}
