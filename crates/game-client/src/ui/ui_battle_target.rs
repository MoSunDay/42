//! Pure-Rust `egui 0.36` Battle Top-Center 99s Countdown Medallion, Projected Unit Plates,
//! NPC Equipment Hover Inspection & Interactive Battlefield Target Selection (`法术 / 普攻 / 保护`).

use game_data::EquipSlot;
use shared_proto::{AutoCombatPreset, BattleUnitSnapshot, TurnCommand, UnitRef};
use xianforge_core::core::math3d::Vec3;

use crate::battle_scene::BattleClientState;
use crate::render_core::Camera25D;
use crate::ui::battle_plates::{render_battlefield_unit_plates, unit_live_world_pos};
use crate::ui::ui_battle_capture::is_unit_capturable_enemy;
use crate::ui::ui_battle_cursor::{
    action_accent_colors, action_target_verb, render_battle_targeting_cursor_overlay,
};
use crate::ui::typography::{rich_heading_in, rich_numeric_in};
use crate::ui::ui_theme::{
    grade_color, BG_CARD, BG_INSET, BORDER_GOLD, EMBER_HI, GOLD_HI, JADE_HI, PVP_HI, SAFE_HI,
    TEXT_SECONDARY,
};

/// Which battlefield unit cohort is selectable for the pending player command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PendingTargetKind {
    EnemyAlive,
    EnemyCapturable,
    AllyAlive,
    AllyDead,
}

impl PendingTargetKind {
    pub const fn zh_prompt(self) -> &'static str {
        match self {
            Self::EnemyAlive => "敌方存活单位",
            Self::EnemyCapturable => "敌方野生可捕召唤兽",
            Self::AllyAlive => "己方存活单位",
            Self::AllyDead => "己方倒地单位",
        }
    }
}

/// Active target-picking state entered after selecting a targeted spell, basic attack, artifact, medicine, or protect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingBattleAction {
    BasicAttack,
    UseSkill { skill_id: String, skill_name: String, target_kind: PendingTargetKind },
    UseArtifact { slot_idx: u8, name: String, target_kind: PendingTargetKind },
    UseMedicine { medicine_id: String, name: String, target_kind: PendingTargetKind },
    ProtectAlly,
    CapturePet { tool_item_def_id: Option<String>, tool_name: String },
}

impl PendingBattleAction {
    pub const fn target_kind(&self) -> PendingTargetKind {
        match self {
            Self::BasicAttack => PendingTargetKind::EnemyAlive,
            Self::UseSkill { target_kind, .. }
            | Self::UseArtifact { target_kind, .. }
            | Self::UseMedicine { target_kind, .. } => *target_kind,
            Self::ProtectAlly => PendingTargetKind::AllyAlive,
            Self::CapturePet { .. } => PendingTargetKind::EnemyCapturable,
        }
    }

    pub fn display_name(&self) -> &str {
        match self {
            Self::BasicAttack => "普通攻击",
            Self::UseSkill { skill_name, .. } => skill_name.as_str(),
            Self::UseArtifact { name, .. } | Self::UseMedicine { name, .. } => name.as_str(),
            Self::ProtectAlly => "保护队友",
            Self::CapturePet { tool_name, .. } => tool_name.as_str(),
        }
    }
}

/// Map a skill/artifact `TargetScope` debug string into whether manual target selection is needed.
/// Returns `None` for self-only or full-team AOE skills that cast immediately without target selection.
pub fn target_kind_from_hint(hint: &str) -> Option<PendingTargetKind> {
    if hint.contains("SelfOnly") || hint.contains("EnemyAll") || hint.contains("AllyAll") || hint.contains("AllyDeadAll") {
        return None;
    }
    if hint.contains("AllyDead") {
        Some(PendingTargetKind::AllyDead)
    } else if hint.contains("Ally") {
        Some(PendingTargetKind::AllyAlive)
    } else {
        Some(PendingTargetKind::EnemyAlive)
    }
}

/// Compact Chinese target scope badge for skill buttons.
pub fn target_scope_badge(hint: &str) -> &'static str {
    if hint.contains("SelfOnly") { "自身" }
    else if hint.contains("EnemyAll") { "敌全" }
    else if hint.contains("EnemyMulti") { "敌群" }
    else if hint.contains("AllyDeadAll") { "全复" }
    else if hint.contains("AllyDead") { "复活" }
    else if hint.contains("AllyAll") { "友全" }
    else if hint.contains("AllyMulti") { "友群" }
    else if hint.contains("Ally") { "友单" }
    else { "敌单" }
}

