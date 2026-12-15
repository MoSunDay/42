//! Pure-Rust WASM/Native `egui 0.36` Declarative-Skinned Bottom-Left Multi-Channel MMO Chat Box
//! with Chinese IME & Clickable TianGan Item Links (`[[kind:Grade:id:name]]`).
//!
//! Directly reuses [`crate::ui::ui_chat_links::render_chat_line_with_links`] so clicking any
//! shared item badge in chat opens the unified Rust [`PinnedItemInspect`] modal immediately.
//! Zero static PNGs, zero `?` tofu glyphs!

use std::collections::VecDeque;

use game_data::GameData;
use shared_proto::{CharSnapshot, ChatChannelKind, ClientMsg, PartyCommand, PartyRecruitCard, ServerMsg};

use crate::assets::catalog::AssetCatalog;
use crate::ui::ui_chat_links::{
    format_chat_item_link, render_chat_line_with_links, ParsedChatItemLink,
};
use crate::ui::ui_skin::{skinned_button, skinned_text_edit, UiSkinCache};
use crate::ui::ui_theme::{
    BG_CARD, BORDER_GOLD, BORDER_SUBTLE, EMBER_HI, GOLD_HI, JADE_HI, PVP_HI, SAFE_HI,
    TEXT_PRIMARY, TEXT_SECONDARY,
};

const MAX_CHAT_ENTRIES: usize = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatChannel {
    All = 0,
    World = 1,
    Team = 2,
    Guild = 3,
    Combat = 4,
    System = 5,
}

