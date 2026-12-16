//! Automated 6-persona x N newbie full 28-step graduation playbook & cold-start AI trajectory
//! generator (`agent_fleet_persona` provenance, zero PII, real `game-server` transitions &
//! real `XianArena v1` combat drill tensors).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::Duration;

use game_data::GameData;
use game_server::auth::AuthCharService;
use game_server::char_sect::{create_wanderer, select_sect_and_sync};
use game_server::daily::DailyQuotaService;
use game_server::db::{now_unix_ms, Database};
use game_server::guide_adapter::{
    ack_tutorial_tip, query_guide_snapshot, record_domain_event, run_guide_drill,
    submit_quiz_answer_tx,
};
use game_server::guild::GuildManager;
use game_server::npc_bond::NpcBondManager;
use game_server::party::PartyManager;
use game_server::pvp::PvpBattleManager;
use game_server::net::session::SessionManager;
use game_server::tower_convoy::NineHeavensTowerManager;
use game_server::world::WorldManager;
use serde::{Deserialize, Serialize};
use shared_proto::{HeroAppearance, NpcBondServerMsg, TalentAllocation, WireGuideMode};
use xianguide::telemetry::{
    anon_player_id, compute_game_data_sha256, CombatTutorialRecord, MacroDecisionStep,
};
use xianguide::GuideDomainEvent;

use crate::guide_cold_start_io::{
    claim_all_steps_and_emit_macro, extract_persisted_combat_pairs_for_char, write_jsonl_checked,
};
use crate::guide_personas::{
    build_guide_persona_profile, deterministic_step_latency_ms, should_make_initial_quiz_mistake,
    GuidePersonaProfile, ALL_SIX_GUIDE_PERSONAS,
};

const COLD_START_SALT: &str = "xianguide-agent-fleet-cold-start-v1";

/// Receipt for a single auto-graduated agent character.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersonaGraduationReceipt {
    pub persona_tag: String,
    pub class_slug: String,
    pub life_profession: String,
    pub anon_player_id: String,
    pub completed_count: u16,
    pub claimed_count: usize,
    pub macro_steps_emitted: usize,
    pub combat_pairs_emitted: usize,
    pub quiz_wrong_retries: u32,
}

/// Summary report across a full 6-persona x N cold-start graduation campaign.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColdStartBatchSummary {
    pub game_data_sha256: String,
    pub agents_per_persona: usize,
    pub total_agents: usize,
    pub graduated_agents: usize,
    pub graduation_rate_pct: f32,
    pub total_macro_records: usize,
    pub total_combat_records: usize,
    pub total_quiz_retries: u32,
    pub per_persona_graduated: BTreeMap<String, usize>,
    pub sects_covered: Vec<String>,
    pub life_professions_covered: Vec<String>,
}

