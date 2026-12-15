//! Platform-neutral (Native + WASM) Social, Guild Hall, Guild War Standings & Settlement,
//! 10-Map Drop Codex (5 Safe + 5 Conquerable PVP + 7 Daily Quotas), and Grade A+ Only Market UI.

use std::collections::BTreeMap;

use game_data::{GameData, Grade, WeaponType};
use shared_proto::{
    CharSnapshot, ClientMsg, GuildCommand, GuildInfoView, GuildRank, GuildWarMapStanding,
    GuildWarStage, MarketItemPayload, MarketListingView, ServerMsg, WarSettlementReport,
};

use crate::growth_panel::grade_frame_key;

/// Four top-level tabs in the Social / Guild / World Drop Codex / A+ Market HUD.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SocialTab {
    GuildHall,
    GuildWar,
    WorldDropCodex,
    MarketAPlus,
}

/// One live guild chat line displayed in the Guild Hall channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuildChatEntry {
    pub sender_char_id: u64,
    pub sender_name: String,
    pub message: String,
}

/// Resolved drop entry shown in the 10-Map World Drop Codex.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DropCodexItem {
    pub drop_id: String,
    pub display_name: String,
    pub category_label: &'static str,
    pub asset_id: Option<String>,
}

/// Daily activity entry paired with the player's live `used_today / daily_limit` quota.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapActivityQuotaView {
    pub activity_id: String,
    pub name: String,
    pub used_today: u16,
    pub daily_limit: u16,
    pub banked_charges: u16,
    pub pvp_maps_only: bool,
}

/// Complete codex card for one of the 10 world maps (`M01`..`M10`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapCodexCard {
    pub map_id: String,
    pub name: String,
    pub is_pvp: bool,
    pub conquerable: bool,
    pub is_main_city: bool,
    pub zone_badge_key: &'static str,
    pub owner_guild_id: Option<u64>,
    pub owner_guild_name: Option<String>,
    pub territory_rule_summary: String,
    pub featured_drops: Vec<DropCodexItem>,
    pub activities: Vec<MapActivityQuotaView>,
}

/// Bag asset card inside the A+ Market listing workbench (strictly separates A/S tradable from C/B bound!).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarketBagItemCard {
    pub item_id: u64,
    pub category: &'static str,
    pub name: String,
    pub grade: Grade,
    pub tradable: bool,
    pub can_list: bool,
    pub frame_atlas_key: &'static str,
    pub badge_atlas_key: &'static str,
    pub blocked_reason: Option<String>,
    pub appearance_id: Option<String>,
}

/// Formatted A+ Market listing row ready for Native `egui` or WASM DOM rendering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarketListingCard {
    pub listing_id: u64,
    pub seller_char_id: u64,
    pub seller_name: String,
    pub is_mine: bool,
    pub grade: Grade,
    pub category: &'static str,
    pub title: String,
    pub price_silver: u64,
    pub frame_atlas_key: &'static str,
    pub badge_atlas_key: &'static str,
    pub appearance_id: Option<String>,
    pub style_tag: Option<String>,
}

/// Market grade filter constrained to tradable tiers (`All Bing+`, `Bing`, `Yi`, `Jia`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarketGradeFilter {
    AllAPlus,
    GradeBing,
    GradeA,
    GradeS,
}

impl MarketGradeFilter {
    pub fn to_proto(self) -> Option<Grade> {
        match self {
            MarketGradeFilter::AllAPlus => None,
            MarketGradeFilter::GradeBing => Some(Grade::Bing),
            MarketGradeFilter::GradeA => Some(Grade::Yi),
            MarketGradeFilter::GradeS => Some(Grade::Jia),
        }
    }
}

/// Platform-neutral state controller for Guild Hall, Guild War, 10-Map Drop Codex, and A+ Market.
pub struct SocialPanelState {
    pub data: GameData,
    pub active_tab: SocialTab,
    pub char_snap: Option<CharSnapshot>,

    // Guild Hall
    pub guild_info: Option<GuildInfoView>,
    pub guild_chat_log: Vec<GuildChatEntry>,
    pub create_guild_name_draft: String,
    pub apply_guild_id_draft: String,
    pub notice_draft: String,
    pub chat_draft: String,

