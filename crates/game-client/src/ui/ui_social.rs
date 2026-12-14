//! Cross-platform (Native + WASM `egui 0.36`) Declarative-Skinned Social / Guild / War / Codex & Market Window.
//!
//! Covers Guild Hall, Guild War Standings (M06~M10), 10-Map World Drop Codex & Quick Challenges,
//! delegating Bing+ Free Market (with Live 3D Try-On Turntable) & War Settlement Report Modal
//! to [`super::ui_social_market`]. Zero static PNGs, zero `?` tofu glyphs!

use game_data::DialogueChallengeKind;
use shared_proto::{ClientMsg, GuildRank};
use crate::ui::challenge_tier_state::build_open_dialogue_msg;

use crate::assets::catalog::AssetCatalog;
use crate::social_panel::{SocialPanelState, SocialTab};
use crate::ui::item_icon_cache::ItemIconCache;
use crate::ui::ui_skin::{
    paint_inline_emblem, paint_skinned_divider, show_skinned_panel, skinned_button, UiSkinCache,
};
use crate::ui::ui_social_market::{render_market_aplus_tab, render_war_settlement_modal};
use crate::ui_theme::{apply_guofeng_theme, GOLD_HI, JADE_HI, PVP_HI, SAFE_HI, TEXT_PRIMARY};

/// Backward-compatible entry point rendering the Social / Guild / War / Codex & Market window.
pub fn show_social_window(
    ctx: &egui::Context,
    open: &mut bool,
    state: &mut SocialPanelState,
    outbound: &mut Vec<ClientMsg>,
) {
    let mut local_skin = UiSkinCache::new();
    show_social_window_with_catalog(ctx, open, state, None, &mut local_skin, None, outbound);
}

/// Full-featured declarative-skinned Social / Guild / War / Codex & 3D Try-On Market window.
pub fn show_social_window_with_catalog(
    ctx: &egui::Context,
    open: &mut bool,
    state: &mut SocialPanelState,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    icon_cache: Option<&mut ItemIconCache>,
    outbound: &mut Vec<ClientMsg>,
) {
    if *open {
        let screen = ctx.content_rect();
        ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, egui::Id::new("xm_social_scrim")))
            .rect_filled(screen, 0.0, egui::Color32::from_rgba_unmultiplied(6, 10, 22, 105));

        let mut close_clicked = false;
        egui::Area::new(egui::Id::new("xm_rust_social_hall"))
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                show_skinned_panel(
                    ui, skin, catalog, "ui_login_card_frame", egui::Margin::symmetric(18, 14),
                    |ui, skin| {
                        ui.set_width(836.0);
                        ui.horizontal(|ui| {
                            paint_inline_emblem(ui, skin, catalog, "ui_emblem_lotus", 17.0);
                            ui.label(egui::RichText::new("仙盟大厅 · 帮派 / 帮战 / 玩法图鉴 / 丙+ 自由交易行").size(15.0).strong().color(GOLD_HI));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, None, "关闭", egui::vec2(64.0, 26.0), TEXT_PRIMARY, 11.5, true).clicked() {
                                    close_clicked = true;
                                }
                            });
                        });
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            for (tab, lbl, w) in [
                                (SocialTab::GuildHall, "帮派大厅", 96.0),
                                (SocialTab::GuildWar, "帮战战况", 96.0),
                                (SocialTab::WorldDropCodex, "挑战玩法与十图图鉴", 150.0),
                                (SocialTab::MarketAPlus, "丙+ 自由交易行(含3D试穿)", 186.0),
                            ] {
                                let sel = state.active_tab == tab;
                                let bg = if sel { "ui_btn_chip_active_9slice" } else { "ui_btn_jade_9slice" };
                                let resp = skinned_button(ui, skin, catalog, bg, None, None, lbl, egui::vec2(w, 28.0), if sel { GOLD_HI } else { TEXT_PRIMARY }, 11.5, true);
                                if tab == SocialTab::WorldDropCodex {
                                    crate::ui::guide::register_ui_anchor(ui.ctx(), "social.tab_codex", resp.rect);
                                    crate::ui::guide::register_ui_anchor(ui.ctx(), "social.activity_taixu", resp.rect);
                                }
                                if resp.clicked() {
                                    state.active_tab = tab;
                                }
                            }
                        });
                        if !state.feedback_banner.is_empty() {
                            ui.add_space(3.0);
                            ui.colored_label(GOLD_HI, &state.feedback_banner);
                        }
                        ui.add_space(3.0);
                        paint_skinned_divider(ui, skin, catalog, 836.0);
                        ui.add_space(4.0);

                        let scroll_h = (ctx.content_rect().height() - 210.0).clamp(320.0, 460.0);
                        egui::ScrollArea::vertical().max_height(scroll_h).min_scrolled_height(scroll_h.min(410.0)).show(ui, |ui| {
                            match state.active_tab {
                                SocialTab::GuildHall => render_guild_hall_tab(ui, state, catalog, skin, outbound),
                                SocialTab::GuildWar => render_guild_war_tab(ui, state, catalog, skin, outbound),
                                SocialTab::WorldDropCodex => render_codex_tab(ui, state, catalog, skin, outbound),
                                SocialTab::MarketAPlus => render_market_aplus_tab(ui, state, catalog, skin, icon_cache, outbound),
                            }
                        });
                    },
                );
            });
        if close_clicked {
            *open = false;
        }
    }

    render_war_settlement_modal(ctx, state, catalog, skin);
}

