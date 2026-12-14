//! 「仙坊代工委造」 pure-Rust `egui 0.36` UI (`我是委托人` & `我是接单工匠`).
//!
//! Calls `xianlife::commission::compute_commission_fee_split` & `compute_craft_score` directly
//! for transparent 5% tax & +10% reputation score previews.

use game_data::{ArtifactCategory, GameData};
use shared_proto::{
    CharSnapshot, ClientMsg, LifeCommand, LifeCommissionPayload, WireCommissionStatus,
    WireLifeSkillKind,
};
use xianlife::commission::compute_commission_fee_split;
use xianlife::craft::beast_taming::{RECIPE_TAME_FUSE_PETS, RECIPE_TAME_LEARN_BOOK};
use xianlife::ranking::compute_craft_score_with_commission_bps;
use xianlife::spec::{find_recipe, LifeSkillSpec};

use crate::ui::life_state::{wire_profession_title, LifeClientState};
use crate::ui::life_workbench::{LifeWorkbenchSelection, TamingSubTab};
use crate::ui::ui_theme::{
    guofeng_card_frame, BORDER_GOLD, GOLD_HI, JADE_HI, PVP_HI, SAFE_HI, TEXT_PRIMARY,
    TEXT_SECONDARY,
};

fn describe_payload(payload: &LifeCommissionPayload, data: &GameData) -> String {
    match payload {
        LifeCommissionPayload::ForgeEquip { recipe_id, appearance_id } => {
            let app = data.equipment_appearance(appearance_id).map_or(appearance_id.as_str(), |a| a.name.as_str());
            format!("打造装备：{app}（{recipe_id}）")
        }
        LifeCommissionPayload::BrewMedicine { recipe_id } => format!("炼丹委造：{recipe_id}"),
        LifeCommissionPayload::CraftArtifact { artifact_id, .. } => {
            let name = data.artifact(artifact_id).map_or(artifact_id.as_str(), |a| a.name.as_str());
            format!("铸炼法器：{name}")
        }
        LifeCommissionPayload::RefineArtifactEssence { recipe_id } => format!("灵韵凝炼：{recipe_id}"),
        LifeCommissionPayload::TameLearnBook { pet_id, low_skill_id, protected_skill_id } => {
            format!("宠物打书：宠#{pet_id} 铭刻 {low_skill_id}（护心：{}）", protected_skill_id.as_deref().unwrap_or("无"))
        }
        LifeCommissionPayload::TameFusePets { main_pet_id, sub_pet_id } => format!("百兽炼妖：主宠#{main_pet_id} + 副宠#{sub_pet_id}"),
    }
}

fn status_zh(s: WireCommissionStatus) -> (&'static str, egui::Color32) {
    match s {
        WireCommissionStatus::Open => ("待接单", JADE_HI),
        WireCommissionStatus::Completed => ("已完成", SAFE_HI),
        WireCommissionStatus::Cancelled => ("已撤销", TEXT_SECONDARY),
        WireCommissionStatus::Expired => ("已过期退款", PVP_HI),
    }
}

pub fn render_commission_tab(
    ui: &mut egui::Ui,
    state: &mut LifeClientState,
    sel: &mut LifeWorkbenchSelection,
    snap: &CharSnapshot,
    data: &GameData,
    spec: &LifeSkillSpec,
    outbound: &mut Vec<ClientMsg>,
) {
    ui.horizontal(|ui| {
        ui.selectable_value(&mut sel.commission_crafter_mode, false, "我是委托人（发单 / 我的委造）");
        ui.selectable_value(&mut sel.commission_crafter_mode, true, "我是接单工匠（专精大厅）");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("刷新订单").clicked() {
                let prof = if sel.commission_crafter_mode {
                    state.profile.profession
                } else {
                    None
                };
                outbound.push(ClientMsg::Life(LifeCommand::QueryCommissions {
                    profession: prof,
                    mine_only: !sel.commission_crafter_mode,
                }));
            }
        });
    });
    ui.colored_label(
        TEXT_SECONDARY,
        "双锁原子托管：发单即锁定材料与灵兽（灵兽所有权始终归属委托人，不可交易/放生，100% 零骗宠）；大师接单一步原子结算，扣 5% 坊市税，大师赚取 95% 银两与 +10% 口碑积分！",
    );
    ui.add_space(4.0);

    if sel.commission_crafter_mode {
        render_crafter_hall(ui, state, snap, data, spec, outbound);
    } else {
        render_client_panel(ui, state, sel, snap, data, spec, outbound);
    }
}