/// Pure check: can `uref` be chosen for `kind` under the current battle snapshot?
pub fn is_valid_target(battle: &BattleClientState, kind: PendingTargetKind, uref: UnitRef) -> bool {
    let Some(snap) = battle.snapshot.as_ref() else { return false };
    let Some(u) = snap.units.iter().find(|u| u.unit_ref == uref) else { return false };
    let is_ally = u.unit_ref.side == battle.self_unit_ref.side;
    match kind {
        PendingTargetKind::EnemyAlive => !is_ally && u.alive,
        PendingTargetKind::EnemyCapturable => is_unit_capturable_enemy(battle, u),
        PendingTargetKind::AllyAlive => {
            is_ally
                && (u.alive
                    || (uref == battle.self_unit_ref
                        && !u.is_pet
                        && u.death_policy == shared_proto::DeathExitPolicy::StayCorpse))
        }
        PendingTargetKind::AllyDead => is_ally && !u.alive && !u.is_pet && u.death_policy == shared_proto::DeathExitPolicy::StayCorpse,
    }
}

/// Pure constructor converting a confirmed target into its wire `TurnCommand`.
pub fn build_command_for_target(action: &PendingBattleAction, target: UnitRef) -> TurnCommand {
    match action {
        PendingBattleAction::BasicAttack => TurnCommand::BasicAttack { target },
        PendingBattleAction::UseSkill { skill_id, .. } => TurnCommand::UseSkill { skill_id: skill_id.clone(), target },
        PendingBattleAction::UseArtifact { slot_idx, .. } => TurnCommand::UseArtifact { artifact_slot: *slot_idx, target },
        PendingBattleAction::UseMedicine { medicine_id, .. } => TurnCommand::UseMedicine { medicine_id: medicine_id.clone(), target },
        PendingBattleAction::ProtectAlly => TurnCommand::Protect { ally: target },
        PendingBattleAction::CapturePet { tool_item_def_id, .. } => TurnCommand::CapturePet {
            target,
            tool_item_def_id: tool_item_def_id.clone(),
        },
    }
}

/// Pick a pseudo-random alive enemy target for timeout auto-basic-attack.
pub fn pick_random_alive_enemy(battle: &BattleClientState, salt: u64) -> Option<UnitRef> {
    let snap = battle.snapshot.as_ref()?;
    let enemies: Vec<UnitRef> = snap
        .units
        .iter()
        .filter(|u| u.unit_ref.side != battle.self_unit_ref.side && u.alive)
        .map(|u| u.unit_ref)
        .collect();
    if enemies.is_empty() {
        return None;
    }
    let clock_bits = (battle.battle_clock_sec() * 1000.0).round() as u64;
    let mut z = snap.battle_id.wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ ((snap.turn as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9))
        ^ clock_bits.wrapping_mul(0x94D0_49BB_1331_11EB)
        ^ salt;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    Some(enemies[(z as usize) % enemies.len()])
}

/// Render the top-center 99-second turn countdown medallion & optional target-selection banner.
/// Returns `true` if the user clicked the Cancel button on the targeting banner.
const BATTLE_TOP_BANNER_BOTTOM_KEY: &str = "xm_battle_top_banner_bottom_y";

/// Read the dynamic bottom-Y of the top-center battle plaque so the Star-Tier Badge (`7★甲+`)
/// always docks crisply below it with strictly ZERO overlap across all resolutions!
pub fn battle_top_banner_bottom_y(ctx: &egui::Context) -> f32 {
    ctx.data(|d| d.get_temp::<f32>(egui::Id::new(BATTLE_TOP_BANNER_BOTTOM_KEY)).unwrap_or(62.0))
}

/// Pure interaction intents returned by the top-center battle countdown medallion.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TopCountdownAction {
    pub cancel_targeting: bool,
    pub cancel_auto_combat: bool,
}

