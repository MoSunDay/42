//! Sub-tabs & confirmation modals for the Pure-Rust `egui 0.36` Shenwu/Menghuan Summon Pet Window:
//! - Fusion Furnace (`炼妖合宠`)
//! - 32-Species Pet Codex (`灵兽图鉴`)
//! - 4-Category Battle Medicine Library (`战备药囊`)
//! - Mandatory double-confirmation Burn Modal (`燃魂`) & Release Modal (`放生`)

use game_data::{MedicineCategory, PetRole, PetSkillTier};
use shared_proto::ClientMsg;

use crate::ui::pet_workbench::PetWorkbenchState;
use crate::ui::ui_theme::{
    grade_color, guofeng_card_frame, BG_INSET, BORDER_GOLD, EMBER_HI, GOLD_HI, JADE_HI, PVP_HI,
    SAFE_HI, TEXT_SECONDARY,
};

pub fn role_cn(role: PetRole) -> &'static str {
    match role {
        PetRole::SpeedSupport => "配速辅助",
        PetRole::TurtleTank => "龟速血耐",
        PetRole::PhysicalBurst => "物理攻宠",
        PetRole::MagicFinisher => "法术输出",
        PetRole::ShieldGuard => "护盾反制",
    }
}

pub fn skill_tier_color(tier: PetSkillTier) -> egui::Color32 {
    match tier {
        PetSkillTier::Low => JADE_HI,
        PetSkillTier::High => egui::Color32::from_rgb(192, 132, 252),
        PetSkillTier::Special => GOLD_HI,
    }
}

pub fn push_or_banner(res: Result<ClientMsg, String>, outbound: &mut Vec<ClientMsg>, banner: &mut String) {
    match res {
        Ok(msg) => outbound.push(msg),
        Err(e) => *banner = e,
    }
}

pub fn render_fusion_tab(ui: &mut egui::Ui, state: &mut PetWorkbenchState, outbound: &mut Vec<ClientMsg>) {
    let cards = state.pet_cards();
    ui.columns(2, |cols| {
        for (col_idx, (title, is_main)) in [
            ("主宠位（65% 造型继承）", true),
            ("副宠位（35% 造型继承）", false),
        ]
        .into_iter()
        .enumerate()
        {
            cols[col_idx].colored_label(GOLD_HI, title);
            egui::ScrollArea::vertical()
                .id_salt(if is_main { "fuse_main_scroll" } else { "fuse_sub_scroll" })
                .max_height(180.0)
                .show(&mut cols[col_idx], |ui| {
                    for c in &cards {
                        let other = if is_main { state.fusion_sub_pet_id } else { state.fusion_main_pet_id };
                        let cur = if is_main { state.fusion_main_pet_id } else { state.fusion_sub_pet_id };
                        let lock = if c.burn_active { " [燃魂锁定]" } else { "" };
                        let btn = egui::Button::selectable(
                            cur == Some(c.pet_id),
                            format!("[{}] {} · 资{} · {}技{lock}", c.grade.zh_title(), c.name, c.aptitude, c.skills.len()),
                        );
                        if ui.add_enabled(!c.burn_active && other != Some(c.pet_id), btn).clicked() {
                            if is_main {
                                state.fusion_main_pet_id = Some(c.pet_id);
                            } else {
                                state.fusion_sub_pet_id = Some(c.pet_id);
                            }
                        }
                    }
                });
        }
    });

    ui.add_space(6.0);
    match state.preview_selected_fusion() {
        Ok(pv) => {
            guofeng_card_frame(BORDER_GOLD).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(GOLD_HI, format!("造型概率：主 {}% / 副 {}%", pv.main_chance_pct, pv.sub_chance_pct));
                    ui.separator();
                    ui.label(format!("预期资质：[{} ~ {}]", pv.aptitude_min, pv.aptitude_max));
                    ui.separator();
                    ui.label(format!("品级：{} ~ {}", pv.min_possible_grade.zh_title(), pv.max_possible_grade.zh_title()));
                });
                let pool_txt: Vec<String> = pv.merged_skill_pool.iter().map(|id| state.skill_name(id)).collect();
                ui.label(format!("候选技能池（{} 个 · 上限 9 技 / 2 特殊）：{}", pool_txt.len(), pool_txt.join("、")));
                if !pv.overlapping_families.is_empty() {
                    ui.colored_label(EMBER_HI, format!("[警] 重叠技能族 {} 个（高阶优先自动去重）", pv.overlapping_families.len()));
                } else {
                    ui.colored_label(SAFE_HI, "[最佳] 双方技能族无重叠，技能池最大化！");
                }
                ui.add_space(4.0);
                let enough = state.silver() >= pv.silver_cost;
                if ui
                    .add_enabled(
                        enough,
                        egui::Button::new(format!("开启炼妖合宠（消耗 {} 银两）", pv.silver_cost)),
                    )
                    .clicked()
                {
                    push_or_banner(state.request_fusion(), outbound, &mut state.feedback_banner);
                }
            });
        }
        Err(hint) => {
            ui.colored_label(TEXT_SECONDARY, hint);
        }
    }
}

