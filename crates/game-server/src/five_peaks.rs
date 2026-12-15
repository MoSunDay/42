//! 「五岳诛邪」 (`five_peaks_purge`) — 5-Stage Mechanic Puzzle Team Dungeon (Daily Cap 1).
//!
//! Features:
//! - Wires all 5 real declarative `BossScript` encounters from `game-ai` (Stage 1..=5)
//! - Full instance lifecycle: create -> per-stage checkpoint settlement -> disconnect resume ->
//!   Stage 5 final completion & instance cleanup -> daily quota enforcement
//! - Anti-farm stage-payout guard (`(char_id, reset_day, stage)` pays out at most once per day)
//! - Primary faucet for 4-school Enlightenment Stones (炎阳/幽冥/疾风/青莲) + B~S gear & tactical artifacts.

use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use game_ai::{
    build_five_peaks_encounter_with_star, BossScriptRuntime, CombatProfile, StrategyConfig,
    TeamDecisionPlanner,
};
use game_core::{
    compute_character_base_stats, generate_pet, ArtifactInstance, ArtifactLoadout, BattleEngine,
    BattleInitState, BattleUnitInit, DeterministicRng, SkillBuild,
};
use game_data::{ChallengeStar, ClassId, DialogueChallengeKind, FormationPos, GameData, Grade, PartyEffectKind};
use xiantier::{assert_locked_instance_star, error_code as tier_error_code, resolve_and_validate_star};
use serde::{Deserialize, Serialize};
use shared_proto::{BattleContext, BattleSide, DailyQuotaEntry, GameErrorCode, UnitRef};

use crate::auth::AuthCharService;
use crate::daily::DailyQuotaService;
use crate::db::{Database, DbError};
use crate::loot::{tx_dispatch_loot_table, LootContext};
use crate::party::PartyCombatantSpec;

