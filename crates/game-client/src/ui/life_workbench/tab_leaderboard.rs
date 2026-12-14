//! Four-track Life-Skill Leaderboard tab (`神匠榜 / 丹圣榜 / 天工榜 / 御灵榜`):
//! Displays BOTH the **Published Active Board** (previous 7-day cycle results taking effect
//! throughout the entire new 7-day cycle) AND the **Live 7-Day Cycle Race** (ranking score
//! accumulating toward the next 7-day zero-reset & publication), plus permanent Total Score.

use shared_proto::{
    CharSnapshot, ClientMsg, LifeCommand, LifeRankEntryView, WireLifeRankBadge, WireLifeSkillKind,
};
use xianlife::spec::LifeSkillSpec;

use crate::ui::life_state::{
    wire_badge_label, wire_board_title, LifeClientState, LifeUiTab,
};
use crate::ui::life_workbench::LifeWorkbenchSelection;
use crate::ui::ui_theme::{
    guofeng_card_frame, BORDER_GOLD, EMBER_HI, GOLD_HI, JADE_HI, SAFE_HI, TEXT_PRIMARY,
    TEXT_SECONDARY,
};

const ALL_TRACKS: [WireLifeSkillKind; 4] = [
    WireLifeSkillKind::EquipForge,
    WireLifeSkillKind::Alchemy,
    WireLifeSkillKind::ArtifactCraft,
    WireLifeSkillKind::BeastTaming,
];

fn badge_color(badge: WireLifeRankBadge) -> egui::Color32 {
    match badge {
        WireLifeRankBadge::GoldSovereign => GOLD_HI,
        WireLifeRankBadge::PurpleGoldSage => egui::Color32::from_rgb(206, 152, 255),
        WireLifeRankBadge::CinnabarVirtuoso => EMBER_HI,
        WireLifeRankBadge::CyanJadeGrandmaster => JADE_HI,
        WireLifeRankBadge::InkJadeMaster => SAFE_HI,
        WireLifeRankBadge::SilverCraftsman => TEXT_PRIMARY,
        WireLifeRankBadge::BronzeArtisan | WireLifeRankBadge::Apprentice => TEXT_SECONDARY,
    }
}

/// Pure helper computing human-readable next-tier chasing progress text for the 7-day ranking race.
pub fn compute_next_tier_hint(
    spec: &LifeSkillSpec,
    rank: Option<u32>,
    season_score: u64,
    bonus_bps: u32,
) -> String {
    if season_score < spec.ranking.unranked_score_threshold {
        let need = spec.ranking.unranked_score_threshold - season_score;
        return format!(
            "新锐冲刺中（当前 +{:.2}%）：距铜印保底 +4.0% 还差 {need} 排行积分",
            bonus_bps as f32 / 100.0
        );
    }
    match rank {
        Some(1) => "已登临本赛道魁首（金印 +15.0% 封顶），保持活跃蝉联下期公示榜首！".to_string(),
        Some(r) => {
            let next_target = spec
                .ranking
                .tiers
                .iter()
                .rev()
                .find(|t| t.max_rank < r && t.bonus_bps > bonus_bps);
            if let Some(t) = next_target {
                let rank_gap = r - t.max_rank;
                format!(
                    "当前第 {r} 名（+{:.1}%）：前进 {rank_gap} 名进入前 {} 名可晋升至 +{:.1}%",
                    bonus_bps as f32 / 100.0,
                    t.max_rank,
                    t.bonus_bps as f32 / 100.0
                )
            } else {
                format!("当前第 {r} 名（+{:.1}%）", bonus_bps as f32 / 100.0)
            }
        }
        None => "当前未上榜：本 7 天周期累计排行积分，周期末清零并于下期公示生效（+4.0%~+15.0%）".to_string(),
    }
}

fn render_entries_list(
    ui: &mut egui::Ui,
    kind: WireLifeSkillKind,
    entries: &[LifeRankEntryView],
    self_char_id: u64,
    score_col_label: &str,
    bonus_prefix: &str,
    empty_hint: &str,
    invite_target: &mut Option<(u64, String, WireLifeSkillKind)>,
) {
    if entries.is_empty() {
        ui.colored_label(TEXT_SECONDARY, empty_hint);
        return;
    }
    egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
        for entry in entries {
            ui.horizontal(|ui| {
                ui.colored_label(GOLD_HI, format!("#{:>3}", entry.rank));
                let b_lbl = wire_badge_label(Some(kind), entry.badge);
                ui.colored_label(badge_color(entry.badge), format!("[{b_lbl}]"));
                ui.colored_label(TEXT_PRIMARY, &entry.char_name);
                ui.separator();
                ui.colored_label(
                    JADE_HI,
                    format!("{score_col_label} {} | 总积分 {}", entry.season_score, entry.lifetime_score),
                );
                ui.separator();
                ui.colored_label(
                    SAFE_HI,
                    format!("{bonus_prefix}+{:.1}%", entry.bonus_bps as f32 / 100.0),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if entry.char_id != self_char_id {
                        if ui.small_button("向TA邀约代工").clicked() {
                            *invite_target = Some((entry.char_id, entry.char_name.clone(), kind));
                        }
                    } else {
                        ui.colored_label(GOLD_HI, "（我）");
                    }
                });
            });
        }
    });
}

