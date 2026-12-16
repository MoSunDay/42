//! Pure-Rust `egui 0.36` XianGuide client state and non-blocking "青莲引路" floating UI.
//! Zero IO, zero external side effects, Native + WASM compatible.

pub mod anchor_registry;
pub mod coach_modal;
pub mod auto_nav_model;
pub mod daily_tracker;
pub mod handbook_modal;
pub mod quiz_drawer;
pub mod spotlight_overlay;
pub mod tracker_card;
pub mod world_beacon;

pub use anchor_registry::{
    anchor_cascade_chain, register_ui_anchor, resolve_spotlight_target, rotate_guide_anchor_frame,
    snapshot_ui_anchors, ResolvedSpotlightTarget, UiAnchorRegistry,
};
pub use coach_modal::{coach_grade_style, infer_review_chapter_for_turn, show_guide_coach_modal};
pub use handbook_modal::{
    build_confirmed_skip_msg, build_replay_chapter_msg, classify_step_status,
    compute_handbook_chapter_summaries, show_guide_handbook_modal, HandbookChapterSummary,
};
pub use quiz_drawer::{build_submit_quiz_msg, show_guide_quiz_drawer};
pub use spotlight_overlay::{
    compute_spotlight_layout, show_guide_spotlight_overlay, SpotlightLayout,
};
pub use daily_tracker::{
    pick_active_daily_row, resolve_daily_auto_nav_target, resolve_newbie_step_auto_nav_target,
    resolve_npc_auto_nav_target, show_right_daily_guide_card, AutoNavArrivalKind,
    AutoNavigateTarget, DailyGuideTrackerState, RightGuideTab,
};
pub use tracker_card::{show_guide_tracker_card, show_guide_tracker_card_with_daily};
pub use world_beacon::{
    arrival_beacon_alpha, resolve_step_world_target, sample_guide_beacon_chain,
    show_active_auto_nav_beacon, show_guide_world_beacon, GuideWorldBeaconCtx, GuideWorldTarget,
};

use game_data::{GameData, GuideChapterSpec, GuideStepSpec};
use shared_proto::{
    ClientMsg, GuideBattleCoachSummary, GuideClientMsg, GuideProgressSnapshot, GuideServerMsg,
    ServerMsg, WireGuideMode,
};
use xianguide::chapters::{
    build_ch1_principle_cards, build_ch2_principle_cards, build_ch3_first_half_principle_cards,
    build_ch3_second_half_principle_cards, build_ch4_principle_cards, build_ch5_principle_cards,
    build_ch6_npc_bond_principle_cards, build_ch6_principle_cards, build_ch7_ch8_principle_cards,
    GuidePrincipleCard,
};

/// Semantic client-side navigation intent triggered when the player clicks a guide quick-jump CTA.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuideUiAction {
    OpenSectHallModal,
    OpenPanel(String),
    TeleportMap(String),
    StartDrill(String),
    OpenQuizDrawer(String),
    OpenHandbook,
    OpenCoachModal,
    AutoNavigate(AutoNavigateTarget),
    OpenNpcRoster,
    OpenDailyChecklist,
}

/// Client-side state container for the XianGuide pure-Rust `egui` overlay suite.
#[derive(Debug, Clone)]
pub struct GuideClientState {
    pub snapshot: Option<GuideProgressSnapshot>,
    pub collapsed: bool,
    pub principle_drawer_open: bool,
    pub handbook_open: bool,
    pub quiz_modal_open: bool,
    pub coach_modal_open: bool,
    pub optional_banner_dismissed: bool,
    pub active_step_id_seen: Option<String>,
    pub active_step_dwell_secs: f32,
    pub hint_opened_for_step: bool,
    pub selected_quiz_option: Option<u8>,
    pub quiz_elapsed_secs: f32,
    pub selected_coach_turn_idx: usize,
    pub selected_handbook_chapter_idx: usize,
    pub skip_confirm_armed: bool,
    pub toast_text: Option<String>,
    pub toast_ttl_secs: f32,
    pub last_quiz_feedback: Option<(bool, String)>,
    pub last_coach_summary: Option<GuideBattleCoachSummary>,
    pub daily_tracker: DailyGuideTrackerState,
}