fn build_selected_commission_payload(
    sel: &LifeWorkbenchSelection,
    data: &GameData,
) -> Option<(LifeCommissionPayload, &'static str)> {
    match sel.track_tab {
        WireLifeSkillKind::EquipForge => {
            let rid = if sel.equip_masterwork {
                "forge_equip_masterwork"
            } else {
                "forge_equip_standard"
            };
            Some((
                LifeCommissionPayload::ForgeEquip {
                    recipe_id: rid.to_string(),
                    appearance_id: sel.equip_appearance_id.clone(),
                },
                rid,
            ))
        }
        WireLifeSkillKind::Alchemy => Some((
            LifeCommissionPayload::BrewMedicine {
                recipe_id: sel.alchemy_recipe_id.clone(),
            },
            "alchemy_heal_bing",
        )),
        WireLifeSkillKind::ArtifactCraft => {
            if sel.artifact_essence_mode {
                Some((
                    LifeCommissionPayload::RefineArtifactEssence {
                        recipe_id: sel.essence_recipe_id.clone(),
                    },
                    "artifact_refine_essence_minor",
                ))
            } else {
                let is_major = data
                    .artifact(&sel.artifact_id)
                    .is_some_and(|a| a.category == ArtifactCategory::MajorTactic);
                let rid = if is_major {
                    "artifact_major_tactic"
                } else {
                    "artifact_minor_tactic"
                };
                Some((
                    LifeCommissionPayload::CraftArtifact {
                        recipe_id: rid.to_string(),
                        artifact_id: sel.artifact_id.clone(),
                    },
                    rid,
                ))
            }
        }
        WireLifeSkillKind::BeastTaming => match sel.taming_subtab {
            TamingSubTab::LearnBook => {
                let pid = sel.book_pet_id?;
                if sel.book_low_skill_id.is_empty() {
                    return None;
                }
                Some((
                    LifeCommissionPayload::TameLearnBook {
                        pet_id: pid,
                        low_skill_id: sel.book_low_skill_id.clone(),
                        protected_skill_id: sel.book_protected_skill_id.clone(),
                    },
                    RECIPE_TAME_LEARN_BOOK,
                ))
            }
            TamingSubTab::FusePets => {
                let m = sel.fuse_main_pet_id?;
                let s = sel.fuse_sub_pet_id?;
                if m == s {
                    return None;
                }
                Some((
                    LifeCommissionPayload::TameFusePets {
                        main_pet_id: m,
                        sub_pet_id: s,
                    },
                    RECIPE_TAME_FUSE_PETS,
                ))
            }
        },
    }
}

fn render_client_panel(
    ui: &mut egui::Ui,
    state: &mut LifeClientState,
    sel: &mut LifeWorkbenchSelection,
    snap: &CharSnapshot,
    data: &GameData,
    spec: &LifeSkillSpec,
    outbound: &mut Vec<ClientMsg>,
) {
    ui.columns(2, |cols| {
        // Left: Publish new commission order
        guofeng_card_frame(BORDER_GOLD).show(&mut cols[0], |ui| {
            ui.colored_label(GOLD_HI, "发布新委造单（复用工坊所选配方/外观/灵兽）");
            ui.horizontal_wrapped(|ui| {
                for kind in [
                    WireLifeSkillKind::EquipForge,
                    WireLifeSkillKind::Alchemy,
                    WireLifeSkillKind::ArtifactCraft,
                    WireLifeSkillKind::BeastTaming,
                ] {
                    if ui
                        .selectable_label(sel.track_tab == kind, wire_profession_title(kind))
                        .clicked()
                    {
                        sel.track_tab = kind;
                    }
                }
            });

            ui.horizontal(|ui| {
                if let Some((cid, name)) = &state.commission_target_crafter {
                    ui.colored_label(SAFE_HI, format!("定向大师：{name} (#{cid})"));
                    if ui.small_button("改为公开大厅").clicked() {
                        state.commission_target_crafter = None;
                    }
                } else {
                    ui.colored_label(JADE_HI, "发布模式：公开大厅（所有对应专精大师可接单）");
                }
            });

            ui.horizontal(|ui| {
                ui.label("代工手续费（银两）：");
                ui.add(
                    egui::DragValue::new(&mut sel.commission_fee_silver)
                        .range(spec.commission.min_fee_silver..=10_000_000)
                        .speed(500),
                );
            });

            let split = compute_commission_fee_split(
                sel.commission_fee_silver,
                spec.commission.market_tax_bps,
            );
            ui.colored_label(
                TEXT_SECONDARY,
                format!(
                    "税费明细：代工费 {} | 5% 坊市税销毁 {} | 大师实得 {}",
                    split.gross_fee_silver, split.tax_burned_silver, split.crafter_net_silver
                ),
            );

            let built = build_selected_commission_payload(sel, data);
            if let Some((payload, fallback_rid)) = built {
                let lookup_rid = match &payload {
                    LifeCommissionPayload::BrewMedicine { recipe_id }
                    | LifeCommissionPayload::RefineArtifactEssence { recipe_id } => recipe_id.as_str(),
                    _ => fallback_rid,
                };
                let recipe_silver = find_recipe(spec, lookup_rid).map_or(0, |r| r.silver_cost);
                let total_escrow = sel.commission_fee_silver.saturating_add(recipe_silver);
                ui.colored_label(TEXT_PRIMARY, format!("委造内容：{}", describe_payload(&payload, data)));
                ui.colored_label(
                    if snap.silver >= total_escrow { SAFE_HI } else { PVP_HI },
                    format!("需托管银两合计：{total_escrow}（含配方银两 {recipe_silver}）"),
                );
                if ui
                    .add_enabled(
                        snap.silver >= total_escrow,
                        egui::Button::new("发布双锁代工委造"),
                    )
                    .clicked()
                {
                    outbound.push(ClientMsg::Life(LifeCommand::CreateCommission {
                        target_crafter_char_id: state.commission_target_crafter.as_ref().map(|(c, _)| *c),
                        fee_silver: sel.commission_fee_silver,
                        payload,
                    }));
                }
            } else {
                ui.colored_label(PVP_HI, "请先在「工坊作业」选定目标灵兽与灵诀书后再发单。");
            }
        });

        // Right: My commissions + 1-click cancel
        guofeng_card_frame(BORDER_GOLD.linear_multiply(0.75)).show(&mut cols[1], |ui| {
            ui.colored_label(GOLD_HI, "我发布的委造单");
            egui::ScrollArea::vertical().max_height(290.0).show(ui, |ui| {
                let mine: Vec<_> = state
                    .commissions
                    .iter()
                    .filter(|o| o.client_char_id == snap.char_id)
                    .collect();
                if mine.is_empty() {
                    ui.colored_label(TEXT_SECONDARY, "暂无本人委造单。");
                }
                for ord in mine {
                    let (st_zh, st_col) = status_zh(ord.status);
                    guofeng_card_frame(BORDER_GOLD.linear_multiply(0.4)).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.colored_label(GOLD_HI, format!("#{}", ord.commission_id));
                            ui.colored_label(st_col, format!("[{st_zh}]"));
                            ui.colored_label(TEXT_PRIMARY, format!("费用 {} 银", ord.fee_silver));
                        });
                        ui.colored_label(TEXT_SECONDARY, describe_payload(&ord.payload, data));
                        if ord.status == WireCommissionStatus::Open
                            && ui.small_button("撤销委造并全额退还").clicked()
                        {
                            outbound.push(ClientMsg::Life(LifeCommand::CancelCommission {
                                commission_id: ord.commission_id,
                            }));
                        }
                    });
                }
            });
        });
    });
}

