//! Pure-Rust (Native + WASM) `egui 0.36` Classic Shenwu / Menghuan In-Battle Command HUD:
//! - Right-center vertical command rail (`法术 / 法器 / 药品 / 召唤 / 普攻 / 防御 / 保护 / 撤退`)
//! - Translucent popover anchored left of rail (Skills, 10-slot Artifacts, 4-cat Medicines,
//!   and 2-Column 20-Carry / 5-Battle-Summon Pet Dialog via `ui_battle_summon`)

use game_data::Grade;
use shared_proto::{AutoCombatPreset, ClientMsg, TurnCommand};

use crate::battle_scene::{BattleClientState, CommandTab};
use crate::ui::ui_battle_summon::{
    render_bottom_right_duo_cards, render_shenwu_battle_summon_dialog, self_pet_ref,
};
use crate::ui::ui_theme::{BORDER_GOLD, GOLD_HI, JADE_HI, SAFE_HI, TEXT_SECONDARY};

/// Persistent UI state for the Shenwu / Menghuan vertical battle command rail & summon dialog.
#[derive(Debug, Clone)]
pub struct BattleRailUiState {
    pub drawer_open: bool,
    pub drawer_tab: CommandTab,
    pub selected_summon_slot: Option<u8>,
    pub queued_hero_cmd: Option<TurnCommand>,
    pub last_turn_seen: u16,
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
            last_turn_seen: 0,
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
            self.drawer_open = false;
            self.status_hint.clear();
        }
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

fn commit_turn_action(
    ui_state: &mut BattleRailUiState,
    battle: &mut BattleClientState,
    cmd: TurnCommand,
    outbound: &mut Vec<ClientMsg>,
) {
    let pet_alive = has_alive_self_pet(battle);
    if ui_state.queued_hero_cmd.is_none() {
        let immediate = !pet_alive || matches!(cmd, TurnCommand::SummonPet { .. } | TurnCommand::Retreat);
        if immediate {
            match battle.submit_command(cmd, None) {
                Ok(msg) => {
                    outbound.push(msg);
                    ui_state.drawer_open = false;
                    ui_state.status_hint = "指令已提交，等待回合结算…".into();
                }
                Err(e) => ui_state.status_hint = e,
            }
        } else {
            ui_state.queued_hero_cmd = Some(cmd);
            ui_state.drawer_open = false;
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
                battle.active_command_unit = Some(battle.self_unit_ref);
                ui_state.status_hint = "人物与灵兽指令已提交！".into();
            }
            Err(e) => ui_state.status_hint = e,
        }
    }
}

fn toggle_tab(ui_state: &mut BattleRailUiState, tab: CommandTab) {
    if ui_state.drawer_open && ui_state.drawer_tab == tab {
        ui_state.drawer_open = false;
    } else {
        ui_state.drawer_open = true;
        ui_state.drawer_tab = tab;
    }
}