pub fn render_leaderboard_tab(
    ui: &mut egui::Ui,
    state: &mut LifeClientState,
    sel: &mut LifeWorkbenchSelection,
    snap: &CharSnapshot,
    spec: &LifeSkillSpec,
    outbound: &mut Vec<ClientMsg>,
) {
    ui.horizontal(|ui| {
        for kind in ALL_TRACKS {
            let selected = state.selected_leaderboard_kind == kind;
            if ui.selectable_label(selected, wire_board_title(kind)).clicked() {
                state.selected_leaderboard_kind = kind;
                outbound.push(ClientMsg::Life(LifeCommand::QueryLeaderboard {
                    kind,
                    page: 1,
                    page_size: 20,
                }));
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("刷新榜单").clicked() {
                let page = state.leaderboard.as_ref().map_or(1, |b| b.page);
                outbound.push(ClientMsg::Life(LifeCommand::QueryLeaderboard {
                    kind: state.selected_leaderboard_kind,
                    page,
                    page_size: 20,
                }));
            }
        });
    });

    ui.horizontal(|ui| {
        if ui
            .selectable_label(sel.show_published_board, "本期公示生效榜（上期7天结算·全程生效）")
            .clicked()
        {
            sel.show_published_board = true;
        }
        if ui
            .selectable_label(!sel.show_published_board, "当前周期实时冲榜（7天清零·下期生效）")
            .clicked()
        {
            sel.show_published_board = false;
        }
    });

    let next_epoch = state.leaderboard.as_ref().map_or(1, |b| b.next_rollover_epoch);
    ui.colored_label(
        TEXT_SECONDARY,
        format!(
            "双积分周期规则：总积分永久累计，排行积分每 7 天清零一次；第 {next_epoch} 期结算后公布新榜并在下一 7 天周期全程生效（+4.0%~+15.0%），周而复始。"
        ),
    );
    ui.add_space(4.0);

    let mut invite_target: Option<(u64, String, WireLifeSkillKind)> = None;
    let mut request_page: Option<(WireLifeSkillKind, u16)> = None;

    guofeng_card_frame(BORDER_GOLD).show(ui, |ui| {
        let Some(board) = &state.leaderboard else {
            ui.colored_label(TEXT_SECONDARY, "正在拉取全服榜单数据…可点击右上「刷新榜单」。");
            return;
        };

        if sel.show_published_board {
            let pub_title = match board.published_epoch {
                Some(ep) => format!(
                    "{} · 第 {ep} 期公示生效榜（本 7 天周期全程生效）",
                    wire_board_title(board.kind)
                ),
                None => format!(
                    "{} · 首期结算尚未公示（可切换「当前周期实时冲榜」查看本期竞争）",
                    wire_board_title(board.kind)
                ),
            };
            ui.colored_label(GOLD_HI, pub_title);
            ui.separator();
            render_entries_list(
                ui,
                board.kind,
                &board.published_entries,
                snap.char_id,
                "上期结算分",
                "生效 ",
                "暂未产生公示榜单，首个 7 天周期结算后将在此公布并生效。",
                &mut invite_target,
            );
        } else {
            ui.colored_label(
                GOLD_HI,
                format!(
                    "{} · 当前周期实时冲榜 第 {} 页（共 {} 位在榜仙友，7 天清零）",
                    wire_board_title(board.kind),
                    board.page,
                    board.total_ranked
                ),
            );
            ui.separator();
            render_entries_list(
                ui,
                board.kind,
                &board.entries,
                snap.char_id,
                "本期排行分",
                "下期预计 ",
                "本 7 天周期暂未有仙友获得排行积分，率先完成作业即可领跑下期榜单！",
                &mut invite_target,
            );
        }

        ui.separator();
        ui.horizontal(|ui| {
            let has_prev = board.page > 1;
            let max_page = ((board.total_ranked as usize)
                .div_ceil(board.page_size.max(1) as usize) as u16)
                .max(1);
            let has_next = board.page < max_page;
            if ui.add_enabled(has_prev, egui::Button::new("上一页").small()).clicked() {
                request_page = Some((board.kind, board.page - 1));
            }
            ui.label(format!("{} / {}", board.page, max_page));
            if ui.add_enabled(has_next, egui::Button::new("下一页").small()).clicked() {
                request_page = Some((board.kind, board.page + 1));
            }
        });
    });

    if let Some((cid, name, kind)) = invite_target {
        state.commission_target_crafter = Some((cid, name));
        sel.track_tab = kind;
        sel.commission_crafter_mode = false;
        state.active_tab = LifeUiTab::Commissions;
        outbound.push(ClientMsg::Life(LifeCommand::QueryCommissions {
            profession: Some(kind),
            mine_only: false,
        }));
    }
    if let Some((kind, next_page)) = request_page {
        outbound.push(ClientMsg::Life(LifeCommand::QueryLeaderboard {
            kind,
            page: next_page,
            page_size: 20,
        }));
    }

    ui.add_space(6.0);
    guofeng_card_frame(JADE_HI.linear_multiply(0.7)).show(ui, |ui| {
        let p = &state.profile;
        let active_summary = match (p.active_rank_epoch, p.current_rank) {
            (Some(ep), Some(r)) => format!("第{ep}期公示生效：第 {r} 名 (+{:.1}%)", p.bonus_bps as f32 / 100.0),
            _ => "本周期生效加成：+0.0%（待下个 7 天周期公示生效）".to_string(),
        };
        let live_hint = compute_next_tier_hint(spec, p.live_cycle_rank, p.season_score, p.bonus_bps);
        ui.colored_label(
            GOLD_HI,
            format!("总积分 {} | 本期排行积分 {} | {active_summary}", p.lifetime_score, p.season_score),
        );
        ui.colored_label(SAFE_HI, format!("本期冲榜进度：{live_hint}"));
    });
}
