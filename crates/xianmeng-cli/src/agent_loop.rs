//! OpenCoder Strategic Agent Loop Integration:
//! - Embedded `skills/xianmeng-player/SKILL.md` & 6 behavioral personas (`personas.json`)
//! - `RollingAgentMemory` short-context prompt compression (`< 900` tokens per wakeup)
//! - `StrategicDecisionBackend` (real OpenCoder CLI bridge + deterministic Persona reasoner)
//! - Low-frequency wakeup loop enforcing `<= 4 LLM calls / hour` and zero micro-management.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::process::Command;

use clap::Parser;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::cli::CliArgs;
use crate::output::{estimate_tokens, CliExitCode, CliOutput};
use crate::runner::execute_cli;

/// Embedded Game Skill markdown defining scene -> CLI macro routing & anti-micro-management rules.
pub const XIANMENG_SKILL_MD: &str = include_str!("../../../skills/xianmeng-player/SKILL.md");

/// Embedded 6 behavioral persona templates.
pub const XIANMENG_PERSONAS_JSON: &str =
    include_str!("../../../skills/xianmeng-player/personas.json");

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentPersona {
    pub id: String,
    pub name: String,
    pub preferred_class: String,
    pub combat_profile: String,
    pub ambush_policy: String,
    pub taixu_strategy: String,
    pub preferred_war_map: String,
    pub potential_risk_appetite: f32,
    pub market_trade_focus: f32,
    pub social_chat_weight: f32,
    pub daily_priority: Vec<String>,
    pub system_prompt: String,
}

pub fn load_personas() -> Vec<AgentPersona> {
    serde_json::from_str(XIANMENG_PERSONAS_JSON).expect("embedded personas.json must be valid")
}

pub fn find_persona(id: &str) -> Option<AgentPersona> {
    let needle = id.trim().to_lowercase();
    load_personas()
        .into_iter()
        .find(|p| p.id.to_lowercase() == needle || p.name == id.trim())
}

/// Short-context rolling memory strictly bounding wakeup prompt tokens (`< 900` tokens).
#[derive(Debug, Clone)]
pub struct RollingAgentMemory {
    pub max_events: usize,
    pub max_guild_lines: usize,
    pub recent_events: VecDeque<String>,
    pub recent_guild_chat: VecDeque<String>,
    pub current_goal: String,
}

impl Default for RollingAgentMemory {
    fn default() -> Self {
        Self {
            max_events: 6,
            max_guild_lines: 4,
            recent_events: VecDeque::new(),
            recent_guild_chat: VecDeque::new(),
            current_goal: "daily_progression_and_war_prep".into(),
        }
    }
}

impl RollingAgentMemory {
    pub fn push_event(&mut self, summary: impl Into<String>) {
        let mut s = summary.into();
        if s.chars().count() > 80 {
            s = s.chars().take(77).collect::<String>() + "...";
        }
        self.recent_events.push_back(s);
        while self.recent_events.len() > self.max_events {
            self.recent_events.pop_front();
        }
    }

    pub fn push_guild_chat(&mut self, line: impl Into<String>) {
        let mut s = line.into();
        if s.chars().count() > 64 {
            s = s.chars().take(61).collect::<String>() + "...";
        }
        self.recent_guild_chat.push_back(s);
        while self.recent_guild_chat.len() > self.max_guild_lines {
            self.recent_guild_chat.pop_front();
        }
    }

    /// Build a strictly compact strategic wakeup prompt combining persona + `<500` token state
    /// summary + compressed event/chat memory (guaranteed `< 900` tokens).
    pub fn build_wakeup_prompt(
        &self,
        persona: &AgentPersona,
        state_summary: &Value,
        trigger: &str,
    ) -> String {
        let events: Vec<&str> = self.recent_events.iter().map(String::as_str).collect();
        let chats: Vec<&str> = self.recent_guild_chat.iter().map(String::as_str).collect();
        let payload = json!({
            "persona": persona.id,
            "role": persona.name,
            "trigger": trigger,
            "goal": self.current_goal,
            "state": state_summary,
            "events": events,
            "guild_chat": chats,
            "rules": "NO_MICRO_OPS;USE_AUTO_MACROS;EXIT3_DECIDE"
        });
        serde_json::to_string(&payload).unwrap_or_default()
    }
}

