//! Pure-functional client state & event reducers for XianLife HUD, profession modal,
//! four-track workbench, leaderboards, and 仙坊代工委造 commissions (Native + WASM).

use shared_proto::{
    LifeCommissionView, LifeLeaderboardView, LifeProfileView, LifeServerEvent, ServerMsg,
    WireLifeRankBadge, WireLifeSkillKind,
};

/// Floating `+/-` vigor popup spawned on every battle settlement (`VigorChanged`).
#[derive(Debug, Clone, PartialEq)]
pub struct VigorFloatingToast {
    pub delta: i32,
    pub reason: String,
    pub capped_at_max: bool,
    pub age_secs: f32,
    pub duration_secs: f32,
}

/// Active tab inside the unified 「仙工百艺」 window (used by Todo 5.1–5.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LifeUiTab {
    #[default]
    Workbench,
    Leaderboard,
    Commissions,
}

/// Pure data state container for all XianLife pure-Rust `egui` views.
#[derive(Debug, Clone)]
pub struct LifeClientState {
    pub profile: LifeProfileView,
    pub profile_loaded: bool,
    pub toasts: Vec<VigorFloatingToast>,
    pub profession_modal_open: bool,
    pub workbench_open: bool,
    pub active_tab: LifeUiTab,
    pub respec_target: Option<WireLifeSkillKind>,
    pub respec_confirmed: bool,
    pub last_banner: Option<String>,
    pub selected_leaderboard_kind: WireLifeSkillKind,
    pub leaderboard: Option<LifeLeaderboardView>,
    pub commissions: Vec<LifeCommissionView>,
    pub commission_target_crafter: Option<(u64, String)>,
}

impl Default for LifeClientState {
    fn default() -> Self {
        Self {
            profile: LifeProfileView::default(),
            profile_loaded: false,
            toasts: Vec::new(),
            profession_modal_open: false,
            workbench_open: false,
            active_tab: LifeUiTab::Workbench,
            respec_target: None,
            respec_confirmed: false,
            last_banner: None,
            selected_leaderboard_kind: WireLifeSkillKind::EquipForge,
            leaderboard: None,
            commissions: Vec::new(),
            commission_target_crafter: None,
        }
    }
}

/// All 4 single-choice professions with their Guofeng title, craft focus, and role tagline.
pub const PROFESSION_CARDS: [(WireLifeSkillKind, &str, &str, &str); 4] = [
    (
        WireLifeSkillKind::EquipForge,
        "神匠 · 打造装备",
        "天干五品无等级装备精铸、乙/甲大师落款铭文",
        "榜首甲品 2.00%->2.45%、丙+率 45%->50.5%，代打满溢口碑",
    ),
    (
        WireLifeSkillKind::Alchemy,
        "丹师 · 炼丹",
        "四大战斗精丹（回血/回蓝/解封/去异常）与洗髓/化灵/续燃灵药",
        "战斗丹「丹成双珠」最高 17%，养成灵药返材保底不通胀",
    ),
    (
        WireLifeSkillKind::ArtifactCraft,
        "天工 · 炼器(法器)",
        "24 件战术法器铸炼与可交易灵韵凝晶凝炼",
        "新铸法器初始灵韵 6->9 点，灵韵凝炼最高 15% 额外双晶",
    ),
    (
        WireLifeSkillKind::BeastTaming,
        "御灵 · 训兽(打书/炼妖)",
        "御灵铭书宠物打书（护心技温和减权）与百兽炼妖合宠",
        "4 技打书护心误顶 25%->18.9%，炼妖天资与多技温和上浮",
    ),
];

/// Guofeng display name for `WireLifeSkillKind`.
pub const fn wire_profession_title(kind: WireLifeSkillKind) -> &'static str {
    match kind {
        WireLifeSkillKind::EquipForge => "神匠·打造装备",
        WireLifeSkillKind::Alchemy => "丹师·炼丹",
        WireLifeSkillKind::ArtifactCraft => "天工·炼器",
        WireLifeSkillKind::BeastTaming => "御灵·训兽",
    }
}

/// Guofeng leaderboard title for `WireLifeSkillKind`.
pub const fn wire_board_title(kind: WireLifeSkillKind) -> &'static str {
    match kind {
        WireLifeSkillKind::EquipForge => "神匠榜",
        WireLifeSkillKind::Alchemy => "丹圣榜",
        WireLifeSkillKind::ArtifactCraft => "天工榜",
        WireLifeSkillKind::BeastTaming => "御灵榜",
    }
}