pub fn render_codex_tab(ui: &mut egui::Ui, state: &mut PetWorkbenchState) {
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut state.codex_role_filter, None, "全部 32 种");
        for role in [
            PetRole::PhysicalBurst,
            PetRole::MagicFinisher,
            PetRole::SpeedSupport,
            PetRole::TurtleTank,
            PetRole::ShieldGuard,
        ] {
            ui.selectable_value(&mut state.codex_role_filter, Some(role), role_cn(role));
        }
        ui.checkbox(&mut state.codex_only_special, "仅看携天生特殊技");
    });
    ui.separator();
    egui::ScrollArea::vertical().id_salt("pet_codex_scroll").show(ui, |ui| {
        for arch in &state.data.pets.archetypes {
            if state.codex_role_filter.is_some_and(|f| f != arch.role) {
                continue;
            }
            if state.codex_only_special && arch.innate_special_skill.is_none() {
                continue;
            }
            let sp = arch
                .innate_special_skill
                .as_deref()
                .map_or_else(|| "多技合宠胚".into(), |id| format!("特·{}", state.skill_name(id)));
            egui::Frame::new()
                .fill(BG_INSET)
                .corner_radius(5.0)
                .inner_margin(egui::Margin::symmetric(8, 5))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(GOLD_HI, &arch.name);
                        ui.colored_label(JADE_HI, format!("[{}]", role_cn(arch.role)));
                        ui.label(sp);
                        ui.colored_label(TEXT_SECONDARY, format!("· 产地 {}", arch.source_maps.join("/")));
                    });
                });
        }
    });
}

fn med_cat_cn(cat: MedicineCategory) -> &'static str {
    match cat {
        MedicineCategory::HealHp => "回血/复活",
        MedicineCategory::RestoreMp => "回蓝",
        MedicineCategory::CleanseSeal => "解封",
        MedicineCategory::CleanseDebuff => "去异常",
    }
}

pub fn render_medicines_tab(ui: &mut egui::Ui, state: &PetWorkbenchState) {
    ui.colored_label(
        TEXT_SECONDARY,
        "单场限用 10 次 · 同回合阶梯药抗：第 1~2 次 100%，第 3/4/5/6+ 次依次降为 75% / 50% / 25% / 0%",
    );
    ui.separator();
    let meds = state.medicines();
    if meds.is_empty() {
        ui.weak("背包暂无战备药品。");
        return;
    }
    egui::ScrollArea::vertical().id_salt("pet_meds_scroll").show(ui, |ui| {
        for m in meds {
            let name = state
                .data
                .medicines
                .medicines
                .iter()
                .find(|s| s.id == m.medicine_id)
                .map(|s| s.name.as_str())
                .unwrap_or(&m.medicine_id);
            ui.horizontal(|ui| {
                ui.colored_label(grade_color(m.grade), format!("[{}] {}", m.grade.zh_title(), name));
                ui.colored_label(SAFE_HI, format!("[{}]", med_cat_cn(m.category)));
                ui.strong(format!("×{}", m.count));
            });
        }
    });
}

pub fn render_burn_modal(ctx: &egui::Context, state: &mut PetWorkbenchState, outbound: &mut Vec<ClientMsg>) {
    let (mut close_modal, mut do_confirm) = (false, false);
    if let Some(modal) = state.burn_modal.as_mut() {
        egui::Window::new("灵兽燃魂 · 世界级帮战后永久消失确认")
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .collapsible(false)
            .resizable(false)
            .default_width(440.0)
            .show(ctx, |ui| {
                ui.colored_label(EMBER_HI, format!("目标召唤兽：[{}] {}", modal.grade.zh_title(), modal.pet_name));
                ui.add_space(4.0);
                ui.label(&modal.warning_text);
                ui.add_space(6.0);
                ui.checkbox(&mut modal.risk_acknowledged, "我已确认：燃魂后全属性 +10%，且世界级帮战结算后永久消失");
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("暂不燃魂").clicked() {
                        close_modal = true;
                    }
                    if ui
                        .add_enabled(modal.risk_acknowledged, egui::Button::new(egui::RichText::new("确认燃魂 (+10%)").color(PVP_HI)))
                        .clicked()
                    {
                        do_confirm = true;
                    }
                });
            });
    }
    if close_modal {
        state.burn_modal = None;
    } else if do_confirm {
        push_or_banner(state.confirm_burn_modal(), outbound, &mut state.feedback_banner);
    }
}

pub fn render_release_modal(ctx: &egui::Context, state: &mut PetWorkbenchState, outbound: &mut Vec<ClientMsg>) {
    let Some(pid) = state.release_confirm_pet_id else {
        return;
    };
    let pet_info = state.pet_cards().into_iter().find(|c| c.pet_id == pid);
    let Some(card) = pet_info else {
        state.release_confirm_pet_id = None;
        return;
    };
    let (mut cancel, mut confirm) = (false, false);
    egui::Window::new("放生召唤兽确认")
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .collapsible(false)
        .resizable(false)
        .default_width(360.0)
        .show(ctx, |ui| {
            ui.label(format!(
                "确定要放生 [{}] {}（资质 {}，{} 技）吗？放生后将永久离队，并按品阶返还化灵丹。",
                card.grade.zh_title(),
                card.name,
                card.aptitude,
                card.skills.len()
            ));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("取消").clicked() {
                    cancel = true;
                }
                if ui.button(egui::RichText::new("确认放生").color(PVP_HI)).clicked() {
                    confirm = true;
                }
            });
        });
    if cancel {
        state.release_confirm_pet_id = None;
    } else if confirm {
        state.release_confirm_pet_id = None;
        push_or_banner(state.request_release_pet(pid), outbound, &mut state.feedback_banner);
    }
}
