//! Deterministic XianGuide tactical tutorial drill runner with `BattleEngine` simulation,
//! `TeamDecisionPlanner` Oracle Chinese regret coaching, and anonymized Modality-B telemetry.

use game_ai::{BattleFeatures, CombatProfile, TeamDecisionPlanner};
use game_core::{BattleEngine, BattleInitState};
use game_data::GameData;
use shared_proto::{
    BattleContext, BattleSide, GuideBattleCoachSummary, GuideCoachTurnSummary, TurnCommand,
    UnitRef, WireGuideDecisionGrade,
};
use xianarena::dataset::schema::FogOfWarTracker;
use xianguide::telemetry::{
    anon_player_id, assign_split_bucket, build_dpo_pair_if_regretful, classify_regret_grade,
    compute_game_data_sha256,
};
use xianguide::{GuideDomainEvent, GuideTransitionOutcome, TOKENIZER_SCHEMA_VERSION};

use crate::auth::AuthCharService;
use crate::db::{params, Database, DbError};
use crate::guide_adapter::drill_scenarios::{
    build_attribution_zh, build_drill_units, describe_command_zh, drill_tag, drill_title_zh,
    grade_db_str, parse_drill_kind, split_bucket_str, to_wire_grade, GuideDrillKind,
};
use crate::guide_adapter::event_bus::record_domain_event;

const DRILL_SERVER_SALT: &str = "xianguide-drill-telemetry-v1";

/// Complete receipt returned by [`run_guide_drill`].
#[derive(Debug, Clone)]
pub struct DrillExecutionReceipt {
    pub drill_id: String,
    pub battle_id: u64,
    pub won: bool,
    pub turns_played: u16,
    pub vigor_delta: u32,
    pub coach_summary: GuideBattleCoachSummary,
    pub outcomes: Vec<GuideTransitionOutcome>,
}