/// Guofeng seal title for `WireLifeRankBadge`.
pub const fn wire_badge_label(
    kind: Option<WireLifeSkillKind>,
    badge: WireLifeRankBadge,
) -> &'static str {
    match badge {
        WireLifeRankBadge::GoldSovereign => "金印·魁首",
        WireLifeRankBadge::PurpleGoldSage => "紫金印·大宗师",
        WireLifeRankBadge::CinnabarVirtuoso => match kind {
            Some(WireLifeSkillKind::EquipForge) => "朱砂印·名匠",
            Some(WireLifeSkillKind::Alchemy) => "朱砂印·丹尊",
            Some(WireLifeSkillKind::ArtifactCraft) => "朱砂印·器宗",
            Some(WireLifeSkillKind::BeastTaming) => "朱砂印·灵圣",
            None => "朱砂印·名家",
        },
        WireLifeRankBadge::CyanJadeGrandmaster => "青玉印·大师",
        WireLifeRankBadge::InkJadeMaster => "墨玉印·巧匠",
        WireLifeRankBadge::SilverCraftsman => "素银印·良工",
        WireLifeRankBadge::BronzeArtisan => "铜印·匠徒",
        WireLifeRankBadge::Apprentice => "初学匠徒",
    }
}

/// Format remaining respec cooldown nicely in Chinese (`已就绪` or `X 天 Y 小时 Z 分`).
pub fn format_respec_cooldown(ready_at_ms: Option<i64>, now_ms: i64) -> (bool, String) {
    let Some(ready_ms) = ready_at_ms else {
        return (true, "随时可转修".to_string());
    };
    if now_ms >= ready_ms {
        return (true, "冷静期已满，可转修".to_string());
    }
    let rem_secs = ((ready_ms - now_ms) / 1_000).max(1);
    let days = rem_secs / 86_400;
    let hours = (rem_secs % 86_400) / 3_600;
    let mins = (rem_secs % 3_600) / 60;
    (false, format!("冷静期剩余 {days} 天 {hours} 小时 {mins} 分"))
}

/// Pure reducer applying an inbound `ServerMsg` onto `LifeClientState`.
pub fn apply_life_server_msg(state: &mut LifeClientState, msg: &ServerMsg) {
    let ServerMsg::Life(evt) = msg else {
        return;
    };
    match evt {
        LifeServerEvent::ProfileSnapshot(view) => {
            state.profile = view.clone();
            state.profile_loaded = true;
            if let Some(p) = view.profession {
                state.selected_leaderboard_kind = p;
                if state.respec_target == Some(p) {
                    state.respec_target = None;
                }
            }
            state.respec_confirmed = false;
        }
        LifeServerEvent::VigorChanged {
            delta,
            current_vigor,
            max_vigor,
            reason,
            capped_at_max,
        } => {
            state.profile.current_vigor = *current_vigor;
            state.profile.max_vigor = *max_vigor;
            state.profile_loaded = true;
            state.toasts.push(VigorFloatingToast {
                delta: *delta,
                reason: reason.clone(),
                capped_at_max: *capped_at_max,
                age_secs: 0.0,
                duration_secs: 2.6,
            });
            if state.toasts.len() > 6 {
                let drop_n = state.toasts.len() - 6;
                state.toasts.drain(0..drop_n);
            }
        }
        LifeServerEvent::TalismanCrafted {
            talismans_crafted,
            vigor_spent,
            silver_spent,
            current_vigor,
        } => {
            state.profile.current_vigor = *current_vigor;
            state.last_banner = Some(format!(
                "成功凝炼 {talismans_crafted} 张「凝精灵符」（耗精力 {vigor_spent}、银两 {silver_spent}），可丢商会交易"
            ));
        }
        LifeServerEvent::TalismanUsed {
            talismans_consumed,
            vigor_restored,
            current_vigor,
            daily_remaining_uses,
        } => {
            state.profile.current_vigor = *current_vigor;
            state.profile.daily_talisman_used = state
                .profile
                .daily_talisman_limit
                .saturating_sub(*daily_remaining_uses);
            state.last_banner = Some(format!(
                "服符成功：消耗 {talismans_consumed} 张凝精灵符，恢复精力 +{vigor_restored}（今日剩余可用 {daily_remaining_uses} 张）"
            ));
            state.toasts.push(VigorFloatingToast {
                delta: *vigor_restored as i32,
                reason: "凝精灵符".to_string(),
                capped_at_max: *current_vigor >= state.profile.max_vigor,
                age_secs: 0.0,
                duration_secs: 2.4,
            });
        }
        LifeServerEvent::ActionResult {
            summary, profile, ..
        } => {
            state.profile = profile.clone();
            state.profile_loaded = true;
            state.last_banner = Some(summary.clone());
        }
        LifeServerEvent::LeaderboardPage(board) => {
            state.leaderboard = Some(board.clone());
        }
        LifeServerEvent::CommissionList { orders } => {
            state.commissions = orders.clone();
        }
        LifeServerEvent::CommissionUpdated { order, summary } => {
            state.last_banner = Some(summary.clone());
            if let Some(slot) = state
                .commissions
                .iter_mut()
                .find(|c| c.commission_id == order.commission_id)
            {
                *slot = order.clone();
            } else {
                state.commissions.insert(0, order.clone());
            }
        }
    }
}

/// Pure frame ticker advancing and pruning floating vigor toasts.
pub fn tick_life_toasts(state: &mut LifeClientState, dt_secs: f32) {
    let dt = dt_secs.clamp(0.0, 0.25);
    for toast in &mut state.toasts {
        toast.age_secs += dt;
    }
    state.toasts.retain(|t| t.age_secs < t.duration_secs);
}
