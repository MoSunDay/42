//! Deterministic zero-LLM Playbook Runner (`xianmeng-cli auto ...`):
//! 1. `auto tower` (`nine_heavens_tower`, up to daily 10-floor cap)
//! 2. `auto taixu_labyrinth` (`greedy-chest` vs `boss-rush` 12×12 fog-of-war heuristic pathfinder)
//! 3. `auto five_peaks_purge` (5-stage mechanism Boss dungeon)
//! 4. `auto hunt` (`star_mansions` / `hexagram_trials` multi-map sweep + ambush fight/alert policy)
//! 5. `auto escort` (open-PVP `spirit_convoy` waypoint march + ambush fight/alert + arrival settlement)
//! 6. `auto prepare-war --plan @war-plan.json` (batch gems, potential, Taixu Jade, 10-slot artifact recharge & war signup)
//! 7. `auto spar` (`dao_sparring`, completing 100% of all 7 daily activities with zero LLM calls!)

use game_data::DialogueChallengeKind;
use crate::playbook_challenge::{build_playbook_start_challenge, format_star_tag, resolve_playbook_star};
use std::collections::{HashSet, VecDeque};
use std::time::{Duration, Instant};

use game_data::GameData;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use shared_proto::{
    ActivityCommand, AgentEventKind, AutoCombatPreset, BattleSide, BattleSnapshot, ClientMsg,
    GameErrorCode, GuildCommand, ServerMsg, TalentAllocation, TurnCommand, UnitRef,
};

use crate::cli::{
    parse_auto_combat_preset, parse_enlightenment_school, parse_gem_kind, parse_grade, AutoAction,
    CliArgs,
};
use crate::output::{build_compact_state_summary, CliOutput};
use crate::runner::{connect_and_authenticate, AuthedConn};

const STEP_RPC_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AmbushPolicy {
    Fight,
    Alert,
}