/// Run all 6 newbie personas x `agents_per_persona` fresh wanderers through 100% of the 28-step
/// newbie guide, optionally archiving PII-free JSONL shards ready for `scripts/export_guide_dataset.py`.
pub fn run_six_persona_cold_start_batch(
    agents_per_persona: usize,
    out_dir: Option<&Path>,
) -> Result<ColdStartBatchSummary, String> {
    let data = GameData::load_embedded().map_err(|e| format!("load GameData: {e}"))?;
    let fp = compute_game_data_sha256(&data);
    let mut macro_out = Vec::with_capacity(6 * agents_per_persona * 31);
    let mut combat_out = Vec::with_capacity(6 * agents_per_persona * 8);
    let mut per_persona: BTreeMap<String, usize> = BTreeMap::new();
    let mut sects = BTreeSet::new();
    let mut lifes = BTreeSet::new();
    let mut graduated = 0usize;
    let mut total_retries = 0u32;

    for (p_idx, persona_kind) in ALL_SIX_GUIDE_PERSONAS.iter().enumerate() {
        let db = Database::open_in_memory().map_err(|e| format!("open db: {e}"))?;
        let world = WorldManager::new(&data, &db).map_err(|e| format!("world: {e}"))?;
        let sessions = SessionManager::new(Duration::from_secs(60));
        let guilds = GuildManager::new();
        let daily = DailyQuotaService::new();
        let tower = NineHeavensTowerManager::new();
        let npc_bond = NpcBondManager::new();
        let parties = PartyManager::new();
        let pvp = PvpBattleManager::new();
        let base_ts = now_unix_ms() + (p_idx as i64) * 100_000;

        for a_idx in 0..agents_per_persona {
            let profile = build_guide_persona_profile(*persona_kind, a_idx);
            let receipt = run_single_agent_graduation(
                &db,
                &data,
                &world,
                &sessions,
                &guilds,
                &daily,
                &tower,
                &npc_bond,
                &parties,
                &pvp,
                &fp,
                &profile,
                p_idx * 1_000 + a_idx,
                base_ts + (a_idx as i64) * 5_000,
                &mut macro_out,
                &mut combat_out,
            )?;
            if receipt.completed_count == 31 && receipt.claimed_count == 31 {
                graduated += 1;
                *per_persona.entry(receipt.persona_tag.clone()).or_insert(0) += 1;
            }
            sects.insert(receipt.class_slug);
            lifes.insert(receipt.life_profession);
            total_retries += receipt.quiz_wrong_retries;
        }
    }

    if let Some(dir) = out_dir {
        write_jsonl_checked(&dir.join("macro_cold_start.jsonl"), &macro_out)?;
        write_jsonl_checked(&dir.join("combat_cold_start.jsonl"), &combat_out)?;
    }

    let total_agents = ALL_SIX_GUIDE_PERSONAS.len() * agents_per_persona;
    Ok(ColdStartBatchSummary {
        game_data_sha256: fp,
        agents_per_persona,
        total_agents,
        graduated_agents: graduated,
        graduation_rate_pct: if total_agents == 0 {
            0.0
        } else {
            100.0 * graduated as f32 / total_agents as f32
        },
        total_macro_records: macro_out.len(),
        total_combat_records: combat_out.len(),
        total_quiz_retries: total_retries,
        per_persona_graduated: per_persona,
        sects_covered: sects.into_iter().collect(),
        life_professions_covered: lifes.into_iter().collect(),
    })
}