impl ChatChannel {
    pub const ALL: [Self; 6] = [
        Self::All,
        Self::World,
        Self::Team,
        Self::Guild,
        Self::Combat,
        Self::System,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "综合",
            Self::World => "世界",
            Self::Team => "队伍",
            Self::Guild => "帮派",
            Self::Combat => "战斗",
            Self::System => "系统",
        }
    }

    pub const fn color(self) -> egui::Color32 {
        match self {
            Self::All => TEXT_PRIMARY,
            Self::World => GOLD_HI,
            Self::Team => JADE_HI,
            Self::Guild => SAFE_HI,
            Self::Combat => EMBER_HI,
            Self::System => TEXT_SECONDARY,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ChatEntry {
    pub channel: ChatChannel,
    pub sender: Option<String>,
    pub text: String,
    pub is_error: bool,
    pub recruit_card: Option<PartyRecruitCard>,
}

#[derive(Debug, Clone)]
pub struct WorldChatUiState {
    pub active_channel: ChatChannel,
    pub entries: VecDeque<ChatEntry>,
    pub unread: [u16; 6],
    pub input_text: String,
    pub expanded: bool,
    pub collapsed: bool,
    pub link_picker_open: bool,
}

impl Default for WorldChatUiState {
    fn default() -> Self {
        let mut st = Self {
            active_channel: ChatChannel::All,
            entries: VecDeque::with_capacity(MAX_CHAT_ENTRIES),
            unread: [0; 6],
            input_text: String::new(),
            expanded: false,
            collapsed: false,
            link_picker_open: false,
        };
        st.push(
            ChatChannel::System,
            None,
            "欢迎踏入《仙盟斩道》纯 Rust WASM 客户端！点击小地图或地面寻路，支持中文输入法与珍品链接展示。",
            false,
        );
        st
    }
}

impl WorldChatUiState {
    pub fn push(
        &mut self,
        channel: ChatChannel,
        sender: Option<String>,
        text: impl Into<String>,
        is_error: bool,
    ) {
        self.push_with_recruit(channel, sender, text, is_error, None);
    }

    pub fn push_with_recruit(
        &mut self,
        channel: ChatChannel,
        sender: Option<String>,
        text: impl Into<String>,
        is_error: bool,
        recruit_card: Option<PartyRecruitCard>,
    ) {
        let entry = ChatEntry {
            channel,
            sender,
            text: text.into(),
            is_error,
            recruit_card,
        };
        self.entries.push_back(entry);
        while self.entries.len() > MAX_CHAT_ENTRIES {
            self.entries.pop_front();
        }
        if self.collapsed || (self.active_channel != ChatChannel::All && self.active_channel != channel) {
            let idx = channel as usize;
            self.unread[idx] = self.unread[idx].saturating_add(1);
        }
    }

    /// Append a `[[kind:Grade:id:name]]` link token (e.g. from Shift+Click Bag Share) into the input box.
    pub fn append_link_token(&mut self, token: &str) {
        if token.is_empty() {
            return;
        }
        if !self.input_text.is_empty() && !self.input_text.ends_with(' ') {
            self.input_text.push(' ');
        }
        self.input_text.push_str(token);
        self.collapsed = false;
    }

    /// Submit current `input_text`: routes Guild chat directly over binary `/ws`, echoes local feedback.
    pub fn submit_input(
        &mut self,
        char_snap: Option<&CharSnapshot>,
        outbound: &mut Vec<ClientMsg>,
    ) {
        let msg = self.input_text.trim().to_string();
        if msg.is_empty() {
            return;
        }
        self.input_text.clear();
        self.link_picker_open = false;

        let has_guild = char_snap.is_some_and(|s| s.guild_id.is_some());
        let wire_channel = match self.active_channel {
            ChatChannel::Team => ChatChannelKind::Party,
            ChatChannel::Guild => {
                if !has_guild {
                    self.push(
                        ChatChannel::System,
                        None,
                        "尚未加入帮派，无法在帮派频道发言。",
                        true,
                    );
                    return;
                }
                ChatChannelKind::Guild
            }
            ChatChannel::World | ChatChannel::All | ChatChannel::Combat | ChatChannel::System => {
                ChatChannelKind::World
            }
        };
        outbound.push(ClientMsg::SendChat {
            channel: wire_channel,
            message: msg,
        });
    }

    /// Ingest live server broadcasts into the corresponding chat channel.
    pub fn apply_server_msg(&mut self, msg: &ServerMsg, game_data: &GameData) {
        match msg {
            ServerMsg::ChatBroadcast {
                channel,
                sender_name,
                message,
                recruit_card,
                ..
            } => {
                let ui_ch = match channel {
                    ChatChannelKind::World | ChatChannelKind::Map => ChatChannel::World,
                    ChatChannelKind::Party => ChatChannel::Team,
                    ChatChannelKind::Guild => ChatChannel::Guild,
                };
                self.push_with_recruit(
                    ui_ch,
                    Some(sender_name.clone()),
                    message.clone(),
                    false,
                    recruit_card.clone(),
                );
            }
            ServerMsg::GuildChatBroadcast { sender_name, message, .. } => {
                let dup = self.entries.back().is_some_and(|last| {
                    last.channel == ChatChannel::Guild
                        && last.sender.as_deref() == Some(sender_name.as_str())
                        && last.text == *message
                });
                if !dup {
                    self.push(ChatChannel::Guild, Some(sender_name.clone()), message.clone(), false);
                }
            }
            ServerMsg::PartyEventNotice { message } => {
                self.push(ChatChannel::Team, None, message.clone(), false);
            }
            ServerMsg::MapEntered { map_id, is_pvp, entities, .. } => {
                let mname = game_data
                    .maps
                    .maps
                    .iter()
                    .find(|m| m.id == *map_id)
                    .map(|m| m.name.as_str())
                    .unwrap_or(map_id.as_str());
                let kind = if *is_pvp { "开放 PVP 领地" } else { "安全修仙域" };
                self.push(
                    ChatChannel::System,
                    None,
                    format!("抵达 {map_id} {mname}（{kind}，同图 {} 人）", entities.len()),
                    false,
                );
            }
            ServerMsg::ActivityFeedback { activity_id, summary, .. } => {
                self.push(ChatChannel::Combat, None, format!("[{activity_id}] {summary}"), false);
            }
            ServerMsg::MarketTradeOk { listing_id, silver_balance } => {
                self.push(
                    ChatChannel::System,
                    None,
                    format!("交易成功！挂单 #{listing_id}，当前银两 {silver_balance}"),
                    false,
                );
            }
            ServerMsg::WarSettlement(r) => {
                self.push(
                    ChatChannel::Combat,
                    None,
                    format!(
                        "帮战第 {} 期结算：枯萎潜能装 {} 件，定灵玉顺延 {} 件",
                        r.war_epoch, r.destroyed_count, r.extended_count
                    ),
                    false,
                );
            }
            ServerMsg::Error { code, message } => {
                self.push(ChatChannel::System, None, format!("[{code:?}] {message}"), true);
            }
            _ => {}
        }
    }
}

/// Backward-compatible entry point rendering the bottom-left Pure-Rust Multi-Channel Chat Box.
pub fn show_world_chat_panel(
    ctx: &egui::Context,
    state: &mut WorldChatUiState,
    char_snap: Option<&CharSnapshot>,
    game_data: &GameData,
    outbound: &mut Vec<ClientMsg>,
) -> Option<ParsedChatItemLink> {
    let mut local_skin = UiSkinCache::new();
    show_world_chat_panel_with_catalog(ctx, state, char_snap, game_data, None, &mut local_skin, outbound)
}

/// Full-featured entry point sharing declarative Guofeng 9-slice UI skins for the chat box.
pub fn show_world_chat_panel_with_catalog(
    ctx: &egui::Context,
    state: &mut WorldChatUiState,
    char_snap: Option<&CharSnapshot>,
    game_data: &GameData,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    outbound: &mut Vec<ClientMsg>,
) -> Option<ParsedChatItemLink> {
    let mut clicked_link = None;
    let screen_w = ctx.content_rect().width().max(640.0);
    let panel_w = if state.expanded {
        (screen_w * 0.34).clamp(360.0, 430.0)
    } else {
        (screen_w * 0.27).clamp(306.0, 344.0)
    };
    let list_h = if state.expanded { 200.0 } else { 112.0 };
    let focused_or_typing = !state.input_text.is_empty() || state.expanded || state.link_picker_open;
    let chat_focus_alpha: u8 = if focused_or_typing { 222 } else { 166 };

    egui::Area::new(egui::Id::new("xm_rust_world_chat_box"))
        .anchor(egui::Align2::LEFT_BOTTOM, egui::vec2(12.0, -12.0))
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(egui::Color32::from_rgba_unmultiplied(10, 15, 26, chat_focus_alpha))
                .stroke(egui::Stroke::new(
                    0.85,
                    if focused_or_typing { BORDER_GOLD.linear_multiply(0.75) } else { BORDER_SUBTLE.linear_multiply(0.55) },
                ))
                .corner_radius(egui::CornerRadius::same(8))
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width(panel_w);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        for ch in ChatChannel::ALL {
                            let sel = state.active_channel == ch;
                            let cnt = if sel { 0 } else { state.unread[ch as usize] };
                            let lbl = if cnt > 0 { format!("{}({})", ch.label(), cnt.min(99)) } else { ch.label().to_string() };
                            let bg = if sel { "ui_btn_chip_active_9slice" } else { "ui_btn_jade_9slice" };
                            let w = if cnt > 0 { 52.0 } else { 42.0 };
                            if skinned_button(ui, skin, catalog, bg, None, None, &lbl, egui::vec2(w, 22.0), if sel { GOLD_HI } else { ch.color() }, 10.5, true).clicked() {
                                state.active_channel = ch;
                                state.unread[ch as usize] = 0;
                                state.collapsed = false;
                            }
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            let col_lbl = if state.collapsed { "展开" } else { "收起" };
                            if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, None, col_lbl, egui::vec2(40.0, 22.0), TEXT_SECONDARY, 10.0, true).clicked() {
                                state.collapsed = !state.collapsed;
                                if !state.collapsed { state.unread[state.active_channel as usize] = 0; }
                            }
                            let exp_lbl = if state.expanded { "精简" } else { "放大" };
                            if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, None, exp_lbl, egui::vec2(40.0, 22.0), JADE_HI, 10.0, true).clicked() {
                                state.expanded = !state.expanded;
                                if state.expanded { state.collapsed = false; }
                            }
                        });
                    });

                    if state.collapsed {
                        return;
                    }

                    ui.add_space(4.0);
                    egui::Frame::new()
                        .fill(egui::Color32::from_rgba_unmultiplied(8, 12, 22, 132))
                        .stroke(egui::Stroke::new(0.8, BORDER_SUBTLE))
                        .corner_radius(egui::CornerRadius::same(5))
                        .inner_margin(egui::Margin::symmetric(7, 5))
                        .show(ui, |ui| {
                            egui::ScrollArea::vertical()
                                .max_height(list_h)
                                .min_scrolled_height(list_h)
                                .stick_to_bottom(true)
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    for entry in &state.entries {
                                        if state.active_channel != ChatChannel::All && entry.channel != state.active_channel {
                                            continue;
                                        }
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing.x = 4.0;
                                            let tag_col = if entry.is_error { PVP_HI } else { entry.channel.color() };
                                            ui.label(egui::RichText::new(format!("[{}]", entry.channel.label())).size(10.5).strong().color(tag_col));
                                            if let Some(ref s) = entry.sender {
                                                ui.label(egui::RichText::new(format!("{s}:")).size(11.0).strong().color(GOLD_HI));
                                            }
                                            if let Some(lk) = render_chat_line_with_links(ui, &entry.text, game_data) {
                                                clicked_link = Some(lk);
                                            }
                                            if let Some(ref card) = entry.recruit_card {
                                                let full = card.current_size >= card.max_size;
                                                let act_name = card
                                                    .activity_ids
                                                    .first()
                                                    .and_then(|id| game_data.activity(id).map(|s| s.name.as_str()))
                                                    .unwrap_or("日常");
                                                let btn_lbl = if full {
                                                    format!("[招募·{act_name} 已满]")
                                                } else {
                                                    format!(
                                                        "[招募·{act_name} {}/{} · 点击申请]",
                                                        card.current_size, card.max_size
                                                    )
                                                };
                                                let resp = ui.add_enabled(
                                                    !full,
                                                    egui::Button::new(
                                                        egui::RichText::new(btn_lbl)
                                                            .size(10.5)
                                                            .strong()
                                                            .color(if full { TEXT_SECONDARY } else { SAFE_HI }),
                                                    )
                                                    .fill(egui::Color32::from_rgba_unmultiplied(16, 44, 42, 200))
                                                    .stroke(egui::Stroke::new(0.8, SAFE_HI.gamma_multiply(0.7))),
                                                );
                                                if resp.clicked() {
                                                    outbound.push(ClientMsg::Party(PartyCommand::Apply {
                                                        party_id: card.party_id,
                                                    }));
                                                }
                                            }
                                        });
                                    }
                                });
                        });

                    if state.link_picker_open {
                        render_item_link_picker(ui, state, char_snap);
                    }

                    ui.add_space(5.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, None, "珍品", egui::vec2(48.0, 28.0), GOLD_HI, 11.0, true)
                            .on_hover_text("插入装备/召唤兽链接")
                            .clicked()
                        {
                            state.link_picker_open = !state.link_picker_open;
                        }
                        let hint = match state.active_channel {
                            ChatChannel::Team => "队伍频道发言（支持中文 IME）…",
                            ChatChannel::Guild => "帮派频道发言（支持中文 IME）…",
                            _ => "世界频道发言（5秒冷却 · 支持中文 IME）…",
                        };
                        let edit_w = (panel_w - 110.0).max(140.0);
                        let resp = skinned_text_edit(ui, skin, catalog, &mut state.input_text, edit_w, hint, false);
                        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if skinned_button(ui, skin, catalog, "ui_btn_cta_gold_9slice", Some("ui_btn_cta_gold_hover_9slice"), None, "发送", egui::vec2(52.0, 28.0), GOLD_HI, 11.5, true).clicked() || enter {
                            state.submit_input(char_snap, outbound);
                        }
                    });
                },
            );
        });

    clicked_link
}