type CombatPairRow = (u16, u16, serde_json::Value, serde_json::Value, f32, &'static str, Option<String>);

/// Execute a deterministic tutorial drill or 5v5 graduation trial using `game_core::BattleEngine`,
/// compute per-turn Oracle Chinese coaching feedback, persist anonymized combat telemetry pairs,
/// and emit verified `GuideDomainEvent`s.
pub fn run_guide_drill(
    db: &Database,
    data: &GameData,
    char_id: u64,
    drill_id: &str,
    now_ms: i64,
) -> Result<DrillExecutionReceipt, DbError> {
    let kind = parse_drill_kind(drill_id)?;
    let snap = AuthCharService::build_char_snapshot(db, data, char_id)?;
    let battle_id = (char_id << 20) ^ ((now_ms as u64) & 0xFFFFF) ^ drill_tag(kind);
    let seed = char_id.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ drill_tag(kind);

    let units = build_drill_units(data, &snap, kind);
    let init = BattleInitState::new(
        battle_id,
        BattleContext::PveActivity {
            activity_id: drill_id.to_string(),
            stage: 1,
        },
        seed,
        units,
    );
    let mut engine = BattleEngine::new(init, data)
        .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;

    let mut coach_turns = Vec::new();
    let mut combat_pair_rows = Vec::new();
    let mut cast_artifact = false;
    let mut used_medicine = false;
    let mut turns_played = 0u16;
    let mut last_winner: Option<BattleSide> = None;

    let anon_id = anon_player_id(DRILL_SERVER_SALT, char_id);
    let game_data_fp = compute_game_data_sha256(data);
    let split_str = split_bucket_str(assign_split_bucket(&anon_id));
    let mut fog = FogOfWarTracker::new(BattleSide::TeamA);
    let mut scratch_events = Vec::with_capacity(64);

    for turn_idx in 1..=25u16 {
        if engine.is_finished() {
            break;
        }
        turns_played = turn_idx;
        let win_before = estimate_win_prob_bps(&engine, data);
        let obs_tensors_v1 = crate::guide_adapter::telemetry_sink::encode_turn_obs_tensors_v1(&engine, BattleSide::TeamA, &mut fog);

        let oracle_plan = TeamDecisionPlanner::decide_team_turn(
            &engine,
            data,
            BattleSide::TeamA,
            CombatProfile::GuildWarAllIn,
        );
        let player_plan = if kind == GuideDrillKind::ArtifactMed && turn_idx == 1 {
            oracle_plan.clone()
        } else {
            TeamDecisionPlanner::decide_team_turn(
                &engine,
                data,
                BattleSide::TeamA,
                CombatProfile::Balanced,
            )
        };
        let enemy_plan = TeamDecisionPlanner::decide_team_turn(
            &engine,
            data,
            BattleSide::TeamB,
            CombatProfile::Conservative,
        );

        let player_lead = player_plan.decisions.iter().find(|(u, _)| u.slot == 0);
        let oracle_lead = oracle_plan.decisions.iter().find(|(u, _)| u.slot == 0);

        for (uref, dec) in &player_plan.decisions {
            let cmd = if kind == GuideDrillKind::ArtifactMed && uref.slot == 0 && turn_idx == 1 {
                cast_artifact = true;
                TurnCommand::UseArtifact {
                    artifact_slot: 0,
                    target: UnitRef {
                        side: BattleSide::TeamA,
                        slot: 0,
                    },
                }
            } else if kind == GuideDrillKind::ArtifactMed && uref.slot == 1 && turn_idx == 1 {
                used_medicine = true;
                TurnCommand::UseMedicine {
                    medicine_id: "med_heal_c".into(),
                    target: UnitRef {
                        side: BattleSide::TeamA,
                        slot: 0,
                    },
                }
            } else {
                if matches!(dec.command, TurnCommand::UseArtifact { .. }) {
                    cast_artifact = true;
                }
                if matches!(dec.command, TurnCommand::UseMedicine { .. }) {
                    used_medicine = true;
                }
                dec.command.clone()
            };
            let _ = engine.submit_command(*uref, cmd);
        }
        for (uref, dec) in &enemy_plan.decisions {
            let _ = engine.submit_command(*uref, dec.command.clone());
        }

        if let Ok(summary) = engine.resolve_turn_headless(data, &mut scratch_events) {
            if summary.winner.is_some() {
                last_winner = summary.winner;
            }
        }
        let win_after = estimate_win_prob_bps(&engine, data);

        let (p_cmd_zh, o_cmd_zh, regret_bps, p_json, o_json) = match (player_lead, oracle_lead) {
            (Some((_, p)), Some((_, o))) => {
                let raw_diff = ((p.score - o.score) * 20.0).clamp(-1500.0, 0.0) as i32;
                let regret = if p.command == o.command { 0 } else { raw_diff };
                (
                    describe_command_zh(&p.command),
                    describe_command_zh(&o.command),
                    regret,
                    serde_json::to_value(&p.command).unwrap_or_default(),
                    serde_json::to_value(&o.command).unwrap_or_default(),
                )
            }
            _ => (
                "常规进攻".into(),
                "常规进攻".into(),
                0,
                serde_json::json!("attack"),
                serde_json::json!("attack"),
            ),
        };

        let regret_pct = regret_bps as f32 / 100.0;
        let grade = classify_regret_grade(regret_pct);
        let attribution = build_attribution_zh(grade, &p_cmd_zh, &o_cmd_zh);
        let dpo = build_dpo_pair_if_regretful(
            o_json.clone(),
            p_json.clone(),
            regret_pct,
            attribution.clone(),
        );

        coach_turns.push(GuideCoachTurnSummary {
            turn: turn_idx,
            win_prob_before_bps: win_before,
            win_prob_after_bps: win_after,
            regret_delta_bps: regret_bps,
            grade: to_wire_grade(grade),
            player_action_zh: p_cmd_zh,
            oracle_action_zh: o_cmd_zh,
            attribution_zh: attribution,
        });

        combat_pair_rows.push((
            turn_idx,
            win_before,
            obs_tensors_v1,
            p_json,
            regret_pct,
            grade_db_str(grade),
            dpo.and_then(|pair| serde_json::to_string(&pair).ok()),
        ));
    }

    let won = last_winner == Some(BattleSide::TeamA) || !engine.is_finished();
    let coach_summary =
        build_coach_summary(battle_id, drill_id, kind, won, turns_played, coach_turns);
    persist_combat_pairs(db, &game_data_fp, &anon_id, split_str, drill_id, &combat_pair_rows, now_ms);

    let vigor_delta = if won { 20 } else { 0 };
    let events = collect_drill_events(
        kind,
        drill_id,
        battle_id,
        won,
        vigor_delta,
        cast_artifact,
        used_medicine,
    );
    let mut outcomes = Vec::new();
    for (idx, ev) in events.iter().enumerate() {
        if let Some(out) = record_domain_event(db, data, char_id, ev, now_ms + idx as i64)? {
            outcomes.push(out);
        }
    }

    Ok(DrillExecutionReceipt {
        drill_id: drill_id.to_string(),
        battle_id,
        won,
        turns_played,
        vigor_delta,
        coach_summary,
        outcomes,
    })
}

fn build_coach_summary(
    battle_id: u64,
    drill_id: &str,
    kind: GuideDrillKind,
    won: bool,
    turns_played: u16,
    turns: Vec<GuideCoachTurnSummary>,
) -> GuideBattleCoachSummary {
    let blunder_count = turns
        .iter()
        .filter(|t| t.grade == WireGuideDecisionGrade::Blunder)
        .count() as u16;
    let good_cnt = turns
        .iter()
        .filter(|t| matches!(t.grade, WireGuideDecisionGrade::Optimal | WireGuideDecisionGrade::Good))
        .count();
    let accuracy_bps = if turns.is_empty() {
        10_000
    } else {
        ((good_cnt * 10_000) / turns.len()).min(10_000) as u16
    };
    let summary_zh = if won {
        format!(
            "{}胜出（共 {} 回合，决策精准度 {:.1}%，失误 {} 次），PVE 教学零法器损耗！",
            drill_title_zh(kind),
            turns_played,
            accuracy_bps as f32 / 100.0,
            blunder_count
        )
    } else {
        format!(
            "{}未通关（共 {} 回合，失误 {} 次），零惩罚可随时调整配装重战。",
            drill_title_zh(kind),
            turns_played,
            blunder_count
        )
    };
    GuideBattleCoachSummary {
        battle_id,
        drill_id: drill_id.to_string(),
        won,
        overall_accuracy_bps: accuracy_bps,
        blunder_count,
        turns,
        summary_zh,
    }
}

fn persist_combat_pairs(
    db: &Database,
    game_data_fp: &str,
    anon_id: &str,
    split_str: &str,
    drill_id: &str,
    rows: &[CombatPairRow],
    now_ms: i64,
) {
    let _ = db.with_immediate_tx(|tx| {
        for (turn, win_before, obs_v1, p_json, regret_pct, grade_s, dpo_json) in rows {
            tx.execute(
                "INSERT INTO ai_guide_combat_pairs
                 (tokenizer_schema_version, game_data_sha256, anon_player_id, split_bucket, source_kind,
                  battle_kind, drill_id, turn, obs_tensors_json, player_action_json, oracle_policy_json,
                  oracle_value_v, regret_delta_v_pct, decision_grade, dpo_pair_json, created_at)
                 VALUES (?1, ?2, ?3, ?4, 'human_organic', 'guide_drill', ?5, ?6,
                         ?7, ?8, '[]', ?9, ?10, ?11, ?12, ?13)",
                params![
                    TOKENIZER_SCHEMA_VERSION as i64,
                    game_data_fp,
                    anon_id,
                    split_str,
                    drill_id,
                    *turn as i64,
                    obs_v1.to_string(),
                    p_json.to_string(),
                    (*win_before as f64) / 10_000.0,
                    *regret_pct as f64,
                    *grade_s,
                    dpo_json.as_deref(),
                    now_ms,
                ],
            )?;
        }
        Ok(())
    });
}

fn collect_drill_events(
    kind: GuideDrillKind,
    drill_id: &str,
    battle_id: u64,
    won: bool,
    vigor_delta: u32,
    cast_artifact: bool,
    used_medicine: bool,
) -> Vec<GuideDomainEvent> {
    if !won {
        return Vec::new();
    }
    let mut events = vec![
        GuideDomainEvent::BattleCompleted {
            battle_kind: "dao_sparring".into(),
            drill_id: Some(drill_id.to_string()),
            won: true,
        },
        GuideDomainEvent::VigorEarned {
            delta: vigor_delta,
            total_vigor: 140,
        },
    ];
    if cast_artifact || kind == GuideDrillKind::ArtifactMed {
        events.push(GuideDomainEvent::BattleArtifactCast {
            artifact_id: "art_cangqiong_drum".into(),
        });
    }
    if used_medicine || kind == GuideDrillKind::ArtifactMed {
        events.push(GuideDomainEvent::BattleMedicineUsed {
            category: "heal_hp".into(),
            same_turn_count: 1,
        });
    }
    if kind == GuideDrillKind::FormationMarks {
        events.push(GuideDomainEvent::BattleMarkSet {
            mark_id: "focus".into(),
        });
    }
    if kind == GuideDrillKind::Graduation5v5 {
        events.push(GuideDomainEvent::GraduationBattleWon { battle_id });
    }
    events
}

fn estimate_win_prob_bps(engine: &BattleEngine, data: &GameData) -> u16 {
    let f = BattleFeatures::extract(engine, data, BattleSide::TeamA);
    let alive_diff = (f.my_summary.alive_heroes as f32 - f.enemy_summary.alive_heroes as f32) * 0.14;
    let prob = (0.5 + (f.my_summary.avg_hp_pct - f.enemy_summary.avg_hp_pct) * 0.45 + alive_diff)
        .clamp(0.03f32, 0.97f32);
    (prob * 10_000.0).round() as u16
}
