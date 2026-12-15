//! Pure-functional data model, daily-guide resolver & action builder for the Daily Activity Checklist (`日常清单`).

use game_data::{DailyArrivalAction, DailyGuideSpec, DialogueChallengeKind, GameData};
use shared_proto::{ActivityCommand, CharSnapshot, ClientMsg};

use crate::ui::challenge_tier_state::build_open_dialogue_msg;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DailyChecklistFilter {
    #[default]
    PendingOnly,
    All,
    SafeOnly,
    PvpOnly,
}

/// Semantic UI actions emitted by the upgraded Daily Activity Guide panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DailyUiAction {
    /// Pin `activity_id` onto the right-side Character Guide (`右边人物指引`).
    TrackDaily(String),
    /// Immediately auto-navigate (cross-map + A* walk + auto-interact) to this daily's guide NPC.
    AutoNavigateDaily {
        activity_id: String,
        map_id: String,
        tile_x: u16,
        tile_y: u16,
        npc_id: String,
        npc_label: String,
        arrival: DailyArrivalAction,
    },
    /// Open the full 63-NPC Humanized Bond Roster modal.
    OpenNpcRoster,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DailyChecklistRow {
    pub activity_id: String,
    pub name: String,
    pub used_today: u16,
    pub daily_limit: u16,
    pub banked_charges: u16,
    pub extra_banked: u16,
    pub remaining_today: u16,
    pub is_done: bool,
    pub pvp_maps_only: bool,
    pub min_party_size: u8,
    pub max_party_size: u8,
    pub allowed_maps: Vec<String>,
    pub primary_map_id: String,
    pub description: String,
    pub mechanic_title: String,
    pub mechanic_summary: String,
    pub dialogue_kind: Option<DialogueChallengeKind>,
    pub guide: Option<DailyGuideSpec>,
    pub guide_npc_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DailyChecklistSummary {
    pub total_activities: usize,
    pub pending_activities: usize,
    pub completed_activities: usize,
    pub total_remaining_runs: u32,
    pub total_daily_runs: u32,
    pub rows: Vec<DailyChecklistRow>,
}

/// Map a daily `activity_id` to its unified XianTier dialogue kind when supported.
pub fn activity_dialogue_kind(activity_id: &str) -> Option<DialogueChallengeKind> {
    match activity_id {
        "star_mansions" => Some(DialogueChallengeKind::StarMansion),
        "hexagram_trials" => Some(DialogueChallengeKind::HexagramTrial),
        "five_peaks_purge" => Some(DialogueChallengeKind::FivePeaksPurge),
        "taixu_labyrinth" => Some(DialogueChallengeKind::TaixuLabyrinth),
        "nine_heavens_tower" => Some(DialogueChallengeKind::NineHeavensTower),
        "dao_sparring" => Some(DialogueChallengeKind::DaoSparring),
        _ => None,
    }
}

/// Pure filter predicate for daily checklist rows.
pub fn matches_daily_filter(row: &DailyChecklistRow, filter: DailyChecklistFilter) -> bool {
    match filter {
        DailyChecklistFilter::PendingOnly => !row.is_done,
        DailyChecklistFilter::All => true,
        DailyChecklistFilter::SafeOnly => !row.pvp_maps_only,
        DailyChecklistFilter::PvpOnly => row.pvp_maps_only,
    }
}

/// Pure aggregation of today's daily activities + declarative `daily_guides.toml` guidance.
pub fn build_daily_checklist(data: &GameData, snap: &CharSnapshot) -> DailyChecklistSummary {
    let mut pending_rows = Vec::new();
    let mut done_rows = Vec::new();
    let mut total_remaining_runs = 0u32;
    let mut total_daily_runs = 0u32;

    for act in &data.activities.activities {
        let quota = snap.daily_quotas.iter().find(|q| q.activity_id == act.id);
        let daily_limit = quota.map(|q| q.daily_limit).unwrap_or(act.daily_limit);
        let used_today = quota.map(|q| q.used_today).unwrap_or(0);
        let base_remaining = daily_limit.saturating_sub(used_today);
        let banked_charges = quota.map(|q| q.banked_charges).unwrap_or(daily_limit);
        let remaining_today = banked_charges;
        let extra_banked = remaining_today.saturating_sub(base_remaining);
        let is_done = remaining_today == 0;
        total_remaining_runs += u32::from(remaining_today);
        total_daily_runs += u32::from(daily_limit);

        let primary_map_id = act
            .allowed_maps
            .first()
            .cloned()
            .unwrap_or_else(|| "M01".to_string());
        let guide = data.daily_guide(&act.id).cloned();
        let guide_npc_name = guide
            .as_ref()
            .and_then(|g| data.npc(&g.guide_npc_id))
            .map(|n| n.name.clone());

        let row = DailyChecklistRow {
            activity_id: act.id.clone(),
            name: act.name.clone(),
            used_today,
            daily_limit,
            banked_charges,
            extra_banked,
            remaining_today,
            is_done,
            pvp_maps_only: act.pvp_maps_only,
            min_party_size: act.min_party_size,
            max_party_size: act.max_party_size,
            allowed_maps: act.allowed_maps.clone(),
            primary_map_id,
            description: act.description.clone(),
            mechanic_title: act.mechanic_title.clone(),
            mechanic_summary: act.mechanic_summary.clone(),
            dialogue_kind: activity_dialogue_kind(&act.id),
            guide,
            guide_npc_name,
        };
        if is_done {
            done_rows.push(row);
        } else {
            pending_rows.push(row);
        }
    }

    let pending_activities = pending_rows.len();
    let completed_activities = done_rows.len();
    let total_activities = pending_activities + completed_activities;
    pending_rows.extend(done_rows);

    DailyChecklistSummary {
        total_activities,
        pending_activities,
        completed_activities,
        total_remaining_runs,
        total_daily_runs,
        rows: pending_rows,
    }
}

/// Pure quick-action resolver for an unfinished daily activity row.
pub fn build_daily_quick_action(
    row: &DailyChecklistRow,
    active_map_id: &str,
) -> (String, ClientMsg) {
    let on_allowed_map = row.allowed_maps.iter().any(|m| m == active_map_id);
    if on_allowed_map {
        if let Some(kind) = row.dialogue_kind {
            return (
                "前往挑战".to_string(),
                build_open_dialogue_msg(kind, active_map_id, None, None),
            );
        }
        if row.activity_id == "spirit_convoy" {
            return (
                "开启护航".to_string(),
                ClientMsg::Activity(ActivityCommand::StartSpiritConvoy {
                    map_id: active_map_id.to_string(),
                }),
            );
        }
    }
    (
        format!("前往 {}", row.primary_map_id),
        ClientMsg::EnterMap {
            map_id: row.primary_map_id.clone(),
        },
    )
}

/// Pure builder converting a daily row's guide metadata into a `DailyUiAction::AutoNavigateDaily`.
pub fn build_daily_auto_nav_action(row: &DailyChecklistRow) -> Option<DailyUiAction> {
    let g = row.guide.as_ref()?;
    let npc_label = row
        .guide_npc_name
        .clone()
        .unwrap_or_else(|| g.nav_label.clone());
    Some(DailyUiAction::AutoNavigateDaily {
        activity_id: row.activity_id.clone(),
        map_id: g.target_map_id.clone(),
        tile_x: g.target_x,
        tile_y: g.target_y,
        npc_id: g.guide_npc_id.clone(),
        npc_label,
        arrival: g.arrival_action,
    })
}

pub(crate) fn format_allowed_maps_brief(data: &GameData, allowed_maps: &[String]) -> String {
    let labels: Vec<String> = allowed_maps
        .iter()
        .take(3)
        .map(|id| {
            data.maps
                .maps
                .iter()
                .find(|m| m.id == *id)
                .map(|m| format!("{}·{}", m.id, m.name))
                .unwrap_or_else(|| id.clone())
        })
        .collect();
    if allowed_maps.len() > 3 {
        format!("{} 等{}图", labels.join(" / "), allowed_maps.len())
    } else {
        labels.join(" / ")
    }
}

pub(crate) fn build_hover_preview(summary: &DailyChecklistSummary) -> String {
    if summary.pending_activities == 0 {
        return format!(
            "【每日日常清单】\n今日全部 {} 项日常已完成！点击可查看明细与指引。",
            summary.total_activities
        );
    }
    let lines: Vec<String> = summary
        .rows
        .iter()
        .filter(|r| !r.is_done)
        .map(|r| format!("• {}：剩余 {}/{} 次", r.name, r.remaining_today, r.daily_limit))
        .collect();
    format!(
        "【今日未完成日常（{}/{} 项）】\n{}\n点击打开日常指引并一键自动导航",
        summary.pending_activities,
        summary.total_activities,
        lines.join("\n")
    )
}
