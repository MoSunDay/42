//! Pure-Rust WASM/Native `egui 0.36` Interactive Free `5×3` Party Formation Grid Column.
//!
//! Displays preset buttons, 3 rows (`前排`/`中排`/`后排`) × 5 columns with `宠跟人走` anchors,
//! independent member effect badges, and click-to-place / click-to-swap squad positioning.

use game_core::{FORMATION_GRID_COLS, FORMATION_GRID_ROWS};
use game_data::{FormationPos, GameData, PartyEffectKind};
use shared_proto::{ClientMsg, PartySnapshot};

use crate::assets::catalog::AssetCatalog;
use crate::ui::party_panel::{build_formation_grid_view, PartyPanelState};
use crate::ui::ui_skin::{skinned_button, UiSkinCache};
use crate::ui::ui_theme::{
    BG_CARD, BG_INSET, BORDER_SUBTLE, EMBER_HI, GOLD_HI, JADE_HI, SAFE_HI, TEXT_PRIMARY,
    TEXT_SECONDARY,
};

pub(crate) fn effect_color(eff: PartyEffectKind) -> egui::Color32 {
    match eff {
        PartyEffectKind::Balanced => TEXT_SECONDARY,
        PartyEffectKind::Offense => EMBER_HI,
        PartyEffectKind::DamageReduction => JADE_HI,
        PartyEffectKind::Speed => GOLD_HI,
        PartyEffectKind::Vitality => SAFE_HI,
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_formation_board_column(
    ui: &mut egui::Ui,
    party: &PartySnapshot,
    party_state: &mut PartyPanelState,
    game_data: &GameData,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    can_edit: bool,
    outbound: &mut Vec<ClientMsg>,
) {
    ui.vertical(|ui| {
        ui.set_width(376.0);
        ui.label(
            egui::RichText::new("自由 5×3 阵法布阵（选中成员点格落位 · 宠跟人走）")
                .size(11.5)
                .strong()
                .color(GOLD_HI),
        );
        if can_edit && !game_data.party_formation.presets.is_empty() {
            ui.add_space(3.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(5.0, 4.0);
                for preset in &game_data.party_formation.presets {
                    let resp = skinned_button(
                        ui,
                        skin,
                        catalog,
                        "ui_btn_jade_9slice",
                        None,
                        None,
                        &preset.name,
                        egui::vec2(82.0, 24.0),
                        TEXT_PRIMARY,
                        10.5,
                        true,
                    );
                    if resp.on_hover_text(&preset.description).clicked() {
                        outbound.push(PartyPanelState::cmd_apply_preset(&preset.id));
                    }
                }
            });
        }
        ui.add_space(5.0);
        let cells = build_formation_grid_view(Some(party));
        let row_names = ["前排", "中排", "后排"];
        for row in 0..FORMATION_GRID_ROWS {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(row_names.get(row as usize).copied().unwrap_or("排"))
                        .size(10.5)
                        .color(TEXT_SECONDARY),
                );
                for col in 0..FORMATION_GRID_COLS {
                    let cell = &cells[(row * FORMATION_GRID_COLS + col) as usize];
                    let is_sel = cell
                        .occupant
                        .as_ref()
                        .is_some_and(|o| Some(o.char_id) == party_state.selected_member_id);
                    let (fill, stroke) = match &cell.occupant {
                        Some(_) if is_sel => (egui::Color32::from_rgb(86, 62, 24), GOLD_HI),
                        Some(occ) => (BG_CARD, effect_color(occ.effect)),
                        None => (BG_INSET, BORDER_SUBTLE),
                    };
                    let resp = egui::Frame::new()
                        .fill(fill)
                        .stroke(egui::Stroke::new(if is_sel { 1.6 } else { 1.0 }, stroke))
                        .corner_radius(egui::CornerRadius::same(5))
                        .inner_margin(egui::Margin::same(4))
                        .show(ui, |ui| {
                            ui.set_min_size(egui::vec2(60.0, 52.0));
                            ui.set_max_size(egui::vec2(60.0, 52.0));
                            ui.vertical_centered(|ui| {
                                if let Some(ref occ) = cell.occupant {
                                    ui.label(egui::RichText::new("宠").size(9.0).color(SAFE_HI));
                                    let short_n: String = occ.name.chars().take(4).collect();
                                    ui.label(
                                        egui::RichText::new(short_n)
                                            .size(10.5)
                                            .strong()
                                            .color(TEXT_PRIMARY),
                                    );
                                    ui.label(
                                        egui::RichText::new(format!("[{}]", occ.effect.short_tag()))
                                            .size(9.5)
                                            .color(effect_color(occ.effect)),
                                    );
                                } else {
                                    ui.add_space(14.0);
                                    ui.label(
                                        egui::RichText::new(format!("{},{}", col + 1, row + 1))
                                            .size(10.0)
                                            .color(BORDER_SUBTLE),
                                    );
                                }
                            });
                        })
                        .response
                        .interact(egui::Sense::click());
                    if resp.clicked() {
                        if let Some(ref occ) = cell.occupant {
                            if can_edit
                                && party_state
                                    .selected_member_id
                                    .is_some_and(|s| s != occ.char_id)
                            {
                                if let Some(sel_id) = party_state.selected_member_id {
                                    outbound.push(PartyPanelState::cmd_set_member_pos(
                                        sel_id,
                                        FormationPos::new(col, row),
                                    ));
                                }
                            } else {
                                party_state.selected_member_id = Some(occ.char_id);
                            }
                        } else if can_edit {
                            if let Some(sel_id) = party_state.selected_member_id {
                                outbound.push(PartyPanelState::cmd_set_member_pos(
                                    sel_id,
                                    FormationPos::new(col, row),
                                ));
                            }
                        }
                    }
                }
            });
            ui.add_space(3.0);
        }
    });
}