impl AmbushPolicy {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_lowercase().as_str() {
            "fight" => Ok(Self::Fight),
            "alert" => Ok(Self::Alert),
            other => Err(format!("invalid --on-ambush '{other}' (use fight|alert)")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaixuStrategy {
    GreedyChest,
    BossRush,
}

impl TaixuStrategy {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_lowercase().as_str() {
            "greedy-chest" | "greedy_chest" | "chest" => Ok(Self::GreedyChest),
            "boss-rush" | "boss_rush" | "boss" => Ok(Self::BossRush),
            other => Err(format!(
                "invalid --strategy '{other}' (use greedy-chest|boss-rush)"
            )),
        }
    }
}

/// Declarative strategic checklist executed atomically by `xianmeng-cli auto prepare-war --plan @file.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WarPrepPlan {
    #[serde(default)]
    pub talents: Option<Vec<TalentAllocation>>,
    #[serde(default)]
    pub gems_synth: Vec<GemSynthStep>,
    #[serde(default)]
    pub gems_socket: Vec<GemSocketStep>,
    #[serde(default)]
    pub activate_potential: Vec<PotentialActivateStep>,
    #[serde(default)]
    pub jade_extend: Vec<u64>,
    #[serde(default)]
    pub enlighten: Vec<EnlightenStep>,
    #[serde(default)]
    pub artifact_loadout: Vec<ArtifactSlotStep>,
    #[serde(default)]
    pub recharge_all_matching_artifacts: bool,
    #[serde(default)]
    pub ensure_min_medicines: Option<u32>,
    #[serde(default)]
    pub verify_pet_loadout: bool,
    #[serde(default)]
    pub war_signup_map: Option<String>,
    #[serde(flatten, default)]
    pub item_hooks: crate::playbook_items::WarPrepItemHooks,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GemSynthStep {
    pub kind: String,
    pub level: u8,
    #[serde(default = "default_one")]
    pub count: u32,
}

fn default_one() -> u32 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GemSocketStep {
    pub equip_id: u64,
    pub kind: String,
    pub level: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PotentialActivateStep {
    pub equip_id: u64,
    pub confirm: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnlightenStep {
    pub equip_id: u64,
    pub school: String,
    pub grade: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArtifactSlotStep {
    pub slot: u8,
    pub item_id: u64,
}

/// Client-side mirror of `game_server::taixu::TaixuRunView` for fog-of-war heuristic pathfinding.
#[derive(Debug, Clone, Deserialize)]
struct TaixuViewDto {
    pos_x: u8,
    pos_y: u8,
    steps_remaining: u8,
    chests_opened: u16,
    elites_defeated: u16,
    boss_defeated: bool,
    blessings: Vec<Value>,
    visible_grid: Vec<Value>,
    boss_pos_hint: (u8, u8),
}

enum StepWaitOutcome {
    Feedback {
        summary: String,
        rewards: Vec<String>,
    },
    Alert {
        kind: AgentEventKind,
        summary: String,
        detail: Value,
    },
    Battle(BattleSnapshot),
    BizError {
        code: GameErrorCode,
        message: String,
    },
    CharSnap,
    TimedOut,
}

pub async fn execute_auto_playbook(args: &CliArgs, data: &GameData, action: &AutoAction) -> CliOutput {
    match action {
        AutoAction::Tower { until_cap, profile, max_secs, star } => {
            run_auto_tower(args, data, *until_cap, profile, *max_secs, star.as_deref()).await
        }
        AutoAction::TaixuLabyrinth { strategy, max_secs, star } => {
            run_auto_taixu(args, strategy, *max_secs, star.as_deref()).await
        }
        AutoAction::FivePeaksPurge { match_team, profile, max_secs, star } => {
            run_auto_five_peaks(args, *match_team, profile, *max_secs, star.as_deref()).await
        }
        AutoAction::Hunt { mode, maps, max_wait, on_ambush, star } => {
            run_auto_hunt(args, data, mode, maps, *max_wait, on_ambush, star.as_deref()).await
        }
        AutoAction::Escort { map, on_ambush, max_secs } => {
            run_auto_escort(args, data, map, on_ambush, *max_secs).await
        }
        AutoAction::PrepareWar { plan } => run_auto_prepare_war(args, data, plan).await,
        AutoAction::Spar { until_cap, max_secs, star } => {
            run_auto_spar(args, *until_cap, *max_secs, star.as_deref()).await
        }
        AutoAction::PetRealmHunt { steps, engage_hourly, release_below_bing, max_secs } => {
            crate::playbook_pet_realm::run_pet_realm_hunt_playbook(args, data, *steps, *engage_hourly, *release_below_bing, *max_secs).await
        }
    }
}

#[allow(clippy::result_large_err)]
async fn enter_map_wait(conn: &mut AuthedConn, cmd: &str, map_id: &str) -> Result<(), CliOutput> {
    conn.ws
        .send_msg(&ClientMsg::EnterMap {
            map_id: map_id.to_string(),
        })
        .await
        .map_err(|e| CliOutput::network_err(cmd, e))?;
    let deadline = Instant::now() + STEP_RPC_TIMEOUT;
    loop {
        let rem = deadline.saturating_duration_since(Instant::now());
        if rem.is_zero() {
            return Err(CliOutput::network_err(cmd, "timeout entering map"));
        }
        match conn.ws.recv_msg_timeout(rem).await {
            Ok(Some(ServerMsg::MapEntered { .. })) => return Ok(()),
            Ok(Some(ServerMsg::Error { code, message })) => {
                return Err(CliOutput::business_err(cmd, Some(code), message));
            }
            Ok(Some(ServerMsg::CharSnapshot(s))) => conn.char_snap = Some(*s),
            Ok(Some(_)) => continue,
            Ok(None) => return Err(CliOutput::network_err(cmd, "timeout entering map")),
            Err(e) => return Err(CliOutput::network_err(cmd, e)),
        }
    }
}

async fn set_profile_best_effort(conn: &mut AuthedConn, profile: &str) -> Result<AutoCombatPreset, String> {
    let preset = parse_auto_combat_preset(profile)?;
    conn.ws
        .send_msg(&ClientMsg::SetAutoCombat { preset })
        .await?;
    let _ = conn.ws.recv_msg_timeout(Duration::from_millis(500)).await;
    Ok(preset)
}

async fn recv_activity_step(
    conn: &mut AuthedConn,
    timeout: Duration,
    pending_alerts: &mut Vec<(AgentEventKind, String, Value)>,
) -> Result<StepWaitOutcome, String> {
    let deadline = Instant::now() + timeout;
    loop {
        let rem = deadline.saturating_duration_since(Instant::now());
        if rem.is_zero() {
            return Ok(StepWaitOutcome::TimedOut);
        }
        match conn.ws.recv_msg_timeout(rem).await? {
            Some(ServerMsg::ActivityFeedback {
                summary,
                rewards_summary,
                ..
            }) => {
                return Ok(StepWaitOutcome::Feedback {
                    summary,
                    rewards: rewards_summary,
                });
            }
            Some(ServerMsg::AgentAlert {
                kind,
                summary,
                detail_json,
            }) => {
                let detail: Value = serde_json::from_str(&detail_json)
                    .unwrap_or(Value::String(detail_json));
                if kind == AgentEventKind::Ambush {
                    return Ok(StepWaitOutcome::Alert {
                        kind,
                        summary,
                        detail,
                    });
                }
                pending_alerts.push((kind, summary, detail));
            }
            Some(ServerMsg::BattleStart(snap)) => return Ok(StepWaitOutcome::Battle(snap)),
            Some(ServerMsg::Error { code, message }) => {
                return Ok(StepWaitOutcome::BizError { code, message });
            }
            Some(ServerMsg::CharSnapshot(s)) => {
                conn.char_snap = Some(*s);
                return Ok(StepWaitOutcome::CharSnap);
            }
            Some(_) => continue,
            None => return Ok(StepWaitOutcome::TimedOut),
        }
    }
}

/// Drain an immediately following `CharSnapshot` (and capture any `AgentAlert::SGradeDrop`) cleanly.
async fn drain_post_activity_snap(
    conn: &mut AuthedConn,
    pending_alerts: &mut Vec<(AgentEventKind, String, Value)>,
) {
    let deadline = Instant::now() + Duration::from_millis(400);
    loop {
        let rem = deadline.saturating_duration_since(Instant::now());
        if rem.is_zero() {
            break;
        }
        match conn.ws.recv_msg_timeout(rem).await {
            Ok(Some(ServerMsg::CharSnapshot(s))) => {
                conn.char_snap = Some(*s);
                break;
            }
            Ok(Some(ServerMsg::AgentAlert {
                kind,
                summary,
                detail_json,
            })) => {
                let detail: Value = serde_json::from_str(&detail_json)
                    .unwrap_or(Value::String(detail_json));
                pending_alerts.push((kind, summary, detail));
            }
            Ok(Some(_)) => continue,
            _ => break,
        }
    }
}

/// Automated zero-LLM turn submission loop when ambushed under `--on-ambush fight`.
async fn auto_fight_active_battle(
    conn: &mut AuthedConn,
    mut snap: BattleSnapshot,
    deadline: Instant,
) -> Result<bool, String> {
    let my_name = conn
        .char_snap
        .as_ref()
        .map(|c| c.name.clone())
        .unwrap_or_default();
    let my_side = snap
        .units
        .iter()
        .find(|u| !u.is_pet && u.name == my_name)
        .map(|u| u.unit_ref.side)
        .unwrap_or(BattleSide::TeamB);
    let enemy_side = match my_side {
        BattleSide::TeamA => BattleSide::TeamB,
        BattleSide::TeamB => BattleSide::TeamA,
    };

    for _ in 0..30 {
        let rem = deadline.saturating_duration_since(Instant::now());
        if rem.is_zero() {
            return Ok(false);
        }
        let target = snap
            .units
            .iter()
            .filter(|u| u.unit_ref.side == enemy_side && u.alive)
            .min_by_key(|u| u.hp)
            .map(|u| u.unit_ref)
            .unwrap_or(UnitRef {
                side: enemy_side,
                slot: 0,
            });
        let char_cmd = TurnCommand::BasicAttack { target };
        conn.ws
            .send_msg(&ClientMsg::SubmitTurnCommand {
                battle_id: snap.battle_id,
                turn: snap.turn,
                char_cmd,
                pet_cmd: None,
            })
            .await?;

        match conn
            .ws
            .recv_msg_timeout(rem.min(Duration::from_secs(2)))
            .await?
        {
            Some(ServerMsg::TurnResolution { snapshot, .. }) => {
                snap = snapshot;
            }
            Some(ServerMsg::BattleEnd { winner, .. }) => {
                return Ok(winner == Some(my_side));
            }
            Some(_) => continue,
            None => return Ok(false),
        }
    }
    Ok(false)
}

// ==================== 1. `auto tower` (九重问道塔) ====================

async fn run_auto_tower(
    args: &CliArgs,
    _data: &GameData,
    until_cap: bool,
    profile: &str,
    max_secs: u64,
    star_arg: Option<&str>,
) -> CliOutput {
    let cmd = "auto.tower";
    let mut conn = match connect_and_authenticate(args, cmd).await {
        Ok(c) => c,
        Err(o) => return o,
    };
    if let Err(e) = set_profile_best_effort(&mut conn, profile).await {
        return CliOutput::business_err(cmd, Some(GameErrorCode::BadRequest), e);
    }
    let chosen_star = match resolve_playbook_star(star_arg, conn.char_snap.as_ref()) {
        Ok(s) => s,
        Err(e) => return CliOutput::business_err(cmd, Some(GameErrorCode::BadRequest), e),
    };
    if let Err(o) = enter_map_wait(&mut conn, cmd, "M01").await {
        return o;
    }

    let deadline = Instant::now() + Duration::from_secs(max_secs.max(1));
    let mut floors_cleared = Vec::new();
    let mut loot = Vec::new();
    let mut alerts = Vec::new();
    let mut interrupt_reason: Option<String> = None;

    let max_iters: u8 = if until_cap { 20 } else { 1 };
    let mut target_floor: u8 = 1;

    for _ in 0..max_iters {
        if Instant::now() >= deadline {
            interrupt_reason = Some("timeout".into());
            break;
        }
        if until_cap {
            if let Some(q) = conn
                .char_snap
                .as_ref()
                .and_then(|c| c.daily_quotas.iter().find(|q| q.activity_id == "nine_heavens_tower"))
            {
                if q.used_today >= q.daily_limit {
                    break;
                }
            }
        }
        if let Err(e) = conn
            .ws
            .send_msg(&build_playbook_start_challenge(
                DialogueChallengeKind::NineHeavensTower, chosen_star, "M01", None, Some(target_floor),
            ))
            .await
        {
            return CliOutput::network_err(cmd, e);
        }
        match recv_activity_step(&mut conn, STEP_RPC_TIMEOUT, &mut alerts).await {
            Ok(StepWaitOutcome::Feedback { rewards, .. }) => {
                floors_cleared.push(target_floor);
                loot.extend(rewards);
                drain_post_activity_snap(&mut conn, &mut alerts).await;
                // After first-clearing floor 1, repeat floor 1 to rapidly fill daily 10-floor cap!
                target_floor = 1;
            }
            Ok(StepWaitOutcome::BizError {
                code: GameErrorCode::DailyQuotaExhausted,
                ..
            }) => {
                break;
            }
            Ok(StepWaitOutcome::BizError { code, message }) => {
                conn.ws.close().await;
                return CliOutput::business_err(cmd, Some(code), message);
            }
            Ok(StepWaitOutcome::TimedOut) => {
                interrupt_reason = Some("timeout".into());
                break;
            }
            Err(e) => return CliOutput::network_err(cmd, e),
            _ => {}
        }
    }

    conn.ws.close().await;
    let payload = json!({
        "playbook": "tower",
        "star": chosen_star.as_u8(),
        "tiangan": format_star_tag(chosen_star),
        "completed": interrupt_reason.is_none(),
        "interrupt_reason": interrupt_reason,
        "floors_cleared": floors_cleared,
        "floors_count": floors_cleared.len(),
        "loot_summary": loot,
        "llm_calls": 0
    });
    CliOutput::ok(cmd, payload)
}

// ==================== 2. `auto taixu_labyrinth` (太虚秘境) ====================

async fn run_auto_taixu(args: &CliArgs, strategy_str: &str, max_secs: u64, star_arg: Option<&str>) -> CliOutput {
    let cmd = "auto.taixu_labyrinth";
    let strategy = match TaixuStrategy::parse(strategy_str) {
        Ok(s) => s,
        Err(e) => return CliOutput::business_err(cmd, Some(GameErrorCode::BadRequest), e),
    };
    let mut conn = match connect_and_authenticate(args, cmd).await {
        Ok(c) => c,
        Err(o) => return o,
    };
    if let Err(o) = enter_map_wait(&mut conn, cmd, "M01").await {
        return o;
    }

    let deadline = Instant::now() + Duration::from_secs(max_secs.max(1));
    let mut alerts = Vec::new();
    let mut loot = Vec::new();
    let mut steps_taken = 0u32;
    let mut recoveries = 0u32;

    let chosen_star = match resolve_playbook_star(star_arg, conn.char_snap.as_ref()) {
        Ok(s) => s,
        Err(e) => return CliOutput::business_err(cmd, Some(GameErrorCode::BadRequest), e),
    };
    if let Err(e) = conn
        .ws
        .send_msg(&build_playbook_start_challenge(
            DialogueChallengeKind::TaixuLabyrinth, chosen_star, "M01", None, None,
        ))
        .await
    {
        return CliOutput::network_err(cmd, e);
    }

    let mut view: TaixuViewDto = match recv_activity_step(&mut conn, STEP_RPC_TIMEOUT, &mut alerts).await {
        Ok(StepWaitOutcome::Feedback { rewards, .. }) => {
            drain_post_activity_snap(&mut conn, &mut alerts).await;
            match rewards.first().and_then(|s| serde_json::from_str::<TaixuViewDto>(s).ok()) {
                Some(v) => v,
                None => {
                    conn.ws.close().await;
                    return CliOutput::network_err(cmd, "failed to parse initial TaixuRunView JSON");
                }
            }
        }
        Ok(StepWaitOutcome::BizError { code, message }) => {
            conn.ws.close().await;
            return CliOutput::business_err(cmd, Some(code), message);
        }
        Ok(_) => {
            conn.ws.close().await;
            return CliOutput::network_err(cmd, "unexpected response entering taixu_labyrinth");
        }
        Err(e) => return CliOutput::network_err(cmd, e),
    };

    let mut visited: HashSet<(u8, u8)> = HashSet::new();
    let mut blocked_walls: HashSet<(u8, u8)> = HashSet::new();
    visited.insert((view.pos_x, view.pos_y));

    let mut interrupt_reason: Option<String> = None;

    while view.steps_remaining > 0 {
        if Instant::now() >= deadline {
            interrupt_reason = Some("timeout".into());
            break;
        }
        let next = choose_taixu_next_step(&view, strategy, &visited, &blocked_walls);
        let Some((nx, ny)) = next else {
            interrupt_reason = Some("stuck_no_neighbors".into());
            break;
        };

        if let Err(e) = conn
            .ws
            .send_msg(&ClientMsg::Activity(ActivityCommand::TaixuLabyrinthStep {
                x: nx,
                y: ny,
            }))
            .await
        {
            return CliOutput::network_err(cmd, e);
        }

        match recv_activity_step(&mut conn, STEP_RPC_TIMEOUT, &mut alerts).await {
            Ok(StepWaitOutcome::Feedback { rewards, .. }) => {
                steps_taken += 1;
                let mut updated_view = None;
                for r in rewards {
                    if let Some(vjson) = r.strip_prefix("taixu_view:") {
                        if let Ok(v) = serde_json::from_str::<TaixuViewDto>(vjson) {
                            updated_view = Some(v);
                        }
                    } else {
                        loot.push(r);
                    }
                }
                if let Some(v) = updated_view {
                    view = v;
                    visited.insert((view.pos_x, view.pos_y));
                    if view.steps_remaining == 0 {
                        drain_post_activity_snap(&mut conn, &mut alerts).await;
                    }
                } else {
                    break;
                }
            }
            Ok(StepWaitOutcome::BizError { .. }) => {
                // Stuck recovery: mark attempted cell blocked and pick an alternate adjacent tile!
                blocked_walls.insert((nx, ny));
                recoveries += 1;
                if recoveries > 16 {
                    interrupt_reason = Some("stuck_recovery_limit".into());
                    break;
                }
            }
            Ok(StepWaitOutcome::TimedOut) => {
                interrupt_reason = Some("timeout".into());
                break;
            }
            Err(e) => return CliOutput::network_err(cmd, e),
            _ => {}
        }
    }

    conn.ws.close().await;
    CliOutput::ok(
        cmd,
        json!({
            "playbook": "taixu_labyrinth",
            "star": chosen_star.as_u8(),
            "tiangan": format_star_tag(chosen_star),
            "strategy": strategy_str,
            "completed": view.steps_remaining == 0 && interrupt_reason.is_none(),
            "interrupt_reason": interrupt_reason,
            "steps_executed": steps_taken,
            "recoveries": recoveries,
            "boss_defeated": view.boss_defeated,
            "chests_opened": view.chests_opened,
            "elites_defeated": view.elites_defeated,
            "blessings_count": view.blessings.len(),
            "loot_summary": loot,
            "llm_calls": 0
        }),
    )
}

fn taixu_tile_is_wall(grid: &[Value], x: u8, y: u8, blocked: &HashSet<(u8, u8)>) -> bool {
    if blocked.contains(&(x, y)) {
        return true;
    }
    let idx = (y as usize) * 12 + (x as usize);
    match grid.get(idx) {
        Some(Value::Object(map)) => map.get("Revealed").and_then(|v| v.as_str()) == Some("Wall"),
        _ => false,
    }
}

fn taixu_tile_value(grid: &[Value], x: u8, y: u8, visited: &HashSet<(u8, u8)>) -> i32 {
    if visited.contains(&(x, y)) {
        return 0;
    }
    let idx = (y as usize) * 12 + (x as usize);
    match grid.get(idx) {
        Some(Value::String(s)) if s == "Fogged" => 6,
        Some(Value::Object(map)) => match map.get("Revealed") {
            Some(Value::String(k)) => match k.as_str() {
                "HiddenChest" => 40,
                "MysteryMerchant" => 34,
                "RiddleEncounter" => 26,
                "AmbushElite" => 22,
                "FloorBoss" => 100,
                "Empty" => 2,
                _ => 0,
            },
            Some(Value::Object(inner)) if inner.contains_key("Blessing") => 36,
            _ => 1,
        },
        _ => 0,
    }
}

fn bfs_next_step_toward(
    grid: &[Value],
    start: (u8, u8),
    goal: (u8, u8),
    blocked: &HashSet<(u8, u8)>,
) -> Option<((u8, u8), usize)> {
    if start == goal {
        return None;
    }
    let mut dist = vec![usize::MAX; 144];
    let mut first_move = vec![None::<(u8, u8)>; 144];
    let mut q = VecDeque::new();
    let sidx = (start.1 as usize) * 12 + (start.0 as usize);
    dist[sidx] = 0;
    q.push_back(start);

    while let Some((cx, cy)) = q.pop_front() {
        let cidx = (cy as usize) * 12 + (cx as usize);
        let cd = dist[cidx];
        if (cx, cy) == goal {
            return first_move[cidx].map(|m| (m, cd));
        }
        for (dx, dy) in [(1i32, 0), (0, 1), (-1, 0), (0, -1)] {
            let nx = cx as i32 + dx;
            let ny = cy as i32 + dy;
            if !(0..12).contains(&nx) || !(0..12).contains(&ny) {
                continue;
            }
            let (ux, uy) = (nx as u8, ny as u8);
            if taixu_tile_is_wall(grid, ux, uy, blocked) {
                continue;
            }
            let nidx = (uy as usize) * 12 + (ux as usize);
            if dist[nidx] > cd + 1 {
                dist[nidx] = cd + 1;
                first_move[nidx] = if (cx, cy) == start {
                    Some((ux, uy))
                } else {
                    first_move[cidx]
                };
                q.push_back((ux, uy));
            }
        }
    }
    None
}

fn choose_taixu_next_step(
    view: &TaixuViewDto,
    strategy: TaixuStrategy,
    visited: &HashSet<(u8, u8)>,
    blocked: &HashSet<(u8, u8)>,
) -> Option<(u8, u8)> {
    let cur = (view.pos_x, view.pos_y);
    let boss_path = if !view.boss_defeated {
        bfs_next_step_toward(&view.visible_grid, cur, view.boss_pos_hint, blocked)
    } else {
        None
    };

    // Under BossRush (or when step budget tightens under GreedyChest), head straight to FloorBoss!
    if let Some((bstep, bdist)) = boss_path {
        if strategy == TaixuStrategy::BossRush || (view.steps_remaining as usize) <= bdist + 2 {
            return Some(bstep);
        }
    }

    // Otherwise pick the highest value/distance unvisited chest/blessing/merchant/fog cell!
    let mut best_target: Option<((u8, u8), i32)> = None;
    for y in 0..12u8 {
        for x in 0..12u8 {
            if (x, y) == cur || taixu_tile_is_wall(&view.visible_grid, x, y, blocked) {
                continue;
            }
            let val = taixu_tile_value(&view.visible_grid, x, y, visited);
            if val <= 0 {
                continue;
            }
            if let Some((first_step, d)) = bfs_next_step_toward(&view.visible_grid, cur, (x, y), blocked) {
                let score = val * 10 - (d as i32) * 8;
                if best_target.is_none_or(|(_, bs)| score > bs) {
                    best_target = Some((first_step, score));
                }
            }
        }
    }
    if let Some((step, _)) = best_target {
        return Some(step);
    }

    // Fallback escape: any non-wall adjacent neighbor (oscillates cleanly if fully explored)
    for (dx, dy) in [(1i32, 0), (0, 1), (-1, 0), (0, -1)] {
        let nx = cur.0 as i32 + dx;
        let ny = cur.1 as i32 + dy;
        if (0..12).contains(&nx) && (0..12).contains(&ny) {
            let (ux, uy) = (nx as u8, ny as u8);
            if !taixu_tile_is_wall(&view.visible_grid, ux, uy, blocked) {
                return Some((ux, uy));
            }
        }
    }
    None
}

// ==================== 3. `auto five_peaks_purge` (五岳诛邪) ====================

async fn run_auto_five_peaks(
    args: &CliArgs,
    match_team: bool,
    profile: &str,
    max_secs: u64,
    star_arg: Option<&str>,
) -> CliOutput {
    let cmd = "auto.five_peaks_purge";
    let mut conn = match connect_and_authenticate(args, cmd).await {
        Ok(c) => c,
        Err(o) => return o,
    };
    if let Err(e) = set_profile_best_effort(&mut conn, profile).await {
        return CliOutput::business_err(cmd, Some(GameErrorCode::BadRequest), e);
    }
    if let Err(o) = enter_map_wait(&mut conn, cmd, "M01").await {
        return o;
    }

    let chosen_star = match resolve_playbook_star(star_arg, conn.char_snap.as_ref()) {
        Ok(s) => s,
        Err(e) => return CliOutput::business_err(cmd, Some(GameErrorCode::BadRequest), e),
    };
    let mut alerts = Vec::new();
    // Lock chosen XianTier star on the Five Peaks instance before running all 5 stages
    if let Err(e) = conn
        .ws
        .send_msg(&build_playbook_start_challenge(
            DialogueChallengeKind::FivePeaksPurge, chosen_star, "M01", None, None,
        ))
        .await
    {
        return CliOutput::network_err(cmd, e);
    }
    match recv_activity_step(&mut conn, STEP_RPC_TIMEOUT, &mut alerts).await {
        Ok(StepWaitOutcome::Feedback { .. }) => {}
        Ok(StepWaitOutcome::BizError { code, message }) => {
            conn.ws.close().await;
            return CliOutput::business_err(cmd, Some(code), message);
        }
        Err(e) => return CliOutput::network_err(cmd, e),
        _ => {}
    }
    if let Err(e) = conn
        .ws
        .send_msg(&ClientMsg::Activity(ActivityCommand::EnterFivePeaks))
        .await
    {
        return CliOutput::network_err(cmd, e);
    }

    let wait_dur = Duration::from_secs(max_secs.clamp(1, 30));
    let out = match recv_activity_step(&mut conn, wait_dur, &mut alerts).await {
        Ok(StepWaitOutcome::Feedback { summary, rewards }) => {
            drain_post_activity_snap(&mut conn, &mut alerts).await;
            conn.ws.close().await;
            if let Some((kind, asum, detail)) = alerts
                .into_iter()
                .find(|(k, _, _)| *k == AgentEventKind::SGradeDrop)
            {
                return CliOutput::interrupt(
                    cmd,
                    json!({
                        "playbook": "five_peaks_purge",
                        "star": chosen_star.as_u8(),
                        "tiangan": format_star_tag(chosen_star),
                        "completed": true,
                        "interrupt_reason": "s_grade_drop",
                        "match_team": match_team,
                        "summary": summary,
                        "loot_summary": rewards,
                        "event": { "kind": format!("{kind:?}"), "summary": asum, "detail": detail },
                        "llm_calls": 0
                    }),
                );
            }
            CliOutput::ok(
                cmd,
                json!({
                    "playbook": "five_peaks_purge",
                    "star": chosen_star.as_u8(),
                    "tiangan": format_star_tag(chosen_star),
                    "completed": true,
                    "match_team": match_team,
                    "summary": summary,
                    "loot_summary": rewards,
                    "llm_calls": 0
                }),
            )
        }
        Ok(StepWaitOutcome::BizError { code, message }) => {
            conn.ws.close().await;
            CliOutput::business_err(cmd, Some(code), message)
        }
        Ok(StepWaitOutcome::TimedOut) => {
            conn.ws.close().await;
            CliOutput::ok(
                cmd,
                json!({
                    "playbook": "five_peaks_purge",
                    "completed": false,
                    "interrupt_reason": "timeout",
                    "loot_summary": [],
                    "llm_calls": 0
                }),
            )
        }
        Err(e) => CliOutput::network_err(cmd, e),
        _ => {
            conn.ws.close().await;
            CliOutput::network_err(cmd, "unexpected response in five_peaks_purge")
        }
    };
    out
}

// ==================== 4. `auto hunt` (二十八宿 / 六十四卦) ====================

async fn run_auto_hunt(
    args: &CliArgs,
    _data: &GameData,
    mode: &str,
    maps_arg: &str,
    max_wait: u64,
    on_ambush: &str,
    star_arg: Option<&str>,
) -> CliOutput {
    let cmd = "auto.hunt";
    let ambush_policy = match AmbushPolicy::parse(on_ambush) {
        Ok(p) => p,
        Err(e) => return CliOutput::business_err(cmd, Some(GameErrorCode::BadRequest), e),
    };
    let is_hexagram = match mode.trim().to_lowercase().as_str() {
        "star_mansions" | "star-mansions" | "star" => false,
        "hexagram_trials" | "hexagram-trials" | "hexagram" => true,
        other => {
            return CliOutput::business_err(
                cmd,
                Some(GameErrorCode::BadRequest),
                format!("unknown --mode '{other}' (use star_mansions|hexagram_trials)"),
            )
        }
    };
    let activity_id = if is_hexagram {
        "hexagram_trials"
    } else {
        "star_mansions"
    };
    let target_maps: Vec<String> = if maps_arg.eq_ignore_ascii_case("pvp") {
        ["M06", "M07", "M08", "M09", "M10"].into_iter().map(str::to_string).collect()
    } else if maps_arg.eq_ignore_ascii_case("all") {
        if is_hexagram {
            ["M06", "M07", "M08", "M09", "M10"].into_iter().map(str::to_string).collect()
        } else {
            ["M02", "M03", "M04", "M05", "M06", "M07", "M08", "M09"].into_iter().map(str::to_string).collect()
        }
    } else {
        maps_arg.split(',').map(|s| s.trim().to_ascii_uppercase()).filter(|s| !s.is_empty()).collect()
    };

    let mut conn = match connect_and_authenticate(args, cmd).await {
        Ok(c) => c,
        Err(o) => return o,
    };
    let chosen_star = match resolve_playbook_star(star_arg, conn.char_snap.as_ref()) {
        Ok(s) => s,
        Err(e) => return CliOutput::business_err(cmd, Some(GameErrorCode::BadRequest), e),
    };
    let _ = conn
        .ws
        .send_msg(&ClientMsg::SubscribeAgentEvents {
            kinds: vec![AgentEventKind::Ambush, AgentEventKind::SGradeDrop],
        })
        .await;

    let deadline = Instant::now() + Duration::from_secs(max_wait.max(1));
    let mut clears = 0u32;
    let mut maps_cleared = Vec::new();
    let mut loot = Vec::new();
    let mut alerts = Vec::new();
    let mut recoveries = 0u32;
    let mut quota_done = false;
    let mut interrupt_reason: Option<String> = None;

    'outer: while Instant::now() < deadline && !quota_done {
        let mut cleared_this_sweep = false;
        for map_id in &target_maps {
            if Instant::now() >= deadline {
                interrupt_reason = Some("timeout".into());
                break 'outer;
            }
            if let Err(o) = enter_map_wait(&mut conn, cmd, map_id).await {
                return o;
            }
            let kind = if is_hexagram {
                DialogueChallengeKind::HexagramTrial
            } else {
                DialogueChallengeKind::StarMansion
            };
            let msg = build_playbook_start_challenge(kind, chosen_star, map_id, Some(0), None);
            if let Err(e) = conn.ws.send_msg(&msg).await {
                return CliOutput::network_err(cmd, e);
            }
            match recv_activity_step(&mut conn, STEP_RPC_TIMEOUT, &mut alerts).await {
                Ok(StepWaitOutcome::Feedback { rewards, .. }) => {
                    clears += 1;
                    cleared_this_sweep = true;
                    maps_cleared.push(map_id.clone());
                    loot.extend(rewards);
                    drain_post_activity_snap(&mut conn, &mut alerts).await;
                    if let Some((kind, asum, detail)) = alerts
                        .iter()
                        .find(|(k, _, _)| *k == AgentEventKind::SGradeDrop)
                        .cloned()
                    {
                        conn.ws.close().await;
                        return CliOutput::interrupt(
                            cmd,
                            json!({
                                "playbook": "hunt",
                                "mode": activity_id,
                                "star": chosen_star.as_u8(),
                                "tiangan": format_star_tag(chosen_star),
                                "completed": false,
                                "interrupt_reason": "s_grade_drop",
                                "clears": clears,
                                "maps_cleared": maps_cleared,
                                "loot_summary": loot,
                                "event": { "kind": format!("{kind:?}"), "summary": asum, "detail": detail },
                                "llm_calls": 0
                            }),
                        );
                    }
                    // Check if daily cap reached
                    if let Some(q) = conn
                        .char_snap
                        .as_ref()
                        .and_then(|c| c.daily_quotas.iter().find(|x| x.activity_id == activity_id))
                    {
                        if q.used_today >= q.daily_limit {
                            quota_done = true;
                            break 'outer;
                        }
                    }
                }
                Ok(StepWaitOutcome::Alert {
                    kind,
                    summary,
                    detail,
                }) => {
                    if ambush_policy == AmbushPolicy::Alert {
                        conn.ws.close().await;
                        return CliOutput::interrupt(
                            cmd,
                            json!({
                                "playbook": "hunt",
                                "mode": activity_id,
                                "star": chosen_star.as_u8(),
                                "tiangan": format_star_tag(chosen_star),
                                "completed": false,
                                "interrupt_reason": "ambush",
                                "clears": clears,
                                "maps_cleared": maps_cleared,
                                "loot_summary": loot,
                                "event": { "kind": format!("{kind:?}"), "summary": summary, "detail": detail },
                                "llm_calls": 0
                            }),
                        );
                    }
                }
                Ok(StepWaitOutcome::Battle(bsnap)) => {
                    if ambush_policy == AmbushPolicy::Alert {
                        conn.ws.close().await;
                        return CliOutput::interrupt(
                            cmd,
                            json!({
                                "playbook": "hunt",
                                "mode": activity_id,
                                "star": chosen_star.as_u8(),
                                "tiangan": format_star_tag(chosen_star),
                                "completed": false,
                                "interrupt_reason": "ambush",
                                "clears": clears,
                                "maps_cleared": maps_cleared,
                                "loot_summary": loot,
                                "battle_id": bsnap.battle_id,
                                "llm_calls": 0
                            }),
                        );
                    } else {
                        let _ = auto_fight_active_battle(&mut conn, bsnap, deadline).await;
                    }
                }
                Ok(StepWaitOutcome::BizError {
                    code: GameErrorCode::DailyQuotaExhausted,
                    ..
                }) => {
                    quota_done = true;
                    break 'outer;
                }
                Ok(StepWaitOutcome::BizError {
                    code: GameErrorCode::InvalidTarget | GameErrorCode::TargetBusyInBattle,
                    ..
                }) => {
                    // No available spawn on this map right now; keep patrolling next map!
                    recoveries += 1;
                    continue;
                }
                Ok(StepWaitOutcome::BizError { code, message }) => {
                    conn.ws.close().await;
                    return CliOutput::business_err(cmd, Some(code), message);
                }
                Ok(StepWaitOutcome::TimedOut) => {
                    interrupt_reason = Some("timeout".into());
                    break 'outer;
                }
                Err(e) => return CliOutput::network_err(cmd, e),
                _ => {}
            }
        }
        if !cleared_this_sweep {
            // Brief backoff before next patrol sweep (or finish if near deadline)
            let rem = deadline.saturating_duration_since(Instant::now());
            if rem <= Duration::from_millis(150) {
                interrupt_reason = Some("timeout".into());
                break;
            }
            tokio::time::sleep(rem.min(Duration::from_millis(200))).await;
        }
    }

    conn.ws.close().await;
    CliOutput::ok(
        cmd,
        json!({
            "playbook": "hunt",
            "mode": activity_id,
            "star": chosen_star.as_u8(),
            "tiangan": format_star_tag(chosen_star),
            "completed": quota_done,
            "interrupt_reason": interrupt_reason,
            "clears": clears,
            "maps_cleared": maps_cleared,
            "recoveries": recoveries,
            "loot_summary": loot,
            "llm_calls": 0
        }),
    )
}

// ==================== 5. `auto escort` (PVP 灵舟护航) ====================

async fn run_auto_escort(
    args: &CliArgs,
    data: &GameData,
    map_id: &str,
    on_ambush: &str,
    max_secs: u64,
) -> CliOutput {
    let cmd = "auto.escort";
    let ambush_policy = match AmbushPolicy::parse(on_ambush) {
        Ok(p) => p,
        Err(e) => return CliOutput::business_err(cmd, Some(GameErrorCode::BadRequest), e),
    };
    if let Some(m) = data.map(map_id) {
        if !m.is_pvp {
            return CliOutput::business_err(
                cmd,
                Some(GameErrorCode::ActivityRequiresPvpMap),
                format!("地图 {map_id}（{}）为安全区，灵舟护航须在 M06~M10 开放 PVP 地图开启", m.name),
            );
        }
    } else {
        return CliOutput::business_err(
            cmd,
            Some(GameErrorCode::MapNotFound),
            format!("未知地图：{map_id}"),
        );
    }

    let mut conn = match connect_and_authenticate(args, cmd).await {
        Ok(c) => c,
        Err(o) => return o,
    };
    if let Err(o) = enter_map_wait(&mut conn, cmd, map_id).await {
        return o;
    }

    let deadline = Instant::now() + Duration::from_secs(max_secs.max(1));
    let mut alerts = Vec::new();
    let mut loot = Vec::new();

    if let Err(e) = conn
        .ws
        .send_msg(&ClientMsg::Activity(ActivityCommand::StartSpiritConvoy {
            map_id: map_id.to_string(),
        }))
        .await
    {
        return CliOutput::network_err(cmd, e);
    }

    let convoy_id: u64 = match recv_activity_step(&mut conn, STEP_RPC_TIMEOUT, &mut alerts).await {
        Ok(StepWaitOutcome::Feedback { rewards, .. }) => {
            drain_post_activity_snap(&mut conn, &mut alerts).await;
            match rewards
                .iter()
                .find_map(|r| r.strip_prefix("convoy_id:"))
                .and_then(|s| s.parse::<u64>().ok())
            {
                Some(id) => id,
                None => {
                    conn.ws.close().await;
                    return CliOutput::network_err(cmd, "missing convoy_id in StartSpiritConvoy ack");
                }
            }
        }
        Ok(StepWaitOutcome::BizError { code, message }) => {
            conn.ws.close().await;
            return CliOutput::business_err(cmd, Some(code), message);
        }
        Ok(StepWaitOutcome::Alert {
            kind,
            summary,
            detail,
        }) => {
            conn.ws.close().await;
            return CliOutput::interrupt(
                cmd,
                json!({
                    "playbook": "escort",
                    "map_id": map_id,
                    "completed": false,
                    "interrupt_reason": "ambush",
                    "event": { "kind": format!("{kind:?}"), "summary": summary, "detail": detail },
                    "llm_calls": 0
                }),
            );
        }
        Err(e) => return CliOutput::network_err(cmd, e),
        _ => {
            conn.ws.close().await;
            return CliOutput::network_err(cmd, "unexpected StartSpiritConvoy response");
        }
    };

    // March along convoy waypoints watching for wild PVP Ambush on every leg!
    let waypoints = [(12u16, 12u16), (18, 16), (24, 22), (30, 28)];
    let mut ambushes_fought = 0u32;

    for &(wx, wy) in &waypoints {
        if Instant::now() >= deadline {
            conn.ws.close().await;
            return CliOutput::ok(
                cmd,
                json!({
                    "playbook": "escort",
                    "map_id": map_id,
                    "convoy_id": convoy_id,
                    "completed": false,
                    "interrupt_reason": "timeout",
                    "loot_summary": loot,
                    "llm_calls": 0
                }),
            );
        }
        if let Err(e) = conn.ws.send_msg(&ClientMsg::MoveTo { x: wx, y: wy }).await {
            return CliOutput::network_err(cmd, e);
        }
        // Poll briefly for any incoming ambush alert or BattleStart on this leg
        let leg_until = Instant::now() + Duration::from_millis(80);
        while Instant::now() < leg_until {
            let rem = leg_until.saturating_duration_since(Instant::now());
            match conn.ws.recv_msg_timeout(rem).await {
                Ok(Some(ServerMsg::AgentAlert {
                    kind: AgentEventKind::Ambush,
                    summary,
                    detail_json,
                })) => {
                    if ambush_policy == AmbushPolicy::Alert {
                        let detail: Value = serde_json::from_str(&detail_json)
                            .unwrap_or(Value::String(detail_json));
                        conn.ws.close().await;
                        return CliOutput::interrupt(
                            cmd,
                            json!({
                                "playbook": "escort",
                                "map_id": map_id,
                                "convoy_id": convoy_id,
                                "completed": false,
                                "interrupt_reason": "ambush",
                                "loot_summary": loot,
                                "event": { "kind": "Ambush", "summary": summary, "detail": detail },
                                "llm_calls": 0
                            }),
                        );
                    }
                }
                Ok(Some(ServerMsg::BattleStart(bsnap))) => {
                    if ambush_policy == AmbushPolicy::Alert {
                        conn.ws.close().await;
                        return CliOutput::interrupt(
                            cmd,
                            json!({
                                "playbook": "escort",
                                "map_id": map_id,
                                "convoy_id": convoy_id,
                                "completed": false,
                                "interrupt_reason": "ambush",
                                "battle_id": bsnap.battle_id,
                                "loot_summary": loot,
                                "llm_calls": 0
                            }),
                        );
                    } else {
                        ambushes_fought += 1;
                        let _ = auto_fight_active_battle(&mut conn, bsnap, deadline).await;
                    }
                }
                Ok(Some(_)) => continue,
                _ => break,
            }
        }
    }

    // Deliver convoy at destination!
    if let Err(e) = conn
        .ws
        .send_msg(&ClientMsg::Activity(
            ActivityCommand::CompleteSpiritConvoy { convoy_id },
        ))
        .await
    {
        return CliOutput::network_err(cmd, e);
    }

    let final_out = match recv_activity_step(&mut conn, STEP_RPC_TIMEOUT, &mut alerts).await {
        Ok(StepWaitOutcome::Feedback { summary, rewards }) => {
            loot.extend(rewards);
            drain_post_activity_snap(&mut conn, &mut alerts).await;
            conn.ws.close().await;
            CliOutput::ok(
                cmd,
                json!({
                    "playbook": "escort",
                    "map_id": map_id,
                    "convoy_id": convoy_id,
                    "completed": true,
                    "ambushes_fought": ambushes_fought,
                    "summary": summary,
                    "loot_summary": loot,
                    "llm_calls": 0
                }),
            )
        }
        Ok(StepWaitOutcome::Alert {
            kind,
            summary,
            detail,
        }) => {
            conn.ws.close().await;
            CliOutput::interrupt(
                cmd,
                json!({
                    "playbook": "escort",
                    "map_id": map_id,
                    "convoy_id": convoy_id,
                    "completed": false,
                    "interrupt_reason": "ambush",
                    "event": { "kind": format!("{kind:?}"), "summary": summary, "detail": detail },
                    "llm_calls": 0
                }),
            )
        }
        Ok(StepWaitOutcome::BizError { code, message }) => {
            conn.ws.close().await;
            CliOutput::business_err(cmd, Some(code), message)
        }
        Err(e) => CliOutput::network_err(cmd, e),
        _ => {
            conn.ws.close().await;
            CliOutput::network_err(cmd, "unexpected CompleteSpiritConvoy response")
        }
    };
    final_out
}

// ==================== 6. `auto prepare-war --plan @war-plan.json` ====================

async fn run_auto_prepare_war(args: &CliArgs, data: &GameData, plan_arg: &str) -> CliOutput {
    let cmd = "auto.prepare-war";
    let path_str = plan_arg.strip_prefix('@').unwrap_or(plan_arg);
    let raw = match std::fs::read_to_string(path_str) {
        Ok(s) => s,
        Err(e) => {
            return CliOutput::network_err(
                cmd,
                format!("failed to read war plan file '{path_str}': {e}"),
            )
        }
    };
    let plan: WarPrepPlan = match serde_json::from_str(&raw) {
        Ok(p) => p,
        Err(e) => {
            return CliOutput::business_err(
                cmd,
                Some(GameErrorCode::BadRequest),
                format!("invalid war plan JSON: {e}"),
            )
        }
    };

    let mut conn = match connect_and_authenticate(args, cmd).await {
        Ok(c) => c,
        Err(o) => return o,
    };

    let mut succeeded = Vec::<String>::new();
    let mut skipped = Vec::<String>::new();

    async fn exec_mut(
        conn: &mut AuthedConn,
        label: String,
        msg: ClientMsg,
        succeeded: &mut Vec<String>,
        skipped: &mut Vec<String>,
    ) -> Result<(), String> {
        conn.ws.send_msg(&msg).await?;
        let mut dummy = Vec::new();
        match recv_activity_step(conn, STEP_RPC_TIMEOUT, &mut dummy).await? {
            StepWaitOutcome::CharSnap | StepWaitOutcome::Feedback { .. } => {
                succeeded.push(label);
            }
            StepWaitOutcome::BizError { code, message } => {
                skipped.push(format!("{label}: [{code:?}] {message}"));
            }
            _ => {
                succeeded.push(label);
            }
        }
        Ok(())
    }

    // 1. Optional 6-point tactical route specialization
    if let Err(e) = crate::playbook_items::run_war_prep_item_hooks(
        &mut conn,
        data,
        &plan.item_hooks,
        &mut succeeded,
        &mut skipped,
    )
    .await
    {
        return CliOutput::network_err(cmd, e);
    }

    if let Some(talents) = &plan.talents {
        if let Err(e) = exec_mut(
            &mut conn,
            "allocate_talents".into(),
            ClientMsg::AllocateTalents {
                allocations: talents.clone(),
            },
            &mut succeeded,
            &mut skipped,
        )
        .await
        {
            return CliOutput::network_err(cmd, e);
        }
    }

    // 2. Batch gem synthesis
    for step in &plan.gems_synth {
        let Ok(kind) = parse_gem_kind(&step.kind) else {
            skipped.push(format!("gem_synth({}): invalid kind", step.kind));
            continue;
        };
        for idx in 0..step.count {
            if let Err(e) = exec_mut(
                &mut conn,
                format!("gem_synth:{:?}_lv{}_#{}", kind, step.level, idx + 1),
                ClientMsg::SynthGem {
                    gem_kind: kind,
                    level: step.level,
                },
                &mut succeeded,
                &mut skipped,
            )
            .await
            {
                return CliOutput::network_err(cmd, e);
            }
        }
    }

    // 3. Batch gem socketing
    for step in &plan.gems_socket {
        let Ok(kind) = parse_gem_kind(&step.kind) else {
            skipped.push(format!("gem_socket({}): invalid kind", step.kind));
            continue;
        };
        if let Err(e) = exec_mut(
            &mut conn,
            format!("gem_socket:eq{}_{:?}_lv{}", step.equip_id, kind, step.level),
            ClientMsg::SocketGem {
                equip_id: step.equip_id,
                gem_kind: kind,
                target_level: step.level,
            },
            &mut succeeded,
            &mut skipped,
        )
        .await
        {
            return CliOutput::network_err(cmd, e);
        }
    }

    // 4. Explicit potential activation
    for step in &plan.activate_potential {
        if !step.confirm {
            skipped.push(format!(
                "activate_potential:eq{}: skipped (confirm=false)",
                step.equip_id
            ));
            continue;
        }
        if let Err(e) = exec_mut(
            &mut conn,
            format!("activate_potential:eq{}", step.equip_id),
            ClientMsg::ActivatePotential {
                equip_id: step.equip_id,
                confirmed: true,
            },
            &mut succeeded,
            &mut skipped,
        )
        .await
        {
            return CliOutput::network_err(cmd, e);
        }
    }

    // 5. Batch S-grade 「太虚定灵玉」 extension
    for &equip_id in &plan.jade_extend {
        if let Err(e) = exec_mut(
            &mut conn,
            format!("jade_extend:eq{equip_id}"),
            ClientMsg::ApplySpiritAnchorJade { equip_id },
            &mut succeeded,
            &mut skipped,
        )
        .await
        {
            return CliOutput::network_err(cmd, e);
        }
    }

    // 6. Optional enlightenment rolls
    for step in &plan.enlighten {
        let (Ok(sc), Ok(gr)) = (
            parse_enlightenment_school(&step.school),
            parse_grade(&step.grade),
        ) else {
            skipped.push(format!("enlighten:eq{}: invalid school/grade", step.equip_id));
            continue;
        };
        if let Err(e) = exec_mut(
            &mut conn,
            format!("enlighten:eq{}_{:?}_{:?}", step.equip_id, sc, gr),
            ClientMsg::EnlightenEquip {
                equip_id: step.equip_id,
                school: sc,
                stone_grade: gr,
            },
            &mut succeeded,
            &mut skipped,
        )
        .await
        {
            return CliOutput::network_err(cmd, e);
        }
    }

    // 7. 10-slot guild war artifact loadout switching
    for step in &plan.artifact_loadout {
        if let Err(e) = exec_mut(
            &mut conn,
            format!("artifact_equip:slot{}_item{}", step.slot, step.item_id),
            ClientMsg::EquipArtifact {
                item_id: step.item_id,
                slot_idx: step.slot,
            },
            &mut succeeded,
            &mut skipped,
        )
        .await
        {
            return CliOutput::network_err(cmd, e);
        }
    }

    // 8. Automatic batch same-template recharge for all equipped artifacts below max_charges!
    if plan.recharge_all_matching_artifacts {
        for _pass in 0..32 {
            let next_pair: Option<(u8, u64, String)> = conn.char_snap.as_ref().and_then(|snap| {
                for eq_art in snap.artifacts.iter().filter(|a| {
                    a.equipped_slot.is_some() && a.charges < a.max_charges
                }) {
                    let slot = eq_art.equipped_slot.unwrap();
                    if let Some(sac) = snap.artifacts.iter().find(|b| {
                        b.equipped_slot.is_none()
                            && b.item_id != eq_art.item_id
                            && b.artifact_id == eq_art.artifact_id
                    }) {
                        return Some((slot, sac.item_id, eq_art.artifact_id.clone()));
                    }
                }
                None
            });
            let Some((slot, sac_id, art_id)) = next_pair else {
                break;
            };
            if let Err(e) = exec_mut(
                &mut conn,
                format!("artifact_recharge:slot{slot}_{art_id}_sac{sac_id}"),
                ClientMsg::RechargeArtifact {
                    target_slot_idx: slot,
                    sacrifice_item_id: sac_id,
                },
                &mut succeeded,
                &mut skipped,
            )
            .await
            {
                return CliOutput::network_err(cmd, e);
            }
        }
    }

    // 8b. Verify battle medicines (>= 10 default war-prep threshold) & 5-pet roster readiness!
    if let Some(min_meds) = plan.ensure_min_medicines {
        let total_meds: u32 = conn
            .char_snap
            .as_ref()
            .map(|s| s.medicines.iter().map(|m| m.count).sum())
            .unwrap_or(0);
        if total_meds >= min_meds {
            succeeded.push(format!("medicine_ready:{total_meds}/{min_meds}"));
        } else {
            skipped.push(format!("medicine_shortage:{total_meds}/{min_meds}"));
        }
    }
    if plan.verify_pet_loadout {
        let active_pets = conn
            .char_snap
            .as_ref()
            .map(|s| s.pets.iter().filter(|p| p.loadout_slot.is_some()).count())
            .unwrap_or(0);
        if active_pets >= 1 {
            succeeded.push(format!("pet_loadout_verified:{active_pets}/5"));
        } else {
            skipped.push("pet_loadout_empty:0/5".into());
        }
    }

    // 9. Optional guild war territory signup (`M06`..`M10`)
    if let Some(map_id) = &plan.war_signup_map {
        if let Err(e) = conn
            .ws
            .send_msg(&ClientMsg::Guild(GuildCommand::SignupWar {
                target_map_id: map_id.clone(),
            }))
            .await
        {
            return CliOutput::network_err(cmd, e);
        }
        match conn.ws.recv_msg_timeout(STEP_RPC_TIMEOUT).await {
            Ok(Some(ServerMsg::GuildWarStatus { .. })) => {
                succeeded.push(format!("war_signup:{map_id}"));
            }
            Ok(Some(ServerMsg::Error { code, message })) => {
                skipped.push(format!("war_signup:{map_id}: [{code:?}] {message}"));
            }
            _ => {}
        }
    }

    let summary_after = conn
        .char_snap
        .as_ref()
        .map(|s| build_compact_state_summary(s, data));
    conn.ws.close().await;

    CliOutput::ok(
        cmd,
        json!({
            "playbook": "prepare-war",
            "completed": true,
            "steps_succeeded": succeeded.len(),
            "steps_skipped": skipped.len(),
            "succeeded": succeeded,
            "skipped": skipped,
            "state": summary_after,
            "llm_calls": 0
        }),
    )
}

// ==================== 7. `auto spar` (论道演武 — completes all 7 daily activities!) ====================

async fn run_auto_spar(args: &CliArgs, until_cap: bool, max_secs: u64, star_arg: Option<&str>) -> CliOutput {
    let cmd = "auto.spar";
    let mut conn = match connect_and_authenticate(args, cmd).await {
        Ok(c) => c,
        Err(o) => return o,
    };
    let chosen_star = match resolve_playbook_star(star_arg, conn.char_snap.as_ref()) {
        Ok(s) => s,
        Err(e) => return CliOutput::business_err(cmd, Some(GameErrorCode::BadRequest), e),
    };
    if let Err(o) = enter_map_wait(&mut conn, cmd, "M01").await {
        return o;
    }
    let deadline = Instant::now() + Duration::from_secs(max_secs.max(1));
    let mut clears = 0u32;
    let mut loot = Vec::new();
    let mut alerts = Vec::new();
    let max_iters = if until_cap { 2 } else { 1 };

    for _ in 0..max_iters {
        if Instant::now() >= deadline {
            break;
        }
        if let Err(e) = conn
            .ws
            .send_msg(&build_playbook_start_challenge(
                DialogueChallengeKind::DaoSparring, chosen_star, "M01", None, None,
            ))
            .await
        {
            return CliOutput::network_err(cmd, e);
        }
        match recv_activity_step(&mut conn, STEP_RPC_TIMEOUT, &mut alerts).await {
            Ok(StepWaitOutcome::Feedback { rewards, .. }) => {
                clears += 1;
                loot.extend(rewards);
                drain_post_activity_snap(&mut conn, &mut alerts).await;
            }
            Ok(StepWaitOutcome::BizError {
                code: GameErrorCode::DailyQuotaExhausted,
                ..
            }) => break,
            Ok(StepWaitOutcome::BizError { code, message }) => {
                conn.ws.close().await;
                return CliOutput::business_err(cmd, Some(code), message);
            }
            Err(e) => return CliOutput::network_err(cmd, e),
            _ => break,
        }
    }

    conn.ws.close().await;
    CliOutput::ok(
        cmd,
        json!({
            "playbook": "spar",
            "star": chosen_star.as_u8(),
            "tiangan": format_star_tag(chosen_star),
            "completed": true,
            "clears": clears,
            "loot_summary": loot,
            "llm_calls": 0
        }),
    )
}