fn render_guild_hall_tab(
    ui: &mut egui::Ui,
    state: &mut SocialPanelState,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    outbound: &mut Vec<ClientMsg>,
) {
    if let Some(info) = state.guild_info.clone() {
        ui.strong(format!(
            "【{}】(#{}) | 成员 {} 人 | 占领领地：{}",
            info.name,
            info.guild_id,
            info.members.len(),
            if info.owned_maps.is_empty() { "暂无".to_string() } else { info.owned_maps.join(", ") }
        ));
        ui.label(format!("帮派公告：{}", info.notice));
        if state.can_manage_guild() {
            ui.horizontal(|ui| {
                ui.text_edit_singleline(&mut state.notice_draft);
                if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, None, "发布公告", egui::vec2(78.0, 24.0), GOLD_HI, 11.0, true).clicked() {
                    if let Ok(msg) = state.request_set_notice(&state.notice_draft) {
                        outbound.push(msg);
                    }
                }
            });
        }
        ui.separator();
        ui.label("帮派成员与战功：");
        for m in &info.members {
            ui.horizontal(|ui| {
                ui.label(format!(
                    "{} ({:?} | {:?}) · {} · 战功 {}",
                    m.name, m.class_id, m.rank, if m.online { "在线" } else { "离线" }, m.war_merit
                ));
                if state.self_guild_rank() == Some(GuildRank::Leader)
                    && Some(m.char_id) != state.self_char_id()
                    && ui.small_button("任帮战指挥").clicked()
                {
                    if let Ok(msg) = state.request_set_member_rank(m.char_id, GuildRank::WarCaptain) {
                        outbound.push(msg);
                    }
                }
            });
        }
        ui.separator();
        ui.strong("帮派实时频道：");
        for line in state.guild_chat_log.iter().rev().take(8).rev() {
            ui.label(format!("[{}] {}", line.sender_name, line.message));
        }
        ui.horizontal(|ui| {
            ui.text_edit_singleline(&mut state.chat_draft);
            if skinned_button(ui, skin, catalog, "ui_btn_cta_gold_9slice", None, None, "发送", egui::vec2(60.0, 24.0), GOLD_HI, 11.0, true).clicked() {
                let txt = state.chat_draft.clone();
                if let Ok(msg) = state.request_guild_chat(&txt) {
                    outbound.push(msg);
                    state.chat_draft.clear();
                }
            }
        });
    } else {
        ui.label("你尚未加入任何帮派，可立即创建或申请加入：");
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut state.create_guild_name_draft).desired_width(180.0).hint_text("输入帮派名号"));
            if skinned_button(ui, skin, catalog, "ui_btn_cta_gold_9slice", None, Some("ui_emblem_sword_crest"), "创建帮派", egui::vec2(104.0, 26.0), GOLD_HI, 11.5, true).clicked() {
                let n = state.create_guild_name_draft.clone();
                if let Ok(msg) = state.request_create_guild(&n) {
                    outbound.push(msg);
                }
            }
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut state.apply_guild_id_draft).desired_width(180.0).hint_text("输入帮派 ID"));
            if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, None, "按帮派ID申请入帮", egui::vec2(138.0, 26.0), TEXT_PRIMARY, 11.0, true).clicked() {
                if let Ok(gid) = state.apply_guild_id_draft.trim().parse::<u64>() {
                    outbound.push(state.request_apply_guild(gid));
                }
            }
        });
    }
}

