//! Wire translation bridge between live `ServerMsg` / `ClientMsg` and the pure Daily Squad FSM,
//! plus low-compute strategic `WakeupScheduler` forwarding (zero LLM wakeups for routine ops).

use std::sync::{Arc, RwLock};

use game_data::GameData;
use shared_proto::{
    ActivityCommand, AgentEventKind, ChatChannelKind, ClientMsg, GameErrorCode, PartyCommand,
    ServerMsg,
};

use crate::scheduler::WakeupPriority;

use super::party_lifecycle::compile_formation_for_members;
use super::runtime::AgentRuntimeHooks;
use super::ws_conn::{AgentAccountSpec, SplitWsConn};
use super::{DailySquadState, SquadAction, SquadEvent, SquadMetricEvent};

pub(crate) const STAR_MANSION_MAPS: &[&str] =
    &["M02", "M03", "M04", "M05", "M06", "M07", "M08", "M09"];
pub(crate) const HEXAGRAM_MAPS: &[&str] = &["M06", "M07", "M08", "M09", "M10"];

pub(crate) struct ExecCtx {
    pub(crate) tower_floor: u8,
    pub(crate) star_map_idx: usize,
    pub(crate) hex_map_idx: usize,
    pub(crate) wakeup_enqueued: usize,
    pub(crate) metrics_emitted: Vec<SquadMetricEvent>,
}

pub(crate) fn register_known_agent(lock: &Arc<RwLock<Vec<u64>>>, cid: u64) {
    if let Ok(mut g) = lock.write() {
        if !g.contains(&cid) {
            g.push(cid);
        }
    }
}

pub(crate) fn snapshot_known_agents(lock: &Arc<RwLock<Vec<u64>>>) -> Vec<u64> {
    lock.read().map(|g| g.clone()).unwrap_or_default()
}

pub(crate) fn translate_server_msg(
    msg: ServerMsg,
    data: &GameData,
    spec: &AgentAccountSpec,
    state: &DailySquadState,
    hooks: &AgentRuntimeHooks,
    ctx: &mut ExecCtx,
    ts: i64,
) -> Option<SquadEvent> {
    match msg {
        ServerMsg::ChatBroadcast {
            channel: ChatChannelKind::World,
            sender_char_id,
            sender_name,
            sender_class,
            message,
            recruit_card,
            ..
        } => {
            let is_known_agent = snapshot_known_agents(&hooks.known_agent_char_ids)
                .contains(&sender_char_id);
            Some(SquadEvent::WorldChatReceived {
                sender_char_id,
                sender_name,
                sender_class,
                message,
                recruit_card,
                is_known_agent,
                now_ms: ts,
            })
        }
        ServerMsg::GlobalRecruitList { recruits } => Some(SquadEvent::GlobalRecruitsReceived {
            recruits,
            known_agent_char_ids: snapshot_known_agents(&hooks.known_agent_char_ids),
            now_ms: ts,
        }),
        ServerMsg::PartySnapshot(snapshot) => Some(SquadEvent::PartyUpdated {
            snapshot,
            known_agent_char_ids: snapshot_known_agents(&hooks.known_agent_char_ids),
            now_ms: ts,
        }),
        ServerMsg::PartyInviteReceived(inv) => {
            let is_known_agent = snapshot_known_agents(&hooks.known_agent_char_ids)
                .contains(&inv.leader_char_id);
            Some(SquadEvent::PartyInviteReceived {
                party_id: inv.party_id,
                leader_char_id: inv.leader_char_id,
                goal_tag: inv.goal_tag,
                is_known_agent,
                now_ms: ts,
            })
        }
        ServerMsg::ActivityFeedback { activity_id, summary, .. } => {
            data.activity(&activity_id)?;
            let defeated = summary.contains("失败")
                || summary.contains("惜败")
                || summary.contains("败北")
                || summary.contains("未扣除");
            if defeated {
                return Some(SquadEvent::ServerRejected {
                    code: GameErrorCode::InvalidTarget,
                    message: format!("{activity_id}: {summary}"),
                    now_ms: ts,
                });
            }
            Some(SquadEvent::ActivityCompleted { activity_id, now_ms: ts })
        }
        ServerMsg::CharSnapshot(snap) => Some(SquadEvent::QuotaSnapshot {
            quotas: snap.daily_quotas,
            current_map: snap.map_id,
            now_ms: ts,
        }),
        ServerMsg::Error { code, message } => {
            if code == GameErrorCode::InvalidTarget {
                match state.active_activity.as_deref() {
                    Some("star_mansions") => {
                        ctx.star_map_idx = (ctx.star_map_idx + 1) % STAR_MANSION_MAPS.len();
                    }
                    Some("hexagram_trials") => {
                        ctx.hex_map_idx = (ctx.hex_map_idx + 1) % HEXAGRAM_MAPS.len();
                    }
                    _ => {}
                }
            }
            Some(SquadEvent::ServerRejected { code, message, now_ms: ts })
        }
        ServerMsg::AgentAlert { kind, summary, .. } => {
            if matches!(
                kind,
                AgentEventKind::SGradeDrop
                    | AgentEventKind::Ambush
                    | AgentEventKind::WarCountdown
                    | AgentEventKind::ChargeLow
                    | AgentEventKind::QuotaDone
            ) {
                if let Some(sched) = &hooks.wakeup_scheduler {
                    let prio = WakeupPriority::from_event(&kind);
                    sched.enqueue(spec.agent_idx, prio, format!("{kind:?}: {summary}"), 280);
                    ctx.wakeup_enqueued += 1;
                }
            }
            None
        }
        _ => None,
    }
}