    // Guild War & Territory
    pub war_epoch: u32,
    pub war_stage: GuildWarStage,
    pub war_maps: Vec<GuildWarMapStanding>,
    pub selected_war_map_id: String,
    pub war_settlement_modal: Option<WarSettlementReport>,
    /// Live map owners synced from `MapEntered` or `GuildWarStatus` (`map_id -> (guild_id, name)`).
    pub map_owners: BTreeMap<String, (u64, String)>,

    // 10-Map Drop Codex
    pub selected_codex_map_id: String,
    pub codex_drop_search: String,

    // Bing+ Free Trade Market & 3D Try-On
    pub market_grade_filter: MarketGradeFilter,
    pub market_style_filter: Option<String>,
    pub market_weapon_filter: Option<WeaponType>,
    pub market_keyword: String,
    pub market_listings: Vec<MarketListingView>,
    pub list_price_draft: u64,
    pub selected_list_item_id: Option<u64>,
    pub tryon_preview: Option<super::market_tryon::MarketTryOnPreview>,

    pub feedback_banner: String,
}

impl SocialPanelState {
    pub fn new(data: GameData) -> Self {
        Self {
            data,
            active_tab: SocialTab::GuildHall,
            char_snap: None,
            guild_info: None,
            guild_chat_log: Vec::new(),
            create_guild_name_draft: String::new(),
            apply_guild_id_draft: String::new(),
            notice_draft: String::new(),
            chat_draft: String::new(),
            war_epoch: 0,
            war_stage: GuildWarStage::Idle,
            war_maps: Vec::new(),
            selected_war_map_id: "M06".into(),
            war_settlement_modal: None,
            map_owners: BTreeMap::new(),
            selected_codex_map_id: "M01".into(),
            codex_drop_search: String::new(),
            market_grade_filter: MarketGradeFilter::AllAPlus,
            market_style_filter: None,
            market_weapon_filter: None,
            market_keyword: String::new(),
            market_listings: Vec::new(),
            list_price_draft: 5000,
            selected_list_item_id: None,
            tryon_preview: None,
            feedback_banner: String::new(),
        }
    }

    pub fn self_char_id(&self) -> Option<u64> {
        self.char_snap.as_ref().map(|c| c.char_id)
    }

    pub fn self_silver(&self) -> u64 {
        self.char_snap.as_ref().map(|c| c.silver).unwrap_or(0)
    }

    /// Consume any relevant `ServerMsg` and update Guild / War / Codex / Market views.
    pub fn apply_server_msg(&mut self, msg: ServerMsg) {
        match msg {
            ServerMsg::CharSnapshot(snap) => {
                self.char_snap = Some(*snap);
            }
            ServerMsg::GuildSnapshot(info) => {
                self.notice_draft = info.notice.clone();
                for mid in &info.owned_maps {
                    self.map_owners
                        .insert(mid.clone(), (info.guild_id, info.name.clone()));
                }
                self.guild_info = Some(info);
            }
            ServerMsg::GuildChatBroadcast {
                sender_char_id,
                sender_name,
                message,
            } => {
                self.guild_chat_log.push(GuildChatEntry {
                    sender_char_id,
                    sender_name,
                    message,
                });
                if self.guild_chat_log.len() > 200 {
                    self.guild_chat_log.remove(0);
                }
            }
            ServerMsg::GuildWarStatus {
                war_epoch,
                stage,
                maps,
            } => {
                self.war_epoch = war_epoch;
                self.war_stage = stage;
                for m in &maps {
                    if let Some(gid) = m.current_owner_guild_id {
                        let gname = m
                            .standings
                            .iter()
                            .find(|(id, _, _)| *id == gid)
                            .map(|(_, n, _)| n.clone())
                            .or_else(|| {
                                self.guild_info
                                    .as_ref()
                                    .filter(|g| g.guild_id == gid)
                                    .map(|g| g.name.clone())
                            })
                            .or_else(|| self.map_owners.get(&m.map_id).map(|(_, n)| n.clone()))
                            .unwrap_or_else(|| format!("帮派#{gid}"));
                        self.map_owners.insert(m.map_id.clone(), (gid, gname));
                    }
                }
                self.war_maps = maps;
            }
            ServerMsg::WarSettlement(report) => {
                for (mid, gid, gname) in &report.map_winners {
                    self.map_owners.insert(mid.clone(), (*gid, gname.clone()));
                }
                self.feedback_banner = format!(
                    "第 {} 期帮战结算完成：易主 {} 图 | 全服销毁潜能装 {} 件 | 太虚定灵玉顺延 {} 件",
                    report.war_epoch,
                    report.map_winners.len(),
                    report.destroyed_count,
                    report.extended_count
                );
                self.war_settlement_modal = Some(report);
            }
            ServerMsg::MapEntered {
                map_id,
                owner_guild_id,
                owner_guild_name,
                ..
            } => {
                if let (Some(gid), Some(gname)) = (owner_guild_id, owner_guild_name) {
                    self.map_owners.insert(map_id, (gid, gname));
                }
            }
            ServerMsg::MarketListings { listings } => {
                self.market_listings = listings;
            }
            ServerMsg::MarketTradeOk {
                listing_id,
                silver_balance,
            } => {
                if let Some(ch) = &mut self.char_snap {
                    ch.silver = silver_balance;
                }
                self.feedback_banner =
                    format!("交易行操作成功（单号 #{listing_id}），当前银两：{silver_balance}");
            }
            ServerMsg::Error { code, message } => {
                self.feedback_banner = format!("操作受阻 [{code:?}]：{message}");
            }
            _ => {}
        }
    }

