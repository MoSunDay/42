//! Pure-functional Agent Daily-Squad recruitment & orchestration kernel.
//!
//! Zero I/O, zero mutable globals, deterministic time-injected transitions:
//! - [`matcher`]: structured `PartyRecruitCard` scoring, Chinese human World shout NLP,
//!   anti-livelock jitter & total-order small-squad merge predicate.
//! - [`templates`]: varied natural Chinese Xianxia World recruitment lines.
//! - [`state_machine`]: pure `step(state, event, cfg, data) -> (new_state, Vec<SquadAction>)`.
//! - [`party_lifecycle`] & [`execution`]: party sync, auto-formation, queue driving & self-healing.

pub mod config;
pub mod execution;
pub mod fleet_runner;
pub mod matcher;
pub mod metrics;
pub mod party_lifecycle;
pub mod runtime;
mod runtime_bridge;
pub mod state_machine;
pub mod templates;
pub mod ws_conn;

use std::collections::BTreeMap;

use game_data::{ClassId, GameData};
use serde::{Deserialize, Serialize};
use shared_proto::{
    DailyQuotaEntry, GameErrorCode, PartyGoalTag, PartyRecruitCard, PartySnapshot,
};

pub use matcher::{
    compute_needed_classes, deterministic_leader_jitter_ms, parse_human_world_shout,
    score_recruit_card, should_merge_into_other_squad, ParsedHumanShout,
};
pub use party_lifecycle::compile_formation_for_members;
pub use state_machine::step;
pub use config::{
    load_policy_file, parse_policy_toml, to_fsm_config, validate_policy,
    DailySquadPolicyConfig, DailySquadRunMode,
};
pub use fleet_runner::{build_balanced_agent_roster, run_daily_squad_fleet, DailySquadFleetReport};
pub use metrics::{compute_p95_u64, DailySquadMetricsCollector, DailySquadMetricsSnapshot};
pub use runtime::{run_agent_daily_squad, AgentRunOptions, AgentRunOutcome, AgentRuntimeHooks};
pub use templates::{activity_zh_name, render_party_notice, render_world_recruit_shout};
pub use ws_conn::{AgentAccountSpec, SplitWsConn};

/// High-level phase of one Agent's daily-task World-recruitment lifecycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DailySquadPhase {
    Idle,
    AuditingQuotas,
    DecidingRole,
    LeaderRecruiting,
    SeekerListening,
    Gathering,
    ExecutingQueue,
    ReRecruiting,
    SoloFallback,
    Completed,
}

/// Role assumed by this Agent within the daily-squad formation flow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SquadRole {
    Undecided,
    Leader,
    Seeker,
    Member,
    Solo,
}

/// One pending daily activity item derived from `CharSnapshot.daily_quotas` + `activities.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DailyTaskItem {
    pub activity_id: String,
    pub remaining: u16,
    pub min_party_size: u8,
    pub max_party_size: u8,
    pub pvp_maps_only: bool,
    pub preferred_map: String,
}

/// Pure policy knobs consumed by the FSM kernel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SquadFsmConfig {
    pub priority_activities: Vec<String>,
    pub include_pvp_activities: bool,
    pub target_party_size: u8,
    pub min_depart_size: u8,
    pub shout_cooldown_ms: i64,
    pub fill_timeout_ms: i64,
    pub leader_jitter_max_ms: i64,
    pub max_leader_ratio: f32,
    pub offline_kick_grace_ms: i64,
    pub max_retries_per_activity: u8,
    pub formation_preset_id: String,
    pub human_priority_bonus: i32,
}

impl Default for SquadFsmConfig {
    fn default() -> Self {
        Self {
            priority_activities: vec![
                "five_peaks_purge".into(),
                "star_mansions".into(),
                "hexagram_trials".into(),
                "nine_heavens_tower".into(),
                "dao_sparring".into(),
                "taixu_labyrinth".into(),
            ],
            include_pvp_activities: false,
            target_party_size: 5,
            min_depart_size: 3,
            shout_cooldown_ms: 16_000,
            fill_timeout_ms: 45_000,
            leader_jitter_max_ms: 4_000,
            max_leader_ratio: 0.25,
            offline_kick_grace_ms: 12_000,
            max_retries_per_activity: 3,
            formation_preset_id: "spearhead_rush".into(),
            human_priority_bonus: 25,
        }
    }
}

/// Structured observability event emitted cleanly by pure transitions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SquadMetricEvent {
    PartyFormed { fill_ms: u64, human_mixed: bool },
    SmallSquadMerged,
    WorldShoutSent,
    WorldShoutThrottled,
    ActivityDone(String),
    ReRecruitTriggered,
    LeaderHandover,
    SoloFallbackTriggered,
    ErrorObserved(GameErrorCode),
}

/// Pure input event fed into [`step`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SquadEvent {
    Start { now_ms: i64 },
    QuotaSnapshot { quotas: Vec<DailyQuotaEntry>, current_map: String, now_ms: i64 },
    GlobalRecruitsReceived { recruits: Vec<PartyRecruitCard>, known_agent_char_ids: Vec<u64>, now_ms: i64 },
    WorldChatReceived {
        sender_char_id: u64,
        sender_name: String,
        sender_class: ClassId,
        message: String,
        recruit_card: Option<PartyRecruitCard>,
        is_known_agent: bool,
        now_ms: i64,
    },
    PartyUpdated { snapshot: Option<PartySnapshot>, known_agent_char_ids: Vec<u64>, now_ms: i64 },
    PartyInviteReceived { party_id: u64, leader_char_id: u64, goal_tag: PartyGoalTag, is_known_agent: bool, now_ms: i64 },
    ActivityCompleted { activity_id: String, now_ms: i64 },
    ServerRejected { code: GameErrorCode, message: String, now_ms: i64 },
    Tick { now_ms: i64 },
}