impl Default for GuideClientState {
    fn default() -> Self {
        Self::new()
    }
}

impl GuideClientState {
    pub fn new() -> Self {
        Self {
            snapshot: None,
            collapsed: false,
            principle_drawer_open: false,
            handbook_open: false,
            quiz_modal_open: false,
            coach_modal_open: false,
            optional_banner_dismissed: false,
            active_step_id_seen: None,
            active_step_dwell_secs: 0.0,
            hint_opened_for_step: false,
            selected_quiz_option: None,
            quiz_elapsed_secs: 0.0,
            selected_coach_turn_idx: 0,
            selected_handbook_chapter_idx: 0,
            skip_confirm_armed: false,
            toast_text: None,
            toast_ttl_secs: 0.0,
            last_quiz_feedback: None,
            last_coach_summary: None,
            daily_tracker: DailyGuideTrackerState::default(),
        }
    }
}

/// Pure function advancing dwell-time and toast timers every rendered frame.
pub fn tick_guide_dwell(state: &mut GuideClientState, dt_secs: f32) {
    let dt = dt_secs.clamp(0.0, 0.25);
    if let Some(snap) = &state.snapshot {
        let cur = snap.current_step_id.as_deref();
        if state.active_step_id_seen.as_deref() != cur {
            state.active_step_id_seen = snap.current_step_id.clone();
            state.active_step_dwell_secs = 0.0;
            state.hint_opened_for_step = false;
            state.selected_quiz_option = None;
            state.quiz_elapsed_secs = 0.0;
            state.last_quiz_feedback = None;
        } else if cur.is_some()
            && (snap.mode == WireGuideMode::Active || snap.replay_chapter_id.is_some())
        {
            state.active_step_dwell_secs = (state.active_step_dwell_secs + dt).min(3_600.0);
            if state.quiz_modal_open || state.principle_drawer_open {
                state.quiz_elapsed_secs = (state.quiz_elapsed_secs + dt).min(3_600.0);
            }
        }
    }
    if state.toast_ttl_secs > 0.0 {
        state.toast_ttl_secs = (state.toast_ttl_secs - dt).max(0.0);
        if state.toast_ttl_secs == 0.0 {
            state.toast_text = None;
        }
    }
}

/// Pure reducer applying authoritative `ServerMsg::Guide(...)` packets into `GuideClientState`.
pub fn apply_guide_server_msg(state: &mut GuideClientState, msg: &ServerMsg) {
    let ServerMsg::Guide(evt) = msg else {
        return;
    };
    match evt {
        GuideServerMsg::GuideStateSync(snap) => {
            if state.active_step_id_seen != snap.current_step_id {
                state.active_step_id_seen = snap.current_step_id.clone();
                state.active_step_dwell_secs = 0.0;
                state.hint_opened_for_step = false;
            }
            if snap.mode == WireGuideMode::Active {
                state.optional_banner_dismissed = false;
            }
            state.snapshot = Some(snap.clone());
        }
        GuideServerMsg::GuideStepCompleted {
            step_id,
            reward_summary,
            graduated_now,
            ..
        } => {
            let banner = if *graduated_now {
                format!("问道初成！已完成全部新手指引（{reward_summary}）")
            } else {
                format!("指引达成 [{step_id}] · 可领取：{reward_summary}")
            };
            state.toast_text = Some(banner);
            state.toast_ttl_secs = 4.5;
        }
        GuideServerMsg::GuideRewardClaimed {
            reward_summary, ..
        } => {
            state.toast_text = Some(format!("已领取指引奖励：{reward_summary}"));
            state.toast_ttl_secs = 3.5;
        }
        GuideServerMsg::GuideStarterKitGranted { summary, .. } => {
            state.toast_text = Some(summary.clone());
            state.toast_ttl_secs = 4.0;
        }
        GuideServerMsg::GuideQuizResult {
            correct,
            explanation_zh,
            ..
        } => {
            state.last_quiz_feedback = Some((*correct, explanation_zh.clone()));
            state.toast_text = Some(if *correct {
                "反事实理解校验通过！".into()
            } else {
                "回答有误，请查看解析后重试".into()
            });
            state.toast_ttl_secs = 4.0;
        }
        GuideServerMsg::GuideCoachReport(summary) => {
            state.last_coach_summary = Some(summary.clone());
            state.coach_modal_open = true;
            state.toast_text = Some(format!(
                "AI 教练复盘就绪（评分 {}%）",
                summary.overall_accuracy_bps / 100
            ));
            state.toast_ttl_secs = 5.0;
        }
    }
}

