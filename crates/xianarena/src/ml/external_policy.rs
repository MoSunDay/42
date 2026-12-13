//! Zero-Dependency HTTP/JSON External Policy Bridge (`ExternalHttpPolicy`) for XianArena.
//!
//! Evaluates any external neural reasoning backend directly inside the authoritative Rust
//! `BattleEngine` with strict zero-leakage `PartialObsState` and zero game-specific heuristics.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use game_ai::{BattlePolicy, PartialBattleView, TeamPolicyOutput, UnitPolicyDecision};
use game_core::battle::{
    is_sealed_all, is_sealed_magic, opposite_side, unlocked_skills_for_build, BattleEngine,
};
use game_data::GameData;
use serde::{Deserialize, Serialize};
use shared_proto::{BattleSide, TurnCommand, UnitRef};

use crate::dataset::schema::{
    compute_unit_legal_mask, extract_partial_obs, FogOfWarTracker, ObservedEnemyUnitState,
    OmniscientUnitState,
};

#[derive(Debug, Clone, Serialize)]
pub(crate) struct LegalActionWire {
    pub(crate) idx: usize,
    pub(crate) kind: String,
    pub(crate) card_id: String,
    pub(crate) target_is_ally: bool,
    pub(crate) target_slot: u8,
    pub(crate) requires_pre_cleanse: bool,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct UnitLegalWire {
    pub(crate) slot: u8,
    pub(crate) actions: Vec<LegalActionWire>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct ExternalTurnRequest<'a> {
    pub(crate) battle_id: u64,
    pub(crate) turn: u16,
    pub(crate) observer_side: String,
    pub(crate) ally_units: &'a [OmniscientUnitState],
    pub(crate) enemy_units: &'a [ObservedEnemyUnitState],
    pub(crate) unit_legal: Vec<UnitLegalWire>,
}

#[derive(Debug, Clone, Deserialize)]
struct SlotChoiceWire {
    slot: u8,
    action_idx: usize,
    #[serde(default)]
    score: f32,
}

#[derive(Debug, Clone, Deserialize)]
struct ExternalTurnResponse {
    choices: Vec<SlotChoiceWire>,
    #[serde(default)]
    value_estimate: Option<f32>,
}

/// Pure HTTP/1.1 `BattlePolicy` delegating every turn to an external neural inference endpoint.
pub struct ExternalHttpPolicy {
    id: String,
    endpoint: String,
    timeout: Duration,
    fog: Option<FogOfWarTracker>,
    last_turn: u16,
}

impl ExternalHttpPolicy {
    pub fn new(id: impl Into<String>, endpoint: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            endpoint: endpoint.into(),
            timeout: Duration::from_secs(30),
            fog: None,
            last_turn: 0,
        }
    }