/// Symmetrical 3-Wing Integrated Guofeng Top Battle Plaque:
/// - Left Wing: Friendly alive count & remaining summons (`我方 10/10 · 召余 5`)
/// - Center Core: Carved round title + tabular countdown (`99s`) + golden hourglass bar
/// - Right Wing: Enemy alive count & PvP/PvE mode seal (`敌方 10/10 · PVE/PVP`)
pub fn render_top_center_countdown(
    ctx: &egui::Context,
    battle: &BattleClientState,
    pending_action: Option<&PendingBattleAction>,
    pet_phase: bool,
    playing: bool,
    submitted: bool,
) -> TopCountdownAction {
    let Some(snap) = battle.snapshot.as_ref() else {
        return TopCountdownAction::default();
    };
    let deadline = snap.turn_deadline_secs.max(1) as f32;
    let remain = battle.turn_countdown_secs.clamp(0.0, deadline);
    let secs_disp = remain.ceil() as u32;
    let urgent = !playing && !submitted && secs_disp <= 15;
    let self_downed = battle.self_unit().is_some_and(|u| !u.alive);
    let mut action = TopCountdownAction::default();

    let ally_side = battle.self_unit_ref.side;
    let ally_alive = snap.units.iter().filter(|u| u.unit_ref.side == ally_side && u.alive).count();
    let ally_total = snap.units.iter().filter(|u| u.unit_ref.side == ally_side).count();
    let enemy_alive = snap.units.iter().filter(|u| u.unit_ref.side != ally_side && u.alive).count();
    let enemy_total = snap.units.iter().filter(|u| u.unit_ref.side != ally_side).count();
    let self_summons_rem = snap
        .units
        .iter()
        .find(|u| u.unit_ref == battle.self_unit_ref)
        .map(|u| 5u8.saturating_sub(u.summons_used))
        .unwrap_or(5);

    let area_resp = egui::Area::new(egui::Id::new("xm_battle_top_center_timer"))
        .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 8.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                egui::Frame::new()
                    .fill(egui::Color32::from_rgba_unmultiplied(12, 18, 32, 224))
                    .stroke(egui::Stroke::new(1.4, if urgent { PVP_HI } else { BORDER_GOLD }))
                    .corner_radius(egui::CornerRadius::same(9))
                    .inner_margin(egui::Margin::symmetric(14, 5))
                    .show(ui, |ui| {
                        let paint_v_rule = |ui: &mut egui::Ui| {
                            let (r, _) = ui.allocate_exact_size(egui::vec2(8.0, 28.0), egui::Sense::hover());
                            ui.painter().line_segment(
                                [egui::pos2(r.center().x, r.min.y + 2.0), egui::pos2(r.center().x, r.max.y - 2.0)],
                                egui::Stroke::new(1.0, BORDER_GOLD.linear_multiply(0.45)),
                            );
                        };
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            // Left Wing: Friendly squad status
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.label(rich_numeric_in(ui.ctx(), format!("我方 {ally_alive}/{ally_total}"), 11.5, SAFE_HI));
                                ui.label(egui::RichText::new(format!("召余 {self_summons_rem}")).size(9.5).color(TEXT_SECONDARY));
                            });
                            paint_v_rule(ui);

                            // Center Core: Round plaque + crisp tabular 99s timer + golden hourglass bar
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                let phase_tag = if playing { "回合演出中" }
                                    else if submitted { "等待回合结束" }
                                    else if pet_phase { "灵兽操作" }
                                    else if self_downed { "倒地预选" }
                                    else { "人物决策" };
                                ui.horizontal(|ui| {
                                    ui.label(rich_heading_in(ui.ctx(), format!("第 {} 回合", snap.turn), 11.5, GOLD_HI));
                                    ui.label(egui::RichText::new(format!("· {phase_tag}")).size(10.0).color(TEXT_SECONDARY));
                                    let (big_txt, big_col) = if playing { ("激战中".to_string(), JADE_HI) }
                                        else if submitted { ("待结算".to_string(), SAFE_HI) }
                                        else { (format!("{secs_disp:02}s"), if urgent { PVP_HI } else { GOLD_HI }) };
                                    ui.label(rich_numeric_in(ui.ctx(), big_txt, 17.0, big_col));
                                });
                                let (bar_r, _) = ui.allocate_exact_size(egui::vec2(154.0, 4.0), egui::Sense::hover());
                                ui.painter().rect_filled(bar_r, 2.0, BG_INSET);
                                let frac = if playing || submitted { 1.0 } else { (remain / deadline).clamp(0.0, 1.0) };
                                let bar_col = if playing { JADE_HI } else if urgent { PVP_HI } else { GOLD_HI };
                                ui.painter().rect_filled(
                                    egui::Rect::from_min_size(bar_r.min, egui::vec2(bar_r.width() * frac, bar_r.height())),
                                    2.0,
                                    bar_col,
                                );
                            });
                            paint_v_rule(ui);

                            // Right Wing: Enemy squad status & PvP/PvE mode seal
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.label(rich_numeric_in(ui.ctx(), format!("敌方 {enemy_alive}/{enemy_total}"), 11.5, PVP_HI));
                                let mode_lbl = if snap.context.is_pvp() { "PVP · 耗充能" } else { "PVE · 免充能" };
                                ui.label(egui::RichText::new(mode_lbl).size(9.5).color(if snap.context.is_pvp() { EMBER_HI } else { JADE_HI }));
                            });
                        });
                    });

                if let Some(summary) = snap.encounter_summary.as_deref().filter(|s| !s.is_empty()) {
                    ui.add_space(4.0);
                    egui::Frame::new()
                        .fill(egui::Color32::from_rgba_unmultiplied(18, 22, 28, 226))
                        .stroke(egui::Stroke::new(1.0, JADE_HI.linear_multiply(0.80)))
                        .corner_radius(egui::CornerRadius::same(6))
                        .inner_margin(egui::Margin::symmetric(10, 3))
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(summary)
                                    .size(10.8)
                                    .strong()
                                    .color(JADE_HI),
                            );
                        });
                }

                if let Some(act) = pending_action {
                    ui.add_space(5.0);
                    egui::Frame::new()
                        .fill(egui::Color32::from_rgba_unmultiplied(24, 18, 12, 232))
                        .stroke(egui::Stroke::new(1.3, GOLD_HI))
                        .corner_radius(egui::CornerRadius::same(7))
                        .inner_margin(egui::Margin::symmetric(12, 4))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "请选择释放目标：【{}】 → 点击{}（右键/Esc 取消）",
                                        act.display_name(), act.target_kind().zh_prompt()
                                    )).size(11.5).strong().color(GOLD_HI),
                                );
                                if ui.small_button("取消").clicked() {
                                    action.cancel_targeting = true;
                                }
                            });
                        });
                }

                if (playing || submitted)
                    && battle.settlement.is_none()
                    && battle.auto_preset != AutoCombatPreset::Manual
                {
                    ui.add_space(4.0);
                    egui::Frame::new()
                        .fill(egui::Color32::from_rgba_unmultiplied(18, 24, 38, 224))
                        .stroke(egui::Stroke::new(1.0, BORDER_GOLD))
                        .corner_radius(egui::CornerRadius::same(6))
                        .inner_margin(egui::Margin::symmetric(10, 3))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.colored_label(GOLD_HI, egui::RichText::new("自动战斗托管中").size(10.5));
                                if ui.small_button("取消自动").clicked() {
                                    action.cancel_auto_combat = true;
                                }
                            });
                        });
                }
            });
        });

    let bottom_y = (area_resp.response.rect.max.y + 4.0).max(58.0);
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(BATTLE_TOP_BANNER_BOTTOM_KEY), bottom_y));
    action
}