/// Build an authoritative `AckTutorialTip` wire message carrying real dwell time & hint signal.
pub fn build_ack_tip_msg(state: &GuideClientState, step_id: &str) -> ClientMsg {
    let dwell_ms = (state.active_step_dwell_secs.max(0.0) * 1_000.0).round() as u64;
    ClientMsg::Guide(GuideClientMsg::AckTutorialTip {
        step_id: step_id.to_string(),
        dwell_ms,
        hint_opened: state.hint_opened_for_step,
    })
}

/// Resolve the currently active `GuideStepSpec` from `GameData` and the synced snapshot.
pub fn active_step_spec<'a>(
    data: &'a GameData,
    snap: &GuideProgressSnapshot,
) -> Option<&'a GuideStepSpec> {
    let sid = snap.current_step_id.as_deref()?;
    data.newbie_guide.steps.iter().find(|s| s.id == sid)
}

/// Resolve the chapter spec and `(completed_in_chapter, total_in_chapter)` counters for `step`.
pub fn chapter_progress_counts<'a>(
    data: &'a GameData,
    snap: &GuideProgressSnapshot,
    step: &GuideStepSpec,
) -> (Option<&'a GuideChapterSpec>, usize, usize) {
    let chap = data
        .newbie_guide
        .chapters
        .iter()
        .find(|c| c.id == step.chapter_id);
    let total = data
        .newbie_guide
        .steps
        .iter()
        .filter(|s| s.chapter_id == step.chapter_id)
        .count();
    let done = data
        .newbie_guide
        .steps
        .iter()
        .filter(|s| {
            s.chapter_id == step.chapter_id && snap.completed_steps.iter().any(|c| c == &s.id)
        })
        .count();
    (chap, done, total)
}

/// Pure resolver mapping a step's `quick_jump_target` string into a typed `GuideUiAction`.
pub fn resolve_quick_jump_action(step: &GuideStepSpec) -> Option<GuideUiAction> {
    let target = step.quick_jump_target.as_deref()?;
    if target == "modal:sect_hall" || target == "panel:sect_hall" {
        Some(GuideUiAction::OpenSectHallModal)
    } else if target == "modal:char_stats" {
        Some(GuideUiAction::OpenPanel("char:stats".to_string()))
    } else if let Some(map_id) = target.strip_prefix("map:") {
        Some(GuideUiAction::TeleportMap(map_id.to_string()))
    } else if let Some(drill_id) = target.strip_prefix("drill:") {
        Some(GuideUiAction::StartDrill(drill_id.to_string()))
    } else if target == "modal:guide_quiz" {
        Some(GuideUiAction::OpenQuizDrawer(step.id.clone()))
    } else if target == "modal:npc_roster" {
        Some(GuideUiAction::OpenNpcRoster)
    } else if target == "modal:daily_checklist" {
        Some(GuideUiAction::OpenDailyChecklist)
    } else if let Some(panel_path) = target.strip_prefix("panel:") {
        Some(GuideUiAction::OpenPanel(panel_path.to_string()))
    } else {
        target
            .strip_prefix("activity:")
            .map(|act_id| GuideUiAction::OpenPanel(format!("social:activity:{act_id}")))
    }
}

/// Pure lookup for the structured Chinese principle card belonging to `step_id`.
pub fn resolve_principle_card(data: &GameData, step_id: &str) -> Option<GuidePrincipleCard> {
    let all_cards = [
        build_ch1_principle_cards(data),
        build_ch2_principle_cards(),
        build_ch3_first_half_principle_cards(data),
        build_ch3_second_half_principle_cards(data),
        build_ch4_principle_cards(data),
        build_ch5_principle_cards(data),
        build_ch6_principle_cards(data),
        build_ch6_npc_bond_principle_cards(data),
        build_ch7_ch8_principle_cards(data),
    ];
    all_cards
        .into_iter()
        .flatten()
        .find(|card| card.step_id == step_id)
}
