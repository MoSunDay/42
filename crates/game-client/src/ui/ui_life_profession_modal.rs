//! Pure-Rust Native + WASM `egui 0.36` Single-Profession Specialization & 7-Day Respec Modal.

use shared_proto::{ClientMsg, LifeCommand, WireLifeSkillKind};

use crate::ui::life_state::{
    format_respec_cooldown, wire_badge_label, wire_profession_title, LifeClientState,
    PROFESSION_CARDS,
};
use crate::ui::ui_theme::{
    guofeng_card_frame, BORDER_GOLD, GOLD_HI, JADE_HI, PVP_HI, SAFE_HI, TEXT_PRIMARY,
    TEXT_SECONDARY,
};

const RESPEC_FEE_SILVER: u64 = 100_000;

/// Render the 「仙工百艺 · 专精择业与转修」 modal enforcing one profession per character
/// and high-friction 7-day / 100k silver / season-score-wipe respec confirmation.
pub fn show_life_profession_modal(
    ctx: &egui::Context,
    state: &mut LifeClientState,
    char_silver: u64,
    now_ms: i64,
    outbound: &mut Vec<ClientMsg>,
) {
    if !state.profession_modal_open {
        return;
    }

    let mut open = state.profession_modal_open;
    egui::Window::new("仙工百艺 · 四系唯一专精契约")
        .open(&mut open)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .collapsible(false)
        .resizable(false)
        .default_width(680.0)
        .show(ctx, |ui| {
            ui.colored_label(
                GOLD_HI,
                egui::RichText::new("每位仙友仅可专精一艺，其余三艺可通过「仙坊代工委造」零风险协作")
                    .strong()
                    .size(14.5),
            );
            ui.colored_label(
                TEXT_SECONDARY,
                "四系独立冲榜（神匠/丹圣/天工/御灵榜），榜位加成温和锁定 +4.0% ~ +15.0% 防止垄断；每期 7 日帮战保留 60% 积分滚存。",
            );
            ui.separator();

            match state.profile.profession {
                None => render_first_choice_cards(ui, state, outbound),
                Some(current_prof) => {
                    render_active_and_respec_view(ui, state, current_prof, char_silver, now_ms, outbound)
                }
            }
        });
    state.profession_modal_open = open;
}

fn render_first_choice_cards(
    ui: &mut egui::Ui,
    state: &mut LifeClientState,
    outbound: &mut Vec<ClientMsg>,
) {
    ui.columns(2, |cols| {
        for (idx, (kind, title, scope, perk)) in PROFESSION_CARDS.iter().enumerate() {
            let col = &mut cols[idx % 2];
            guofeng_card_frame(BORDER_GOLD).show(col, |ui| {
                ui.set_min_height(112.0);
                ui.colored_label(GOLD_HI, egui::RichText::new(*title).strong().size(15.0));
                ui.colored_label(TEXT_PRIMARY, *scope);
                ui.colored_label(JADE_HI, *perk);
                ui.add_space(6.0);
                if ui
                    .button(format!("择定专精 · {}", wire_profession_title(*kind)))
                    .clicked()
                {
                    outbound.push(ClientMsg::Life(LifeCommand::ChooseProfession { kind: *kind }));
                    state.profession_modal_open = false;
                }
            });
            col.add_space(8.0);
        }
    });
}

fn render_active_and_respec_view(
    ui: &mut egui::Ui,
    state: &mut LifeClientState,
    current_prof: WireLifeSkillKind,
    char_silver: u64,
    now_ms: i64,
    outbound: &mut Vec<ClientMsg>,
) {
    let p = &state.profile;
    let badge = wire_badge_label(Some(current_prof), p.badge);
    let bonus_pct = p.bonus_bps as f32 / 100.0;

    guofeng_card_frame(BORDER_GOLD).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.colored_label(
                GOLD_HI,
                egui::RichText::new(format!("当前专精：{}", wire_profession_title(current_prof)))
                    .strong()
                    .size(15.0),
            );
            ui.colored_label(
                SAFE_HI,
                format!("印记：{badge} | 实时加成：+{bonus_pct:.1}%"),
            );
        });
        ui.colored_label(
            TEXT_PRIMARY,
            format!(
                "当季积分：{} | 累计积分：{} | 完成次数：{} | 当前精力：{}/{}",
                p.season_score, p.lifetime_score, p.total_crafts, p.current_vigor, p.max_vigor
            ),
        );
    });

    ui.add_space(8.0);
    ui.colored_label(GOLD_HI, egui::RichText::new("高门槛转修（7 日冷静期）").strong());
    let (cd_ready, cd_label) = format_respec_cooldown(p.respec_ready_at_ms, now_ms);
    let silver_ok = char_silver >= RESPEC_FEE_SILVER;

    ui.horizontal(|ui| {
        ui.colored_label(if cd_ready { SAFE_HI } else { PVP_HI }, format!("冷静期：{cd_label}"));
        ui.separator();
        ui.colored_label(
            if silver_ok { SAFE_HI } else { PVP_HI },
            format!("手续费：{RESPEC_FEE_SILVER} 银两（当前持有 {char_silver}）"),
        );
    });

    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.label("选择目标新专精：");
        for (kind, title, _, _) in PROFESSION_CARDS {
            if kind == current_prof {
                continue;
            }
            let selected = state.respec_target == Some(kind);
            if ui.selectable_label(selected, title).clicked() {
                state.respec_target = Some(kind);
                state.respec_confirmed = false;
            }
        }
    });

    ui.add_space(6.0);
    guofeng_card_frame(PVP_HI.linear_multiply(0.8)).show(ui, |ui| {
        ui.colored_label(
            PVP_HI,
            "警示：转修将立即扣除 100,000 银两、清空旧赛道当季积分并退出旧榜（当前精力完整保留），且重新触发 7 日转修冷静期！",
        );
        ui.checkbox(
            &mut state.respec_confirmed,
            "我已知晓并确认放弃旧赛道当季积分与排名",
        );
    });

    ui.add_space(6.0);
    let can_submit = cd_ready && silver_ok && state.respec_confirmed && state.respec_target.is_some();
    ui.horizontal(|ui| {
        if ui
            .add_enabled(can_submit, egui::Button::new("确认转修新专精"))
            .clicked()
        {
            if let Some(target) = state.respec_target {
                outbound.push(ClientMsg::Life(LifeCommand::RespecProfession {
                    target,
                    confirmed: true,
                }));
                state.respec_confirmed = false;
                state.profession_modal_open = false;
            }
        }
        if ui.button("关闭").clicked() {
            state.profession_modal_open = false;
        }
    });
}
