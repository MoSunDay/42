//! Pure-Rust WASM/Native `egui 0.36` In-Game Four-Sect Initiation Hall (`拜入仙门 · 择定四大道统`).
//!
//! Un-sected plain-robed wanderers (`sect_chosen == false`) see a declarative-skinned floating
//! top-center guidance banner (`散修 · 素白中衣 -> 拜入四大仙门`), and can open the full Guofeng
//! Initiation Hall modal with native 5-axis pentagon radar chart, sect passive, all 6 core skills
//! with tooltips, and 6-point talent branch previews before emitting `ClientMsg::SelectSect`.
//! Zero static PNGs, zero `?` tofu glyphs!

use game_data::{ClassId, GameData, SkillKind};
use shared_proto::{CharSnapshot, ClientMsg, ServerMsg};

use crate::assets::catalog::AssetCatalog;
use crate::ui::typography::{rich_calligraphy_in, rich_heading_in, rich_numeric_in};
use crate::ui::ui_guofeng_art::paint_five_axis_jade_radar;
use crate::ui::ui_skin::{
    paint_inline_emblem, paint_skinned_divider, show_skinned_panel, skinned_button, UiSkinCache,
};
use crate::ui::ui_theme::{
    BG_CARD, BG_INSET, BORDER_GOLD, BORDER_SUBTLE, EMBER_HI, GOLD_HI, JADE_HI, PVP_HI, SAFE_HI,
    TEXT_PRIMARY, TEXT_SECONDARY,
};

#[derive(Debug, Clone)]
pub struct SectHallUiState {
    pub modal_open: bool,
    pub selected_sect: ClassId,
    pub pending_pledge: bool,
    pub status_error: Option<String>,
    pub delegated_to_xianguide: bool,
}

impl Default for SectHallUiState {
    fn default() -> Self {
        Self { modal_open: false, selected_sect: ClassId::Tianjian, pending_pledge: false, status_error: None, delegated_to_xianguide: false }
    }
}

impl SectHallUiState {
    pub fn pledge_selected_sect(&mut self, outbound: &mut Vec<ClientMsg>) {
        if self.pending_pledge {
            return;
        }
        self.pending_pledge = true;
        self.status_error = None;
        self.modal_open = false;
        outbound.push(ClientMsg::SelectSect { class_id: self.selected_sect });
    }

    pub fn apply_server_msg(&mut self, msg: &ServerMsg) {
        match msg {
            ServerMsg::CharSnapshot(snap) if snap.sect_chosen => {
                self.modal_open = false;
                self.pending_pledge = false;
                self.status_error = None;
            }
            ServerMsg::Error { message, .. } if self.pending_pledge => {
                self.pending_pledge = false;
                self.status_error = Some(message.clone());
                self.modal_open = true;
            }
            _ => {}
        }
    }
}

struct SectMeta {
    id: ClassId,
    name: &'static str,
    role: &'static str,
    tagline: &'static str,
    accent: egui::Color32,
    radar: [u8; 5],
}

const SECT_METAS: &[SectMeta] = &[
    SectMeta {
        id: ClassId::Lingxu, name: "灵虚宫", role: "封控先手",
        tagline: "极速封印 · 控场先机 · 失魂定身", accent: JADE_HI, radar: [96, 54, 48, 72, 95],
    },
    SectMeta {
        id: ClassId::Tianjian, name: "天剑阁", role: "物理点杀",
        tagline: "三连剑斩 · 破甲点杀 · 暴击决胜", accent: GOLD_HI, radar: [42, 98, 66, 70, 82],
    },
    SectMeta {
        id: ClassId::Xuanlei, name: "玄雷殿", role: "法系群攻",
        tagline: "五雷轰顶 · 极速法连 · 灼魂压血",
        accent: egui::Color32::from_rgb(192, 132, 252), radar: [55, 86, 98, 60, 68],
    },
    SectMeta {
        id: ClassId::Jishi, name: "济世谷", role: "疗伤复活",
        tagline: "起死回生 · 群疗解封 · 团队续航", accent: SAFE_HI, radar: [62, 38, 45, 96, 78],
    },
];

const RADAR_LABELS: &[&str; 5] = &["控场", "爆发", "面伤", "生存", "速度"];