#[allow(clippy::too_many_arguments)]
fn run_single_agent_graduation(
    db: &Database,
    data: &GameData,
    world: &WorldManager,
    sessions: &SessionManager,
    guilds: &GuildManager,
    daily: &DailyQuotaService,
    tower: &NineHeavensTowerManager,
    npc_bond: &NpcBondManager,
    parties: &PartyManager,
    pvp: &PvpBattleManager,
    fp: &str,
    profile: &GuidePersonaProfile,
    global_idx: usize,
    base_ts: i64,
    macro_out: &mut Vec<MacroDecisionStep>,
    combat_out: &mut Vec<CombatTutorialRecord>,
) -> Result<PersonaGraduationReceipt, String> {
    let user = format!("af_guide_{}_{}", profile.persona_tag, global_idx);
    let acc = AuthCharService::register(db, &user, "fleet_pass_999")
        .map_err(|e| format!("register {user}: {e}"))?;
    let (cid, _) = create_wanderer(
        db,
        data,
        acc,
        &format!("问道使者{}", global_idx % 999),
        &HeroAppearance::default(),
    )
    .map_err(|e| format!("create_wanderer: {e}"))?;
    let anon_id = anon_player_id(COLD_START_SALT, (global_idx as u64) + 1);

    // Chapter 1: Real HUD ack, sect select, talent allocate, and real first spar drill
    ack_tutorial_tip(db, data, cid, "ch1_01_world_hud", 1100, profile.opens_hints, base_ts + 1)
        .map_err(|e| format!("ch1_01 ack: {e}"))?;
    select_sect_and_sync(db, data, cid, profile.class_id)
        .map_err(|e| format!("select_sect: {e}"))?;
    let first_talent = data
        .class(profile.class_id)
        .ok_or("missing class spec")?
        .talents[0]
        .id
        .clone();
    AuthCharService::allocate_talents(
        db,
        data,
        cid,
        &[TalentAllocation {
            talent_id: first_talent,
            rank: 1,
        }],
    )
    .map_err(|e| format!("allocate_talents: {e}"))?;
    let _ = record_domain_event(
        db,
        data,
        cid,
        &GuideDomainEvent::SectSelected { class_id: profile.class_slug.into() },
        base_ts + 2,
    );
    let _ = record_domain_event(
        db,
        data,
        cid,
        &GuideDomainEvent::TalentsAllocated { points_spent: 1 },
        base_ts + 3,
    );
    let spar = run_guide_drill(db, data, cid, "drill_first_spar", base_ts + 4)
        .map_err(|e| format!("drill_first_spar: {e}"))?;
    if !spar.won {
        return Err("drill_first_spar did not win".into());
    }

    // Chapters 2..6 in strict chronological DAG order (submitting each chapter's quiz as it unlocks)
    let mut quiz_retries = 0u32;
    let ch2_to_ch3_3 = [
        GuideDomainEvent::VigorEarned { delta: 20, total_vigor: 140 },
        GuideDomainEvent::TipAcknowledged { step_id: "ch2_01_vigor_loop".into(), dwell_ms: 1500, hint_opened: profile.opens_hints },
        GuideDomainEvent::LifeSkillLearned { profession: profile.life_profession.into() },
        GuideDomainEvent::LifeCraftCompleted { profession: profile.life_profession.into(), recipe_id: profile.life_recipe_id.into() },
        GuideDomainEvent::CommissionInteracted { action: "browse".into() },
        GuideDomainEvent::EquipCrafted { appearance_id: "app_armor_qingyun_robe".into() },
        GuideDomainEvent::EquipIdentified { slot: "armor".into(), grade: "Ding".into() },
        GuideDomainEvent::EquipEquipped { slot: "armor".into() },
        GuideDomainEvent::BoundItemSalvaged,
        GuideDomainEvent::GemSynthed { gem_kind: "xuantie".into(), target_level: 2 },
        GuideDomainEvent::GemSocketed { gem_kind: "xuantie".into(), level: 2 },
    ];
    emit_events(db, data, cid, &ch2_to_ch3_3, base_ts + 10)?;
    quiz_retries += submit_one_quiz(db, data, cid, profile, global_idx, 0, "ch3_04_potential_and_jade", "quiz_ch3_potential_jade", base_ts + 25)?;

    let ch3_5_to_ch5_1 = [
        GuideDomainEvent::EquipEnlightened { school: profile.enlightenment_school.into() },
        GuideDomainEvent::EquipBurnReviewed,
        GuideDomainEvent::MarketTryOnInspected,
        GuideDomainEvent::EnteredMap { map_id: "L01".into() },
        GuideDomainEvent::WildPetCaptured { map_id: "L01".into(), grade: "Ding".into() },
        GuideDomainEvent::PetWashed,
        GuideDomainEvent::PetBookLearned { skill_id: "p_phys_crit_low".into() },
        GuideDomainEvent::PetFused { result_skill_count: 5 },
        GuideDomainEvent::PetLoadoutSet { slot_idx: 0 },
        GuideDomainEvent::ArtifactEquipped { artifact_id: "art_cangqiong_drum".into(), slot_idx: 2 },
        GuideDomainEvent::ArtifactRecharged { slot_idx: 2, added_charges: 2 },
    ];
    emit_events(db, data, cid, &ch3_5_to_ch5_1, base_ts + 30)?;
    quiz_retries += submit_one_quiz(db, data, cid, profile, global_idx, 1, "ch5_02_artifact_recharge_rule", "quiz_ch5_artifact_charge", base_ts + 45)?;

    let ch5_3_to_ch6_1 = [
        GuideDomainEvent::BattleArtifactCast { artifact_id: "art_cangqiong_drum".into() },
        GuideDomainEvent::BattleMedicineUsed { category: "heal_hp".into(), same_turn_count: 1 },
        GuideDomainEvent::BattleCompleted { battle_kind: "dao_sparring".into(), drill_id: Some("drill_artifact_med".into()), won: true },
        GuideDomainEvent::PartyFormationAdjusted { effect_id: profile.formation_effect_slug.into() },
    ];
    emit_events(db, data, cid, &ch5_3_to_ch6_1, base_ts + 50)?;
    quiz_retries += submit_one_quiz(db, data, cid, profile, global_idx, 2, "ch6_01_party_and_formation", "quiz_ch6_formation_tradeoff", base_ts + 58)?;

    let ch6_2 = [
        GuideDomainEvent::BattleMarkSet { mark_id: "focus".into() },
        GuideDomainEvent::BattleCompleted { battle_kind: "dao_sparring".into(), drill_id: Some("drill_formation_marks".into()), won: true },
    ];
    emit_events(db, data, cid, &ch6_2, base_ts + 62)?;

    // Ch6.3 & Ch6.4: Real XianBond talk + dialogue event + spirit tea gift + party invite + counterfactual quiz
    let today = daily.current_day();
    let bond_npc = "npc_m01_taishang_elder";
    let talk_msg = npc_bond
        .talk_npc(db, data, cid, bond_npc, today, Some(90_000 + global_idx as u64))
        .map_err(|e| format!("npc_bond talk: {e:?}"))?;
    let (talked_cnt, ev_id, is_pk) = match talk_msg {
        NpcBondServerMsg::TalkOutcome {
            talked_today_count,
            event: Some(ev),
            ..
        } => (talked_today_count, ev.event_id, ev.event_kind == "pk_challenge"),
        other => return Err(format!("unexpected TalkOutcome: {other:?}")),
    };
    let _ = npc_bond
        .respond_dialogue_event(db, data, world, sessions, pvp, cid, ev_id, if is_pk { 0 } else { 1 })
        .map_err(|e| format!("npc_bond respond: {e:?}"))?;
    let gift_msg = npc_bond
        .gift_npc(db, data, cid, bond_npc, today)
        .map_err(|e| format!("npc_bond gift: {e:?}"))?;
    let new_aff = match gift_msg {
        NpcBondServerMsg::EventResolved { new_affinity, .. } => new_affinity,
        _ => 39,
    };
    let (inv_msg, _) = npc_bond
        .invite_npc_to_party(db, data, world, parties, cid, bond_npc, Some(50))
        .map_err(|e| format!("npc_bond invite: {e:?}"))?;
    let accepted = matches!(inv_msg, NpcBondServerMsg::InviteOutcome { accepted: true, .. });
    emit_events(
        db,
        data,
        cid,
        &[
            GuideDomainEvent::NpcTalked { npc_id: bond_npc.into(), talked_today_count: talked_cnt },
            GuideDomainEvent::NpcDialogueEventResolved { npc_id: bond_npc.into(), event_kind: "dialogue_event".into(), pk_duel: false },
            GuideDomainEvent::NpcGifted { npc_id: bond_npc.into(), new_affinity: new_aff },
            GuideDomainEvent::NpcPartyInvited { npc_id: bond_npc.into(), accepted, affinity: new_aff },
        ],
        base_ts + 64,
    )?;
    quiz_retries += submit_one_quiz(
        db, data, cid, profile, global_idx, 3,
        "ch6_04_npc_gift_and_party_invite", "quiz_ch6_npc_bond_rules", base_ts + 68,
    )?;

    // Ch7.0: Redesigned Daily Hub + Right-Side Auto-Nav acknowledgment
    ack_tutorial_tip(db, data, cid, "ch7_00_daily_hub_and_auto_nav", 1500, profile.opens_hints, base_ts + 70)
        .map_err(|e| format!("ch7_00 ack: {e}"))?;

    // Chapters 7 & 8: Real Nine Heavens Tower, Taixu Labyrinth, 10-map atlas, Ch7 Quiz, Guild creation & 5v5 Graduation Trial
    let _ = tower
        .challenge_floor(db, data, daily, cid, "M01", 1, Some(true), 70_000 + global_idx as u64)
        .map_err(|e| format!("tower floor 1: {e}"))?;
    emit_events(
        db,
        data,
        cid,
        &[
            GuideDomainEvent::ActivityProgressed { activity_id: "nine_heavens_tower".into(), progress_steps: 1, won: true },
            GuideDomainEvent::ActivityProgressed { activity_id: "taixu_labyrinth".into(), progress_steps: 3, won: false },
        ],
        base_ts + 68,
    )?;
    ack_tutorial_tip(db, data, cid, "ch7_03_star_mansions_and_five_peaks", 1600, profile.opens_hints, base_ts + 72)
        .map_err(|e| format!("ch7_03 ack: {e}"))?;
    quiz_retries += submit_one_quiz(db, data, cid, profile, global_idx, 4, "ch7_04_pvp_territory_convoy_hexagram", "quiz_ch7_pvp_territory", base_ts + 73)?;

    let guild = guilds
        .create_guild(db, world, sessions, cid, &format!("仙盟{}号", global_idx))
        .map_err(|e| format!("create_guild: {e}"))?;
    record_domain_event(
        db,
        data,
        cid,
        &GuideDomainEvent::GuildJoinedOrCreated { guild_id: guild.guild_id },
        base_ts + 75,
    )
    .map_err(|e| format!("ch8_01 guild: {e}"))?;

    let grad = run_guide_drill(db, data, cid, "drill_graduation_5v5", base_ts + 80)
        .map_err(|e| format!("drill_graduation_5v5: {e}"))?;
    if !grad.won {
        return Err("drill_graduation_5v5 did not win".into());
    }

    let emitted_macro =
        claim_all_steps_and_emit_macro(db, data, cid, &anon_id, fp, profile, global_idx, base_ts, macro_out)?;
    let snap = query_guide_snapshot(db, data, cid, base_ts + 200)
        .map_err(|e| format!("final snapshot: {e}"))?;
    if snap.mode != WireGuideMode::Graduated || snap.completed_count != 31 {
        return Err(format!("agent {global_idx} did not reach 31/31 Graduated: {snap:?}"));
    }

    let combat_pairs = extract_persisted_combat_pairs_for_char(db, fp, cid, &anon_id)?;
    let emitted_combat = combat_pairs.len();
    combat_out.extend(combat_pairs);

    Ok(PersonaGraduationReceipt {
        persona_tag: profile.persona_tag.into(),
        class_slug: profile.class_slug.into(),
        life_profession: profile.life_profession.into(),
        anon_player_id: anon_id,
        completed_count: snap.completed_count,
        claimed_count: snap.claimed_steps.len(),
        macro_steps_emitted: emitted_macro,
        combat_pairs_emitted: emitted_combat,
        quiz_wrong_retries: quiz_retries,
    })
}

