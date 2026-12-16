//! Pure auto-navigation target types & resolvers for daily guides, newbie steps, and 63 NPCs.

use game_data::{DailyArrivalAction, DialogueChallengeKind, GameData};

use crate::ui::daily_checklist::model::{activity_dialogue_kind, DailyChecklistRow};

/// Action automatically executed when the character arrives at an auto-navigation destination.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AutoNavArrivalKind {
    OpenNpcBondModal { npc_id: String },
    OpenDailyChallenge { kind: DialogueChallengeKind, npc_id: Option<String> },
    StartSpiritConvoy { npc_id: Option<String> },
    OpenPanel(String),
}

/// Typed world destination dispatched when clicking any guide info in the right-side tracker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoNavigateTarget {
    pub map_id: String,
    pub tile_x: u16,
    pub tile_y: u16,
    pub npc_id: Option<String>,
    pub npc_label: String,
    pub activity_id: Option<String>,
    pub arrival: AutoNavArrivalKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RightGuideTab {
    #[default]
    DailyGuide,
    NewbieGuide,
}

/// Client-side state for the right-side Character Daily Guide & active auto-navigation.
#[derive(Debug, Clone, Default)]
pub struct DailyGuideTrackerState {
    pub active_tab: RightGuideTab,
    pub pinned_activity_id: Option<String>,
    pub active_auto_nav: Option<AutoNavigateTarget>,
    pub daily_collapsed: bool,
    pub user_chose_tab: bool,
}

/// Pure resolver mapping a daily `activity_id` to its exact `AutoNavigateTarget`.
pub fn resolve_daily_auto_nav_target(
    data: &GameData,
    activity_id: &str,
) -> Option<AutoNavigateTarget> {
    let g = data.daily_guide(activity_id)?;
    let npc_label = data
        .npc(&g.guide_npc_id)
        .map(|n| n.name.clone())
        .unwrap_or_else(|| g.nav_label.clone());
    let arrival = match g.arrival_action {
        DailyArrivalAction::TalkGuideNpc => AutoNavArrivalKind::OpenNpcBondModal {
            npc_id: g.guide_npc_id.clone(),
        },
        DailyArrivalAction::OpenChallengeDialogue => {
            if let Some(kind) = activity_dialogue_kind(activity_id) {
                AutoNavArrivalKind::OpenDailyChallenge {
                    kind,
                    npc_id: Some(g.guide_npc_id.clone()),
                }
            } else {
                AutoNavArrivalKind::OpenNpcBondModal {
                    npc_id: g.guide_npc_id.clone(),
                }
            }
        }
        DailyArrivalAction::StartSpiritConvoy => AutoNavArrivalKind::StartSpiritConvoy {
            npc_id: Some(g.guide_npc_id.clone()),
        },
    };
    Some(AutoNavigateTarget {
        map_id: g.target_map_id.clone(),
        tile_x: g.target_x,
        tile_y: g.target_y,
        npc_id: Some(g.guide_npc_id.clone()),
        npc_label,
        activity_id: Some(activity_id.to_string()),
        arrival,
    })
}

/// Pure resolver mapping ANY of the 63 humanized NPCs to an `AutoNavigateTarget`.
pub fn resolve_npc_auto_nav_target(data: &GameData, npc_id: &str) -> Option<AutoNavigateTarget> {
    let npc = data.npc(npc_id)?;
    Some(AutoNavigateTarget {
        map_id: npc.map_id.clone(),
        tile_x: npc.pos_x,
        tile_y: npc.pos_y,
        npc_id: Some(npc.id.clone()),
        npc_label: npc.name.clone(),
        activity_id: None,
        arrival: AutoNavArrivalKind::OpenNpcBondModal {
            npc_id: npc.id.clone(),
        },
    })
}

/// Pure resolver mapping a newbie-guide step ID to a cross-map/in-map `AutoNavigateTarget`.
pub fn resolve_newbie_step_auto_nav_target(
    data: &GameData,
    step_id: &str,
) -> Option<AutoNavigateTarget> {
    let (map_id, tx, ty, npc_id, label) = match step_id {
        "ch1_01_world_hud" | "ch1_02_select_sect" => (
            "M01",
            20u16,
            12u16,
            Some("npc_m01_taishang_elder"),
            "天京仙城 · 太上师尊",
        ),
        "ch1_04_first_spar"
        | "ch5_03_medicine_resistance_drill"
        | "ch6_02_battle_marks"
        | "ch8_02_graduation_trial" => (
            "M01",
            23,
            14,
            Some("npc_m01_sparring_referee"),
            "天京仙城 · 论道执事",
        ),
        "ch4_01_enter_pet_realm" | "ch4_02_capture_wild_pet" => (
            "L01",
            31,
            35,
            Some("npc_l01_pet_realm_envoy"),
            "万灵栖境 · 御灵仙使",
        ),
        "ch6_03_npc_bond_and_event" | "ch6_04_npc_gift_and_party_invite" => (
            "M01",
            20,
            12,
            Some("npc_m01_taishang_elder"),
            "天京仙城 · 太上师尊（道友结交）",
        ),
        "ch7_00_daily_hub_and_auto_nav" | "ch7_01_nine_heavens_tower" => (
            "M01",
            16,
            19,
            Some("npc_m01_tower_swordsman"),
            "天京仙城 · 凌霄试塔客",
        ),
        "ch7_02_taixu_labyrinth" => (
            "M01",
            18,
            30,
            Some("npc_m01_taixu_explorer"),
            "天京仙城 · 太虚探秘术士",
        ),
        "ch8_01_guild_and_war_cycle" => (
            "G01",
            22,
            20,
            Some("npc_g01_guild_steward"),
            "仙盟聚义山庄 · 聚义使总管",
        ),
        _ => return None,
    };
    let resolved_npc = npc_id.filter(|id| data.npc(id).is_some()).map(str::to_string);
    let arrival = match &resolved_npc {
        Some(nid) => AutoNavArrivalKind::OpenNpcBondModal { npc_id: nid.clone() },
        None => AutoNavArrivalKind::OpenPanel("social:codex".into()),
    };
    Some(AutoNavigateTarget {
        map_id: map_id.to_string(),
        tile_x: tx,
        tile_y: ty,
        npc_id: resolved_npc,
        npc_label: label.to_string(),
        activity_id: None,
        arrival,
    })
}

/// Pick the daily activity currently focused in the right-side Character Guide.
pub fn pick_active_daily_row<'a>(
    rows: &'a [DailyChecklistRow],
    pinned_id: Option<&str>,
) -> Option<&'a DailyChecklistRow> {
    if let Some(pid) = pinned_id {
        if let Some(r) = rows.iter().find(|r| r.activity_id == pid) {
            return Some(r);
        }
    }
    rows.iter().find(|r| !r.is_done).or_else(|| rows.first())
}
