//! Native `egui 0.36` 5v5 / 10v10 Turn-Based Battle HUD, 10-Slot Artifact Bar & Settlement Report.

use shared_proto::{AutoCombatPreset, BattleSide, ClientMsg, TurnCommand};

use crate::battle_scene::{
    format_status_badge, medicine_resistance_badge, BattleClientState, CommandTab,
};
use crate::ui_theme::{
    apply_guofeng_theme, guofeng_card_frame, render_stat_bar, BORDER_GOLD, GOLD_HI, JADE_HI,
    PVP_HI, SAFE_HI,
};

/// Render one immediate-mode `egui` frame of the 5v5/10v10 battle interface,
/// emitting user-selected `TurnCommand`s into `outbound`.
pub fn render_battle_egui_frame(
    ctx: &egui::Context,
    state: &mut BattleClientState,
    outbound: &mut Vec<ClientMsg>,
) -> usize {
    apply_guofeng_theme(ctx);
    let raw_input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 720.0),
        )),
        ..Default::default()
    };

    let mut pending_cmd: Option<TurnCommand> = None;
    let mut pending_auto: Option<AutoCombatPreset> = None;

    let mut output = ctx.run_ui(raw_input, |ui| {
        // 1. Top-Center Anchored Turn & 99s Countdown Tactical Bar
        egui::Window::new("回合制战局总览")
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 10.0))
            .collapsible(false)
            .resizable(false)
            .show(ui.ctx(), |ui| {
                if let Some(snap) = &state.snapshot {
                    ui.horizontal(|ui| {
                        ui.colored_label(GOLD_HI, egui::RichText::new(format!("第 {} 回合", snap.turn)).strong());
                        ui.separator();
                        let cd_text = if state.is_playing_events() {
                            "[演出] 正在播放回合演出…".to_string()
                        } else {
                            format!("[计时] 剩余决策时间：{:.1} 秒", state.turn_countdown_secs)
                        };
                        ui.colored_label(
                            if state.turn_countdown_secs <= 10.0 { PVP_HI } else { GOLD_HI },
                            cd_text,
                        );
                        ui.separator();
                        ui.colored_label(
                            if snap.context.is_pvp() { PVP_HI } else { SAFE_HI },
                            if snap.context.is_pvp() {
                                "[PVP] 模式（法器每次消耗 1 充能）"
                            } else {
                                "[PVE] 模式（法器免扣充能）"
                            },
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.label("自动托管策略：");
                        for (preset, name) in [
                            (AutoCombatPreset::Manual, "手动"),
                            (AutoCombatPreset::Conservative, "稳健保命"),
                            (AutoCombatPreset::Balanced, "均衡战术"),
                            (AutoCombatPreset::GuildWarAllIn, "帮战全力"),
                        ] {
                            if ui.selectable_label(state.auto_preset == preset, name).clicked() {
                                pending_auto = Some(preset);
                            }
                        }
                    });
                }
            });

        // 2. Left & Right Anchored TeamA / TeamB Unit Status Panels with custom HP/MP/Rage Bars
        if let Some(snap) = &state.snapshot {
            for (side, title, anchor, offset, bar_color) in [
                (BattleSide::TeamA, "我方斜阵 (TeamA)", egui::Align2::LEFT_CENTER, egui::vec2(12.0, -30.0), SAFE_HI),
                (BattleSide::TeamB, "敌方斜阵 (TeamB)", egui::Align2::RIGHT_CENTER, egui::vec2(-12.0, -30.0), PVP_HI),
            ] {
                egui::Window::new(title)
                    .anchor(anchor, offset)
                    .collapsible(false)
                    .resizable(false)
                    .show(ui.ctx(), |ui| {
                        for u in snap.units.iter().filter(|u| u.unit_ref.side == side) {
                            let statuses: Vec<String> = u
                                .statuses
                                .iter()
                                .map(|s| {
                                    let b = format_status_badge(s);
                                    format!("[{}:{}]", b.short_label, b.remaining_turns)
                                })
                                .collect();
                            let alive_tag = if u.alive { "" } else { " [倒地]" };
                            let shield_tag = if u.shield > 0 { format!(" [盾{}]", u.shield) } else { String::new() };
                            let role_tag = if u.is_pet { "[宠]" } else { "[人]" };
                            let quota_tag = if !u.is_pet {
                                format!(" · 召{}/5 药{}/10", u.summons_used, u.medicines_used)
                            } else {
                                String::new()
                            };
                            let res_tag = medicine_resistance_badge(u.turn_medicines_taken)
                                .map(|b| format!(" [{b}]"))
                                .unwrap_or_default();
                            guofeng_card_frame(if u.alive { bar_color } else { egui::Color32::DARK_GRAY })
                                .show(ui, |ui| {
                                    ui.label(format!(
                                        "S{} {role_tag} {}{}{}{quota_tag}{res_tag} {}",
                                        u.unit_ref.slot,
                                        u.name,
                                        alive_tag,
                                        shield_tag,
                                        statuses.join(" ")
                                    ));
                                    if side == state.self_unit_ref.side {
                                        ui.horizontal(|ui| {
                                            render_stat_bar(ui, "HP", u.hp, u.max_hp, bar_color, 118.0);
                                            render_stat_bar(ui, "MP", u.mp, u.max_mp, JADE_HI, 84.0);
                                            render_stat_bar(ui, "怒", u.rage as u32, u.max_rage as u32, BORDER_GOLD, 64.0);
                                        });
                                    }
                                });
                        }
                    });
            }
        }

        // 3. Command Panel: 门派技能 / 10 槽法器 / 4 类药品 (限10次) / 5 槽召唤兽 / 快捷指令
        let target = state.selected_target.or_else(|| state.default_enemy_target());
        let ally_target = Some(state.self_unit_ref);
        let skills = state.skill_buttons();
        let artifacts = state.artifact_dock_buttons();
        let medicines = state.medicine_buttons(ally_target);
        let pets = state.pet_summon_buttons();
        let is_pvp = state.is_pvp_battle();
        let self_meds = state.self_unit().map(|u| u.medicines_used).unwrap_or(0);
        let self_summons = state.self_unit().map(|u| u.summons_used).unwrap_or(0);

        let cmd_locked = state.is_playing_events()
            || state.has_pending_turn_transition()
            || state.settlement.is_some()
            || state.snapshot.as_ref().is_some_and(|s| state.submitted_turn == Some(s.turn));
        if !cmd_locked {
        egui::Window::new("战斗指令面板 · 技能 / 十槽法器 / 药品 / 召唤兽")
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(-80.0, -10.0))
            .collapsible(false)
            .resizable(false)
            .show(ui.ctx(), |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut state.active_tab, CommandTab::Skills, "门派技能 (6)");
                ui.selectable_value(
                    &mut state.active_tab,
                    CommandTab::Artifacts,
                    format!("战术法器 ({}/10 槽)", artifacts.len()),
                );
                ui.selectable_value(
                    &mut state.active_tab,
                    CommandTab::Medicines,
                    format!("战斗药品 ({self_meds}/10)"),
                );
                ui.selectable_value(
                    &mut state.active_tab,
                    CommandTab::SummonPets,
                    format!("召唤兽 ({self_summons}/5)"),
                );
                ui.selectable_value(
                    &mut state.active_tab,
                    CommandTab::QuickActions,
                    "防御 / 保护 / 撤退",
                );
            });
            ui.separator();

            match state.active_tab {
                CommandTab::Skills => {
                    for (idx, sk) in skills.iter().enumerate() {
                        let scope_tag = if sk.target_hint.contains("Dead") {
                            "复活".to_string()
                        } else if sk.target_hint.contains("Self") {
                            "护体".to_string()
                        } else if sk.max_targets > 1 {
                            format!("群{}", sk.max_targets)
                        } else if sk.hits > 1 {
                            format!("单×{}", sk.hits)
                        } else {
                            "单".to_string()
                        };
                        let rest_tag = if sk.rest_after_use { " 休1" } else { "" };
                        let talent_star = if !sk.talent_bonuses.is_empty() || sk.is_talent_unlocked {
                            " ★专精"
                        } else {
                            ""
                        };
                        let label = format!(
                            "[{}] {} [{}]（{} MP）{}{}",
                            idx + 1,
                            sk.name,
                            scope_tag,
                            sk.mp_cost,
                            rest_tag,
                            talent_star
                        );
                        let mut tip = String::new();
                        if let Some(reason) = &sk.disabled_reason {
                            tip.push_str(&format!("[警] {reason}\n"));
                        }
                        tip.push_str(&sk.description);
                        if sk.power_pct > 0 {
                            tip.push_str(&format!("\n倍率：{}%", sk.power_pct));
                        }
                        if sk.ignore_def_pct > 0 {
                            tip.push_str(&format!(" · 无视防御 {}%", sk.ignore_def_pct));
                        }
                        if sk.speed_factor_pct > 100 {
                            tip.push_str(&format!(" · 速率 {}%", sk.speed_factor_pct));
                        }
                        if !sk.talent_bonuses.is_empty() {
                            tip.push_str("\n[专精强化]：");
                            for b in &sk.talent_bonuses {
                                tip.push_str(&format!("\n  • {b}"));
                            }
                        }
                        let resp = ui
                            .add_enabled(sk.enabled, egui::Button::new(label))
                            .on_hover_text(tip);
                        if resp.clicked() {
                            if let Some(t) = target {
                                pending_cmd = Some(TurnCommand::UseSkill {
                                    skill_id: sk.skill_id.clone(),
                                    target: t,
                                });
                            }
                        }
                    }
                }
                CommandTab::Artifacts => {
                    for art in &artifacts {
                        let anim_badge = art
                            .charge_anim
                            .map(|(d, _)| format!(" [{d}]"))
                            .unwrap_or_default();
                        let label = format!(
                            "槽{} {} [{:?}] | 战意{} | 充能 {}/{}{}",
                            art.slot_idx + 1,
                            art.name,
                            art.grade,
                            art.rage_cost,
                            art.charges,
                            art.max_charges,
                            anim_badge
                        );
                        let tip = crate::ui::ui_battle_tooltip::format_artifact_plain_tooltip(
                            art,
                            state.data.artifact(&art.artifact_id),
                            state.self_unit().is_some_and(|u| !u.alive),
                        );
                        let resp = ui
                            .add_enabled(art.enabled, egui::Button::new(label))
                            .on_hover_text(tip);
                        if resp.clicked() {
                            if let Some(t) = target {
                                pending_cmd = Some(TurnCommand::UseArtifact {
                                    artifact_slot: art.slot_idx,
                                    target: t,
                                });
                            }
                        }
                    }
                }
                CommandTab::Medicines => {
                    for med in &medicines {
                        let res_warn = if med.next_resistance_pct > 0 {
                            format!(" [警·药抗 -{}%]", med.next_resistance_pct)
                        } else {
                            String::new()
                        };
                        let label = format!(
                            "{} [{:?}/{:?}] ×{}{res_warn}",
                            med.name, med.category, med.grade, med.count
                        );
                        let resp = ui
                            .add_enabled(med.enabled, egui::Button::new(label))
                            .on_hover_text(
                                med.disabled_reason
                                    .as_deref()
                                    .unwrap_or("单场限 10 次，同回合第 3 药起触发 -25%/-50%/-75%/-100% 药抗"),
                            );
                        if resp.clicked() {
                            pending_cmd = Some(TurnCommand::UseMedicine {
                                medicine_id: med.medicine_id.clone(),
                                target: state.self_unit_ref,
                            });
                        }
                    }
                }
                CommandTab::SummonPets => {
                    egui::ScrollArea::vertical()
                        .id_salt("battle_summon_pets_scroll")
                        .max_height(150.0)
                        .show(ui, |ui| {
                            for p in &pets {
                                let label = format!(
                                    "槽{} {} ({:?} | {} | 资质 {})",
                                    p.loadout_slot + 1,
                                    p.name,
                                    p.role,
                                    p.grade.zh_title(),
                                    p.aptitude
                                );
                                let resp = ui
                                    .add_enabled(p.enabled, egui::Button::new(label))
                                    .on_hover_text(
                                        p.disabled_reason
                                            .as_deref()
                                            .unwrap_or("召唤/替换前排召唤兽（最多携带 20 只，单场最多召唤 5 只）"),
                                    );
                                if resp.clicked() {
                                    pending_cmd = Some(TurnCommand::SummonPet {
                                        loadout_slot: p.loadout_slot,
                                    });
                                }
                            }
                        });
                }
                CommandTab::Capture => {
                    ui.label("请在右侧战斗指令栏点击「捕捉」选择捕灵器具并指定目标。");
                }
                CommandTab::QuickActions => {
                    ui.horizontal(|ui| {
                        if ui.button("普攻").clicked() {
                            if let Some(t) = target {
                                pending_cmd = Some(TurnCommand::BasicAttack { target: t });
                            }
                        }
                        if ui.button("防御").clicked() {
                            pending_cmd = Some(TurnCommand::Defend);
                        }
                        if ui.button("保护队友").clicked() {
                            pending_cmd = Some(TurnCommand::Protect {
                                ally: state.self_unit_ref,
                            });
                        }
                        let retreat_btn =
                            ui.add_enabled(!is_pvp, egui::Button::new("撤退"));
                        if retreat_btn.clicked() {
                            pending_cmd = Some(TurnCommand::Retreat);
                        }
                    });
                }
            }
        });
        }

        // 4. Bottom-Right Anchored Combat Log + Centered Settlement Modal
        egui::Window::new("战斗播报与特效演出流")
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-12.0, -10.0))
            .collapsible(false)
            .resizable(false)
            .show(ui.ctx(), |ui| {
                ui.colored_label(
                    JADE_HI,
                    format!(
                        "活跃 VFX：{} | 飘字：{}",
                        state.active_vfx.len(),
                        state.floating_texts.len()
                    ),
                );
                for line in state.combat_log.iter().rev().take(8) {
                    ui.label(line);
                }
            });

        if let Some(rep) = &state.settlement {
            egui::Window::new("战斗结算战报")
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .collapsible(false)
                .resizable(false)
                .show(ui.ctx(), |ui| {
                    ui.colored_label(
                        if rep.self_won { GOLD_HI } else { PVP_HI },
                        egui::RichText::new(if rep.self_won {
                            "[胜] 仙盟告捷！"
                        } else {
                            "[终] 战局落幕"
                        })
                        .strong()
                        .size(18.0),
                    );
                    ui.label(format!(
                        "总回合数：{} | 伤害次数：{} | 治疗次数：{} | 祭出法器：{}（PVP 消耗充能 {}）",
                        rep.total_turns,
                        rep.total_damage_events,
                        rep.total_heal_events,
                        rep.total_artifacts_cast,
                        rep.total_pvp_charges_consumed
                    ));
                    for r in &rep.rewards_summary {
                        ui.label(format!("  • {r}"));
                    }
                });
        }
    });

    if let Some(cmd) = pending_cmd {
        if let Ok(msg) = state.submit_command(cmd, None) {
            outbound.push(msg);
        }
    }
    if let Some(preset) = pending_auto {
        outbound.push(state.set_auto_combat(preset));
    }

    let shapes = output.shapes.len();
    output.textures_delta.clear();
    shapes
}
