//! Pure-Rust (Native + WASM) `egui 0.36` Classic Shenwu / Menghuan In-Battle Command HUD:
//! - Top-Left: Hero Portrait + HP/MP/Rage + Active Front-Row Pet Dual Cards
//! - Top-Center: 99-Second Turn Countdown Medallion + Timeout Auto Random Basic Attack
//! - Battlefield: Projected Unit HP/Name Plates, NPC Gear Hover & Clickable Target Selection
//! - Right-Center: Vertical Command Rail (`法术 / 法器 / 药品 / 召唤 / 普攻 / 防御 / 保护 / 撤退`)
//! - Popover: Icon-Backed Skills, 10-slot Artifacts, 4-cat Medicines & 20-Carry Pet Summon Dialog

use game_data::{Grade, MedicineCategory, SkillKind};
use shared_proto::{AutoCombatPreset, CharSnapshot, ClientMsg, TurnCommand, UnitRef};

use crate::assets::catalog::AssetCatalog;
use crate::battle_scene::{BattleClientState, CommandTab};
use crate::ui::item_icon_cache::ItemIconCache;
use crate::ui::ui_battle_float_text::render_battle_floating_texts;
use crate::ui::ui_battle_capture::{
    can_use_capture_rail, render_capture_escrow_banner, render_capture_tool_drawer,
};
use crate::ui::ui_battle_summon::{
    render_shenwu_battle_summon_dialog_20x, render_top_left_battle_hero_card, self_pet_ref,
};
use crate::ui::ui_battle_target::{
    build_command_for_target, is_valid_target, pick_random_alive_enemy,
    render_battlefield_units_and_targeting, render_top_center_countdown, target_kind_from_hint,
    target_scope_badge, PendingBattleAction, PendingTargetKind,
};
use crate::ui::ui_battle_tooltip::{
    build_artifact_tooltip_model, build_skill_tooltip_model, render_artifact_hover_tooltip,
    render_skill_hover_tooltip, show_instant_widget_tooltip,
};
use crate::ui::ui_theme::{
    boxed_frame, grade_color, grade_seal_bg, paint_tex_tile, BG_CARD, BG_INSET, BORDER_GOLD,
    BORDER_SUBTLE, EMBER_HI, GOLD_HI, JADE_HI, TEXT_PRIMARY, TEXT_SECONDARY,
};

/// Classic right-inward horizontal inset (px from right edge) shifting the battle rail leftward into view.
pub fn battle_rail_right_inset(screen_width: f32) -> f32 {
    (screen_width * 0.115).clamp(76.0, 210.0)
}

/// Vertical offset from center placing the battle command rail cleanly beside the ally diagonal formation.
pub const BATTLE_RAIL_Y_OFFSET: f32 = -44.0;

/// Persistent UI state for the vertical battle command rail, targeting & summon dialog.
#[derive(Debug, Clone)]
pub struct BattleRailUiState {
    pub drawer_open: bool,
    pub drawer_tab: CommandTab,
    pub selected_summon_slot: Option<u8>,
    pub queued_hero_cmd: Option<TurnCommand>,
    pub pending_action: Option<PendingBattleAction>,
    pub last_turn_seen: u16,
    pub timeout_auto_fired_turn: Option<u16>,
    pub status_hint: String,
    pub exit_battle_requested: bool,
}

impl Default for BattleRailUiState {
    fn default() -> Self {
        Self {
            drawer_open: false,
            drawer_tab: CommandTab::Skills,
            selected_summon_slot: None,
            queued_hero_cmd: None,
            pending_action: None,
            last_turn_seen: 0,
            timeout_auto_fired_turn: None,
            status_hint: String::new(),
            exit_battle_requested: false,
        }
    }
}

impl BattleRailUiState {
    pub fn reset_for_new_battle(&mut self) {
        *self = Self::default();
    }

    fn sync_turn(&mut self, turn: u16) {
        if turn != self.last_turn_seen {
            self.last_turn_seen = turn;
            self.queued_hero_cmd = None;
            self.pending_action = None;
            self.drawer_open = false;
            self.timeout_auto_fired_turn = None;
            self.status_hint.clear();
        }
    }

    /// Enter manual target selection for Basic Attack (`普攻`, `Alt+A`).
    pub fn begin_basic_attack_targeting(&mut self, battle: &mut BattleClientState) {
        self.drawer_open = false;
        self.pending_action = Some(PendingBattleAction::BasicAttack);
        battle.set_hovered_skill(None);
        self.status_hint = "普通攻击：请点击战场中的敌方目标（右键 / Esc 取消）".into();
    }

    /// Enter manual target selection for Protect (`保护`, `Alt+T`).
    pub fn begin_protect_targeting(&mut self, battle: &mut BattleClientState) {
        self.drawer_open = false;
        self.pending_action = Some(PendingBattleAction::ProtectAlly);
        battle.set_hovered_skill(None);
        self.status_hint = "保护：请点击战场中的己方存活单位（右键 / Esc 取消）".into();
    }