fn render_guild_war_tab(
    ui: &mut egui::Ui,
    state: &mut SocialPanelState,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    outbound: &mut Vec<ClientMsg>,
) {
    ui.horizontal(|ui| {
        ui.strong(format!("第 {} 期帮派领地争夺战 | 当前阶段：{:?}", state.war_epoch, state.war_stage));
        if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, Some("ui_emblem_rotate"), "刷新战况", egui::vec2(92.0, 24.0), JADE_HI, 11.0, true).clicked() {
            outbound.push(state.request_query_guild_war());
        }
    });
    ui.separator();
    ui.label("5 张可争夺开放 PVP 领地（M06~M10）积分榜与宣战入口：");
    for map_id in ["M06", "M07", "M08", "M09", "M10"] {
        let map_name = state.data.map(map_id).map(|m| m.name.as_str()).unwrap_or(map_id);
        let standing = state.war_maps.iter().find(|s| s.map_id == map_id);
        let owner_label = state.map_owners.get(map_id).map(|(_, n)| format!("当前领主：【{n}】")).unwrap_or_else(|| "当前领主：无主".into());
        ui.horizontal(|ui| {
            ui.strong(format!("[{map_id}] {map_name} — {owner_label}"));
            if state.can_signup_war()
                && skinned_button(ui, skin, catalog, "ui_btn_cta_gold_9slice", None, None, "报名争夺", egui::vec2(82.0, 24.0), GOLD_HI, 11.0, true).clicked()
            {
                if let Ok(msg) = state.request_signup_war(map_id) {
                    outbound.push(msg);
                }
            }
        });
        if let Some(st) = standing {
            for (idx, (_, gname, pts)) in st.standings.iter().enumerate() {
                ui.label(format!("    #{}: {} — {} 分", idx + 1, gname, pts));
            }
        }
    }
}

fn render_codex_tab(
    ui: &mut egui::Ui,
    state: &mut SocialPanelState,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    outbound: &mut Vec<ClientMsg>,
) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(5.0, 4.0);
        ui.strong("[快捷挑战]");
        for (lbl, kind, color, width, floor) in [
            ("道法切磋", DialogueChallengeKind::DaoSparring, GOLD_HI, 80.0, None),
            ("二十八宿", DialogueChallengeKind::StarMansion, GOLD_HI, 80.0, None),
            ("六十四卦", DialogueChallengeKind::HexagramTrial, GOLD_HI, 80.0, None),
            ("五岳诛邪", DialogueChallengeKind::FivePeaksPurge, JADE_HI, 76.0, None),
            ("太虚秘境", DialogueChallengeKind::TaixuLabyrinth, JADE_HI, 76.0, None),
            ("九重问道塔", DialogueChallengeKind::NineHeavensTower, JADE_HI, 88.0, Some(1)),
            ("万灵明雷", DialogueChallengeKind::PetRealmHourlyBoss, JADE_HI, 76.0, None),
        ] {
            if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, None, lbl, egui::vec2(width, 24.0), color, 11.0, true).clicked() {
                outbound.push(build_open_dialogue_msg(kind, "M01", None, floor));
            }
        }
    });
    ui.separator();
    ui.horizontal(|ui| {
        ui.label("按物品/宝石/法器/活动反查产地：");
        ui.text_edit_singleline(&mut state.codex_drop_search);
    });
    ui.separator();
    for card in state.search_drop_sources(&state.codex_drop_search) {
        ui.horizontal(|ui| {
            let (zone, zcol) = if card.is_pvp { ("[开放PVP领地]", PVP_HI) } else { ("[安全区]", SAFE_HI) };
            ui.colored_label(zcol, format!("[{}] {} {zone}", card.map_id, card.name));
            if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, None, "前往该图", egui::vec2(74.0, 24.0), TEXT_PRIMARY, 11.0, true).clicked() {
                if let Ok(msg) = state.request_travel_to_map(&card.map_id) {
                    outbound.push(msg);
                }
            }
        });
        ui.label(&card.territory_rule_summary);
        if !card.featured_drops.is_empty() {
            let drops: Vec<String> = card.featured_drops.iter().map(|d| format!("[{}] {}", d.category_label, d.display_name)).collect();
            ui.label(format!("  特产产出：{}", drops.join(" · ")));
        }
        if !card.activities.is_empty() {
            let acts: Vec<String> = card.activities.iter().map(|a| format!("{} ({}/{})", a.name, a.used_today, a.daily_limit)).collect();
            ui.label(format!("  日常活动配额：{}", acts.join(" | ")));
        }
        ui.separator();
    }
}

pub fn render_social_egui_frame(
    ctx: &egui::Context,
    state: &mut SocialPanelState,
    outbound: &mut Vec<ClientMsg>,
) -> usize {
    apply_guofeng_theme(ctx);
    let raw_input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0))),
        ..Default::default()
    };
    let mut open = true;
    let mut output = ctx.run_ui(raw_input, |ui| {
        show_social_window(ui.ctx(), &mut open, state, outbound);
    });
    let shapes = output.shapes.len();
    output.textures_delta.clear();
    shapes
}
