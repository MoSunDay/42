//! Per-frame declarative UI anchor registry (`ui_anchor_id -> egui::Rect`) and cascading
//! parent-entry resolution for XianGuide's non-blocking spotlight overlay.

use std::collections::BTreeMap;

const ANCHOR_STORE_ID: &str = "xm_xianguide_anchor_registry_v1";

/// Double-buffered per-frame anchor store held inside `egui::Context` temporary memory.
#[derive(Debug, Clone, Default)]
pub struct UiAnchorRegistry {
    pub current: BTreeMap<String, egui::Rect>,
    pub previous: BTreeMap<String, egui::Rect>,
}

impl UiAnchorRegistry {
    /// Lookup an anchor rect from the current frame, falling back to the previous frame so
    /// overlays painted in any order never suffer a 1-frame flicker.
    pub fn get(&self, anchor_id: &str) -> Option<egui::Rect> {
        self.current
            .get(anchor_id)
            .or_else(|| self.previous.get(anchor_id))
            .copied()
    }

    /// Number of unique anchors visible across the active frame pair.
    pub fn len(&self) -> usize {
        self.current.len().max(self.previous.len())
    }

    pub fn is_empty(&self) -> bool {
        self.current.is_empty() && self.previous.is_empty()
    }
}

/// Concrete resolved spotlight target after applying parent-entry cascade rules.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedSpotlightTarget {
    pub requested_anchor_id: String,
    pub resolved_anchor_id: String,
    pub rect: egui::Rect,
    pub cascaded_via_parent: bool,
    pub hint_zh: String,
}

/// Rotate the frame buffer at the end of a UI pass (`previous = current; current.clear()`).
pub fn rotate_guide_anchor_frame(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        let reg = d.get_temp_mut_or_default::<UiAnchorRegistry>(egui::Id::new(ANCHOR_STORE_ID));
        reg.previous = std::mem::take(&mut reg.current);
    });
}

/// Register a rendered widget's exact screen-space `egui::Rect` under a stable `ui_anchor_id`.
pub fn register_ui_anchor(ctx: &egui::Context, anchor_id: &str, rect: egui::Rect) {
    if !rect.is_finite() || rect.width() <= 0.5 || rect.height() <= 0.5 {
        return;
    }
    ctx.data_mut(|d| {
        let reg = d.get_temp_mut_or_default::<UiAnchorRegistry>(egui::Id::new(ANCHOR_STORE_ID));
        reg.current.insert(anchor_id.to_string(), rect);
    });
}

/// Snapshot the current double-buffered `UiAnchorRegistry` for pure inspection or rendering.
pub fn snapshot_ui_anchors(ctx: &egui::Context) -> UiAnchorRegistry {
    ctx.data(|d| {
        d.get_temp::<UiAnchorRegistry>(egui::Id::new(ANCHOR_STORE_ID))
            .unwrap_or_default()
    })
}