    /// Cancel any active target-picking state; returns `true` if one was active.
    pub fn cancel_pending_action(&mut self, battle: &mut BattleClientState) -> bool {
        if self.pending_action.take().is_some() {
            battle.set_hovered_skill(None);
            self.status_hint = "已取消目标选择".into();
            true
        } else {
            false
        }
    }

    /// Toggle a specific battle drawer tab (`Skills | Artifacts | Medicines | SummonPets`).
    pub fn toggle_drawer_tab(&mut self, tab: CommandTab, battle: &mut BattleClientState) {
        self.pending_action = None;
        battle.set_hovered_skill(None);
        if self.drawer_open && self.drawer_tab == tab {
            self.drawer_open = false;
        } else {
            self.drawer_open = true;
            self.drawer_tab = tab;
        }
    }

    /// Commit a directly picked 3D battlefield target (`pick_battle_unit`) if awaiting target selection.
    pub fn try_commit_picked_target(
        &mut self,
        battle: &mut BattleClientState,
        uref: UnitRef,
        outbound: &mut Vec<ClientMsg>,
    ) -> bool {
        let Some(act) = self.pending_action.clone() else {
            return false;
        };
        if !is_valid_target(battle, act.target_kind(), uref) {
            self.status_hint = format!("目标无效：请选择{}", act.target_kind().zh_prompt());
            return false;
        }
        self.pending_action = None;
        battle.set_hovered_skill(None);
        battle.selected_target = Some(uref);
        let cmd = build_command_for_target(&act, uref);
        commit_turn_action(self, battle, cmd, outbound);
        true
    }
}

fn has_alive_self_pet(state: &BattleClientState) -> bool {
    let Some(pref) = self_pet_ref(state) else {
        return false;
    };
    state
        .snapshot
        .as_ref()
        .is_some_and(|s| s.units.iter().any(|u| u.unit_ref == pref && u.alive))
}

pub(crate) fn commit_turn_action(
    ui_state: &mut BattleRailUiState,
    battle: &mut BattleClientState,
    cmd: TurnCommand,
    outbound: &mut Vec<ClientMsg>,
) {
    let pet_alive = has_alive_self_pet(battle);
    if ui_state.queued_hero_cmd.is_none() {
        let immediate =
            !pet_alive || matches!(cmd, TurnCommand::SummonPet { .. } | TurnCommand::Retreat);
        if immediate {
            match battle.submit_command(cmd, None) {
                Ok(msg) => {
                    outbound.push(msg);
                    ui_state.drawer_open = false;
                    ui_state.pending_action = None;
                    ui_state.status_hint = "指令已提交，等待回合结算…".into();
                }
                Err(e) => ui_state.status_hint = e,
            }
        } else {
            ui_state.queued_hero_cmd = Some(cmd);
            ui_state.drawer_open = false;
            ui_state.pending_action = None;
            if let Some(pref) = self_pet_ref(battle) {
                battle.active_command_unit = Some(pref);
            }
            ui_state.status_hint = "人物指令已就绪，请为前排召唤兽下达指令".into();
        }
    } else if let Some(hero_cmd) = ui_state.queued_hero_cmd.take() {
        match battle.submit_command(hero_cmd, Some(cmd)) {
            Ok(msg) => {
                outbound.push(msg);
                ui_state.drawer_open = false;
                ui_state.pending_action = None;
                battle.active_command_unit = Some(battle.self_unit_ref);
                ui_state.status_hint = "人物与灵兽指令已提交！".into();
            }
            Err(e) => ui_state.status_hint = e,
        }
    }
}

fn skill_kind_grade(kind: SkillKind) -> Grade {
    match kind {
        SkillKind::Seal | SkillKind::Debuff => Grade::Yi,
        SkillKind::Heal | SkillKind::Cleanse | SkillKind::Revive => Grade::Bing,
        SkillKind::Buff | SkillKind::CounterStance => Grade::Ding,
        _ => Grade::Jia,
    }
}

fn skill_kind_short(kind: SkillKind) -> &'static str {
    match kind {
        SkillKind::PhysicalAttack => "剑",
        SkillKind::MagicAttack => "法",
        SkillKind::Seal => "封",
        SkillKind::Debuff => "咒",
        SkillKind::Heal => "疗",
        SkillKind::Cleanse => "净",
        SkillKind::Revive => "复",
        SkillKind::Buff => "增",
        SkillKind::CounterStance => "御",
        SkillKind::ChargeUp => "蓄",
    }
}

