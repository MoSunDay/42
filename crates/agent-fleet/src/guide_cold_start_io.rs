//! Modality A/B telemetry emission & PII-checked JSONL archival helpers for `agent-fleet`
//! XianGuide cold-start batch campaigns.

use std::fs::{create_dir_all, File};
use std::io::{BufWriter, Write};
use std::path::Path;

use game_data::GameData;
use game_server::db::Database;
use game_server::guide_adapter::claim_step_reward_tx;
use serde::Serialize;
use serde_json::{json, Value};
use xianguide::spec::ordered_step_ids;
use xianguide::telemetry::{
    anon_player_id, build_combat_tutorial_record, build_macro_decision_step,
    contains_forbidden_pii, CombatTutorialInput, CombatTutorialRecord, DataSourceKind,
    MacroDecisionStep, MacroStepInput,
};

use crate::guide_personas::{deterministic_step_latency_ms, GuidePersonaProfile};

const QUIZ_STEP_IDS: [&str; 5] = [
    "ch3_04_potential_and_jade",
    "ch5_02_artifact_recharge_rule",
    "ch6_01_party_and_formation",
    "ch6_04_npc_gift_and_party_invite",
    "ch7_04_pvp_territory_convoy_hexagram",
];

/// Claim all 28 completed guide steps idempotently and append anonymized Modality A records.
#[allow(clippy::too_many_arguments)]
pub(crate) fn claim_all_steps_and_emit_macro(
    db: &Database,
    data: &GameData,
    cid: u64,
    anon_id: &str,
    fp: &str,
    profile: &GuidePersonaProfile,
    global_idx: usize,
    base_ts: i64,
    macro_out: &mut Vec<MacroDecisionStep>,
) -> Result<usize, String> {
    let ordered = ordered_step_ids(&data.newbie_guide);
    let mut emitted = 0usize;
    for (s_idx, sid) in ordered.iter().enumerate() {
        claim_step_reward_tx(db, data, cid, sid, base_ts + 100 + s_idx as i64)
            .map_err(|e| format!("claim {sid}: {e}"))?;
        let lat = deterministic_step_latency_ms(profile, global_idx, s_idx);
        let is_quiz = QUIZ_STEP_IDS.contains(&sid.as_str());
        let chosen = if is_quiz {
            json!({"op": "complete_step", "persona": profile.persona_tag, "quiz_passed": true})
        } else {
            json!({
                "op": "complete_step",
                "persona": profile.persona_tag,
                "class": profile.class_slug,
                "life": profile.life_profession,
            })
        };
        let step_rec = build_macro_decision_step(MacroStepInput {
            game_data_sha256: fp.to_string(),
            anon_player_id: anon_id.to_string(),
            source_kind: DataSourceKind::AgentFleetPersona,
            guide_step_id: sid.clone(),
            obs_snapshot: json!({
                "persona": profile.persona_tag,
                "class_id": profile.class_slug,
                "life_profession": profile.life_profession,
                "formation_preset": profile.formation_preset,
            }),
            legal_action_space: vec!["complete_step".into(), "open_hint".into()],
            chosen_action: chosen,
            decision_latency_ms: lat,
            hint_opened: profile.opens_hints,
            post_obs_delta: json!({"step_claimed": true, "graduated": s_idx + 1 == ordered.len()}),
            shaped_reward: 1.0,
            timestamp_ms: base_ts + (s_idx as i64) * 1_200,
        })
        .map_err(|e| format!("macro telemetry {sid}: {e}"))?;
        macro_out.push(step_rec);
        emitted += 1;
    }
    Ok(emitted)
}

/// Extract persisted `XianArena v1` combat drill pairs for one graduated agent character.
pub(crate) fn extract_persisted_combat_pairs_for_char(
    db: &Database,
    fp: &str,
    char_id: u64,
    fleet_anon_id: &str,
) -> Result<Vec<CombatTutorialRecord>, String> {
    let drill_anon = anon_player_id("xianguide-drill-telemetry-v1", char_id);
    db.with_conn(|conn| {
        let mut stmt = conn.prepare(
            "SELECT battle_kind, drill_id, turn, obs_tensors_json, player_action_json,
                    oracle_policy_json, oracle_value_v, regret_delta_v_pct
             FROM ai_guide_combat_pairs
             WHERE anon_player_id = ?1
             ORDER BY created_at ASC, turn ASC",
        )?;
        let rows = stmt.query_map([drill_anon.as_str()], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, f64>(6)?,
                r.get::<_, f64>(7)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (bkind, drill_id, turn, obs_s, pa_s, pi_s, v, regret) = row?;
            let obs_val: Value = serde_json::from_str(&obs_s).unwrap_or_else(|_| json!({}));
            let pa_val: Value = serde_json::from_str(&pa_s).unwrap_or_else(|_| json!({}));
            let mut pi_vec: Vec<f32> = serde_json::from_str(&pi_s).unwrap_or_default();
            if pi_vec.is_empty() {
                pi_vec = vec![0.15, 0.85];
            }
            let legal = vec![true; pi_vec.len()];
            if let Ok(rec) = build_combat_tutorial_record(CombatTutorialInput {
                game_data_sha256: fp.to_string(),
                anon_player_id: fleet_anon_id.to_string(),
                source_kind: DataSourceKind::AgentFleetPersona,
                battle_kind: bkind,
                drill_id,
                turn: turn.max(1) as u16,
                obs_tensors: obs_val,
                legal_mask: legal,
                player_action: pa_val,
                oracle_action: json!({"op": "oracle_plan"}),
                oracle_policy_pi: pi_vec,
                oracle_value_v: v as f32,
                regret_delta_v_pct: regret as f32,
                attribution_zh: "冷启动智能体演武决策复盘".into(),
            }) {
                out.push(rec);
            }
        }
        Ok(out)
    })
    .map_err(|e| format!("query combat pairs: {e}"))
}

/// Write UTF-8 JSONL rows while enforcing the zero-PII redline on every serialized line.
pub(crate) fn write_jsonl_checked<T: Serialize>(path: &Path, rows: &[T]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
    }
    let file = File::create(path).map_err(|e| format!("create {}: {e}", path.display()))?;
    let mut w = BufWriter::new(file);
    for row in rows {
        let line = serde_json::to_string(row).map_err(|e| format!("serialize: {e}"))?;
        if contains_forbidden_pii(&line) {
            return Err(format!("PII redline violated writing {}", path.display()));
        }
        writeln!(w, "{line}").map_err(|e| format!("write {}: {e}", path.display()))?;
    }
    w.flush().map_err(|e| format!("flush: {e}"))
}
