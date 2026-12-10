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
    build_five_peaks_encounter, BossScriptRuntime, CombatProfile, StrategyConfig,
    TeamDecisionPlanner,
};
use game_core::{
    compute_character_base_stats, generate_equipment, generate_pet, ArtifactInstance,
    ArtifactLoadout, BattleEngine, BattleInitState, BattleUnitInit, DeterministicRng,
    SkillBuild,
};
use game_data::{ClassId, EnlightenmentSchool, EquipSlot, GameData, GemKind, Grade};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use shared_proto::{BattleContext, BattleSide, DailyQuotaEntry, GameErrorCode, UnitRef};

use crate::auth::{equip_slot_to_str, AuthCharService};
use crate::daily::{
    grant_artifact_in_tx, grant_enlightenment_stone_in_tx, grant_gems_in_tx, grant_silver_in_tx,
    next_reward_item_id, DailyQuotaService,
};
use crate::db::{grade_str, now_unix_ms, Database, DbError};

pub const FIVE_PEAKS_TOTAL_STAGES: u8 = 5;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FivePeaksInstance {
    pub instance_id: u64,
    pub leader_char_id: u64,
    pub party_members: Vec<u64>,
    pub reset_day: i64,
    pub current_stage: u8,
    pub cleared_stages: Vec<u8>,
    pub completed: bool,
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
        let today = daily.current_day();

        // Check if leader already has an active unfinished instance from today -> resume cleanly!
        {
            let mut st = self.inner.lock().unwrap();
            if let Some(&iid) = st.active_by_leader.get(&leader_char_id) {
                if let Some(inst) = st.instances.get(&iid) {
                    if !inst.completed && inst.reset_day == today {
                        return Ok(inst.clone());
                    }
                }
                // Stale instance from a previous day -> purge cleanly
                st.active_by_leader.remove(&leader_char_id);
                st.instances.remove(&iid);
            }
        }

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
            reset_day: today,
            current_stage: next_stage,
            cleared_stages: already_paid.into_iter().collect(),
            completed: false,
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

        let stage = inst.current_stage;
        let (boss_units, boss_script) =
            build_five_peaks_encounter(data, stage, BattleSide::TeamB, seed);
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
                let player_squad = build_five_peaks_party_squad(db, data, inst.leader_char_id, seed)?;
                run_boss_script_stage(data, stage, player_squad, boss_units, &boss_script, seed)?
            }
        };

        if !victory {
            return Ok(FivePeaksStageOutcome {
                instance_id,
                stage,
                boss_title,
                victory: false,
                turns_played,
                triggered_mechanics,
                rewards_summary: vec![],
                s_grade_alert: None,
                dungeon_completed: false,
                updated_quota: None,
            });
        }

        // Check anti-farm payout guard for `(leader_char_id, reset_day, stage)`
        let should_pay_stage = {
            let mut st = self.inner.lock().unwrap();
            st.paid_stages_today
                .entry((inst.leader_char_id, inst.reset_day))
                .or_default()
                .insert(stage)
        };

        let is_final_stage = stage == FIVE_PEAKS_TOTAL_STAGES;
        let today = daily.current_day();

        let (rewards_summary, s_grade_alert, updated_quota) = db.with_immediate_tx(|tx| {
            let mut rewards = Vec::new();
            let mut s_alert: Option<String> = None;

            if should_pay_stage {
                let mut rng = DeterministicRng::new(
                    seed ^ inst.leader_char_id.wrapping_mul(0x55AA_1234) ^ (stage as u64 * 997),
                );
                // Stage 1..4 pay 6,000 silver each; Stage 5 pays 18,000 silver -> exact 42,000 total!
                let stage_silver = if is_final_stage { 18_000i64 } else { 6_000i64 };
                grant_silver_in_tx(tx, inst.leader_char_id, stage_silver)?;
                rewards.push(format!("第 {stage} 关银两 +{stage_silver}"));

                // Primary faucet: 4-school Enlightenment Stones (炎阳/幽冥/疾风/青莲)
                let schools = [
                    EnlightenmentSchool::Yanyang,
                    EnlightenmentSchool::Youming,
                    EnlightenmentSchool::Jifeng,
                    EnlightenmentSchool::Qinglian,
                ];
                let school = schools[(stage as usize + rng.next_u64() as usize) % schools.len()];
                let stone_grade = if is_final_stage {
                    match rng.next_u64() % 100 {
                        0..=14 => Grade::S,
                        15..=69 => Grade::A,
                        _ => Grade::B,
                    }
                } else if rng.next_u64() % 100 < 35 {
                    Grade::A
                } else {
                    Grade::B
                };
                let stone_cnt = if is_final_stage { 2 } else { 1 };
                grant_enlightenment_stone_in_tx(
                    tx,
                    inst.leader_char_id,
                    school,
                    stone_grade,
                    stone_cnt,
                )?;
                rewards.push(format!("{:?} 级点化灵石 x{stone_cnt}", stone_grade));
                if stone_grade == Grade::S {
                    s_alert = Some("五岳诛邪掉落 S 级绝品点化灵石！".into());
                }

                // Defensive gems on intermediate stages (Xuantie / Biyu)
                if !is_final_stage {
                    let gk = if stage % 2 == 1 {
                        GemKind::Xuantie
                    } else {
                        GemKind::Biyu
                    };
                    grant_gems_in_tx(tx, data, inst.leader_char_id, gk, 2, 1)?;
                    rewards.push("2 级防御宝石 x1".into());
                } else {
                    // Stage 5 Finale: B~S Equipment Blank + Team Tactic Artifact!
                    let eq_grade = match rng.next_u64() % 100 {
                        0..=9 => Grade::S,
                        10..=49 => Grade::A,
                        _ => Grade::B,
                    };
                    let slots = EquipSlot::all();
                    let slot = slots[(rng.next_u64() as usize) % slots.len()];
                    let eq_id = next_reward_item_id();
                    let eq = generate_equipment(data, eq_id, slot, eq_grade, &mut rng)
                        .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;
                    let affixes_json = serde_json::to_string(&eq.affixes)?;
                    let trad = if eq.tradable { 1 } else { 0 };
                    tx.execute(
                        "INSERT INTO items_equipment (
                            item_id, owner_char_id, slot, name, grade, primary_value, secondary_value,
                            affixes_json, gem_kind, gem_level, potential_active, activated_war_epoch,
                            extension_charges, enlightenment_json, tradable, location, version, updated_at
                         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL, 0, 0, NULL, 0, NULL, ?9, 'bag', 1, ?10)",
                        params![
                            eq_id as i64,
                            inst.leader_char_id as i64,
                            equip_slot_to_str(slot),
                            eq.name,
                            grade_str(eq_grade),
                            eq.primary_value as i64,
                            eq.secondary_value as i64,
                            affixes_json,
                            trad,
                            now_unix_ms()
                        ],
                    )?;
                    rewards.push(format!("{:?} 级装备「{}」x1", eq_grade, eq.name));
                    if eq_grade == Grade::S {
                        s_alert = Some(format!("五岳魔尊掉落 S 级装备「{}」！", eq.name));
                    }

                    // Tactic artifact from Five Peaks loot pool
                    let arts = [
                        "art_fanhun_talisman",
                        "art_fuyao_flag",
                        "art_zhoutian_banner",
                        "art_ganlin_chalice",
                    ];
                    let art_id = arts[(rng.next_u64() as usize) % arts.len()];
                    let spec = data.artifact(art_id).unwrap();
                    let rolled = if rng.next_u64() % 100 < 40 {
                        Grade::A
                    } else {
                        Grade::B
                    };
                    let art_grade = rolled.max(spec.min_grade).min(spec.max_grade);
                    grant_artifact_in_tx(tx, data, inst.leader_char_id, art_id, art_grade, 4)?;
                    rewards.push(format!("{:?} 级法器「{}」x1", art_grade, spec.name));
                }
            }

            let quota = if is_final_stage {
                Some(DailyQuotaService::consume_quota_in_tx(
                    tx,
                    data,
                    inst.leader_char_id,
                    "five_peaks_purge",
                    1,
                    true,
                    today,
                )?)
            } else {
                None
            };

            Ok((rewards, s_alert, quota))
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

    /// Enter (or resume) and execute all remaining stages `current_stage..=5` of 五岳诛邪.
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
    );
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
    leader_char_id: u64,
    seed: u64,
) -> Result<Vec<BattleUnitInit>, DbError> {
    let snap = AuthCharService::build_char_snapshot(db, data, leader_char_id)?;
    let mut rng = DeterministicRng::new(seed ^ 0x5555_9001);
    let mut out = Vec::with_capacity(5);

    let build0 = SkillBuild::validate_and_create(data, snap.class_id, &snap.talents)
        .unwrap_or_else(|_| SkillBuild::base_only(snap.class_id));
    let mut loadout0 = ArtifactLoadout::new();
    for a in &snap.artifacts {
        if let Some(s) = a.equipped_slot {
            if let Ok(inst) =
                ArtifactInstance::new(data, a.item_id, a.artifact_id.clone(), a.grade, a.charges)
            {
                let _ = loadout0.equip(data, inst, s as usize);
            }
        }
    }
    // Equip a PvE-free 锁魂镇岳铃 on slot 9 if free so Stage 4 rage-interrupt mechanic is counterable!
    if loadout0.get(9).is_none() && !loadout0.contains_template("art_suohun_bell") {
        if let Ok(bell) = ArtifactInstance::new(data, 790_000, "art_suohun_bell", Grade::A, 10) {
            let _ = loadout0.equip(data, bell, 9);
        }
    }
    let pet0 = generate_pet(data, 790_100, "pet_yunling", Grade::A, &mut rng).unwrap();
    let mut stats0 = snap.stats;
    // Ensure a fresh C-starter player matched with a full dungeon team has safe-set baseline parity
    stats0.hp = stats0.hp.max(4600);
    stats0.patk = stats0.patk.max(1200);
    stats0.matk = stats0.matk.max(1200);
    stats0.pdef = stats0.pdef.max(850);
    stats0.mdef = stats0.mdef.max(850);
    stats0.spd = stats0.spd.max(620);

    let mut lead = BattleUnitInit::hero(
        UnitRef {
            side: BattleSide::TeamA,
            slot: 0,
        },
        snap.name,
        snap.class_id,
        snap.hero_asset_id,
        stats0,
    )
    .with_build(build0)
    .with_artifacts(loadout0)
    .with_pet_roster(vec![pet0]);
    lead.initial_rage = 90;
    out.push(lead);

    let teammates = [
        (ClassId::Lingxu, "五岳队友·灵虚", "pet_yunling", &["art_suohun_bell", "art_taiqing_vase"][..]),
        (ClassId::Tianjian, "五岳队友·天剑", "pet_cangyuan_chi", &["art_pojun_sword"][..]),
        (ClassId::Xuanlei, "五岳队友·玄雷", "pet_jiuwei_fox", &["art_lihuo_lamp"][..]),
        (ClassId::Jishi, "五岳队友·济世", "pet_xuanjia_turtle", &["art_taiqing_vase", "art_ganlin_chalice"][..]),
    ];
    for (idx, (cid, name, pet_arch, arts)) in teammates.into_iter().enumerate() {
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
                Grade::A,
                10,
            ) {
                let _ = lo.equip(data, inst, aidx);
            }
        }
        let pet = generate_pet(data, 790_101 + idx as u64, pet_arch, Grade::A, &mut rng).unwrap();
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
        .with_pet_roster(vec![pet]);
        u.initial_rage = 90;
        out.push(u);
    }

    Ok(out)
}