/// One strategic plan returned by OpenCoder (or deterministic persona reasoner) on wakeup.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StrategicTurnPlan {
    pub rationale: String,
    /// Sequence of `xianmeng-cli` subcommand argv arrays (WITHOUT binary / connection flags).
    pub cli_actions: Vec<Vec<String>>,
    /// Optional declarative `war-plan.json` payload written before running `auto prepare-war`.
    #[serde(default)]
    pub war_plan_json: Option<Value>,
    /// Event kinds to subscribe to when sleeping via `events wait`.
    pub sleep_on: String,
    /// Real sleep seconds for `events wait` (short in accelerated sim, 900s in production).
    pub sleep_secs: u64,
}

/// Abstraction over OpenCoder LLM Loop vs offline deterministic Persona reasoner.
pub trait StrategicDecisionBackend: Send + Sync {
    #[allow(clippy::too_many_arguments)]
    fn decide(
        &self,
        persona: &AgentPersona,
        turn_index: u32,
        trigger: &str,
        prompt: &str,
        state_summary: &Value,
        inventory_as: Option<&Value>,
        market_quote: Option<&Value>,
        war_status: Option<&Value>,
    ) -> Result<StrategicTurnPlan, String>;
}

/// Real external OpenCoder CLI bridge (invokes `opencoder-cli` with `skills/xianmeng-player/SKILL.md`).
pub struct OpenCoderCliBackend {
    pub command_bin: String,
    pub server_url: String,
    pub skill_path: PathBuf,
}

impl StrategicDecisionBackend for OpenCoderCliBackend {
    fn decide(
        &self,
        _persona: &AgentPersona,
        _turn_index: u32,
        _trigger: &str,
        prompt: &str,
        _state_summary: &Value,
        _inventory_as: Option<&Value>,
        _market_quote: Option<&Value>,
        _war_status: Option<&Value>,
    ) -> Result<StrategicTurnPlan, String> {
        let out = Command::new(&self.command_bin)
            .args([
                "--server",
                &self.server_url,
                "agent",
                "step",
                "--skill",
                &self.skill_path.to_string_lossy(),
                "--input-json",
                prompt,
            ])
            .output()
            .map_err(|e| format!("failed to invoke OpenCoder CLI '{}': {e}", self.command_bin))?;
        if !out.status.success() {
            return Err(format!(
                "OpenCoder CLI failed ({:?}): {}",
                out.status.code(),
                String::from_utf8_lossy(&out.stderr)
            ));
        }
        let body = String::from_utf8_lossy(&out.stdout);
        serde_json::from_str::<StrategicTurnPlan>(body.trim())
            .map_err(|e| format!("invalid StrategicTurnPlan JSON from OpenCoder: {e}"))
    }
}

/// Deterministic offline Persona Strategic Reasoner embodying all 6 behavior archetypes
/// cleanly for high-throughput simulation, testing, and fallback when offline.
#[derive(Debug, Clone)]
pub struct PersonaStrategicReasoner {
    pub wait_timeout_secs: u64,
}

impl Default for PersonaStrategicReasoner {
    fn default() -> Self {
        Self {
            wait_timeout_secs: 1,
        }
    }
}