/// Pure declarative cascade chain mapping every `newbie_guide` `ui_anchor_id` to its
/// outer HUD entry fallback when the inner sub-panel is currently closed.
pub fn anchor_cascade_chain(anchor_id: &str) -> &'static [&'static str] {
    match anchor_id {
        "hud.btn_stats" => &["hud.btn_stats", "guide.tracker_cta"],
        "hud.sect_hall" => &["hud.sect_hall", "guide.tracker_cta"],
        "hud.btn_spar" => &["hud.btn_spar", "guide.tracker_cta"],
        "hud.vigor_bar" => &["hud.vigor_bar", "hud.btn_life", "guide.tracker_cta"],
        "hud.btn_bag" => &["hud.btn_bag", "guide.tracker_cta"],
        "hud.btn_map" => &["hud.btn_map", "guide.tracker_cta"],
        "hud.btn_pets" => &["hud.btn_pets", "guide.tracker_cta"],
        "hud.btn_party" => &["hud.btn_party", "guide.tracker_cta"],
        "hud.btn_social" => &["hud.btn_social", "guide.tracker_cta"],
        "growth.tab_talents" => &["growth.tab_talents", "hud.btn_growth", "guide.tracker_cta"],
        "growth.tab_forge" => &["growth.tab_forge", "hud.btn_growth", "guide.tracker_cta"],
        "growth.tab_gems" => &["growth.tab_gems", "hud.btn_growth", "guide.tracker_cta"],
        "growth.btn_potential_info" => &[
            "growth.btn_potential_info",
            "growth.tab_gems",
            "hud.btn_growth",
            "guide.tracker_cta",
        ],
        "growth.tab_enlightenment" => &[
            "growth.tab_enlightenment",
            "hud.btn_growth",
            "guide.tracker_cta",
        ],
        "growth.tab_artifacts" => &["growth.tab_artifacts", "hud.btn_growth", "guide.tracker_cta"],
        "growth.btn_artifact_recharge" => &[
            "growth.btn_artifact_recharge",
            "growth.tab_artifacts",
            "hud.btn_growth",
            "guide.tracker_cta",
        ],
        "life.btn_learn" => &["life.btn_learn", "hud.btn_life", "hud.vigor_bar", "guide.tracker_cta"],
        "life.btn_craft" => &["life.btn_craft", "hud.btn_life", "hud.vigor_bar", "guide.tracker_cta"],
        "life.tab_commission" => &[
            "life.tab_commission",
            "life.btn_craft",
            "hud.btn_life",
            "hud.vigor_bar",
            "guide.tracker_cta",
        ],
        "pets.tab_fusion" => &["pets.tab_fusion", "hud.btn_pets", "guide.tracker_cta"],
        "social.activity_taixu" => &[
            "social.activity_taixu",
            "social.tab_codex",
            "hud.btn_social",
            "guide.tracker_cta",
        ],
        "social.tab_codex" => &["social.tab_codex", "hud.btn_social", "guide.tracker_cta"],
        "battle.btn_capture" => &["battle.btn_capture", "hud.btn_map", "guide.tracker_cta"],
        "battle.artifact_dock" => &["battle.artifact_dock", "guide.tracker_cta"],
        "battle.btn_marks" => &["battle.btn_marks", "guide.tracker_cta"],
        "npc_bond.btn_talk" => &["npc_bond.btn_talk", "hud.btn_npc_roster", "guide.tracker_cta"],
        "npc_bond.btn_gift" => &[
            "npc_bond.btn_gift",
            "npc_bond.btn_talk",
            "hud.btn_npc_roster",
            "guide.tracker_cta",
        ],
        "npc_bond.btn_invite" => &[
            "npc_bond.btn_invite",
            "npc_bond.btn_gift",
            "hud.btn_npc_roster",
            "guide.tracker_cta",
        ],
        "hud.btn_npc_roster" => &["hud.btn_npc_roster", "guide.tracker_cta"],
        "daily.btn_auto_nav" => &[
            "daily.btn_auto_nav",
            "guide.daily_nav_card",
            "hud.btn_daily",
            "guide.tracker_cta",
        ],
        "guide.daily_nav_card" => &["guide.daily_nav_card", "hud.btn_daily", "guide.tracker_cta"],
        "hud.btn_daily" => &["hud.btn_daily", "guide.tracker_cta"],
        "guide.btn_graduation" => &["guide.btn_graduation", "guide.tracker_cta"],
        _ => &["guide.tracker_cta"],
    }
}

/// Pure resolver returning the highest-priority visible anchor along `anchor_cascade_chain`.
pub fn resolve_spotlight_target(
    registry: &UiAnchorRegistry,
    requested_anchor_id: &str,
) -> Option<ResolvedSpotlightTarget> {
    if let Some(exact) = registry.get(requested_anchor_id) {
        return Some(ResolvedSpotlightTarget {
            requested_anchor_id: requested_anchor_id.to_string(),
            resolved_anchor_id: requested_anchor_id.to_string(),
            rect: exact,
            cascaded_via_parent: false,
            hint_zh: direct_hint_zh(requested_anchor_id).to_string(),
        });
    }
    for &candidate in anchor_cascade_chain(requested_anchor_id) {
        if let Some(rect) = registry.get(candidate) {
            let cascaded = candidate != requested_anchor_id;
            let hint_zh = if cascaded {
                cascaded_entry_hint_zh(candidate)
            } else {
                direct_hint_zh(candidate)
            };
            return Some(ResolvedSpotlightTarget {
                requested_anchor_id: requested_anchor_id.to_string(),
                resolved_anchor_id: candidate.to_string(),
                rect,
                cascaded_via_parent: cascaded,
                hint_zh: hint_zh.to_string(),
            });
        }
    }
    None
}