pub const FIVE_PEAKS_TOTAL_STAGES: u8 = 5;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FivePeaksInstance {
    pub instance_id: u64,
    pub leader_char_id: u64,
    pub party_members: Vec<u64>,
    #[serde(default)]
    pub member_formations: Vec<(u64, FormationPos, PartyEffectKind)>,
    pub reset_day: i64,
    pub current_stage: u8,
    pub cleared_stages: Vec<u8>,
    pub completed: bool,
    pub challenge_star: ChallengeStar,
    pub star_scaling_active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FivePeaksStageOutcome {
    pub instance_id: u64,
    pub stage: u8,
    pub boss_title: String,
    pub victory: bool,
    pub turns_played: u16,
    pub triggered_mechanics: Vec<String>,
    pub rewards_summary: Vec<String>,
    pub s_grade_alert: Option<String>,
    pub dungeon_completed: bool,
    pub updated_quota: Option<DailyQuotaEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FivePeaksRunOutcome {
    pub instance_id: u64,
    pub stages_cleared: Vec<u8>,
    pub total_turns: u16,
    pub all_rewards: Vec<String>,
    pub s_grade_alert: Option<String>,
    pub completed: bool,
    pub summary: String,
}

#[derive(Default)]
struct FivePeaksState {
    instances: HashMap<u64, FivePeaksInstance>,
    active_by_leader: HashMap<u64, u64>,
    /// Anti-farm guard: `(char_id, reset_day)` -> set of stages (`1..=5`) that already paid out today.
    paid_stages_today: HashMap<(u64, i64), BTreeSet<u8>>,
}

/// Authoritative dungeon instance manager for 五岳诛邪 (`five_peaks_purge`).
pub struct FivePeaksManager {
    next_instance_id: AtomicU64,
    inner: Mutex<FivePeaksState>,
}

impl Default for FivePeaksManager {
    fn default() -> Self {
        Self::new()
    }
}

impl FivePeaksManager {
    pub fn new() -> Self {
        Self {
            next_instance_id: AtomicU64::new(1),
            inner: Mutex::new(FivePeaksState::default()),
        }
    }

    pub fn active_instance_count(&self) -> usize {
        self.inner.lock().unwrap().instances.len()
    }

    pub fn get_active_instance_for_leader(&self, leader_char_id: u64) -> Option<FivePeaksInstance> {
        let st = self.inner.lock().unwrap();
        let iid = st.active_by_leader.get(&leader_char_id)?;
        st.instances.get(iid).cloned()
    }

    /// Create a new 五岳诛邪 instance OR resume an existing unfinished instance for `leader_char_id`
    /// on the same logical day (disconnect recovery without losing cleared stage progress!).
    pub fn enter_or_resume(
        &self,
        db: &Database,
        data: &GameData,
        daily: &DailyQuotaService,
        leader_char_id: u64,
        current_map_id: &str,
        party_members: Vec<u64>,
    ) -> Result<FivePeaksInstance, DbError> {
        self.enter_or_resume_with_star(db, data, daily, leader_char_id, current_map_id, party_members, None)
    }

    /// Enter or resume a Five Peaks instance with an explicit locked `ChallengeStar` (anti-tamper across stages 1..5).
    #[allow(clippy::too_many_arguments)]
    pub fn enter_or_resume_with_star(
        &self,
        db: &Database,
        data: &GameData,
        daily: &DailyQuotaService,
        leader_char_id: u64,
        current_map_id: &str,
        party_members: Vec<u64>,
        requested_star: Option<ChallengeStar>,
    ) -> Result<FivePeaksInstance, DbError> {
        let today = daily.current_day();
        let kind = DialogueChallengeKind::FivePeaksPurge;

        // Check if leader already has an active unfinished instance from today -> enforce locked star & resume!
        {
            let mut st = self.inner.lock().unwrap();
            if let Some(&iid) = st.active_by_leader.get(&leader_char_id) {
                if let Some(inst) = st.instances.get(&iid) {
                    if !inst.completed && inst.reset_day == today {
                        assert_locked_instance_star(data, kind, inst.challenge_star, requested_star)
                            .map_err(|e| DbError::rejected(tier_error_code(&e), e.to_string()))?;
                        return Ok(inst.clone());
                    }
                }
                st.active_by_leader.remove(&leader_char_id);
                st.instances.remove(&iid);
            }
        }
        let resolved_star = resolve_and_validate_star(data, kind, requested_star)
            .map_err(|e| DbError::rejected(tier_error_code(&e), e.to_string()))?;

        // Validate map (M01), party size (3..=5), and daily cap (1/day)
        let party_size = party_members.len().min(u8::MAX as usize) as u8;
        daily.validate_entry(
            db,
            data,
            leader_char_id,
            "five_peaks_purge",
            current_map_id,
            party_size,
            1,
        )?;

        let instance_id = self.next_instance_id.fetch_add(1, Ordering::Relaxed);
        let already_paid = {
            let st = self.inner.lock().unwrap();
            st.paid_stages_today
                .get(&(leader_char_id, today))
                .cloned()
                .unwrap_or_default()
        };
        let next_stage = (1..=FIVE_PEAKS_TOTAL_STAGES)
            .find(|s| !already_paid.contains(s))
            .unwrap_or(1);

        let inst = FivePeaksInstance {
            instance_id,
            leader_char_id,
            party_members,
            member_formations: Vec::new(),
            reset_day: today,
            current_stage: next_stage,
            cleared_stages: already_paid.into_iter().collect(),
            completed: false,
            challenge_star: resolved_star,
            star_scaling_active: requested_star.is_some(),
        };

        let mut st = self.inner.lock().unwrap();
        st.active_by_leader.insert(leader_char_id, instance_id);
        st.instances.insert(instance_id, inst.clone());
        Ok(inst)
    }

    /// Abandon an active dungeon instance cleanly (note: already-paid stages for today remain
    /// recorded in `paid_stages_today` to prevent abandoning before Stage 5 to re-farm Stages 1..4!).
    pub fn abandon_instance(&self, leader_char_id: u64) -> bool {
        let mut st = self.inner.lock().unwrap();
        if let Some(iid) = st.active_by_leader.remove(&leader_char_id) {
            st.instances.remove(&iid);
            true
        } else {
            false
        }
    }

    /// Execute the current stage (`1..=5`) of `instance_id` against the real `BossScript` encounter.
    /// - Defeat: consumes 0 quota, keeps `current_stage` for retry.
    /// - Victory: grants per-stage checkpoint rewards (enlightenment stones + silver + stage 5 finale
    ///   gear/artifact), advances `current_stage`; on Stage 5 completion, consumes daily quota (1/1)
    ///   and destroys the finished instance cleanly!
    pub fn challenge_current_stage(
        &self,
        db: &Database,
        data: &GameData,
        daily: &DailyQuotaService,
        instance_id: u64,
        forced_outcome: Option<bool>,
        seed: u64,
    ) -> Result<FivePeaksStageOutcome, DbError> {
        self.challenge_current_stage_with_star(db, data, daily, instance_id, None, forced_outcome, seed)
    }

    /// Challenge the current stage enforcing the instance's entry-locked `ChallengeStar`.
    #[allow(clippy::too_many_arguments)]
    pub fn challenge_current_stage_with_star(
        &self,
        db: &Database,
        data: &GameData,
        daily: &DailyQuotaService,
        instance_id: u64,
        attempted_star: Option<ChallengeStar>,
        forced_outcome: Option<bool>,
        seed: u64,
    ) -> Result<FivePeaksStageOutcome, DbError> {
        let inst = {
            let st = self.inner.lock().unwrap();
            st.instances
                .get(&instance_id)
                .cloned()
                .ok_or_else(|| {
                    DbError::rejected(GameErrorCode::BadRequest, "五岳诛邪副本实例不存在或已结束")
                })?
        };
        if inst.completed || inst.current_stage > FIVE_PEAKS_TOTAL_STAGES {
            return Err(DbError::rejected(
                GameErrorCode::DailyQuotaExhausted,
                "本次五岳诛邪已全部通关",
            ));
        }

        let locked_star = assert_locked_instance_star(
            data,
            DialogueChallengeKind::FivePeaksPurge,
            inst.challenge_star,
            attempted_star,
        )
        .map_err(|e| DbError::rejected(tier_error_code(&e), e.to_string()))?;
        let stage = inst.current_stage;
        let (boss_units, boss_script) =
            build_five_peaks_encounter_with_star(data, stage, locked_star, BattleSide::TeamB, seed);
        let boss_title = boss_script.title.clone();

        let (victory, turns_played, triggered_mechanics) = match forced_outcome {
            Some(v) => (
                v,
                5,
                boss_script
                    .rules
                    .iter()
                    .map(|r| r.id.clone())
                    .collect::<Vec<_>>(),
            ),
            None => {
                let player_squad = build_five_peaks_party_squad(db, data, &inst, seed)?;
                run_boss_script_stage(data, stage, player_squad, boss_units, &boss_script, seed)?
            }
        };

        if !victory {
            let mut loss_summary = Vec::new();
            if let Ok(settled) = crate::life_adapter::battle_vigor::settle_pve_vigor(
                db, data, 33, xianlife::ports::BattleKind::FivePeaksPurge, &inst.party_members, false, turns_played,
            ) {
                if let Some(lead) = settled.into_iter().find(|s| s.char_id == inst.leader_char_id) {
                    loss_summary.push(lead.summary_line);
                }
            }
            return Ok(FivePeaksStageOutcome {
                instance_id,
                stage,
                boss_title,
                victory: false,
                turns_played,
                triggered_mechanics,
                rewards_summary: loss_summary,
                s_grade_alert: None,
                dungeon_completed: false,
                updated_quota: None,
            });
        }

        // Anti-farm payout guard per real DB-backed member `(member_cid, reset_day, stage)`
        let mut real_members: Vec<u64> = inst
            .party_members
            .iter()
            .copied()
            .filter(|&cid| {
                cid > 0
                    && (cid == inst.leader_char_id
                        || db.get_character(cid as i64).ok().flatten().is_some())
            })
            .collect();
        if !real_members.contains(&inst.leader_char_id) {
            real_members.insert(0, inst.leader_char_id);
        }
        let mut eligible_pay_members: Vec<u64> = Vec::new();
        {
            let mut st = self.inner.lock().unwrap();
            for &mcid in &real_members {
                if st
                    .paid_stages_today
                    .entry((mcid, inst.reset_day))
                    .or_default()
                    .insert(stage)
                {
                    eligible_pay_members.push(mcid);
                }
            }
        }
        let should_pay_stage = eligible_pay_members.contains(&inst.leader_char_id);

        let is_final_stage = stage == FIVE_PEAKS_TOTAL_STAGES;
        let today = daily.current_day();

        let (mut rewards_summary, s_grade_alert, updated_quota) = db.with_immediate_tx(|tx| {
            let mut rewards = Vec::new();
            let mut s_alert: Option<String> = None;

            let table_id = if is_final_stage {
                "lt_five_peaks_finale"
            } else {
                "lt_five_peaks_stage"
            };
            let map_ctx = if is_final_stage { "M06" } else { "M01" };
            for &member_cid in &eligible_pay_members {
                let is_leader = member_cid == inst.leader_char_id;
                let member_seed = seed ^ member_cid.wrapping_mul(0x55AA_1234) ^ (stage as u64 * 997);
                let mut lctx = LootContext::new("five_peaks_purge", member_seed).with_map(map_ctx, false);
                if inst.star_scaling_active {
                    lctx = lctx.with_challenge_star(data, DialogueChallengeKind::FivePeaksPurge, locked_star);
                }
                let out = tx_dispatch_loot_table(tx, data, member_cid, table_id, lctx)?;
                if is_leader {
                    rewards.extend(out.summary_lines);
                }
                if s_alert.is_none() {
                    s_alert = out.s_grade_alert;
                }
            }
            let _ = should_pay_stage;

            let mut leader_quota = None;
            if is_final_stage {
                for &member_cid in &real_members {
                    if inst.star_scaling_active {
                        if let Ok(rec) = crate::challenge_dialogue::record_challenge_star_clear_in_tx(
                            tx, data, member_cid, DialogueChallengeKind::FivePeaksPurge, locked_star, turns_played,
                        ) {
                            if member_cid == inst.leader_char_id {
                                rewards.extend(rec.milestone_summary_lines);
                            }
                        }
                    }
                    if let Ok(q) = DailyQuotaService::consume_quota_in_tx(
                        tx,
                        data,
                        member_cid,
                        "five_peaks_purge",
                        1,
                        true,
                        today,
                    ) {
                        if member_cid == inst.leader_char_id {
                            leader_quota = Some(q);
                        }
                    }
                }
            }

            Ok((rewards, s_alert, leader_quota))
        })?;

        // Advance stage or finalize & destroy instance on Stage 5 completion
        {
            let mut st = self.inner.lock().unwrap();
            if is_final_stage {
                st.active_by_leader.remove(&inst.leader_char_id);
                st.instances.remove(&instance_id);
            } else if let Some(live) = st.instances.get_mut(&instance_id) {
                if !live.cleared_stages.contains(&stage) {
                    live.cleared_stages.push(stage);
                }
                live.current_stage = stage + 1;
            }
        }

        let vig_star = inst.star_scaling_active.then_some((DialogueChallengeKind::FivePeaksPurge, locked_star));
        if let Ok(settled) = crate::life_adapter::battle_vigor::settle_pve_vigor_with_star(
            db, data, 33, xianlife::ports::BattleKind::FivePeaksPurge, &real_members, true, turns_played, vig_star,
        ) {
            if let Some(lead) = settled.into_iter().find(|s| s.char_id == inst.leader_char_id) {
                rewards_summary.push(lead.summary_line);
            }
        }

        Ok(FivePeaksStageOutcome {
            instance_id,
            stage,
            boss_title,
            victory: true,
            turns_played,
            triggered_mechanics,
            rewards_summary,
            s_grade_alert,
            dungeon_completed: is_final_stage,
            updated_quota,
        })
    }

    /// Enter (or resume) and execute all remaining stages `current_stage..=5` of 五岳诛邪
    /// carrying a live party's real `Following` members, free `FormationPos`, and `PartyEffectKind`.
    #[allow(clippy::too_many_arguments)]
    pub fn run_full_dungeon_with_party(
        &self,
        db: &Database,
        data: &GameData,
        daily: &DailyQuotaService,
        leader_char_id: u64,
        current_map_id: &str,
        party_specs: Vec<PartyCombatantSpec>,
        seed: u64,
    ) -> Result<FivePeaksRunOutcome, DbError> {
        self.run_full_dungeon_with_party_and_star(
            db, data, daily, leader_char_id, current_map_id, party_specs, None, seed,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn run_full_dungeon_with_party_and_star(
        &self,
        db: &Database,
        data: &GameData,
        daily: &DailyQuotaService,
        leader_char_id: u64,
        current_map_id: &str,
        party_specs: Vec<PartyCombatantSpec>,
        star: Option<ChallengeStar>,
        seed: u64,
    ) -> Result<FivePeaksRunOutcome, DbError> {
        let mut party_members: Vec<u64> = party_specs.iter().map(|s| s.char_id).collect();
        while party_members.len() < 3 {
            party_members.push(0);
        }
        let inst = self.enter_or_resume_with_star(
            db, data, daily, leader_char_id, current_map_id, party_members, star,
        )?;
        {
            let mut st = self.inner.lock().unwrap();
            if let Some(live) = st.instances.get_mut(&inst.instance_id) {
                live.member_formations = party_specs
                    .into_iter()
                    .map(|s| (s.char_id, s.formation_pos, s.effect))
                    .collect();
            }
        }
        self.execute_remaining_stages(db, data, daily, inst, seed)
    }

    /// Enter (or resume) and execute all remaining stages `current_stage..=5` of 五岳诛邪.
    #[allow(clippy::too_many_arguments)]
    pub fn run_full_dungeon(
        &self,
        db: &Database,
        data: &GameData,
        daily: &DailyQuotaService,
        leader_char_id: u64,
        current_map_id: &str,
        party_members: Vec<u64>,
        seed: u64,
    ) -> Result<FivePeaksRunOutcome, DbError> {
        let inst = self.enter_or_resume(
            db,
            data,
            daily,
            leader_char_id,
            current_map_id,
            party_members,
        )?;
        self.execute_remaining_stages(db, data, daily, inst, seed)
    }

    fn execute_remaining_stages(
        &self,
        db: &Database,
        data: &GameData,
        daily: &DailyQuotaService,
        inst: FivePeaksInstance,
        seed: u64,
    ) -> Result<FivePeaksRunOutcome, DbError> {
        let mut stages_cleared = Vec::new();
        let mut total_turns = 0u16;
        let mut all_rewards = Vec::new();
        let mut s_grade_alert = None;
        let mut completed = false;

        for stg in inst.current_stage..=FIVE_PEAKS_TOTAL_STAGES {
            let res = self.challenge_current_stage(
                db,
                data,
                daily,
                inst.instance_id,
                None,
                seed.wrapping_add(stg as u64 * 1009),
            )?;
            total_turns = total_turns.saturating_add(res.turns_played);
            if !res.victory {
                break;
            }
            stages_cleared.push(res.stage);
            all_rewards.extend(res.rewards_summary);
            if res.s_grade_alert.is_some() {
                s_grade_alert = res.s_grade_alert;
            }
            if res.dungeon_completed {
                completed = true;
                break;
            }
        }

        let summary = if completed {
            format!(
                "五岳诛邪 5 关全通！（共 {} 回合，已结算每日通关配额 1/1）",
                total_turns
            )
        } else {
            format!(
                "五岳诛邪推进至第 {} 关（已保留关卡进度，可调整配装继续挑战）",
                stages_cleared.last().copied().unwrap_or(0)
            )
        };
        Ok(FivePeaksRunOutcome {
            instance_id: inst.instance_id,
            stages_cleared,
            total_turns,
            all_rewards,
            s_grade_alert,
            completed,
            summary,
        })
    }
}

fn run_boss_script_stage(
    data: &GameData,
    stage: u8,
    player_units: Vec<BattleUnitInit>,
    boss_units: Vec<BattleUnitInit>,
    script: &game_ai::BossScript,
    seed: u64,
) -> Result<(bool, u16, Vec<String>), DbError> {
    let mut all_units = player_units;
    all_units.extend(boss_units);
    let init = BattleInitState::new(
        seed,
        BattleContext::PveActivity {
            activity_id: "five_peaks_purge".into(),
            stage,
        },
        seed,
        all_units,
    )
    .with_encounter_summary(game_ai::five_peaks_stage_summary(stage));
    let mut engine = BattleEngine::new(init, data)
        .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;
    let mut runtime = BossScriptRuntime::new();
    let player_strat = StrategyConfig::from_profile(CombatProfile::GuildWarAllIn);

    let mut turns = 0u16;
    while !engine.is_finished() && turns < 45 {
        let p_plan = TeamDecisionPlanner::decide_team_turn_with_strategy(
            &engine,
            data,
            BattleSide::TeamA,
            &player_strat,
        );
        for (u, act) in p_plan.decisions {
            let _ = engine.submit_command(u, act.command);
        }

        let b_plan = runtime.decide_boss_turn(&mut engine, data, BattleSide::TeamB, script);
        for (u, act) in b_plan.decisions {
            let _ = engine.submit_command(u, act.command);
        }

        let res = engine
            .resolve_turn(data)
            .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;
        turns = res.turn;
        if res.finished {
            let mech_ids: Vec<String> = runtime
                .triggered_rule_ids
                .into_iter()
                .map(|(_, id)| id)
                .collect();
            return Ok((res.winner == Some(BattleSide::TeamA), turns, mech_ids));
        }
    }
    let mech_ids: Vec<String> = runtime
        .triggered_rule_ids
        .into_iter()
        .map(|(_, id)| id)
        .collect();
    Ok((false, turns, mech_ids))
}

fn build_five_peaks_party_squad(
    db: &Database,
    data: &GameData,
    inst: &FivePeaksInstance,
    seed: u64,
) -> Result<Vec<BattleUnitInit>, DbError> {
    let mut rng = DeterministicRng::new(seed ^ 0x5555_9001);
    let mut out = Vec::with_capacity(5);

    let mut real_ids: Vec<u64> = inst
        .party_members
        .iter()
        .copied()
        .filter(|&cid| {
            cid > 0
                && (cid == inst.leader_char_id
                    || db.get_character(cid as i64).ok().flatten().is_some())
        })
        .take(5)
        .collect();
    if !real_ids.contains(&inst.leader_char_id) {
        real_ids.insert(0, inst.leader_char_id);
        real_ids.truncate(5);
    }

    let mut lead_snap_opt = None;
    let mut lead_stats_opt = None;
    for (slot, cid) in real_ids.iter().copied().enumerate() {
        let snap = AuthCharService::build_char_snapshot(db, data, cid)?;
        let (fpos, peff) = inst
            .member_formations
            .iter()
            .find(|(id, _, _)| *id == cid)
            .map(|&(_, p, e)| (p, e))
            .unwrap_or((FormationPos::default_for_slot(slot as u8), PartyEffectKind::Balanced));
        let build = SkillBuild::validate_and_create(data, snap.class_id, &snap.talents)
            .unwrap_or_else(|_| SkillBuild::base_only(snap.class_id));
        let mut loadout = ArtifactLoadout::new();
        for a in &snap.artifacts {
            if let Some(s) = a.equipped_slot {
                if let Ok(inst_a) =
                    ArtifactInstance::new(data, a.item_id, a.artifact_id.clone(), a.grade, a.charges)
                {
                    let _ = loadout.equip(data, inst_a, s as usize);
                }
            }
        }
        if slot == 0 && loadout.get(9).is_none() && !loadout.contains_template("art_suohun_bell") {
            if let Ok(bell) = ArtifactInstance::new(data, 790_000, "art_suohun_bell", Grade::Yi, 10)
            {
                let _ = loadout.equip(data, bell, 9);
            }
        }
        let pet = generate_pet(data, 790_100 + slot as u64, "pet_yunling", Grade::Yi, &mut rng).unwrap();
        let mut stats = snap.stats;
        stats.hp = stats.hp.max(4600);
        stats.patk = stats.patk.max(1200);
        stats.matk = stats.matk.max(1200);
        stats.pdef = stats.pdef.max(850);
        stats.mdef = stats.mdef.max(850);
        stats.spd = stats.spd.max(620);

        if slot == 0 {
            lead_snap_opt = Some(snap.clone());
            lead_stats_opt = Some(stats);
        }
        let hero_apps = shared_proto::extract_equipped_appearances(&snap.equipment);
        let mut hero = BattleUnitInit::hero(
            UnitRef {
                side: BattleSide::TeamA,
                slot: slot as u8,
            },
            snap.name,
            snap.class_id,
            snap.hero_asset_id,
            stats,
        )
        .with_build(build)
        .with_artifacts(loadout)
        .with_pet_roster(vec![pet])
        .with_formation(fpos, peff)
        .with_equipped_appearances(hero_apps);
        hero.initial_rage = 90;
        out.push(hero);
    }

    if real_ids.len() == 1 {
        if let (Some(lead_snap), Some(lead_stats)) = (lead_snap_opt.as_ref(), lead_stats_opt) {
            let mut helpers =
                game_core::build_solo_matched_helpers(data, lead_snap, lead_stats, seed)
                    .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;
            for h in &mut helpers {
                h.initial_rage = 90;
            }
            out.extend(helpers);
            return Ok(out);
        }
    }

    let teammates = [
        (ClassId::Lingxu, "五岳队友·灵虚", "pet_yunling", &["art_suohun_bell", "art_taiqing_vase"][..]),
        (ClassId::Tianjian, "五岳队友·天剑", "pet_cangyuan_chi", &["art_pojun_sword"][..]),
        (ClassId::Xuanlei, "五岳队友·玄雷", "pet_jiuwei_fox", &["art_lihuo_lamp"][..]),
        (ClassId::Jishi, "五岳队友·济世", "pet_xuanjia_turtle", &["art_taiqing_vase", "art_ganlin_chalice"][..]),
    ];
    for (idx, (cid, name, pet_arch, arts)) in teammates.into_iter().enumerate() {
        let next_slot = idx + 1;
        if next_slot < out.len() {
            continue;
        }
        let cls = data.class(cid).unwrap();
        let mut st = compute_character_base_stats(data, cid).unwrap();
        st.hp = (st.hp as f32 * 2.3) as u32;
        st.patk = (st.patk as f32 * 2.1) as u32;
        st.matk = (st.matk as f32 * 2.1) as u32;
        st.pdef = (st.pdef as f32 * 2.0) as u32;
        st.mdef = (st.mdef as f32 * 2.0) as u32;
        st.spd = (st.spd as f32 * 1.9) as u32;
        let mut lo = ArtifactLoadout::new();
        for (aidx, aid) in arts.iter().enumerate() {
            if let Ok(inst) = ArtifactInstance::new(
                data,
                790_200 + (idx * 10 + aidx) as u64,
                *aid,
                Grade::Yi,
                10,
            ) {
                let _ = lo.equip(data, inst, aidx);
            }
        }
        let pet = generate_pet(data, 790_101 + idx as u64, pet_arch, Grade::Yi, &mut rng).unwrap();
        let mut u = BattleUnitInit::hero(
            UnitRef {
                side: BattleSide::TeamA,
                slot: (idx + 1) as u8,
            },
            name,
            cid,
            cls.hero_asset_id.clone(),
            st,
        )
        .with_artifacts(lo)
        .with_pet_roster(vec![pet])
        .with_equipped_appearances(
            game_core::generate_npc_random_equipment(data, seed ^ ((idx as u64 + 1) * 0x94D0_49BB), &[Grade::Yi, Grade::Jia], 25, 0.0).appearances,
        );
        u.initial_rage = 90;
        out.push(u);
    }

    Ok(out)
}