/// Render the Shenwu / Menghuan pure-Rust battle command rail, popover & bottom-right status cards.
pub fn show_battle_rust_hud<F>(
    ctx: &egui::Context,
    battle: &mut BattleClientState,
    ui_state: &mut BattleRailUiState,
    mut icon_lookup: F,
    outbound: &mut Vec<ClientMsg>,
) where
    F: FnMut(&str, Grade, u32) -> Option<egui::TextureId>,
{
    let Some(turn) = battle.snapshot.as_ref().map(|s| s.turn) else {
        return;
    };
    ui_state.sync_turn(turn);

    let playing = battle.is_playing_events();
    let submitted = battle.submitted_turn == Some(turn);
    let locked = playing || submitted || battle.settlement.is_some();
    let pet_phase = ui_state.queued_hero_cmd.is_some();
    let is_pvp = battle.is_pvp_battle();
    let target = battle.selected_target.or_else(|| battle.default_enemy_target());
    let ally_target = Some(battle.self_unit_ref);
    let mut chosen_cmd: Option<TurnCommand> = None;

    // 1. Right-Center Vertical Shenwu / Menghuan Command Rail
    egui::Window::new("mh_battle_rail")
        .title_bar(false)
        .anchor(egui::Align2::RIGHT_CENTER, egui::vec2(-10.0, -18.0))
        .collapsible(false)
        .resizable(false)
        .frame(egui::Frame::window(ctx.style_of(egui::Theme::Dark).as_ref()).stroke(egui::Stroke::new(1.2, BORDER_GOLD)))
        .show(ctx, |ui| {
            ui.set_width(78.0);
            let phase_lbl = if playing {
                ("演出中", GOLD_HI)
            } else if submitted {
                ("已提交", SAFE_HI)
            } else if pet_phase {
                ("[灵兽]", JADE_HI)
            } else {
                ("[人物]", GOLD_HI)
            };
            ui.vertical_centered(|ui| {
                ui.colored_label(phase_lbl.1, egui::RichText::new(phase_lbl.0).strong().size(11.5));
                ui.separator();

                let rail_btn = |ui: &mut egui::Ui, label: &str, active: bool, enabled: bool| -> bool {
                    let text = if active {
                        egui::RichText::new(label).color(GOLD_HI).strong()
                    } else {
                        egui::RichText::new(label)
                    };
                    ui.add_enabled(enabled, egui::Button::new(text).min_size(egui::vec2(68.0, 26.0))).clicked()
                };

                if rail_btn(ui, if pet_phase { "宠技" } else { "法术" }, ui_state.drawer_open && ui_state.drawer_tab == CommandTab::Skills, !locked) {
                    toggle_tab(ui_state, CommandTab::Skills);
                }
                if !pet_phase && rail_btn(ui, "法器", ui_state.drawer_open && ui_state.drawer_tab == CommandTab::Artifacts, !locked) {
                    toggle_tab(ui_state, CommandTab::Artifacts);
                }
                if rail_btn(ui, "药品", ui_state.drawer_open && ui_state.drawer_tab == CommandTab::Medicines, !locked) {
                    toggle_tab(ui_state, CommandTab::Medicines);
                }
                if !pet_phase && rail_btn(ui, "召唤", ui_state.drawer_open && ui_state.drawer_tab == CommandTab::SummonPets, !locked) {
                    toggle_tab(ui_state, CommandTab::SummonPets);
                }
                ui.separator();
                if rail_btn(ui, if pet_phase { "攻击" } else { "普攻" }, false, !locked && target.is_some()) {
                    if let Some(t) = target {
                        chosen_cmd = Some(TurnCommand::BasicAttack { target: t });
                    }
                }
                if rail_btn(ui, "防御", false, !locked) {
                    chosen_cmd = Some(TurnCommand::Defend);
                }
                if rail_btn(ui, "保护", false, !locked) {
                    chosen_cmd = Some(TurnCommand::Protect { ally: battle.self_unit_ref });
                }
                if pet_phase {
                    if rail_btn(ui, "< 改人", false, !locked) {
                        ui_state.queued_hero_cmd = None;
                        battle.active_command_unit = Some(battle.self_unit_ref);
                        ui_state.status_hint = "已撤回人物指令，可重新选择".into();
                    }
                } else if !is_pvp && rail_btn(ui, "撤退", false, !locked) {
                    chosen_cmd = Some(TurnCommand::Retreat);
                }
                ui.separator();
                let is_auto = battle.auto_preset != AutoCombatPreset::Manual;
                if rail_btn(ui, if is_auto { "取消自动" } else { "自动" }, is_auto, true) {
                    let next = if is_auto { AutoCombatPreset::Manual } else { AutoCombatPreset::Balanced };
                    outbound.push(battle.set_auto_combat(next));
                }
            });
        });

    // 2. Floating Sub-Panel Popover anchored LEFT of the Right Command Rail
    if ui_state.drawer_open && !locked {
        let title = match ui_state.drawer_tab {
            CommandTab::Skills if pet_phase => "[灵兽] 召唤兽主动技",
            CommandTab::Skills => "[法术] 门派法术",
            CommandTab::Artifacts => "❖ 十槽战术法器",
            CommandTab::Medicines => "[药品] 战备药品（单场限 10 次）",
            CommandTab::SummonPets => "[召唤] 召唤兽出战（最多携带 20 只 · 单场限召 5 只）",
            CommandTab::QuickActions => "[指令] 快捷指令",
        };
        let mut open_flag = ui_state.drawer_open;
        egui::Window::new(title)
            .open(&mut open_flag)
            .anchor(egui::Align2::RIGHT_CENTER, egui::vec2(-98.0, -18.0))
            .collapsible(false)
            .resizable(false)
            .default_width(476.0)
            .frame(egui::Frame::window(ctx.style_of(egui::Theme::Dark).as_ref()).stroke(egui::Stroke::new(1.2, BORDER_GOLD)))
            .show(ctx, |ui| {
                ui.set_min_width(452.0);
                match ui_state.drawer_tab {
                    CommandTab::Skills => {
                        let acting = if pet_phase { self_pet_ref(battle).unwrap_or(battle.self_unit_ref) } else { battle.self_unit_ref };
                        let skills = battle.skill_buttons_for_unit(acting);
                        if skills.is_empty() {
                            ui.colored_label(TEXT_SECONDARY, "当前单位无可用主动技能，可直接普攻或防御。");
                        } else {
                            egui::Grid::new("mh_bsk_grid").num_columns(2).spacing([6.0, 5.0]).show(ui, |ui| {
                                for (i, sk) in skills.iter().enumerate() {
                                    let lbl = format!("{}（{} MP）", sk.name, sk.mp_cost);
                                    let resp = ui
                                        .add_enabled(sk.enabled, egui::Button::new(lbl).min_size(egui::vec2(216.0, 30.0)))
                                        .on_hover_text(sk.disabled_reason.as_deref().unwrap_or(&sk.description));
                                    if resp.clicked() {
                                        let tgt = if sk.target_hint.contains("Ally") || sk.target_hint.contains("Self") { ally_target } else { target };
                                        if let Some(t) = tgt {
                                            chosen_cmd = Some(TurnCommand::UseSkill { skill_id: sk.skill_id.clone(), target: t });
                                        }
                                    }
                                    if i % 2 == 1 {
                                        ui.end_row();
                                    }
                                }
                            });
                        }
                    }
                    CommandTab::Artifacts => {
                        let arts = battle.artifact_dock_buttons();
                        egui::Grid::new("mh_bart_grid").num_columns(2).spacing([6.0, 5.0]).show(ui, |ui| {
                            for (i, art) in arts.iter().enumerate() {
                                let lbl = format!("槽{} {} · 怒{} · 充{}/{}", art.slot_idx + 1, art.name, art.rage_cost, art.charges, art.max_charges);
                                let resp = ui
                                    .add_enabled(art.enabled, egui::Button::new(lbl).min_size(egui::vec2(216.0, 28.0)))
                                    .on_hover_text(art.disabled_reason.as_deref().unwrap_or("释放战术法器"));
                                if resp.clicked() {
                                    if let Some(t) = target {
                                        chosen_cmd = Some(TurnCommand::UseArtifact { artifact_slot: art.slot_idx, target: t });
                                    }
                                }
                                if i % 2 == 1 {
                                    ui.end_row();
                                }
                            }
                        });
                    }
                    CommandTab::Medicines => {
                        let meds = battle.medicine_buttons(ally_target);
                        let used = battle.self_unit().map(|u| u.medicines_used).unwrap_or(0);
                        ui.colored_label(TEXT_SECONDARY, format!("单场已用药 {used}/10 · 同回合第 3 药起触发阶梯药抗"));
                        ui.add_space(4.0);
                        egui::ScrollArea::vertical().id_salt("mh_bmed_scroll").max_height(240.0).show(ui, |ui| {
                            for med in &meds {
                                let warn = if med.next_resistance_pct > 0 { format!(" [药抗-{}%]", med.next_resistance_pct) } else { String::new() };
                                let lbl = format!("[{}] {} ×{}{warn}", med.grade.zh_title(), med.name, med.count);
                                if ui
                                    .add_enabled(med.enabled, egui::Button::new(lbl).min_size(egui::vec2(420.0, 26.0)))
                                    .on_hover_text(med.disabled_reason.as_deref().unwrap_or("对己方单位使用药品"))
                                    .clicked()
                                {
                                    chosen_cmd = Some(TurnCommand::UseMedicine { medicine_id: med.medicine_id.clone(), target: battle.self_unit_ref });
                                }
                            }
                        });
                    }
                    CommandTab::SummonPets => {
                        let pets = battle.pet_summon_buttons();
                        if let Some(slot) = render_shenwu_battle_summon_dialog(ui, battle, &mut ui_state.selected_summon_slot, &pets, &mut icon_lookup) {
                            chosen_cmd = Some(TurnCommand::SummonPet { loadout_slot: slot });
                        }
                    }
                    CommandTab::QuickActions => {}
                }
            });
        ui_state.drawer_open = open_flag;
    }

    // 3. Bottom-Right Compact Hero + Active Front-Row Pet Status Dual Cards
    render_bottom_right_duo_cards(ctx, battle, &ui_state.status_hint);

    // 4. Pure-Rust Battle Settlement Modal (shown once final turn playback finishes)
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
                            ui.colored_label(SAFE_HI, format!("• {line}"));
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
    }
}