fn medicine_icon_asset(category: MedicineCategory) -> &'static str {
    match category {
        MedicineCategory::HealHp => "item_med_heal",
        MedicineCategory::RestoreMp => "item_med_mp",
        MedicineCategory::CleanseSeal => "item_med_cleanse_seal",
        MedicineCategory::CleanseDebuff => "item_med_cleanse_debuff",
    }
}

fn fire_timeout_random_basic_attack(
    ui_state: &mut BattleRailUiState,
    battle: &mut BattleClientState,
    turn: u16,
    outbound: &mut Vec<ClientMsg>,
) {
    ui_state.timeout_auto_fired_turn = Some(turn);
    ui_state.pending_action = None;
    ui_state.drawer_open = false;
    battle.set_hovered_skill(None);

    let hero_cmd = ui_state.queued_hero_cmd.take().unwrap_or_else(|| {
        pick_random_alive_enemy(battle, 0x11)
            .map(|target| TurnCommand::BasicAttack { target })
            .unwrap_or(TurnCommand::Defend)
    });
    let pet_cmd = if has_alive_self_pet(battle) {
        Some(
            pick_random_alive_enemy(battle, 0x22)
                .map(|target| TurnCommand::BasicAttack { target })
                .unwrap_or(TurnCommand::Defend),
        )
    } else {
        None
    };

    match battle.submit_command(hero_cmd, pet_cmd) {
        Ok(msg) => {
            outbound.push(msg);
            battle.active_command_unit = Some(battle.self_unit_ref);
            ui_state.status_hint = "决策超时（99s），已自动随机普通攻击！".into();
        }
        Err(e) => ui_state.status_hint = e,
    }
}

/// Backward-compatible pure-Rust battle HUD entry point (used by unit tests).
pub fn show_battle_rust_hud<F>(
    ctx: &egui::Context,
    battle: &mut BattleClientState,
    ui_state: &mut BattleRailUiState,
    icon_lookup: F,
    outbound: &mut Vec<ClientMsg>,
) where
    F: FnMut(&str, Grade, u32) -> Option<egui::TextureId>,
{
    show_battle_rust_hud_with_assets(ctx, battle, ui_state, icon_lookup, None, None, None, outbound);
}

/// Full-featured Shenwu / Menghuan Battle HUD with VFX skill icons, target picking, 99s timer & portrait.
#[allow(clippy::too_many_arguments)]
pub fn show_battle_rust_hud_with_assets<F>(
    ctx: &egui::Context,
    battle: &mut BattleClientState,
    ui_state: &mut BattleRailUiState,
    mut icon_lookup: F,
    catalog: Option<&AssetCatalog>,
    icon_cache: Option<&mut ItemIconCache>,
    char_snap: Option<&CharSnapshot>,
    outbound: &mut Vec<ClientMsg>,
) where
    F: FnMut(&str, Grade, u32) -> Option<egui::TextureId>,
{
    show_battle_rust_hud_impl(ctx, battle, ui_state, &mut icon_lookup, catalog, icon_cache, char_snap, outbound);
}