fn direct_hint_zh(anchor_id: &str) -> &'static str {
    match anchor_id {
        "hud.btn_stats" => "点击查看人物属性面板",
        "hud.sect_hall" => "点击进入四大仙门拜师",
        "hud.btn_spar" => "点击开启道法切磋演武",
        "hud.vigor_bar" => "查看精力条与仙工百艺入口",
        "hud.btn_bag" => "点击打开行囊穿戴或分解",
        "hud.btn_map" => "点击打开世界地图传送",
        "hud.btn_pets" => "点击打开灵兽工作台",
        "hud.btn_party" => "点击打开五人组队与自由阵法",
        "hud.btn_social" => "点击打开仙盟帮派与日常活动",
        "growth.tab_talents" => "切换至此分配 6 点道途专精",
        "growth.tab_forge" => "切换至打造鉴定工坊",
        "growth.tab_gems" => "切换至宝石合成与镶嵌",
        "growth.btn_potential_info" => "查看 1~6 安全线与 7~10 潜能规则",
        "growth.tab_enlightenment" => "切换至四大流派装备点化",
        "growth.tab_artifacts" => "切换至十槽战术法器台",
        "growth.btn_artifact_recharge" => "在此执行同名法器充能",
        "life.btn_learn" => "点击择定一门专属生活技艺",
        "life.btn_craft" => "点击打开仙工工坊开始制作",
        "life.tab_commission" => "体验仙坊代工托管",
        "pets.tab_fusion" => "切换至炼妖合宠炉",
        "social.activity_taixu" => "在此进入太虚秘境探索",
        "social.tab_codex" => "查阅十图掉落图鉴与挑战",
        "battle.btn_capture" => "压低气血后点击此处捕捉灵兽",
        "battle.artifact_dock" => "战意足够时点击施放法器",
        "battle.btn_marks" => "点击设置集火/封印战术标记",
        "npc_bond.btn_talk" => "点击「闲谈结交」触发随机奇遇或切磋 PK",
        "npc_bond.btn_gift" => "点击「奉茶赠礼」提升友好度 (+24)",
        "npc_bond.btn_invite" => "点击「邀请入队」邀拟人道友携灵兽共战",
        "hud.btn_npc_roster" => "点击打开 63 位拟人道友名录与自动导航",
        "daily.btn_auto_nav" => "点击「自动导航前往」跨图寻路至日常指引 NPC",
        "guide.daily_nav_card" => "点击右侧日常指引信息即刻自动导航",
        "hud.btn_daily" => "点击展开重塑版每日日常指引总览",
        "guide.btn_graduation" => "点击开启 5v5 毕业演武试炼",
        _ => "点击此处继续当前指引",
    }
}

fn cascaded_entry_hint_zh(parent_anchor_id: &str) -> &'static str {
    match parent_anchor_id {
        "hud.btn_growth" => "先点击打开【养成】面板",
        "hud.btn_pets" => "先点击打开【灵兽】面板",
        "hud.btn_social" => "先点击打开【仙盟】面板",
        "hud.btn_life" | "hud.vigor_bar" => "先点击打开【百艺】生活面板",
        "hud.btn_map" => "先点击【传送】前往目标地图",
        "growth.tab_gems" => "先切换至【装备宝石】页签",
        "growth.tab_artifacts" => "先切换至【法器充能】页签",
        "social.tab_codex" => "先切换至【挑战与图鉴】页签",
        "hud.btn_npc_roster" => "先打开【道友名录】寻访拟人道友",
        "hud.btn_daily" => "先展开【每日日常】查看指引与自动导航",
        "guide.daily_nav_card" => "点击右侧【日常指引】卡片自动导航",
        "npc_bond.btn_gift" => "先【奉茶赠礼】提升道友友好度",
        "npc_bond.btn_talk" => "先【闲谈结交】开启道友奇遇",
        _ => "点击「青莲引路」一键直达",
    }
}