fn slot_short_zh(slot: EquipSlot) -> &'static str {
    match slot {
        EquipSlot::Weapon => "武",
        EquipSlot::Helmet => "冠",
        EquipSlot::Armor => "甲",
        EquipSlot::Necklace => "链",
        EquipSlot::Belt => "带",
        EquipSlot::Boots => "靴",
    }
}

fn render_unit_hover_tooltip(ui: &mut egui::Ui, battle: &BattleClientState, u: &BattleUnitSnapshot) {
    let is_ally = u.unit_ref.side == battle.self_unit_ref.side;
    let side_tag = if is_ally { "己方" } else { "敌方" };
    let role_tag = if u.is_pet { "灵兽" } else { "人物" };
    ui.label(egui::RichText::new(format!("[{side_tag}·{role_tag}] {}", u.name)).size(12.0).strong().color(GOLD_HI));
    if is_ally {
        ui.label(format!("气血 {}/{} · 法力 {}/{}", u.hp, u.max_hp, u.mp, u.max_mp));
    } else {
        ui.colored_label(TEXT_SECONDARY, if u.alive { "状态：作战中" } else { "状态：已倒地" });
    }
    let death_txt = if u.is_pet || u.death_policy == shared_proto::DeathExitPolicy::ExitOnDeath {
        "死亡规则：立即退场（不可拉起）"
    } else {
        "死亡规则：倒地留场（可拉起）"
    };
    if let Some(tag) = u.role_tag.as_deref() {
        ui.colored_label(JADE_HI, format!("战场定位：{tag} · {death_txt}"));
    } else {
        ui.colored_label(TEXT_SECONDARY, death_txt);
    }
    if !u.equipped_appearances.is_empty() {
        ui.separator();
        ui.label(egui::RichText::new("当前穿戴装备：").size(10.5).color(JADE_HI));
        for eq in &u.equipped_appearances {
            let app_name = battle.data.equipment_appearances.appearances.iter()
                .find(|a| a.id == eq.appearance_id)
                .map(|a| a.name.as_str())
                .unwrap_or(eq.appearance_id.as_str());
            let burn = if eq.burn_active { " [燃]" } else { "" };
            ui.colored_label(grade_color(eq.grade), format!("[{}] {} ({}){burn}", slot_short_zh(eq.slot), app_name, eq.grade.zh_name()));
        }
    }
}