#[allow(clippy::too_many_arguments)]
fn show_battle_rust_hud_impl(
    ctx: &egui::Context,
    battle: &mut BattleClientState,
    ui_state: &mut BattleRailUiState,
    icon_lookup: &mut dyn FnMut(&str, Grade, u32) -> Option<egui::TextureId>,
    catalog: Option<&AssetCatalog>,
    mut icon_cache: Option<&mut ItemIconCache>,
    char_snap: Option<&CharSnapshot>,
    outbound: &mut Vec<ClientMsg>,
) {
    let Some(turn) = battle.snapshot.as_ref().map(|s| s.turn) else {
        return;
    };
    ui_state.sync_turn(turn);

    let playing = battle.is_playing_events() || battle.has_pending_turn_transition();
    let submitted = battle.submitted_turn == Some(turn);
    let locked = playing || submitted || battle.settlement.is_some();
    let pet_phase = ui_state.queued_hero_cmd.is_some();
    let self_downed = battle.self_unit().is_some_and(|u| !u.alive);
    let is_pvp = battle.is_pvp_battle();

    // 0. Automatic Random Basic Attack when 99s decision countdown expires!
    if !locked && battle.turn_countdown_secs <= 0.0 && ui_state.timeout_auto_fired_turn != Some(turn) {
        fire_timeout_random_basic_attack(ui_state, battle, turn, outbound);
        return;
    }

    // Right-click cancels active target selection immediately (classic Shenwu feel)
    if ui_state.pending_action.is_some() && ctx.input(|i| i.pointer.secondary_clicked()) {
        ui_state.cancel_pending_action(battle);
    }

    let mut chosen_cmd: Option<TurnCommand> = None;

    // 1. Top-Center 99-Second Turn Countdown Medallion & Targeting Banner
    let top_action = render_top_center_countdown(
        ctx,
        battle,
        ui_state.pending_action.as_ref(),
        pet_phase,
        playing,
        submitted,
    );
    if top_action.cancel_targeting {
        ui_state.cancel_pending_action(battle);
    }
    if top_action.cancel_auto_combat {
        outbound.push(battle.set_auto_combat(AutoCombatPreset::Manual));
    }

    // 1b. Hourly Bing+ Victory-Escrow Reminder Banner (if any wild summon is escrowed)
    render_capture_escrow_banner(ctx, battle);

    // 2. Projected Unit Overhead Plates, NPC Gear Hover & Clickable Target Selection
    if let Some(picked_ref) =
        render_battlefield_units_and_targeting(ctx, battle, ui_state.pending_action.as_ref(), locked)
    {
        if let Some(act) = ui_state.pending_action.take() {
            battle.set_hovered_skill(None);
            chosen_cmd = Some(build_command_for_target(&act, picked_ref));
        }
    }

    // 2b. Guofeng Calligraphy Floating Combat Texts (Crit 1.45×, ShieldBreak, Heal, Status)
    render_battle_floating_texts(ctx, battle);

    // 3. Top-Left Hero Portrait + HP/MP/Rage + Active Front-Row Pet Card
    render_top_left_battle_hero_card(
        ctx,
        battle,
        &ui_state.status_hint,
        catalog,
        icon_cache.as_deref_mut(),
        char_snap,
    );

    // 4. Right-Inward Vertical Battle Command Rail (hidden after command submission, during playback, or while aiming!)
    let screen_w = ctx.content_rect().width().max(320.0);
    let rail_right_inset = battle_rail_right_inset(screen_w);
    let attacking_pending = matches!(ui_state.pending_action, Some(PendingBattleAction::BasicAttack));
    let protect_pending = matches!(ui_state.pending_action, Some(PendingBattleAction::ProtectAlly));
    if !locked && ui_state.pending_action.is_none() {
    egui::Window::new("mh_battle_rail")
        .id(egui::Id::new("mh_battle_rail"))
        .title_bar(false)
        .anchor(egui::Align2::RIGHT_CENTER, egui::vec2(-rail_right_inset, BATTLE_RAIL_Y_OFFSET))
        .collapsible(false)
        .resizable(false)
        .frame(
            egui::Frame::window(ctx.style_of(egui::Theme::Dark).as_ref())
                .fill(egui::Color32::from_rgba_unmultiplied(12, 18, 34, 232))
                .stroke(egui::Stroke::new(1.4, BORDER_GOLD))
                .corner_radius(egui::CornerRadius::same(8))
                .inner_margin(egui::Margin::symmetric(8, 8)),
        )
        .show(ctx, |ui| {
            ui.set_width(92.0);
            let phase_lbl = if pet_phase {
                ("[灵兽]", JADE_HI)
            } else if self_downed {
                ("[倒地预选]", EMBER_HI)
            } else {
                ("[人物]", GOLD_HI)
            };
            ui.vertical_centered(|ui| {
                ui.colored_label(phase_lbl.1, egui::RichText::new(phase_lbl.0).strong().size(11.5));
                ui.separator();

                let rail_btn = |ui: &mut egui::Ui, label: &str, tip: &str, active: bool, enabled: bool| -> bool {
                    let fill = if active {
                        egui::Color32::from_rgba_unmultiplied(78, 56, 20, 235)
                    } else {
                        egui::Color32::from_rgba_unmultiplied(20, 29, 48, 224)
                    };
                    let stroke = if active {
                        egui::Stroke::new(1.3, GOLD_HI)
                    } else {
                        egui::Stroke::new(0.9, BORDER_GOLD.linear_multiply(0.58))
                    };
                    let text = if active {
                        egui::RichText::new(label).size(12.0).color(GOLD_HI).strong()
                    } else {
                        egui::RichText::new(label).size(12.0).color(TEXT_PRIMARY)
                    };
                    let btn = egui::Button::new(text)
                        .fill(fill)
                        .stroke(stroke)
                        .corner_radius(egui::CornerRadius::same(5))
                        .min_size(egui::vec2(84.0, 26.0));
                    ui.add_enabled(enabled, btn)
                        .on_hover_text(tip)
                        .clicked()
                };

                if rail_btn(ui, if pet_phase { "宠技" } else { "法术" }, "选择法术 (Alt+W / Alt+Q)", ui_state.drawer_open && ui_state.drawer_tab == CommandTab::Skills, !locked) {
                    ui_state.toggle_drawer_tab(CommandTab::Skills, battle);
                }
                if !pet_phase && rail_btn(ui, "法器", "战术法器 (Alt+F)", ui_state.drawer_open && ui_state.drawer_tab == CommandTab::Artifacts, !locked) {
                    ui_state.toggle_drawer_tab(CommandTab::Artifacts, battle);
                }
                if rail_btn(ui, "药品", "战备药品 (Alt+E)", ui_state.drawer_open && ui_state.drawer_tab == CommandTab::Medicines, !locked) {
                    ui_state.toggle_drawer_tab(CommandTab::Medicines, battle);
                }
                if !pet_phase && rail_btn(ui, "召唤", "召唤灵兽 (Alt+R)", ui_state.drawer_open && ui_state.drawer_tab == CommandTab::SummonPets, !locked) {
                    ui_state.toggle_drawer_tab(CommandTab::SummonPets, battle);
                }
                if !pet_phase {
                    let capture_avail = can_use_capture_rail(battle);
                    let cap_active = (ui_state.drawer_open && ui_state.drawer_tab == CommandTab::Capture)
                        || matches!(ui_state.pending_action, Some(PendingBattleAction::CapturePet { .. }));
                    let cap_tip = if capture_avail {
                        "捕捉野生召唤兽（选择捕灵器具并查看实时捕获率）"
                    } else {
                        "仅万灵栖境战斗且场上有存活野生可捕召唤兽时可用"
                    };
                    if rail_btn(ui, "捕捉", cap_tip, cap_active, !locked && capture_avail) {
                        ui_state.toggle_drawer_tab(CommandTab::Capture, battle);
                    }
                }
                ui.separator();
                if rail_btn(ui, if pet_phase { "攻击" } else { "普攻" }, "普通攻击：点击后再选敌方目标 (Alt+A)", attacking_pending, !locked) {
                    if attacking_pending {
                        ui_state.cancel_pending_action(battle);
                    } else {
                        ui_state.begin_basic_attack_targeting(battle);
                    }
                }
                if rail_btn(ui, "防御", "本回合防御减伤 (Alt+D)", false, !locked) {
                    ui_state.pending_action = None;
                    battle.set_hovered_skill(None);
                    chosen_cmd = Some(TurnCommand::Defend);
                }
                if rail_btn(ui, "保护", "保护己方目标 (Alt+T)", protect_pending, !locked) {
                    if protect_pending {
                        ui_state.cancel_pending_action(battle);
                    } else {
                        ui_state.begin_protect_targeting(battle);
                    }
                }
                if pet_phase {
                    if rail_btn(ui, "< 改人", "撤回人物指令重新下达", false, !locked) {
                        ui_state.queued_hero_cmd = None;
                        ui_state.pending_action = None;
                        battle.set_hovered_skill(None);
                        battle.active_command_unit = Some(battle.self_unit_ref);
                        ui_state.status_hint = "已撤回人物指令，可重新选择".into();
                    }
                } else if !is_pvp && rail_btn(ui, "撤退", "退出当前战斗", false, !locked) {
                    chosen_cmd = Some(TurnCommand::Retreat);
                }
                ui.separator();
                let is_auto = battle.auto_preset != AutoCombatPreset::Manual;
                if rail_btn(ui, if is_auto { "取消自动" } else { "自动" }, "切换自动战斗 (Alt+Z)", is_auto, true) {
                    let next = if is_auto { AutoCombatPreset::Manual } else { AutoCombatPreset::Balanced };
                    outbound.push(battle.set_auto_combat(next));
                }
            });
        });
    }

    // 5. Floating Sub-Panel Popover anchored LEFT of the shifted Command Rail
    if ui_state.drawer_open && !locked {
        let title = match ui_state.drawer_tab {
            CommandTab::Skills if pet_phase => "[灵兽] 召唤兽主动技（点选后指定目标）",
            CommandTab::Skills => "[法术] 门派法术（点选后指定释放目标）",
            CommandTab::Artifacts => "「器」十槽战术法器",
            CommandTab::Medicines => "[药品] 战备药品（单场限 10 次）",
            CommandTab::SummonPets => "[召唤] 召唤兽出战（最多携带 20 只 · 单场限召 5 只）",
            CommandTab::Capture => "[捕捉] 捕灵器具与实时捕获率预览",
            CommandTab::QuickActions => "[指令] 快捷指令",
        };
        let mut open_flag = ui_state.drawer_open;
        let acting_ref = if pet_phase {
            self_pet_ref(battle).unwrap_or(battle.self_unit_ref)
        } else {
            battle.self_unit_ref
        };
        let ally_target = Some(battle.self_unit_ref);
        let default_enemy = battle.selected_target.or_else(|| battle.default_enemy_target());

        let drawer_right_offset = (rail_right_inset + 102.0).min((screen_w - 504.0).max(102.0));
        egui::Window::new(title)
            .id(egui::Id::new("mh_battle_drawer"))
            .open(&mut open_flag)
            .anchor(egui::Align2::RIGHT_CENTER, egui::vec2(-drawer_right_offset, BATTLE_RAIL_Y_OFFSET))
            .collapsible(false)
            .resizable(false)
            .default_width(492.0)
            .frame(egui::Frame::window(ctx.style_of(egui::Theme::Dark).as_ref()).stroke(egui::Stroke::new(1.2, BORDER_GOLD)))
            .show(ctx, |ui| {
                ui.set_min_width(472.0);
                match ui_state.drawer_tab {
                    CommandTab::Skills => {
                        let actor_downed = !pet_phase && self_downed;
                        if actor_downed {
                            ui.colored_label(EMBER_HI, egui::RichText::new("人物已倒地，可预选法术：若本回合被拉起将自动施放").size(10.5));
                            ui.add_space(3.0);
                        }
                        let skills = battle.skill_buttons_for_unit(acting_ref);
                        if skills.is_empty() {
                            ui.colored_label(TEXT_SECONDARY, "当前单位无可用主动技能，可直接普攻或防御。");
                        } else {
                            let mut hovered_any = false;
                            egui::Grid::new("mh_bsk_grid").num_columns(2).spacing([7.0, 6.0]).show(ui, |ui| {
                                for (i, sk) in skills.iter().enumerate() {
                                    let g = skill_kind_grade(sk.kind);
                                    let scope_lbl = target_scope_badge(&sk.target_hint);
                                    let needs_target = target_kind_from_hint(&sk.target_hint);
                                    let frame_stroke = if sk.enabled { grade_color(g).linear_multiply(0.85) } else { BORDER_SUBTLE };
                                    let resp = boxed_frame(if sk.enabled { BG_CARD } else { BG_INSET }, frame_stroke, 1.0, 6, 6, 5)
                                        .show(ui, |ui| {
                                            ui.style_mut().interaction.selectable_labels = false;
                                            ui.set_min_size(egui::vec2(222.0, 42.0));
                                            ui.horizontal(|ui| {
                                                let (ir, _) = ui.allocate_exact_size(egui::vec2(36.0, 36.0), egui::Sense::empty());
                                                let tid = match (icon_cache.as_deref_mut(), catalog) {
                                                    (Some(c), Some(cat)) => c.ensure_skill_badge_by_id(ui.ctx(), cat, &sk.skill_id, &sk.vfx_asset_id, sk.kind, 72),
                                                    _ => icon_lookup(&sk.vfx_asset_id, g, 48),
                                                };
                                                paint_tex_tile(ui.painter(), ir, tid, grade_seal_bg(g), frame_stroke, 5.0, skill_kind_short(sk.kind), 15.0, grade_color(g));

                                                ui.vertical(|ui| {
                                                    ui.horizontal(|ui| {
                                                        ui.label(egui::RichText::new(&sk.name).size(12.0).strong().color(if sk.enabled { TEXT_PRIMARY } else { TEXT_SECONDARY }));
                                                        ui.label(egui::RichText::new(format!("[{scope_lbl}]")).size(9.5).color(if needs_target.is_some() { GOLD_HI } else { JADE_HI }));
                                                    });
                                                    ui.label(egui::RichText::new(format!("消耗 {} MP · {}目标", sk.mp_cost, sk.max_targets)).size(10.0).color(TEXT_SECONDARY));
                                                });
                                            });
                                        })
                                        .response
                                        .interact(if sk.enabled { egui::Sense::click() } else { egui::Sense::hover() });
                                    if resp.hovered() {
                                        ui.painter().rect_stroke(resp.rect, 6.0, egui::Stroke::new(1.4, GOLD_HI), egui::StrokeKind::Inside);
                                        let tip_model = build_skill_tooltip_model(sk, actor_downed);
                                        show_instant_widget_tooltip(&resp, 292.0, |tip_ui| render_skill_hover_tooltip(tip_ui, &tip_model));
                                        if sk.enabled {
                                            hovered_any = true;
                                            battle.set_hovered_skill(Some(sk.skill_id.clone()));
                                        }
                                    }
                                    if resp.clicked() && sk.enabled {
                                        if let Some(tk) = needs_target {
                                            ui_state.pending_action = Some(PendingBattleAction::UseSkill {
                                                skill_id: sk.skill_id.clone(),
                                                skill_name: sk.name.clone(),
                                                target_kind: tk,
                                            });
                                            ui_state.drawer_open = false;
                                            battle.set_hovered_skill(Some(sk.skill_id.clone()));
                                            ui_state.status_hint = format!("已选【{}】：请点击{}", sk.name, tk.zh_prompt());
                                        } else {
                                            let immediate_t = if sk.target_hint.contains("Self") || sk.target_hint.contains("Ally") {
                                                Some(acting_ref)
                                            } else {
                                                default_enemy
                                            };
                                            if let Some(t) = immediate_t {
                                                battle.set_hovered_skill(None);
                                                chosen_cmd = Some(TurnCommand::UseSkill { skill_id: sk.skill_id.clone(), target: t });
                                            }
                                        }
                                    }
                                    if i % 2 == 1 {
                                        ui.end_row();
                                    }
                                }
                            });
                            if !hovered_any && ui_state.pending_action.is_none() {
                                battle.set_hovered_skill(None);
                            }
                        }
                    }
                    CommandTab::Artifacts => {
                        if self_downed {
                            ui.colored_label(EMBER_HI, egui::RichText::new("人物已倒地，可预选法器：若本回合被拉起将自动祭出").size(10.5));
                            ui.add_space(3.0);
                        }
                        let arts = battle.artifact_dock_buttons();
                        if arts.is_empty() {
                            ui.colored_label(TEXT_SECONDARY, "尚未装配战术法器，可在养成面板装配后使用。");
                        } else {
                            egui::Grid::new("mh_bart_grid").num_columns(2).spacing([6.0, 5.0]).show(ui, |ui| {
                                for (i, art) in arts.iter().enumerate() {
                                    let spec = battle.data.artifact(&art.artifact_id);
                                    let hint = spec.map(|s| format!("{:?}", s.target)).unwrap_or_else(|| "EnemySingle".into());
                                    let needs_t = target_kind_from_hint(&hint);
                                    let a_stroke = if art.enabled { grade_color(art.grade) } else { BORDER_SUBTLE };
                                    let resp = boxed_frame(if art.enabled { BG_CARD } else { BG_INSET }, a_stroke, 0.9, 5, 5, 4)
                                        .show(ui, |ui| {
                                            ui.style_mut().interaction.selectable_labels = false;
                                            ui.set_min_size(egui::vec2(222.0, 34.0));
                                            ui.horizontal(|ui| {
                                                let (ir, _) = ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::empty());
                                                let tid = match (icon_cache.as_deref_mut(), catalog) {
                                                    (Some(c), Some(cat)) => c.ensure_asset_icon(ui.ctx(), cat, &art.asset_id, art.grade, 56),
                                                    _ => None,
                                                };
                                                paint_tex_tile(ui.painter(), ir, tid, grade_seal_bg(art.grade), a_stroke, 4.0, "", 10.0, a_stroke);
                                                ui.vertical(|ui| {
                                                    ui.label(egui::RichText::new(format!("槽{} {}", art.slot_idx + 1, art.name)).size(11.0).color(if art.enabled { grade_color(art.grade) } else { TEXT_SECONDARY }));
                                                    ui.label(egui::RichText::new(format!("怒{} · 充{}/{}", art.rage_cost, art.charges, art.max_charges)).size(9.5).color(TEXT_SECONDARY));
                                                });
                                            });
                                        })
                                        .response
                                        .interact(if art.enabled { egui::Sense::click() } else { egui::Sense::hover() });
                                    if resp.hovered() {
                                        ui.painter().rect_stroke(resp.rect, 5.0, egui::Stroke::new(1.4, GOLD_HI), egui::StrokeKind::Inside);
                                        let tip_model = build_artifact_tooltip_model(art, spec, self_downed);
                                        show_instant_widget_tooltip(&resp, 296.0, |tip_ui| render_artifact_hover_tooltip(tip_ui, &tip_model));
                                    }
                                    if resp.clicked() && art.enabled {
                                        if let Some(tk) = needs_t {
                                            ui_state.pending_action = Some(PendingBattleAction::UseArtifact { slot_idx: art.slot_idx, name: art.name.clone(), target_kind: tk });
                                            ui_state.drawer_open = false;
                                            ui_state.status_hint = format!("法器【{}】：请点击{}", art.name, tk.zh_prompt());
                                        } else if let Some(t) = if hint.contains("Ally") || hint.contains("Self") { ally_target } else { default_enemy } {
                                            chosen_cmd = Some(TurnCommand::UseArtifact { artifact_slot: art.slot_idx, target: t });
                                        }
                                    }
                                    if i % 2 == 1 {
                                        ui.end_row();
                                    }
                                }
                            });
                        }
                    }
                    CommandTab::Medicines => {
                        let meds = battle.medicine_buttons(ally_target);
                        let used = battle.self_unit().map(|u| u.medicines_used).unwrap_or(0);
                        ui.colored_label(TEXT_SECONDARY, format!("单场已用药 {used}/10 · 同回合第 3 药起触发阶梯药抗"));
                        ui.add_space(4.0);
                        egui::ScrollArea::vertical().id_salt("mh_bmed_scroll").max_height(240.0).show(ui, |ui| {
                            for med in &meds {
                                let warn = if med.next_resistance_pct > 0 { format!(" [药抗-{}%]", med.next_resistance_pct) } else { String::new() };
                                let tk = if med.medicine_id.contains("revive") { PendingTargetKind::AllyDead } else { PendingTargetKind::AllyAlive };
                                let m_stroke = if med.enabled { grade_color(med.grade) } else { BORDER_SUBTLE };
                                let resp = boxed_frame(if med.enabled { BG_CARD } else { BG_INSET }, m_stroke, 0.9, 5, 6, 4)
                                    .show(ui, |ui| {
                                        ui.style_mut().interaction.selectable_labels = false;
                                        ui.set_min_width(440.0);
                                        ui.horizontal(|ui| {
                                            let (ir, _) = ui.allocate_exact_size(egui::vec2(26.0, 26.0), egui::Sense::empty());
                                            let tid = match (icon_cache.as_deref_mut(), catalog) {
                                                (Some(c), Some(cat)) => c.ensure_asset_icon(ui.ctx(), cat, medicine_icon_asset(med.category), med.grade, 52),
                                                _ => None,
                                            };
                                            paint_tex_tile(ui.painter(), ir, tid, grade_seal_bg(med.grade), m_stroke, 4.0, "", 10.0, m_stroke);
                                            ui.label(egui::RichText::new(format!("[{}] {} ×{}{warn}", med.grade.zh_title(), med.name, med.count)).size(11.5).color(if med.enabled { grade_color(med.grade) } else { TEXT_SECONDARY }));
                                        });
                                    })
                                    .response
                                    .interact(if med.enabled { egui::Sense::click() } else { egui::Sense::hover() });
                                if resp.on_hover_text(med.disabled_reason.as_deref().unwrap_or("点击后选择己方用药目标")).clicked() && med.enabled {
                                    ui_state.pending_action = Some(PendingBattleAction::UseMedicine { medicine_id: med.medicine_id.clone(), name: med.name.clone(), target_kind: tk });
                                    ui_state.drawer_open = false;
                                    ui_state.status_hint = format!("药品【{}】：请点击{}", med.name, tk.zh_prompt());
                                }
                                ui.add_space(3.0);
                            }
                        });
                    }
                    CommandTab::SummonPets => {
                        let pets = battle.pet_summon_buttons();
                        if let Some(slot) = render_shenwu_battle_summon_dialog_20x(ui, battle, &mut ui_state.selected_summon_slot, &pets, catalog, icon_cache.as_deref_mut(), icon_lookup) {
                            chosen_cmd = Some(TurnCommand::SummonPet { loadout_slot: slot });
                        }
                    }
                    CommandTab::Capture => {
                        if let Some((tool_id, tool_name)) = render_capture_tool_drawer(
                            ui,
                            battle,
                            char_snap,
                            catalog,
                            icon_cache,
                        ) {
                            ui_state.pending_action = Some(PendingBattleAction::CapturePet {
                                tool_item_def_id: tool_id,
                                tool_name: tool_name.clone(),
                            });
                            ui_state.drawer_open = false;
                            battle.set_hovered_skill(None);
                            ui_state.status_hint = format!("已选【{tool_name}】：请点击敌方野生可捕召唤兽（右键/Esc 取消）");
                        }
                    }
                    CommandTab::QuickActions => {}
                }
            });
        ui_state.drawer_open = open_flag;
    }

    // 6. Pure-Rust Battle Settlement Modal (shown once final turn playback finishes)
    if !playing {
        if let Some(ref setl) = battle.settlement {
            egui::Window::new(if setl.self_won { "斩道得胜 · 战局结算" } else { "虽败犹荣 · 战局结算" })
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .collapsible(false)
                .resizable(false)
                .default_width(380.0)
                .frame(egui::Frame::window(ctx.style_of(egui::Theme::Dark).as_ref()).stroke(egui::Stroke::new(1.5, BORDER_GOLD)))
                .show(ctx, |ui| {
                    ui.colored_label(
                        if setl.self_won { GOLD_HI } else { TEXT_SECONDARY },
                        egui::RichText::new(format!(
                            "历时 {} 回合 · 攻击 {} 次 · 治疗 {} 次 · 法器 {} 次",
                            setl.total_turns, setl.total_damage_events, setl.total_heal_events, setl.total_artifacts_cast
                        ))
                        .size(12.0),
                    );
                    ui.separator();
                    if setl.rewards_summary.is_empty() {
                        ui.label("本场切磋无额外战利品。");
                    } else {
                        for line in &setl.rewards_summary {
                            crate::ui::ui_battle_tier_hud::render_reward_line_highlighted(ui, line);
                        }
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let exit_btn = egui::Button::new(egui::RichText::new("返回仙城").strong().color(GOLD_HI))
                            .min_size(egui::vec2(160.0, 30.0));
                        if ui.add(exit_btn).clicked() {
                            ui_state.exit_battle_requested = true;
                        }
                    });
                });
        }
    }

    if let Some(cmd) = chosen_cmd {
        commit_turn_action(ui_state, battle, cmd, outbound);
        if battle.submitted_turn == Some(turn) {
            ctx.request_repaint();
        }
    }
}