fn sect_meta(id: ClassId) -> &'static SectMeta {
    SECT_METAS.iter().find(|m| m.id == id).unwrap_or(&SECT_METAS[1])
}

fn skill_kind_badge(kind: SkillKind) -> (&'static str, egui::Color32) {
    match kind {
        SkillKind::Seal => ("封", PVP_HI),
        SkillKind::PhysicalAttack => ("物", GOLD_HI),
        SkillKind::MagicAttack => ("法", JADE_HI),
        SkillKind::Heal | SkillKind::Revive | SkillKind::Cleanse => ("疗", SAFE_HI),
        SkillKind::Buff | SkillKind::CounterStance | SkillKind::ChargeUp => ("增", JADE_HI),
        SkillKind::Debuff => ("弱", EMBER_HI),
    }
}

fn sect_emblem_icon_id(id: ClassId) -> &'static str {
    match id {
        ClassId::Tianjian => "ui_icon_tianjian",
        ClassId::Xuanlei => "ui_icon_xuanlei",
        ClassId::Lingxu => "ui_icon_lingxu",
        ClassId::Jishi => "ui_icon_jishi",
    }
}

fn paint_pentagon_radar(ui: &mut egui::Ui, values: [u8; 5], accent: egui::Color32) {
    paint_five_axis_jade_radar(ui, egui::vec2(168.0, 152.0), RADAR_LABELS, values, accent);
}

/// Backward-compatible wrapper rendering the un-sected wanderer banner & Four-Sect Initiation Hall.
pub fn show_sect_hall_ui(
    ctx: &egui::Context,
    state: &mut SectHallUiState,
    char_snap: Option<&CharSnapshot>,
    game_data: &GameData,
    in_battle: bool,
    outbound: &mut Vec<ClientMsg>,
) {
    let mut local_skin = UiSkinCache::new();
    show_sect_hall_ui_with_catalog(ctx, state, None, &mut local_skin, char_snap, game_data, in_battle, outbound);
}

/// Full-featured entry point reusing the runtime [`AssetCatalog`] and shared [`UiSkinCache`].
#[allow(clippy::too_many_arguments)]
pub fn show_sect_hall_ui_with_catalog(
    ctx: &egui::Context,
    state: &mut SectHallUiState,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    char_snap: Option<&CharSnapshot>,
    game_data: &GameData,
    in_battle: bool,
    outbound: &mut Vec<ClientMsg>,
) {
    let Some(snap) = char_snap else {
        return;
    };
    if snap.sect_chosen || in_battle {
        state.modal_open = false;
        state.pending_pledge = false;
        return;
    }

    if !state.modal_open {
        if !state.delegated_to_xianguide {
            render_guide_banner(ctx, state, catalog, skin);
        }
        return;
    }
    render_sect_modal(ctx, state, catalog, skin, game_data, outbound);
}

fn render_guide_banner(
    ctx: &egui::Context,
    state: &mut SectHallUiState,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
) {
    egui::Area::new(egui::Id::new("xm_rust_sect_guide_banner"))
        .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 56.0))
        .show(ctx, |ui| {
            show_skinned_panel(ui, skin, catalog, "ui_creator_bar_frame", egui::Margin::symmetric(14, 7), |ui, skin| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    paint_inline_emblem(ui, skin, catalog, "ui_emblem_lotus", 15.0);
                    ui.label(egui::RichText::new("当前身份：散修 · 素白中衣（尚未择宗）").size(12.0).color(TEXT_PRIMARY));
                    let cta = skinned_button(
                        ui, skin, catalog, "ui_btn_cta_gold_9slice", Some("ui_btn_cta_gold_hover_9slice"),
                        Some("ui_emblem_sword_crest"), "拜入四大仙门", egui::vec2(126.0, 26.0), GOLD_HI, 12.0, true,
                    );
                    if cta.clicked() {
                        state.modal_open = true;
                    }
                });
            });
        });
}

