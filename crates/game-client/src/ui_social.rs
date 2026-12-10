//! Native `egui 0.36` UI for Guild Hall, Guild War Standings & Settlement Report Modal,
//! 10-Map World Drop Codex (5 Safe + 5 PVP + 7 Daily Quotas), and A+ Only Market Workbench.

use shared_proto::{ClientMsg, GuildRank};

use crate::social_panel::{MarketGradeFilter, SocialPanelState, SocialTab};

pub fn render_social_egui_frame(
    ctx: &egui::Context,
    state: &mut SocialPanelState,
    outbound: &mut Vec<ClientMsg>,
) -> usize {
    let raw_input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 720.0),
        )),
        ..Default::default()
    };

    let mut output = ctx.run_ui(raw_input, |ui| {
        egui::Window::new("仙盟问道 · 帮派大厅 / 帮战战况 / 十图产出图鉴 / A+ 交易行").show(
            ui.ctx(),
            |ui| {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut state.active_tab, SocialTab::GuildHall, "帮派大厅");
                    ui.selectable_value(&mut state.active_tab, SocialTab::GuildWar, "帮战战况");
                    ui.selectable_value(
                        &mut state.active_tab,
                        SocialTab::WorldDropCodex,
                        "十图产出图鉴",
                    );
                    ui.selectable_value(
                        &mut state.active_tab,
                        SocialTab::MarketAPlus,
                        "A+ 交易行",
                    );
                });
                if !state.feedback_banner.is_empty() {
                    ui.colored_label(egui::Color32::GOLD, &state.feedback_banner);
                }
                ui.separator();

                match state.active_tab {
                    SocialTab::GuildHall => {
                        if let Some(info) = state.guild_info.clone() {
                            ui.strong(format!(
                                "【{}】(#{}) | 成员 {} 人 | 占领领地：{}",
                                info.name,
                                info.guild_id,
                                info.members.len(),
                                if info.owned_maps.is_empty() {
                                    "暂无".to_string()
                                } else {
                                    info.owned_maps.join(", ")
                                }
                            ));
                            ui.label(format!("帮派公告：{}", info.notice));
                            if state.can_manage_guild() {
                                ui.horizontal(|ui| {
                                    ui.text_edit_singleline(&mut state.notice_draft);
                                    if ui.button("发布公告").clicked() {
                                        if let Ok(msg) =
                                            state.request_set_notice(&state.notice_draft)
                                        {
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
                                        m.name,
                                        m.class_id,
                                        m.rank,
                                        if m.online { "在线" } else { "离线" },
                                        m.war_merit
                                    ));
                                    if state.self_guild_rank() == Some(GuildRank::Leader)
                                        && Some(m.char_id) != state.self_char_id()
                                    {
                                        if ui.button("任帮战指挥").clicked() {
                                            if let Ok(msg) = state.request_set_member_rank(
                                                m.char_id,
                                                GuildRank::WarCaptain,
                                            ) {
                                                outbound.push(msg);
                                            }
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
                                if ui.button("发送").clicked() {
                                    let txt = state.chat_draft.clone();
                                    if let Ok(msg) = state.request_guild_chat(&txt) {
                                        outbound.push(msg);
                                        state.chat_draft.clear();
                                    }
                                }
                            });
                        } else {
                            ui.label("你尚未加入任何帮派，可立即创建或申请加入：");
                            ui.horizontal(|ui| {
                                ui.text_edit_singleline(&mut state.create_guild_name_draft);
                                if ui.button("创建帮派").clicked() {
                                    let n = state.create_guild_name_draft.clone();
                                    if let Ok(msg) = state.request_create_guild(&n) {
                                        outbound.push(msg);
                                    }
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.text_edit_singleline(&mut state.apply_guild_id_draft);
                                if ui.button("按帮派ID申请入帮").clicked() {
                                    if let Ok(gid) = state.apply_guild_id_draft.trim().parse::<u64>()
                                    {
                                        outbound.push(state.request_apply_guild(gid));
                                    }
                                }
                            });
                        }
                    }
                    SocialTab::GuildWar => {
                        ui.horizontal(|ui| {
                            ui.strong(format!(
                                "第 {} 期帮派领地争夺战 | 当前阶段：{:?}",
                                state.war_epoch, state.war_stage
                            ));
                            if ui.button("刷新实时战况").clicked() {
                                outbound.push(state.request_query_guild_war());
                            }
                        });
                        ui.separator();
                        ui.label("5 张可争夺开放 PVP 领地（M06~M10）积分榜与宣战入口：");
                        for map_id in ["M06", "M07", "M08", "M09", "M10"] {
                            let map_name = state
                                .data
                                .map(map_id)
                                .map(|m| m.name.as_str())
                                .unwrap_or(map_id);
                            let standing = state.war_maps.iter().find(|s| s.map_id == map_id);
                            let owner_label = state
                                .map_owners
                                .get(map_id)
                                .map(|(_, n)| format!("当前领主：【{n}】"))
                                .unwrap_or_else(|| "当前领主：无主".into());
                            ui.horizontal(|ui| {
                                ui.strong(format!("[{map_id}] {map_name} — {owner_label}"));
                                if state.can_signup_war() && ui.button("报名争夺此图").clicked() {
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
                    SocialTab::WorldDropCodex => {
                        ui.horizontal(|ui| {
                            ui.label("按物品/宝石/法器/活动反查产地：");
                            ui.text_edit_singleline(&mut state.codex_drop_search);
                        });
                        ui.separator();
                        let entries = state.search_drop_sources(&state.codex_drop_search);
                        for card in entries {
                            ui.horizontal(|ui| {
                                let zone = if card.is_pvp {
                                    "⚔ 开放PVP领地"
                                } else {
                                    "🛡 安全区"
                                };
                                ui.strong(format!("[{}] {} ({zone})", card.map_id, card.name));
                                if ui.button("前往该图").clicked() {
                                    if let Ok(msg) = state.request_travel_to_map(&card.map_id) {
                                        outbound.push(msg);
                                    }
                                }
                            });
                            ui.label(&card.territory_rule_summary);
                            if !card.featured_drops.is_empty() {
                                let drops: Vec<String> = card
                                    .featured_drops
                                    .iter()
                                    .map(|d| format!("[{}] {}", d.category_label, d.display_name))
                                    .collect();
                                ui.label(format!("  特产产出：{}", drops.join(" · ")));
                            }
                            if !card.activities.is_empty() {
                                let acts: Vec<String> = card
                                    .activities
                                    .iter()
                                    .map(|a| {
                                        format!("{} ({}/{})", a.name, a.used_today, a.daily_limit)
                                    })
                                    .collect();
                                ui.label(format!("  日常活动配额：{}", acts.join(" | ")));
                            }
                            ui.separator();
                        }
                    }
                    SocialTab::MarketAPlus => {
                        ui.strong(format!(
                            "A+ 交易行（铁律：仅限 A / S 级物品流通，C / B 级系统绑定） | 当前银两：{}",
                            state.self_silver()
                        ));
                        ui.horizontal(|ui| {
                            ui.selectable_value(
                                &mut state.market_grade_filter,
                                MarketGradeFilter::AllAPlus,
                                "全部 A/S",
                            );
                            ui.selectable_value(
                                &mut state.market_grade_filter,
                                MarketGradeFilter::GradeA,
                                "仅 A 级",
                            );
                            ui.selectable_value(
                                &mut state.market_grade_filter,
                                MarketGradeFilter::GradeS,
                                "仅 S 级",
                            );
                            ui.text_edit_singleline(&mut state.market_keyword);
                            if ui.button("搜索").clicked() {
                                outbound.push(state.request_market_query());
                            }
                        });
                        ui.separator();
                        ui.strong("在售 A+ 商品：");
                        for card in state.market_listing_cards() {
                            ui.horizontal(|ui| {
                                ui.label(format!(
                                    "[{}] {} | 卖家：{} | {} 银两 ({})",
                                    card.category,
                                    card.title,
                                    card.seller_name,
                                    card.price_silver,
                                    card.frame_atlas_key
                                ));
                                if card.is_mine {
                                    if ui.button("撤单").clicked() {
                                        if let Ok(msg) =
                                            state.request_cancel_listing(card.listing_id)
                                        {
                                            outbound.push(msg);
                                        }
                                    }
                                } else if ui.button("立即购买").clicked() {
                                    if let Ok(msg) = state.request_buy_listing(card.listing_id) {
                                        outbound.push(msg);
                                    }
                                }
                            });
                        }

                        ui.separator();
                        ui.strong("我的背包装备/法器/召唤兽上架区（C/B 绑定自动置灰禁售）：");
                        for item in state.listable_bag_items() {
                            ui.horizontal(|ui| {
                                ui.label(format!(
                                    "[{}] {} ({:?}品 | {})",
                                    item.category,
                                    item.name,
                                    item.grade,
                                    if item.can_list { "A+可交易" } else { "绑定禁售" }
                                ));
                                if item.can_list {
                                    if ui
                                        .button(format!("以 {} 银两上架", state.list_price_draft))
                                        .clicked()
                                    {
                                        let price = state.list_price_draft;
                                        if let Ok(msg) = state.request_list_item(item.item_id, price)
                                        {
                                            outbound.push(msg);
                                        }
                                    }
                                } else if let Some(reason) = &item.blocked_reason {
                                    ui.colored_label(egui::Color32::GRAY, reason);
                                }
                            });
                        }
                    }
                }
            },
        );

        // Guild War Settlement Report Modal (Territory Winners + Potential Destroyed / Taixu Jade Extended)
        if let Some(report) = state.war_settlement_modal.clone() {
            let mut dismiss = false;
            egui::Window::new(format!("📜 第 {} 期帮战结算战报", report.war_epoch)).show(
                ui.ctx(),
                |ui| {
                    ui.strong(format!(
                        "全服潜能结算：销毁 {} 件 | 太虚定灵玉顺延 {} 件",
                        report.destroyed_count, report.extended_count
                    ));
                    ui.separator();
                    ui.label("领地占领结果：");
                    for (mid, _, gname) in &report.map_winners {
                        ui.label(format!("  • [{mid}] 归属【{gname}】（享单向宣战特权）"));
                    }
                    if !report.personal_items.is_empty() {
                        ui.separator();
                        ui.label("个人潜能装备结算明细：");
                        for item in &report.personal_items {
                            if item.destroyed {
                                ui.colored_label(
                                    egui::Color32::LIGHT_RED,
                                    format!("  ✕ {} — 潜能耗尽已销毁", item.equip_name),
                                );
                            } else {
                                ui.colored_label(
                                    egui::Color32::LIGHT_GREEN,
                                    format!(
                                        "  ✦ {} — 太虚定灵玉护佑顺延（剩余顺延 {} 期）",
                                        item.equip_name, item.remaining_extensions
                                    ),
                                );
                            }
                        }
                    }
                    if ui.button("知悉并关闭战报").clicked() {
                        dismiss = true;
                    }
                },
            );
            if dismiss {
                state.dismiss_war_settlement_modal();
            }
        }
    });

    let shapes = output.shapes.len();
    output.textures_delta.clear();
    shapes
}