    // ==================== 1. Guild Hall Commands ====================

    pub fn self_guild_rank(&self) -> Option<GuildRank> {
        let cid = self.self_char_id()?;
        let g = self.guild_info.as_ref()?;
        g.members.iter().find(|m| m.char_id == cid).map(|m| m.rank)
    }

    pub fn can_manage_guild(&self) -> bool {
        matches!(
            self.self_guild_rank(),
            Some(GuildRank::Leader | GuildRank::ViceLeader)
        )
    }

    pub fn can_signup_war(&self) -> bool {
        matches!(
            self.self_guild_rank(),
            Some(GuildRank::Leader | GuildRank::ViceLeader | GuildRank::WarCaptain)
        )
    }

    pub fn request_create_guild(&mut self, name: &str) -> Result<ClientMsg, String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("帮派名称不可为空".into());
        }
        Ok(ClientMsg::Guild(GuildCommand::Create {
            name: trimmed.to_string(),
        }))
    }

    pub fn request_apply_guild(&self, guild_id: u64) -> ClientMsg {
        ClientMsg::Guild(GuildCommand::Apply { guild_id })
    }

    pub fn request_approve_member(&self, char_id: u64) -> Result<ClientMsg, String> {
        if !self.can_manage_guild() {
            return Err("仅帮主或副帮主可审批入帮申请".into());
        }
        Ok(ClientMsg::Guild(GuildCommand::Approve { char_id }))
    }

    pub fn request_set_member_rank(
        &self,
        char_id: u64,
        rank: GuildRank,
    ) -> Result<ClientMsg, String> {
        if self.self_guild_rank() != Some(GuildRank::Leader) {
            return Err("仅帮主可任命或调整帮派职位".into());
        }
        Ok(ClientMsg::Guild(GuildCommand::SetRank { char_id, rank }))
    }

    pub fn request_kick_member(&self, char_id: u64) -> Result<ClientMsg, String> {
        if !self.can_manage_guild() {
            return Err("仅帮主或副帮主可请离帮众".into());
        }
        Ok(ClientMsg::Guild(GuildCommand::Kick { char_id }))
    }

    pub fn request_set_notice(&self, notice: &str) -> Result<ClientMsg, String> {
        if !self.can_manage_guild() {
            return Err("仅帮主或副帮主可修改帮派公告".into());
        }
        Ok(ClientMsg::Guild(GuildCommand::SetNotice {
            notice: notice.trim().to_string(),
        }))
    }

    pub fn request_guild_chat(&mut self, message: &str) -> Result<ClientMsg, String> {
        if self.guild_info.is_none() {
            return Err("尚未加入任何帮派，无法发言".into());
        }
        let trimmed = message.trim();
        if trimmed.is_empty() {
            return Err("帮派聊天消息不可为空".into());
        }
        Ok(ClientMsg::Guild(GuildCommand::Chat {
            message: trimmed.to_string(),
        }))
    }

    // ==================== 2. Guild War Commands ====================

    pub fn request_query_guild_war(&self) -> ClientMsg {
        ClientMsg::QueryGuildWar
    }

    pub fn request_signup_war(&self, target_map_id: &str) -> Result<ClientMsg, String> {
        if !self.can_signup_war() {
            return Err("仅帮主、副帮主或帮战指挥可报名帮战宣战".into());
        }
        let map = self
            .data
            .map(target_map_id)
            .ok_or_else(|| format!("未知地图编号：{target_map_id}"))?;
        if !map.is_pvp || !map.conquerable {
            return Err(format!("【{}】为安全区，仅可对 M06~M10 开放 PVP 领地宣战", map.name));
        }
        Ok(ClientMsg::Guild(GuildCommand::SignupWar {
            target_map_id: target_map_id.to_string(),
        }))
    }

    pub fn dismiss_war_settlement_modal(&mut self) {
        self.war_settlement_modal = None;
    }

    // ==================== 3. 10-Map Drop Codex & Daily Quotas ====================

    /// Build complete codex entries for all 10 world maps (`M01`..`M10`: 5 Safe + 5 Conquerable PVP).
    pub fn map_codex_entries(&self) -> Vec<MapCodexCard> {
        self.data
            .maps
            .maps
            .iter()
            .map(|m| {
                let owner = self.map_owners.get(&m.id);
                let owner_guild_id = owner.map(|(gid, _)| *gid);
                let owner_guild_name = owner.map(|(_, n)| n.clone());
                let territory_rule_summary = if !m.is_pvp {
                    "安全区：禁止野外 PVP，稳定产出基础宝石、药品与常规点化灵石".to_string()
                } else if let Some(ref gname) = owner_guild_name {
                    format!(
                        "开放 PVP 领地（当前占领：【{gname}】）— 仅占领帮派可发起单向宣战，非占领方不可攻击领主帮众！"
                    )
                } else {
                    "开放 PVP 领地（暂无占领帮派）— 自由切磋，帮战获胜方将夺得本地单向宣战特权".to_string()
                };

                let featured_drops = m
                    .featured_drops
                    .iter()
                    .map(|drop_id| self.resolve_drop_item(drop_id))
                    .collect();

                let activities = self
                    .data
                    .activities
                    .activities
                    .iter()
                    .filter(|act| act.allowed_maps.iter().any(|id| id == &m.id))
                    .map(|act| {
                        let q = self
                            .char_snap
                            .as_ref()
                            .and_then(|c| c.daily_quotas.iter().find(|q| q.activity_id == act.id));
                        MapActivityQuotaView {
                            activity_id: act.id.clone(),
                            name: act.name.clone(),
                            used_today: q.map(|x| x.used_today).unwrap_or(0),
                            daily_limit: q.map(|x| x.daily_limit).unwrap_or(act.daily_limit),
                            banked_charges: q.map(|x| x.banked_charges).unwrap_or(0),
                            pvp_maps_only: act.pvp_maps_only,
                        }
                    })
                    .collect();

                MapCodexCard {
                    map_id: m.id.clone(),
                    name: m.name.clone(),
                    is_pvp: m.is_pvp,
                    conquerable: m.conquerable,
                    is_main_city: m.is_main_city,
                    zone_badge_key: if m.is_pvp {
                        "ui:badge_pvp_zone.png"
                    } else {
                        "ui:badge_safe_zone.png"
                    },
                    owner_guild_id,
                    owner_guild_name,
                    territory_rule_summary,
                    featured_drops,
                    activities,
                }
            })
            .collect()
    }

    /// Reverse-lookup which maps drop a given item name or drop ID (e.g. `"太虚定灵玉"` -> `["M10"]`).
    pub fn search_drop_sources(&self, query: &str) -> Vec<MapCodexCard> {
        let q = query.trim().to_lowercase();
        let all = self.map_codex_entries();
        if q.is_empty() {
            return all;
        }
        all.into_iter()
            .filter(|card| {
                card.name.to_lowercase().contains(&q)
                    || card.map_id.to_lowercase().contains(&q)
                    || card.featured_drops.iter().any(|d| {
                        d.drop_id.to_lowercase().contains(&q)
                            || d.display_name.to_lowercase().contains(&q)
                    })
                    || card
                        .activities
                        .iter()
                        .any(|a| a.name.to_lowercase().contains(&q))
            })
            .collect()
    }

    /// One-click travel from the 10-Map Drop Codex directly into the target map.
    pub fn request_travel_to_map(&self, map_id: &str) -> Result<ClientMsg, String> {
        if self.data.map(map_id).is_none() {
            return Err(format!("未知地图：{map_id}"));
        }
        Ok(ClientMsg::EnterMap {
            map_id: map_id.to_string(),
        })
    }

    fn resolve_drop_item(&self, drop_id: &str) -> DropCodexItem {
        if drop_id == self.data.gems.spirit_anchor_jade.id {
            return DropCodexItem {
                drop_id: drop_id.to_string(),
                display_name: format!("{}（甲品极稀有·潜能无限顺延）", self.data.gems.spirit_anchor_jade.name),
                category_label: "甲品至宝",
                asset_id: Some(self.data.gems.spirit_anchor_jade.asset_id.clone()),
            };
        }
        if let Some(g) = self.data.gems.gems.iter().find(|g| g.id == drop_id) {
            return DropCodexItem {
                drop_id: drop_id.to_string(),
                display_name: format!("{}（{:?}）", g.name, g.stat),
                category_label: "属性宝石",
                asset_id: Some(g.asset_id.clone()),
            };
        }
        if let Some(a) = self.data.artifact(drop_id) {
            return DropCodexItem {
                drop_id: drop_id.to_string(),
                display_name: format!("{}（{}）", a.name, a.tactic_role),
                category_label: "战术法器",
                asset_id: Some(a.asset_id.clone()),
            };
        }
        if let Some(e) = self
            .data
            .enlightenment
            .schools
            .iter()
            .find(|s| s.id == drop_id)
        {
            return DropCodexItem {
                drop_id: drop_id.to_string(),
                display_name: format!("{}灵石（主加 {:?}）", e.name, e.primary_stat),
                category_label: "点化灵石",
                asset_id: Some(self.data.enlightenment.stone_asset_id.clone()),
            };
        }
        if let Some(m) = self.data.medicines.medicines.iter().find(|m| m.id == drop_id) {
            return DropCodexItem {
                drop_id: drop_id.to_string(),
                display_name: format!("{}（{}）", m.name, m.grade.zh_title()),
                category_label: "战斗药品",
                asset_id: Some(m.asset_id.clone()),
            };
        }
        DropCodexItem {
            drop_id: drop_id.to_string(),
            display_name: drop_id.to_string(),
            category_label: "特产",
            asset_id: None,
        }
    }

    // ==================== 4. Grade A+ Only Market UI ====================

    pub fn request_market_query(&self) -> ClientMsg {
        let kw = self.market_keyword.trim();
        ClientMsg::MarketQuery {
            grade_filter: self.market_grade_filter.to_proto(),
            keyword: if kw.is_empty() {
                None
            } else {
                Some(kw.to_string())
            },
        }
    }

    /// Format active Bing+ Market listings filtered by grade & 6-style Guofeng tag.
    pub fn market_listing_cards(&self) -> Vec<MarketListingCard> {
        let my_id = self.self_char_id();
        let grade_req = self.market_grade_filter.to_proto();
        self.market_listings
            .iter()
            .filter(|l| grade_req.is_none_or(|g| l.grade == g))
            .filter_map(|l| {
                let (category, title, appearance_id, style_tag) = match &l.item {
                    MarketItemPayload::Equipment(eq) => {
                        let app = self.data.equipment_appearance(&eq.appearance_id);
                        let style = app.map(|a| a.style_tag.clone());
                        if let Some(ref want) = self.market_style_filter {
                            if style.as_deref() != Some(want.as_str()) { return None; }
                        }
                        if let Some(wf) = self.market_weapon_filter {
                            if app.and_then(|a| a.weapon_type) != Some(wf) { return None; }
                        }
                        let disp = app.map(|a| a.name.as_str()).unwrap_or(eq.name.as_str());
                        ("装备", format!("{disp} ({})", eq.grade.zh_title()), Some(eq.appearance_id.clone()), style)
                    }
                    other => {
                        if self.market_style_filter.is_some() || self.market_weapon_filter.is_some() {
                            return None;
                        }
                        let (c, t) = match other {
                            MarketItemPayload::Artifact(art) => {
                                let name = self.data.artifact(&art.artifact_id).map(|s| s.name.as_str()).unwrap_or(&art.artifact_id);
                                ("法器", format!("{name} ({} · 充能 {}/{})", art.grade.zh_title(), art.charges, art.max_charges))
                            }
                            MarketItemPayload::Pet(pet) => ("召唤兽", format!("{} ({} · 资质 {})", pet.name, pet.grade.zh_title(), pet.aptitude)),
                            MarketItemPayload::Gem { gem_kind, level, count } => ("宝石", format!("{gem_kind:?} Lv{level} ×{count}")),
                            MarketItemPayload::SpiritAnchorJade { count } => ("甲品至宝", format!("太虚定灵玉 ×{count}")),
                            MarketItemPayload::EnlightenmentStone { school, grade, count } => ("点化灵石", format!("{school:?} [{}] ×{count}", grade.zh_title())),
                            MarketItemPayload::Medicine { medicine_id, grade, count } => ("药品", format!("{medicine_id} [{}] ×{count}", grade.zh_title())),
                            MarketItemPayload::Stack { item_def_id, count } => {
                                let name = self.data.items.get(item_def_id).map(|d| d.name.as_str()).unwrap_or(item_def_id);
                                ("奇珍杂物", format!("{name} ×{count}"))
                            }
                            MarketItemPayload::Equipment(_) => unreachable!(),
                        };
                        (c, t, None, None)
                    }
                };
                Some(MarketListingCard {
                    listing_id: l.listing_id,
                    seller_char_id: l.seller_char_id,
                    seller_name: l.seller_name.clone(),
                    is_mine: my_id == Some(l.seller_char_id),
                    grade: l.grade,
                    category,
                    title,
                    price_silver: l.price_silver,
                    frame_atlas_key: grade_frame_key(l.grade),
                    badge_atlas_key: "ui:badge_tradable_aplus.png",
                    appearance_id,
                    style_tag,
                })
            })
            .collect()
    }

    /// Inspect all unequipped bag Equipment, Artifacts, and Pets — strictly enforcing the
    /// **A+ Only Trading Redline** (`Grade::Yi | Grade::Jia` enabled; `Grade::Ding | Grade::Bing` disabled & tagged bound!).
    pub fn listable_bag_items(&self) -> Vec<MarketBagItemCard> {
        let Some(ch) = &self.char_snap else {
            return Vec::new();
        };
        let mut out = Vec::new();

        for eq in ch.equipment.iter().filter(|e| !e.equipped) {
            let can_list = eq.grade.is_tradable() && eq.tradable && !eq.potential_active;
            let blocked_reason = if !eq.grade.is_tradable() || !eq.tradable {
                Some("戊/丁品系统绑定不可交易（仅丙/乙/甲品可上架交易行，可前往分解回收）".into())
            } else if eq.potential_active {
                Some("已激活潜能燃烧态装备不可上架交易行".into())
            } else {
                None
            };
            out.push(MarketBagItemCard {
                item_id: eq.item_id,
                category: "装备",
                name: eq.name.clone(),
                grade: eq.grade,
                tradable: eq.tradable && eq.grade.is_tradable(),
                can_list,
                frame_atlas_key: if eq.potential_active {
                    "ui:frame_potential_ignited.png"
                } else {
                    grade_frame_key(eq.grade)
                },
                badge_atlas_key: if can_list {
                    "ui:badge_tradable_aplus.png"
                } else {
                    "ui:badge_bound_cb.png"
                },
                blocked_reason,
                appearance_id: Some(eq.appearance_id.clone()),
            });
        }

        for art in ch.artifacts.iter().filter(|a| a.equipped_slot.is_none()) {
            let name = self
                .data
                .artifact(&art.artifact_id)
                .map(|s| s.name.clone())
                .unwrap_or_else(|| art.artifact_id.clone());
            let can_list = art.grade.is_tradable() && art.tradable;
            let blocked_reason = if !can_list {
                Some("戊/丁品法器系统绑定不可交易（仅丙/乙/甲品可上架交易行）".into())
            } else {
                None
            };
            out.push(MarketBagItemCard {
                item_id: art.item_id,
                category: "法器",
                name,
                grade: art.grade,
                tradable: can_list,
                can_list,
                frame_atlas_key: grade_frame_key(art.grade),
                badge_atlas_key: if can_list {
                    "ui:badge_tradable_aplus.png"
                } else {
                    "ui:badge_bound_cb.png"
                },
                blocked_reason, appearance_id: None,
            });
        }

        for pet in ch.pets.iter().filter(|p| p.loadout_slot.is_none()) {
            let can_list = pet.grade.is_tradable() && pet.tradable && !pet.burn_active;
            let blocked_reason = if pet.burn_active {
                Some("已开启燃魂燃烧的灵兽绑定锁定，不可上架交易行".into())
            } else if !can_list {
                Some("戊/丁品召唤兽系统绑定不可交易（仅丙/乙/甲品可上架交易行）".into())
            } else {
                None
            };
            out.push(MarketBagItemCard {
                item_id: pet.pet_id,
                category: "召唤兽",
                name: pet.name.clone(),
                grade: pet.grade,
                tradable: can_list,
                can_list,
                frame_atlas_key: grade_frame_key(pet.grade),
                badge_atlas_key: if can_list {
                    "ui:badge_tradable_aplus.png"
                } else {
                    "ui:badge_bound_cb.png"
                },
                blocked_reason, appearance_id: None,
            });
        }

        out
    }

    /// Client-side A+ redline guard before sending `ClientMsg::MarketListItem`.
    pub fn request_list_item(
        &mut self,
        item_id: u64,
        price_silver: u64,
    ) -> Result<ClientMsg, String> {
        if price_silver == 0 {
            return Err("上架银两售价必须大于 0".into());
        }
        let card = self
            .listable_bag_items()
            .into_iter()
            .find(|c| c.item_id == item_id)
            .ok_or("未在背包中找到该未装备物品")?;
        if !card.can_list {
            let reason = card
                .blocked_reason
                .unwrap_or_else(|| "仅丙/乙/甲品物品可上架交易行".into());
            self.feedback_banner = reason.clone();
            return Err(reason);
        }
        Ok(ClientMsg::MarketListItem {
            item_id,
            price_silver,
        })
    }

    pub fn request_buy_listing(&mut self, listing_id: u64) -> Result<ClientMsg, String> {
        let l = self
            .market_listings
            .iter()
            .find(|x| x.listing_id == listing_id)
            .ok_or("该交易行商品已下架或不存在")?;
        if self.self_char_id() == Some(l.seller_char_id) {
            return Err("不可购买自己上架的商品，请点击撤单".into());
        }
        if self.self_silver() < l.price_silver {
            return Err(format!(
                "银两不足：需要 {} 两，当前仅 {} 两",
                l.price_silver,
                self.self_silver()
            ));
        }
        Ok(ClientMsg::MarketBuy { listing_id })
    }

    pub fn request_cancel_listing(&self, listing_id: u64) -> Result<ClientMsg, String> {
        let l = self
            .market_listings
            .iter()
            .find(|x| x.listing_id == listing_id)
            .ok_or("未找到该挂单")?;
        if self.self_char_id() != Some(l.seller_char_id) {
            return Err("仅卖家本人可撤销挂单".into());
        }
        Ok(ClientMsg::MarketCancel { listing_id })
    }
}