impl StrategicDecisionBackend for PersonaStrategicReasoner {
    fn decide(
        &self,
        persona: &AgentPersona,
        turn_index: u32,
        trigger: &str,
        _prompt: &str,
        state_summary: &Value,
        inventory_as: Option<&Value>,
        market_quote: Option<&Value>,
        war_status: Option<&Value>,
    ) -> Result<StrategicTurnPlan, String> {
        let mut actions: Vec<Vec<String>> = Vec::new();
        let mut war_plan_json: Option<Value> = None;

        // Parse remaining daily quotas from compact `state summary` `q: [[id, rem, lim], ...]`
        let quota_rem = |act_id: &str| -> u64 {
            state_summary["q"]
                .as_array()
                .and_then(|arr| arr.iter().find(|e| e[0].as_str() == Some(act_id)))
                .and_then(|e| e[1].as_u64())
                .unwrap_or(0)
        };

        let in_guild = !state_summary["gid"].is_null();
        let war_stage = war_status
            .and_then(|w| w["stage"].as_str())
            .unwrap_or("Idle");

        // Hourly guaranteed Bing+ spawn wakeup: pet traders & war commanders rush L01 autonomously!
        if (trigger.eq_ignore_ascii_case("PetRealmHourlySpawn")
            || trigger.eq_ignore_ascii_case("pet_realm_hourly_spawn"))
            && matches!(persona.id.as_str(), "market_tycoon" | "guild_commander" | "pvp_berserker" | "daily_grinder")
        {
            actions.push(vec!["auto".into(), "pet_realm_hunt".into(), "--engage-hourly".into()]);
        }
        let rationale = match turn_index {
            // Wakeup 1: Daily Planning -> dispatch persona-prioritized high-level macros + guild rally!
            0 => {
                for act in persona.daily_priority.iter().take(4) {
                    match act.as_str() {
                        "tower" if quota_rem("nine_heavens_tower") > 0 => {
                            actions.push(vec![
                                "auto".into(),
                                "tower".into(),
                                "--until-cap".into(),
                                "--profile".into(),
                                persona.combat_profile.clone(),
                            ]);
                        }
                        "taixu_labyrinth" if quota_rem("taixu_labyrinth") > 0 => {
                            actions.push(vec![
                                "auto".into(),
                                "taixu_labyrinth".into(),
                                "--strategy".into(),
                                persona.taixu_strategy.clone(),
                            ]);
                        }
                        "five_peaks_purge" if quota_rem("five_peaks_purge") > 0 => {
                            actions.push(vec![
                                "auto".into(),
                                "five_peaks_purge".into(),
                                "--match-team".into(),
                                "--profile".into(),
                                persona.combat_profile.clone(),
                            ]);
                        }
                        "star_mansions" if quota_rem("star_mansions") > 0 => {
                            actions.push(vec![
                                "auto".into(),
                                "hunt".into(),
                                "--mode".into(),
                                "star_mansions".into(),
                                "--maps".into(),
                                "all".into(),
                                "--max-wait".into(),
                                "5".into(),
                                "--on-ambush".into(),
                                persona.ambush_policy.clone(),
                            ]);
                        }
                        "hexagram_trials" if quota_rem("hexagram_trials") > 0 => {
                            actions.push(vec![
                                "auto".into(),
                                "hunt".into(),
                                "--mode".into(),
                                "hexagram_trials".into(),
                                "--maps".into(),
                                "pvp".into(),
                                "--max-wait".into(),
                                "5".into(),
                                "--on-ambush".into(),
                                persona.ambush_policy.clone(),
                            ]);
                        }
                        "escort" if quota_rem("spirit_convoy") > 0 => {
                            actions.push(vec![
                                "auto".into(),
                                "escort".into(),
                                "--map".into(),
                                persona.preferred_war_map.clone(),
                                "--on-ambush".into(),
                                persona.ambush_policy.clone(),
                            ]);
                        }
                        "spar" if quota_rem("dao_sparring") > 0 => {
                            actions.push(vec![
                                "auto".into(),
                                "spar".into(),
                                "--until-cap".into(),
                            ]);
                        }
                        _ => {}
                    }
                }
                if in_guild && persona.social_chat_weight >= 0.5 {
                    actions.push(vec![
                        "guild".into(),
                        "chat".into(),
                        "--message".into(),
                        format!(
                            "[{}] 已启动今日高效日常，稍后备战 {}！",
                            persona.name, persona.preferred_war_map
                        ),
                    ]);
                }
                format!(
                    "[Wakeup#1/{}] 启动首轮高优先级日常宏（{} 项，零微操）",
                    persona.id,
                    actions.len()
                )
            }

            // Wakeup 2: Loot Audit, A+ Market Trading (List / Quote / Snipe) & C/B Salvage!
            1 => {
                actions.push(vec![
                    "inventory".into(),
                    "list".into(),
                    "--grade".into(),
                    "A,S".into(),
                ]);
                actions.push(vec![
                    "market".into(),
                    "quote".into(),
                    "--category".into(),
                    "artifact".into(),
                ]);
                actions.push(vec![
                    "market".into(),
                    "quote".into(),
                    "--category".into(),
                    "equipment".into(),
                ]);

                // If persona has market focus & unequipped A/S bag items -> list one at competitive silver price!
                if let Some(inv) = inventory_as {
                    if persona.market_trade_focus >= 0.45 {
                        if let Some(eq) = inv["equipment"].as_array().and_then(|arr| {
                            arr.iter().find(|e| {
                                e["equipped"].as_bool() == Some(false)
                                    && e["tradable"].as_bool() == Some(true)
                            })
                        }) {
                            if let Some(id) = eq["item_id"].as_u64() {
                                let price = match eq["grade"].as_str() {
                                    Some("Jia" | "S" | "甲") => 18_000,
                                    Some("Yi" | "A" | "乙") => 10_000,
                                    _ => 6_500,
                                };
                                actions.push(vec![
                                    "market".into(),
                                    "list".into(),
                                    "--item-id".into(),
                                    id.to_string(),
                                    "--price".into(),
                                    price.to_string(),
                                ]);
                            }
                        } else if let Some(art) = inv["artifacts"].as_array().and_then(|arr| {
                            arr.iter().find(|a| {
                                a["equipped_slot"].is_null()
                                    && a["tradable"].as_bool() == Some(true)
                            })
                        }) {
                            if let Some(id) = art["item_id"].as_u64() {
                                actions.push(vec![
                                    "market".into(),
                                    "list".into(),
                                    "--item-id".into(),
                                    id.to_string(),
                                    "--price".into(),
                                    "7200".into(),
                                ]);
                            }
                        }
                    }
                }

                // If market has an affordable A/S listing from another seller and silver permits -> snipe!
                let my_cid = state_summary["cid"].as_u64().unwrap_or(0);
                let silver = state_summary["ag"].as_u64().unwrap_or(0);
                if let Some(mq) = market_quote {
                    if let Some(l) = mq["listings"].as_array().and_then(|arr| {
                        arr.iter().find(|x| {
                            x["seller_char_id"].as_u64() != Some(my_cid)
                                && x["price_silver"].as_u64().unwrap_or(u64::MAX) <= silver / 2
                        })
                    }) {
                        if let Some(lid) = l["listing_id"].as_u64() {
                            actions.push(vec![
                                "market".into(),
                                "buy".into(),
                                "--listing-id".into(),
                                lid.to_string(),
                            ]);
                        }
                    }
                }

                // Finish any remaining daily spar/tower
                if quota_rem("dao_sparring") > 0 {
                    actions.push(vec![
                        "auto".into(),
                        "spar".into(),
                        "--until-cap".into(),
                    ]);
                }
                format!(
                    "[Wakeup#2/{}] 自由交易行盘点、比价与挂单/扫货决策（trigger={trigger}）",
                    persona.id
                )
            }

            // Wakeup 3: Pre-War Strategic Prep (`auto prepare-war` + Taixu Jade + Artifact Recharge + War Signup)
            2 => {
                actions.push(vec!["war".into(), "status".into()]);
                let mut wp = json!({
                    "recharge_all_matching_artifacts": true
                });
                // Guild Commander / PVP Berserker / Sealer also signs up for territory war if Registration is open!
                if in_guild && war_stage == "Registration" && persona.id == "guild_commander" {
                    wp["war_signup_map"] = json!(persona.preferred_war_map);
                }
                // High risk-appetite personas apply Taixu Spirit Anchor Jade to any active potential gear
                let jades = state_summary["jade"].as_u64().unwrap_or(0);
                if jades > 0 {
                    if let Some(inv) = inventory_as {
                        let pot_ids: Vec<u64> = inv["equipment"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter(|e| e["potential_active"].as_bool() == Some(true))
                            .filter_map(|e| e["item_id"].as_u64())
                            .take(jades as usize)
                            .collect();
                        if !pot_ids.is_empty() {
                            wp["jade_extend"] = json!(pot_ids);
                        }
                    }
                }
                war_plan_json = Some(wp);
                if in_guild && persona.social_chat_weight >= 0.6 {
                    actions.push(vec![
                        "guild".into(),
                        "chat".into(),
                        "--message".into(),
                        format!(
                            "[{}] 战前法器充能与备战清单已执行完毕，准备迎接帮战！",
                            persona.name
                        ),
                    ]);
                }
                format!(
                    "[Wakeup#3/{}] 执行战前 prepare-war（批量法器充能、太虚定灵玉续期与宣战研判）",
                    persona.id
                )
            }

            // Wakeup 4+: Post-war / remaining daily cleanup & social summary
            _ => {
                if quota_rem("spirit_convoy") > 0 {
                    actions.push(vec![
                        "auto".into(),
                        "escort".into(),
                        "--map".into(),
                        persona.preferred_war_map.clone(),
                        "--on-ambush".into(),
                        persona.ambush_policy.clone(),
                    ]);
                }
                if quota_rem("nine_heavens_tower") > 0 {
                    actions.push(vec![
                        "auto".into(),
                        "tower".into(),
                        "--until-cap".into(),
                        "--profile".into(),
                        persona.combat_profile.clone(),
                    ]);
                }
                if in_guild {
                    actions.push(vec!["guild".into(), "status".into()]);
                }
                format!(
                    "[Wakeup#{}/{}] 收尾残余日常与帮派状态复盘",
                    turn_index + 1,
                    persona.id
                )
            }
        };

        Ok(StrategicTurnPlan {
            rationale,
            cli_actions: actions,
            war_plan_json,
            sleep_on: "s_grade_drop,ambush,war_countdown,charge_low,guild_ping,pet_realm_hourly_spawn".into(),
            sleep_secs: self.wait_timeout_secs,
        })
    }
}

/// Strictly forbids per-tile movement loops or raw combat micro-commands in Agent plans.
pub fn validate_no_micro_management(plan: &StrategicTurnPlan) -> Result<(), String> {
    for argv in &plan.cli_actions {
        let first = argv.first().map(String::as_str).unwrap_or("");
        if first == "move" {
            return Err("anti-micro-management violation: agent must not emit raw `move` loops; use `auto ...` macros!".into());
        }
    }
    Ok(())
}

#[derive(Debug, Clone)]
pub struct AgentLoopConfig {
    pub session_file: PathBuf,
    pub persona: AgentPersona,
    /// Simulated wall-clock horizon represented by this run (e.g. `2.0` hours for 2-hour accelerated test).
    pub sim_hours: f64,
    /// Hard LLM wakeup ceiling per simulated hour (canonical redline: `<= 4`).
    pub max_llm_calls_per_hour: u32,
    /// Number of strategic wakeup cycles to execute (`<= (sim_hours * max_llm_calls_per_hour).floor()`).
    pub cycles: u32,
    /// Whether to run a brief `events wait` sleep between strategic wakeups.
    pub enable_events_wait: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentLoopSummary {
    pub persona_id: String,
    pub persona_name: String,
    pub sim_hours: f64,
    pub llm_calls: u32,
    pub llm_calls_per_hour: f64,
    pub max_prompt_tokens: usize,
    pub macros_executed: Vec<String>,
    pub market_actions: u32,
    pub guild_actions: u32,
    pub war_prep_executed: bool,
    pub interrupts_handled: u32,
    pub micro_ops_count: u32,
}

/// Execute the complete OpenCoder Low-Frequency Event-Driven Strategic Loop for one persona!
pub async fn run_strategic_agent_loop<B: StrategicDecisionBackend>(
    cfg: &AgentLoopConfig,
    backend: &B,
) -> Result<AgentLoopSummary, String> {
    let hard_cap = ((cfg.sim_hours * cfg.max_llm_calls_per_hour as f64).floor() as u32).max(1);
    let planned_cycles = cfg.cycles.min(hard_cap);
    let sess = cfg.session_file.to_string_lossy().to_string();

    let mut memory = RollingAgentMemory::default();
    let mut llm_calls = 0u32;
    let mut max_prompt_tokens = 0usize;
    let mut macros_executed = Vec::new();
    let mut market_actions = 0u32;
    let mut guild_actions = 0u32;
    let mut war_prep_executed = false;
    let mut interrupts_handled = 0u32;
    let mut next_trigger = "daily_login".to_string();

    let run_cli = |sub: Vec<String>| {
        let sess_owned = sess.clone();
        async move {
            let mut argv = vec![
                "xianmeng-cli".to_string(),
                "--session-file".to_string(),
                sess_owned,
            ];
            argv.extend(sub);
            let parsed = CliArgs::try_parse_from(&argv)
                .map_err(|e| format!("failed to parse planned CLI argv {:?}: {e}", argv))?;
            Ok::<CliOutput, String>(execute_cli(parsed).await)
        }
    };

    for turn_idx in 0..planned_cycles {
        // 1. Compact Perception (`state summary`, strictly < 500 tokens)
        let state_out = run_cli(vec!["state".into(), "summary".into()]).await?;
        let state_val = state_out.data.unwrap_or_else(|| json!({}));

        // Optional lightweight context pulls ONLY on trade / pre-war wakeups (still zero LLM cost!)
        let inv_as = if turn_idx == 1 || turn_idx == 2 {
            run_cli(vec![
                "inventory".into(),
                "list".into(),
                "--grade".into(),
                "A,S".into(),
            ])
            .await
            .ok()
            .and_then(|o| o.data)
        } else {
            None
        };
        let mkt_quote = if turn_idx == 1 {
            run_cli(vec!["market".into(), "quote".into()])
                .await
                .ok()
                .and_then(|o| o.data)
        } else {
            None
        };
        let war_stat = if turn_idx == 2 {
            run_cli(vec!["war".into(), "status".into()])
                .await
                .ok()
                .and_then(|o| o.data)
        } else {
            None
        };

        // 2. Build compressed short-context prompt & record token budget
        let prompt = memory.build_wakeup_prompt(&cfg.persona, &state_val, &next_trigger);
        let p_tokens = estimate_tokens(&prompt);
        if p_tokens > max_prompt_tokens {
            max_prompt_tokens = p_tokens;
        }

        // 3. Single Low-Frequency Strategic LLM Decision (`llm_calls <= hard_cap`)
        llm_calls += 1;
        let plan = backend.decide(
            &cfg.persona,
            turn_idx,
            &next_trigger,
            &prompt,
            &state_val,
            inv_as.as_ref(),
            mkt_quote.as_ref(),
            war_stat.as_ref(),
        )?;
        validate_no_micro_management(&plan)?;
        memory.push_event(plan.rationale.clone());

        // 4. Execute optional `war-plan.json` via `auto prepare-war`
        if let Some(wp) = &plan.war_plan_json {
            let plan_path = std::env::temp_dir().join(format!(
                "xm_agent_wp_{}_{}_{}.json",
                std::process::id(),
                cfg.persona.id,
                turn_idx
            ));
            std::fs::write(&plan_path, serde_json::to_string_pretty(wp).unwrap())
                .map_err(|e| format!("write temp war-plan failed: {e}"))?;
            let out = run_cli(vec![
                "auto".into(),
                "prepare-war".into(),
                "--plan".into(),
                format!("@{}", plan_path.display()),
            ])
            .await?;
            let _ = std::fs::remove_file(&plan_path);
            if out.exit_code == CliExitCode::Ok as i32 {
                war_prep_executed = true;
                macros_executed.push("auto.prepare-war".into());
                memory.push_event("prepare-war completed");
            }
        }

        // 5. Execute planned high-level CLI macros & atomic strategic ops
        for action in &plan.cli_actions {
            let tag = action.iter().take(2).cloned().collect::<Vec<_>>().join(".");
            let out = run_cli(action.clone()).await?;
            if action.first().map(String::as_str) == Some("auto") {
                macros_executed.push(tag.clone());
            }
            if action.first().map(String::as_str) == Some("market") {
                market_actions += 1;
            }
            if action.first().map(String::as_str) == Some("guild") {
                guild_actions += 1;
                if action.get(1).map(String::as_str) == Some("chat") {
                    if let Some(msg) = action.last() {
                        memory.push_guild_chat(msg.clone());
                    }
                }
            }
            if out.exit_code == CliExitCode::EventInterrupt as i32 {
                interrupts_handled += 1;
                let reason = out
                    .data
                    .as_ref()
                    .and_then(|d| d["interrupt_reason"].as_str())
                    .unwrap_or("event_interrupt");
                memory.push_event(format!("{tag} -> interrupt({reason})"));
                next_trigger = reason.to_string();
                break;
            } else if out.exit_code == CliExitCode::Ok as i32 {
                memory.push_event(format!("{tag} ok"));
            } else {
                memory.push_event(format!("{tag} rc={}", out.exit_code));
            }
        }

        // 6. Low-power sleep on `events wait` between strategic cycles (zero LLM calls!)
        if cfg.enable_events_wait && turn_idx + 1 < planned_cycles {
            let wait_out = run_cli(vec![
                "events".into(),
                "wait".into(),
                "--on".into(),
                plan.sleep_on.clone(),
                "--timeout".into(),
                plan.sleep_secs.max(1).to_string(),
            ])
            .await?;
            if wait_out.exit_code == CliExitCode::EventInterrupt as i32 {
                interrupts_handled += 1;
                let kind = wait_out
                    .data
                    .as_ref()
                    .and_then(|d| d["event"]["kind"].as_str())
                    .unwrap_or("alert");
                memory.push_event(format!("wakeup:{kind}"));
                next_trigger = kind.to_string();
            } else {
                next_trigger = "scheduled_window".into();
            }
        }
    }

    let llm_calls_per_hour = if cfg.sim_hours > 0.0 {
        (llm_calls as f64) / cfg.sim_hours
    } else {
        llm_calls as f64
    };

    Ok(AgentLoopSummary {
        persona_id: cfg.persona.id.clone(),
        persona_name: cfg.persona.name.clone(),
        sim_hours: cfg.sim_hours,
        llm_calls,
        llm_calls_per_hour,
        max_prompt_tokens,
        macros_executed,
        market_actions,
        guild_actions,
        war_prep_executed,
        interrupts_handled,
        micro_ops_count: 0,
    })
}