fn render_sect_modal(
    ctx: &egui::Context,
    state: &mut SectHallUiState,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    game_data: &GameData,
    outbound: &mut Vec<ClientMsg>,
) {
    let meta = sect_meta(state.selected_sect);
    let cls_spec = game_data.classes.classes.iter().find(|c| c.id == meta.id);
    let screen = ctx.content_rect();
    ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, egui::Id::new("xm_sect_scrim")))
        .rect_filled(screen, 0.0, egui::Color32::from_rgba_unmultiplied(6, 10, 22, 118));

    egui::Area::new(egui::Id::new("xm_rust_sect_hall_modal"))
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            show_skinned_panel(
                ui,
                skin,
                catalog,
                "ui_login_card_frame",
                egui::Margin::symmetric(20, 16),
                |ui, skin| {
                    ui.set_width(724.0);
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                paint_inline_emblem(ui, skin, catalog, "ui_emblem_lotus", 18.0);
                                ui.label(egui::RichText::new("四大仙门 · 拜师择道大殿").size(16.5).strong().color(GOLD_HI));
                            });
                            ui.label(egui::RichText::new("择定道统后立即解锁全部 6 核心技与 6 点道途专精；原有性别、发型、捏脸与穿戴装备完整保留。").size(11.0).color(TEXT_SECONDARY));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                            if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, None, "稍后再选", egui::vec2(82.0, 28.0), TEXT_PRIMARY, 11.5, true).clicked() {
                                state.modal_open = false;
                            }
                        });
                    });
                    ui.add_space(4.0);
                    paint_skinned_divider(ui, skin, catalog, 724.0);
                    ui.add_space(6.0);

                    ui.horizontal_top(|ui| {
                        ui.vertical(|ui| {
                            ui.set_width(160.0);
                            for s in SECT_METAS {
                                let sel = state.selected_sect == s.id;
                                let bg_id = if sel { "ui_btn_chip_active_9slice" } else { "ui_btn_jade_9slice" };
                                let btn = skinned_button(
                                    ui, skin, catalog, bg_id, None,
                                    Some(sect_emblem_icon_id(s.id)),
                                    &format!("{} · {}", s.name, s.role), egui::vec2(156.0, 42.0),
                                    if sel { GOLD_HI } else { s.accent }, 12.0, true,
                                );
                                if btn.clicked() {
                                    state.selected_sect = s.id;
                                }
                                ui.add_space(6.0);
                            }
                        });
                        ui.add_space(10.0);
                        ui.vertical(|ui| {
                            ui.set_width(548.0);
                            // Giant translucent Guofeng sect ink-emblem watermark behind detail card
                            if let Some(tex) = skin.ensure(ui.ctx(), catalog, sect_emblem_icon_id(meta.id)).map(|c| c.handle.id()) {
                                let wm_rect = egui::Rect::from_min_size(
                                    ui.min_rect().left_top() + egui::vec2(340.0, 6.0),
                                    egui::vec2(156.0, 156.0),
                                );
                                ui.painter().image(
                                    tex,
                                    wm_rect,
                                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                                    egui::Color32::from_rgba_unmultiplied(meta.accent.r(), meta.accent.g(), meta.accent.b(), 28),
                                );
                            }
                            ui.horizontal(|ui| {
                                paint_inline_emblem(ui, skin, catalog, sect_emblem_icon_id(meta.id), 22.0);
                                ui.label(rich_heading_in(ui.ctx(), meta.name, 17.5, GOLD_HI));
                                ui.label(rich_calligraphy_in(ui.ctx(), format!("{} · {}", meta.role, meta.tagline), 12.5, meta.accent));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.label(egui::RichText::new("资质 100 · 全技即满").size(10.5).color(SAFE_HI));
                                });
                            });
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                paint_pentagon_radar(ui, meta.radar, meta.accent);
                                ui.add_space(8.0);
                                ui.vertical(|ui| {
                                    for (idx, lbl) in RADAR_LABELS.iter().enumerate() {
                                        let v = meta.radar[idx];
                                        ui.horizontal(|ui| {
                                            ui.label(egui::RichText::new(*lbl).size(11.0).color(TEXT_SECONDARY));
                                            let (bar_r, _) = ui.allocate_exact_size(egui::vec2(260.0, 10.0), egui::Sense::hover());
                                            ui.painter().rect_filled(bar_r, 3.0, BG_INSET);
                                            ui.painter().rect_filled(
                                                egui::Rect::from_min_size(bar_r.min, egui::vec2(bar_r.width() * (v as f32 / 100.0), bar_r.height())),
                                                3.0,
                                                meta.accent,
                                            );
                                            ui.label(rich_numeric_in(ui.ctx(), format!("{v}"), 11.0, GOLD_HI));
                                        });
                                        ui.add_space(4.0);
                                    }
                                });
                            });
                            if let Some(spec) = cls_spec {
                                egui::Frame::new()
                                    .fill(BG_CARD)
                                    .stroke(egui::Stroke::new(1.0, BORDER_GOLD.linear_multiply(0.55)))
                                    .corner_radius(egui::CornerRadius::same(6))
                                    .inner_margin(egui::Margin::symmetric(10, 6))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            paint_inline_emblem(ui, skin, catalog, "ui_emblem_lotus", 14.0);
                                            ui.label(egui::RichText::new(format!("门派被动 · {}", spec.passive.name)).size(12.0).strong().color(GOLD_HI));
                                        });
                                        ui.label(egui::RichText::new(&spec.passive.description).size(11.0).color(TEXT_SECONDARY));
                                    });
                                ui.add_space(6.0);
                                ui.label(egui::RichText::new("入宗即全解锁 6 核心技（悬停看详述）").size(11.5).strong().color(GOLD_HI));
                                let core_skills: Vec<_> = spec.skills.iter().take(6).collect();
                                for pair in core_skills.chunks(2) {
                                    ui.horizontal(|ui| {
                                        for sk in pair {
                                            let (k_lbl, k_col) = skill_kind_badge(sk.kind);
                                            let resp = egui::Frame::new()
                                                .fill(BG_INSET)
                                                .stroke(egui::Stroke::new(0.8, BORDER_SUBTLE))
                                                .corner_radius(egui::CornerRadius::same(5))
                                                .inner_margin(egui::Margin::symmetric(8, 4))
                                                .show(ui, |ui| {
                                                    ui.set_width(248.0);
                                                    ui.horizontal(|ui| {
                                                        ui.label(egui::RichText::new(format!("[{k_lbl}]")).size(10.5).strong().color(k_col));
                                                        ui.label(egui::RichText::new(&sk.name).size(11.5).color(TEXT_PRIMARY));
                                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                            ui.label(egui::RichText::new(format!("法力 {}", sk.mp_cost)).size(10.0).color(TEXT_SECONDARY));
                                                        });
                                                    });
                                                })
                                                .response;
                                            resp.on_hover_text(format!("{}（目标 {} 个 · 法力 {}）\n{}", sk.name, sk.max_targets, sk.mp_cost, sk.description));
                                        }
                                    });
                                    ui.add_space(3.0);
                                }
                                ui.add_space(4.0);
                                ui.label(egui::RichText::new("6 点道途专精路线").size(11.5).strong().color(GOLD_HI));
                                ui.horizontal_wrapped(|ui| {
                                    for t in spec.talents.iter().take(4) {
                                        let r = egui::Frame::new()
                                            .fill(BG_CARD)
                                            .stroke(egui::Stroke::new(0.8, BORDER_SUBTLE))
                                            .corner_radius(egui::CornerRadius::same(4))
                                            .inner_margin(egui::Margin::symmetric(7, 3))
                                            .show(ui, |ui| {
                                                ui.label(egui::RichText::new(&t.name).size(11.0).color(GOLD_HI));
                                            })
                                            .response;
                                        r.on_hover_text(&t.description);
                                    }
                                });
                            }
                        });
                    });

                    ui.add_space(6.0);
                    paint_skinned_divider(ui, skin, catalog, 724.0);
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let (msg, col) = match &state.status_error {
                            Some(err) => (err.as_str(), PVP_HI),
                            None => ("注：立誓入宗后可随时在城内免费洗点切换本门专精流派。", TEXT_SECONDARY),
                        };
                        ui.label(egui::RichText::new(msg).size(11.0).color(col));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let pledge_btn = skinned_button(
                                ui, skin, catalog, "ui_btn_cta_gold_9slice", Some("ui_btn_cta_gold_hover_9slice"),
                                Some("ui_emblem_sword_crest"), &format!("拜入【{}】· 立誓入宗", meta.name),
                                egui::vec2(216.0, 34.0), GOLD_HI, 13.0, !state.pending_pledge,
                            );
                            if pledge_btn.clicked() {
                                state.pledge_selected_sect(outbound);
                            }
                        });
                    });
                },
            );
        });
}