    pub(crate) fn post_json(&self, path: &str, body: &str) -> Result<String, String> {
        let host_port = self
            .endpoint
            .trim_start_matches("http://")
            .trim_end_matches('/');
        let mut stream = TcpStream::connect(host_port)
            .map_err(|e| format!("connect {host_port}: {e}"))?;
        let _ = stream.set_read_timeout(Some(self.timeout));
        let _ = stream.set_write_timeout(Some(self.timeout));
        let req = format!(
            "POST {path} HTTP/1.1\r\nHost: {host_port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream
            .write_all(req.as_bytes())
            .map_err(|e| format!("write http request: {e}"))?;
        let mut raw = Vec::with_capacity(4096);
        stream
            .read_to_end(&mut raw)
            .map_err(|e| format!("read http response: {e}"))?;
        let text = String::from_utf8(raw).map_err(|e| format!("utf8 http response: {e}"))?;
        let (_, payload) = text
            .split_once("\r\n\r\n")
            .ok_or_else(|| "malformed HTTP response (missing CRLFCRLF)".to_string())?;
        Ok(payload.to_string())
    }
}

pub(crate) fn enumerate_unit_actions(
    engine: &BattleEngine,
    data: &GameData,
    side: BattleSide,
    ally: &OmniscientUnitState,
) -> (Vec<LegalActionWire>, Vec<TurnCommand>) {
    let uref = ally.unit_ref;
    let mask = compute_unit_legal_mask(engine, uref, data);
    let mut wires = Vec::new();
    let mut cmds = Vec::new();
    if !ally.alive || !mask.can_act {
        return (wires, cmds);
    }

    let mut push = |kind: &str,
                    card_id: String,
                    target: UnitRef,
                    cmd: TurnCommand,
                    requires_pre_cleanse: bool| {
        let idx = cmds.len();
        wires.push(LegalActionWire {
            idx,
            kind: kind.to_string(),
            card_id,
            target_is_ally: target.side == side,
            target_slot: target.slot,
            requires_pre_cleanse,
        });
        cmds.push(cmd);
    };

    for &t in &mask.legal_basic_attack_targets {
        push("basic_attack", "core:basic_attack".into(), t, TurnCommand::BasicAttack { target: t }, false);
    }
    if mask.can_defend {
        push("defend", "core:defend".into(), uref, TurnCommand::Defend, false);
    }
    for &a in &mask.legal_protect_allies {
        push("protect", "core:protect".into(), a, TurnCommand::Protect { ally: a }, false);
    }
    for &s in &mask.legal_summon_slots {
        push("summon_pet", format!("core:summon_slot_{s}"), uref, TurnCommand::SummonPet { loadout_slot: s }, false);
    }
    for sk in &mask.legal_skills {
        for &t in &sk.legal_targets {
            push("skill", sk.skill_id.clone(), t, TurnCommand::UseSkill { skill_id: sk.skill_id.clone(), target: t }, false);
        }
    }
    for art in &mask.legal_artifacts {
        let art_id = ally
            .artifacts
            .get(art.slot as usize)
            .map(|a| a.artifact_id.clone())
            .unwrap_or_else(|| format!("artifact_slot_{}", art.slot));
        for &t in &art.legal_targets {
            push("artifact", art_id.clone(), t, TurnCommand::UseArtifact { artifact_slot: art.slot, target: t }, false);
        }
    }
    for med in &mask.legal_medicines {
        for &t in &med.legal_targets {
            push("medicine", med.medicine_id.clone(), t, TurnCommand::UseMedicine { medicine_id: med.medicine_id.clone(), target: t }, false);
        }
    }

    // Engine turn-order legality: pre-cleansed sealed heroes unlock class skills same turn.
    if !ally.is_pet {
        if let Some(live_u) = engine.unit(uref) {
            if is_sealed_magic(&live_u.statuses) || is_sealed_all(&live_u.statuses) {
                let sk_ids = live_u
                    .skill_build
                    .as_ref()
                    .and_then(|b| unlocked_skills_for_build(data, b).ok())
                    .unwrap_or_default();
                let opp = opposite_side(side);
                for sk_id in sk_ids {
                    if let Some(sk) = data.skill(&sk_id) {
                        if live_u.mp >= sk.mp_cost {
                            let (t_side, need_dead) = match sk.target {
                                game_data::TargetScope::AllySingle
                                | game_data::TargetScope::AllyMulti
                                | game_data::TargetScope::AllyAll
                                | game_data::TargetScope::SelfOnly => (side, false),
                                game_data::TargetScope::AllyDeadSingle
                                | game_data::TargetScope::AllyDeadAll => (side, true),
                                _ => (opp, false),
                            };
                            for tslot in 0..10u8 {
                                let tgt = UnitRef { side: t_side, slot: tslot };
                                let ok = engine.unit(tgt).is_some_and(|e| {
                                    if need_dead {
                                        !e.alive
                                    } else {
                                        e.alive && (t_side == side || !e.is_stealthed())
                                    }
                                });
                                if ok {
                                    push("skill", sk.id.clone(), tgt, TurnCommand::UseSkill { skill_id: sk.id.clone(), target: tgt }, true);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    (wires, cmds)
}

impl BattlePolicy for ExternalHttpPolicy {
    fn policy_id(&self) -> &str {
        &self.id
    }

    fn decide_team_turn(&mut self, view: &PartialBattleView<'_>) -> TeamPolicyOutput {
        let t0 = Instant::now();
        let side = view.side;
        let engine = view.engine;
        let data = view.data;

        if self.fog.is_none() || engine.turn() <= self.last_turn {
            self.fog = Some(FogOfWarTracker::new(side));
        }
        self.last_turn = engine.turn();
        let fog = self.fog.as_mut().unwrap();
        let obs = extract_partial_obs(engine, side, fog);

        let mut unit_legal = Vec::with_capacity(obs.ally_units.len());
        let mut cmd_table: Vec<(u8, Vec<TurnCommand>)> = Vec::with_capacity(obs.ally_units.len());
        for ally in &obs.ally_units {
            let (wires, cmds) = enumerate_unit_actions(engine, data, side, ally);
            if !wires.is_empty() {
                unit_legal.push(UnitLegalWire { slot: ally.unit_ref.slot, actions: wires });
                cmd_table.push((ally.unit_ref.slot, cmds));
            }
        }

        let req = ExternalTurnRequest {
            battle_id: view.budget.seed,
            turn: engine.turn(),
            observer_side: format!("{side:?}"),
            ally_units: &obs.ally_units,
            enemy_units: &obs.enemy_units,
            unit_legal,
        };
        let body = serde_json::to_string(&req).expect("serialize ExternalTurnRequest");
        let resp_text = self
            .post_json("/decide", &body)
            .unwrap_or_else(|e| panic!("ExternalHttpPolicy '{}' failed: {e}", self.id));
        let resp: ExternalTurnResponse = serde_json::from_str(&resp_text)
            .unwrap_or_else(|e| panic!("parse ExternalTurnResponse failed: {e}; raw={resp_text}"));

        let mut decisions = Vec::with_capacity(resp.choices.len());
        for ch in resp.choices {
            if let Some((_, cmds)) = cmd_table.iter().find(|(s, _)| *s == ch.slot) {
                if let Some(cmd) = cmds.get(ch.action_idx) {
                    decisions.push(UnitPolicyDecision {
                        actor: UnitRef { side, slot: ch.slot },
                        command: cmd.clone(),
                        score: ch.score,
                        reason: format!("external_http(idx={})", ch.action_idx),
                        action_probs: vec![],
                    });
                }
            }
        }
        decisions.sort_by_key(|d| d.actor.slot);
        TeamPolicyOutput {
            policy_id: self.id.clone(),
            decisions,
            value_estimate: resp.value_estimate,
            elapsed_us: t0.elapsed().as_micros() as u64,
            fallback_triggered: false,
            illegal_repairs: 0,
        }
    }
}