fn emit_events(
    db: &Database,
    data: &GameData,
    cid: u64,
    events: &[GuideDomainEvent],
    ts_start: i64,
) -> Result<(), String> {
    for (idx, ev) in events.iter().enumerate() {
        record_domain_event(db, data, cid, ev, ts_start + idx as i64)
            .map_err(|e| format!("domain event {idx}: {e}"))?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn submit_one_quiz(
    db: &Database,
    data: &GameData,
    cid: u64,
    profile: &GuidePersonaProfile,
    global_idx: usize,
    quiz_ordinal: usize,
    step_id: &str,
    quiz_id: &str,
    ts: i64,
) -> Result<u32, String> {
    let correct_idx = data
        .newbie_guide
        .steps
        .iter()
        .find(|s| s.id == step_id)
        .and_then(|s| s.quiz_card.as_ref())
        .map(|q| q.correct_option_idx as u8)
        .ok_or_else(|| format!("missing quiz spec for {step_id}"))?;
    let lat = deterministic_step_latency_ms(profile, global_idx, 100 + quiz_ordinal);
    let mut retries = 0u32;
    if should_make_initial_quiz_mistake(profile, global_idx, quiz_ordinal) {
        let wrong_idx = if correct_idx == 0 { 1 } else { 0 };
        let _ = submit_quiz_answer_tx(db, data, cid, step_id, quiz_id, wrong_idx, lat, ts);
        retries += 1;
    }
    let ans = submit_quiz_answer_tx(db, data, cid, step_id, quiz_id, correct_idx, lat + 200, ts + 1)
        .map_err(|e| format!("quiz {quiz_id}: {e}"))?;
    if !ans.correct {
        return Err(format!("quiz {quiz_id} did not pass"));
    }
    Ok(retries)
}