/// Pure side-effect intent returned by [`step`] for the async runtime to execute.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SquadAction {
    QueryGlobalRecruits { activity_id: Option<String> },
    CreateParty { goal_tag: PartyGoalTag, auto_approve: bool },
    PostWorldRecruit { activity_ids: Vec<String>, needed_classes: Vec<ClassId>, min_members: u8, message: String },
    SendPartyChat { message: String },
    ApplyToParty { party_id: u64 },
    RespondInvite { party_id: u64, accept: bool },
    ApproveApplication { char_id: u64, accept: bool },
    ConfigureFormation { preset_id: String, goal_tag: PartyGoalTag, members: Vec<(u64, ClassId)> },
    KickMember { char_id: u64 },
    LeaveParty,
    DisbandParty,
    ReturnToParty,
    MoveToMap { map_id: String },
    LaunchActivity { activity_id: String, map_id: String },
    ScheduleTimer { wake_at_ms: i64 },
    EmitMetric(SquadMetricEvent),
}

/// Complete immutable state of one Agent's daily-squad FSM.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DailySquadState {
    pub char_id: u64,
    pub name: String,
    pub class_id: ClassId,
    pub current_map: String,
    pub phase: DailySquadPhase,
    pub role: SquadRole,
    pub planned_queue: Vec<DailyTaskItem>,
    pub completed_activities: Vec<String>,
    pub skipped_activities: Vec<String>,
    pub active_party: Option<PartySnapshot>,
    pub last_shout_ms: i64,
    pub last_directory_poll_ms: i64,
    pub phase_entered_ms: i64,
    pub decide_promote_at_ms: i64,
    pub shout_seq: u32,
    pub applied_party_ids: Vec<u64>,
    pub rejected_party_ids: Vec<u64>,
    pub member_offline_since_ms: BTreeMap<u64, i64>,
    pub activity_retries: BTreeMap<String, u8>,
    pub formation_applied: bool,
    pub active_activity: Option<String>,
    pub recruit_epoch: u32,
    pub known_human_in_party: bool,
}

impl DailySquadState {
    pub fn new(char_id: u64, name: impl Into<String>, class_id: ClassId, map_id: impl Into<String>) -> Self {
        Self {
            char_id,
            name: name.into(),
            class_id,
            current_map: map_id.into(),
            phase: DailySquadPhase::Idle,
            role: SquadRole::Undecided,
            planned_queue: Vec::new(),
            completed_activities: Vec::new(),
            skipped_activities: Vec::new(),
            active_party: None,
            last_shout_ms: i64::MIN / 4,
            last_directory_poll_ms: i64::MIN / 4,
            phase_entered_ms: 0,
            decide_promote_at_ms: 0,
            shout_seq: 0,
            applied_party_ids: Vec::new(),
            rejected_party_ids: Vec::new(),
            member_offline_since_ms: BTreeMap::new(),
            activity_retries: BTreeMap::new(),
            formation_applied: false,
            active_activity: None,
            recruit_epoch: 0,
            known_human_in_party: false,
        }
    }
}

/// Pure function building an ordered daily execution queue from quotas + `activities.toml`.
pub fn build_daily_queue(
    quotas: &[DailyQuotaEntry],
    data: &GameData,
    cfg: &SquadFsmConfig,
) -> Vec<DailyTaskItem> {
    let mut items: Vec<(usize, bool, DailyTaskItem)> = Vec::new();
    for spec in &data.activities.activities {
        if spec.pvp_maps_only && !cfg.include_pvp_activities {
            continue;
        }
        let Some(order_idx) = cfg.priority_activities.iter().position(|id| id == &spec.id) else {
            continue;
        };
        let q = quotas.iter().find(|e| e.activity_id == spec.id);
        let used = q.map_or(0, |e| e.used_today);
        let limit = q.map_or(spec.daily_limit, |e| e.daily_limit);
        let banked = q.map_or(0, |e| e.banked_charges);
        let remaining = banked.max(limit.saturating_sub(used));
        if remaining == 0 {
            continue;
        }
        let preferred_map = spec.allowed_maps.first().cloned().unwrap_or_else(|| "M01".into());
        items.push((
            order_idx,
            spec.min_party_size <= 1,
            DailyTaskItem {
                activity_id: spec.id.clone(),
                remaining,
                min_party_size: spec.min_party_size,
                max_party_size: spec.max_party_size,
                pvp_maps_only: spec.pvp_maps_only,
                preferred_map,
            },
        ));
    }
    items.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    items.into_iter().map(|(_, _, item)| item).collect()
}

/// Pure helper mapping the head of a daily queue to an appropriate `PartyGoalTag`.
pub fn goal_tag_for_queue(queue: &[DailyTaskItem]) -> PartyGoalTag {
    match queue.first().map(|t| t.activity_id.as_str()) {
        Some("five_peaks_purge") => PartyGoalTag::FivePeaks,
        Some("star_mansions") => PartyGoalTag::StarMansion,
        Some("hexagram_trials") => PartyGoalTag::HexagramTrial,
        _ => PartyGoalTag::DailyActivities,
    }
}