pub(crate) async fn execute_actions(
    ws: &SplitWsConn,
    data: &GameData,
    hooks: &AgentRuntimeHooks,
    ctx: &mut ExecCtx,
    actions: Vec<SquadAction>,
    next_wake_ms: &mut i64,
) -> Result<(), String> {
    for act in actions {
        match act {
            SquadAction::QueryGlobalRecruits { activity_id } => {
                ws.send(ClientMsg::Party(PartyCommand::ListGlobalRecruits {
                    activity_id,
                    goal_tag: None,
                }))
                .await?;
            }
            SquadAction::CreateParty { goal_tag, auto_approve } => {
                ws.send(ClientMsg::Party(PartyCommand::Create { goal_tag, auto_approve })).await?;
            }
            SquadAction::PostWorldRecruit { activity_ids, needed_classes, min_members, message } => {
                ws.send(ClientMsg::Party(PartyCommand::PostWorldRecruit {
                    activity_ids,
                    needed_classes,
                    min_members,
                    message,
                }))
                .await?;
            }
            SquadAction::SendPartyChat { message } => {
                ws.send(ClientMsg::SendChat { channel: ChatChannelKind::Party, message }).await?;
            }
            SquadAction::ApplyToParty { party_id } => {
                ws.send(ClientMsg::Party(PartyCommand::Apply { party_id })).await?;
            }
            SquadAction::RespondInvite { party_id, accept } => {
                ws.send(ClientMsg::Party(PartyCommand::RespondInvite { party_id, accept })).await?;
            }
            SquadAction::ApproveApplication { char_id, accept } => {
                ws.send(ClientMsg::Party(PartyCommand::ApproveApplication { char_id, accept })).await?;
            }
            SquadAction::ConfigureFormation { preset_id, goal_tag, members } => {
                for msg in compile_formation_for_members(data, &preset_id, goal_tag, &members) {
                    ws.send(msg).await?;
                }
            }
            SquadAction::KickMember { char_id } => {
                ws.send(ClientMsg::Party(PartyCommand::Kick { char_id })).await?;
            }
            SquadAction::LeaveParty => {
                ws.send(ClientMsg::Party(PartyCommand::Leave)).await?;
            }
            SquadAction::DisbandParty => {
                ws.send(ClientMsg::Party(PartyCommand::Disband)).await?;
            }
            SquadAction::ReturnToParty => {
                ws.send(ClientMsg::Party(PartyCommand::ReturnToParty)).await?;
            }
            SquadAction::MoveToMap { map_id } => {
                ws.send(ClientMsg::EnterMap { map_id }).await?;
            }
            SquadAction::LaunchActivity { activity_id, map_id } => {
                let (eff_map, cmd) = match activity_id.as_str() {
                    "five_peaks_purge" => (map_id, ActivityCommand::EnterFivePeaks),
                    "star_mansions" => {
                        let m = STAR_MANSION_MAPS[ctx.star_map_idx % STAR_MANSION_MAPS.len()].to_string();
                        (m.clone(), ActivityCommand::StartStarMansion { map_id: m, spawn_id: 0 })
                    }
                    "hexagram_trials" => {
                        let m = HEXAGRAM_MAPS[ctx.hex_map_idx % HEXAGRAM_MAPS.len()].to_string();
                        (m.clone(), ActivityCommand::StartHexagramTrial { map_id: m, spawn_id: 0 })
                    }
                    "nine_heavens_tower" => (map_id, ActivityCommand::EnterNineHeavensTower { floor: ctx.tower_floor }),
                    "dao_sparring" => (map_id, ActivityCommand::StartDaoSparring),
                    "taixu_labyrinth" => (map_id, ActivityCommand::EnterTaixuLabyrinth),
                    "spirit_convoy" => (map_id.clone(), ActivityCommand::StartSpiritConvoy { map_id }),
                    _ => continue,
                };
                if activity_id == "star_mansions" || activity_id == "hexagram_trials" {
                    ws.send(ClientMsg::EnterMap { map_id: eff_map }).await?;
                }
                ws.send(ClientMsg::Activity(cmd)).await?;
            }
            SquadAction::ScheduleTimer { wake_at_ms } => {
                if wake_at_ms < *next_wake_ms {
                    *next_wake_ms = wake_at_ms;
                }
            }
            SquadAction::EmitMetric(ev) => {
                ctx.metrics_emitted.push(ev.clone());
                if let Some(sink) = &hooks.metric_sink {
                    sink(ev);
                }
            }
        }
    }
    Ok(())
}