fn render_item_link_picker(
    ui: &mut egui::Ui,
    state: &mut WorldChatUiState,
    char_snap: Option<&CharSnapshot>,
) {
    let Some(snap) = char_snap else { return; };
    egui::Frame::new()
        .fill(BG_CARD)
        .stroke(egui::Stroke::new(0.8, BORDER_GOLD.linear_multiply(0.6)))
        .corner_radius(egui::CornerRadius::same(5))
        .inner_margin(egui::Margin::symmetric(6, 4))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new("点击插入：").size(10.5).color(GOLD_HI));
                for eq in snap.equipment.iter().take(4) {
                    let id = if eq.appearance_id.is_empty() { "equip_item" } else { eq.appearance_id.as_str() };
                    if ui.small_button(format!("[{}·{}]", eq.grade.zh_name(), eq.name)).clicked() {
                        state.append_link_token(&format_chat_item_link("eq", eq.grade, id, &eq.name));
                        state.link_picker_open = false;
                    }
                }
                for pet in snap.pets.iter().take(3) {
                    if ui.small_button(format!("[{}·{}]", pet.grade.zh_name(), pet.name)).clicked() {
                        state.append_link_token(&format_chat_item_link("pet", pet.grade, &pet.archetype_id, &pet.name));
                        state.link_picker_open = false;
                    }
                }
            });
        });
}