fn render_crafter_hall(
    ui: &mut egui::Ui,
    state: &LifeClientState,
    snap: &CharSnapshot,
    data: &GameData,
    spec: &LifeSkillSpec,
    outbound: &mut Vec<ClientMsg>,
) {
    let Some(my_prof) = state.profile.profession else {
        guofeng_card_frame(PVP_HI.linear_multiply(0.7)).show(ui, |ui| {
            ui.colored_label(GOLD_HI, "请先学习一项生活技能专精，方可承接对应赛道的仙坊代工委造！");
        });
        return;
    };

    guofeng_card_frame(BORDER_GOLD).show(ui, |ui| {
        ui.colored_label(
            GOLD_HI,
            format!(
                "专精接单大厅 · {}（当前精力 {}/{} | 代工额外 +10% 口碑积分）",
                wire_profession_title(my_prof),
                state.profile.current_vigor,
                state.profile.max_vigor
            ),
        );
        ui.separator();
        let matching: Vec<_> = state
            .commissions
            .iter()
            .filter(|o| {
                o.status == WireCommissionStatus::Open
                    && o.profession == my_prof
                    && o.client_char_id != snap.char_id
                    && (o.target_crafter_char_id.is_none()
                        || o.target_crafter_char_id == Some(snap.char_id))
            })
            .collect();

        if matching.is_empty() {
            ui.colored_label(TEXT_SECONDARY, "当前大厅暂无匹配你专精的待接委造单，请点击「刷新订单」。");
            return;
        }
        egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
            for ord in matching {
                let split = compute_commission_fee_split(ord.fee_silver, spec.commission.market_tax_bps);
                let est_score = compute_craft_score_with_commission_bps(
                    ord.vigor_cost,
                    10_000,
                    0,
                    true,
                    spec.ranking.commission_score_bonus_bps,
                );
                let enough_vigor = state.profile.current_vigor >= ord.vigor_cost;
                guofeng_card_frame(BORDER_GOLD.linear_multiply(0.5)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let tag = if ord.target_crafter_char_id.is_some() {
                            "【定向邀约】"
                        } else {
                            "【公开】"
                        };
                        ui.colored_label(GOLD_HI, format!("{tag} #{} · 委托人：{}", ord.commission_id, ord.client_name));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add_enabled(enough_vigor, egui::Button::new("原子接单出货").small())
                                .clicked()
                            {
                                outbound.push(ClientMsg::Life(LifeCommand::AcceptCommission {
                                    commission_id: ord.commission_id,
                                }));
                            }
                        });
                    });
                    ui.colored_label(TEXT_PRIMARY, describe_payload(&ord.payload, data));
                    ui.colored_label(
                        SAFE_HI,
                        format!(
                            "消耗精力 {} | 税后实得银两 +{}（税 {}）| 保底积分 +{}（含+10%口碑）",
                            ord.vigor_cost,
                            split.crafter_net_silver,
                            split.tax_burned_silver,
                            est_score
                        ),
                    );
                });
            }
        });
    });
}