pub fn render_battlefield_units_and_targeting(
    ctx: &egui::Context,
    battle: &mut BattleClientState,
    pending_action: Option<&PendingBattleAction>,
    locked: bool,
) -> Option<UnitRef> {
    let units: Vec<BattleUnitSnapshot> = battle.snapshot.as_ref()?.units.clone();
    let screen = ctx.content_rect();
    let vw = screen.width().max(1.0).round() as u32;
    let vh = screen.height().max(1.0).round() as u32;
    let cam = battle.camera_rig.apply_to_camera(Camera25D::battle_turn_based());
    let pulse = ((ctx.input(|i| i.time) as f32 * 5.0).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
    let mut confirmed_target: Option<UnitRef> = None;
    let mut hovered_valid_target = false;

    let _ = render_battlefield_unit_plates(ctx, battle, pending_action, pulse);

    for u in &units {
        let pos = unit_live_world_pos(battle, u.unit_ref);
        let body_y = if u.is_pet { 0.55 } else { 0.95 };

        if let Some([bu, bv]) = cam.project_to_norm(Vec3::new(pos[0], pos[1] + body_y, pos[2]), vw, vh) {
            if (-0.05..=1.05).contains(&bu) && (-0.05..=1.05).contains(&bv) {
                let valid_pick = !locked && pending_action.is_some_and(|act| is_valid_target(battle, act.target_kind(), u.unit_ref));
                let (hit_w, hit_h) = if u.is_pet { (58.0, 62.0) } else { (70.0, 86.0) };
                let top_left = egui::pos2(
                    (screen.min.x + bu * screen.width() - hit_w * 0.5).clamp(screen.min.x, (screen.max.x - hit_w).max(screen.min.x)),
                    (screen.min.y + bv * screen.height() - hit_h * 0.5).clamp(screen.min.y, (screen.max.y - hit_h).max(screen.min.y)),
                );
                egui::Area::new(egui::Id::new(("xm_bunit_pick", u.unit_ref.side, u.unit_ref.slot)))
                    .fixed_pos(top_left)
                    .order(egui::Order::Middle)
                    .show(ctx, |ui| {
                        let (rect, resp) = ui.allocate_exact_size(egui::vec2(hit_w, hit_h), egui::Sense::click());
                        if valid_pick {
                            let hovered = resp.hovered();
                            let act = pending_action.expect("valid_pick implies pending_action");
                            let (idle_col, hi_col) = action_accent_colors(act);
                            let ring_col = if hovered { hi_col } else { idle_col };
                            let alpha = if hovered { 248 } else { (155.0 + pulse * 80.0) as u8 };
                            let c = egui::Color32::from_rgba_unmultiplied(ring_col.r(), ring_col.g(), ring_col.b(), alpha);
                            ui.painter().circle_stroke(rect.center(), hit_w * 0.42 + if hovered { 4.5 } else { pulse * 2.5 }, egui::Stroke::new(if hovered { 2.8 } else { 1.8 }, c));
                            if hovered {
                                hovered_valid_target = true;
                                battle.selected_target = Some(u.unit_ref);
                                let verb = action_target_verb(act);
                                let tag_r = egui::Rect::from_center_size(egui::pos2(rect.center().x, rect.min.y + 8.0), egui::vec2(62.0, 16.0));
                                ui.painter().rect_filled(tag_r, 4.0, BG_CARD);
                                ui.painter().rect_stroke(tag_r, 4.0, egui::Stroke::new(1.0, hi_col), egui::StrokeKind::Inside);
                                ui.painter().text(tag_r.center(), egui::Align2::CENTER_CENTER, verb, egui::FontId::proportional(10.0), GOLD_HI);
                            }
                            if resp.clicked() {
                                battle.selected_target = Some(u.unit_ref);
                                confirmed_target = Some(u.unit_ref);
                            }
                        } else if resp.clicked() && !locked {
                            battle.selected_target = Some(u.unit_ref);
                        }
                        resp.on_hover_ui(|tip_ui| render_unit_hover_tooltip(tip_ui, battle, u));
                    });
            }
        }
    }

    if !locked {
        if let Some(act) = pending_action {
            render_battle_targeting_cursor_overlay(ctx, act, hovered_valid_target, pulse);
        }
    }

    confirmed_target
}
