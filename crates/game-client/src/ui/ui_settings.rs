//! Pure-Rust `egui 0.36` Shenwu-style System Settings Modal (`系统设置`, Shortcut: `Alt+S`).
//! Controls live WebAudio BGM/SFX mute & volume, battle camera motion preset, PVE playback speed & hotkey help.

use crate::assets::catalog::AssetCatalog;
use crate::ui::ui_skin::{
    paint_inline_emblem, paint_skinned_divider, show_skinned_panel, skinned_button, UiSkinCache,
};
use crate::ui::ui_theme::{
    boxed_frame, BG_CARD, BORDER_SUBTLE, GOLD_HI, JADE_HI, PVP_HI, TEXT_PRIMARY, TEXT_SECONDARY,
};
use crate::ui::ui_world_hud::WorldHudAction;

/// Persistent client-side system settings synchronized live to WebAudio & battle camera/speed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemSettingsState {
    pub open: bool,
    pub bgm_enabled: bool,
    pub bgm_volume_pct: u8,
    pub sfx_enabled: bool,
    pub sfx_volume_pct: u8,
    /// `0 = Standard`, `1 = Reduced`, `2 = Static`
    pub camera_preset: u8,
    /// `0 = 1.0x Classic`, `1 = 1.35x Brisk`, `2 = 1.75x Swift`
    pub battle_speed: u8,
    /// Set when camera preset or battle speed changes so WASM bridge syncs once.
    pub battle_sync_dirty: bool,
}

impl Default for SystemSettingsState {
    fn default() -> Self {
        Self {
            open: false,
            bgm_enabled: true,
            bgm_volume_pct: 80,
            sfx_enabled: true,
            sfx_volume_pct: 90,
            camera_preset: 0,
            battle_speed: 0,
            battle_sync_dirty: false,
        }
    }
}

impl SystemSettingsState {
    /// Pure helper computing normalized `(bgm_gain, sfx_gain)` multipliers in `0.0..=1.0`.
    pub fn effective_audio_gains(&self) -> (f32, f32) {
        let bgm = if self.bgm_enabled {
            (self.bgm_volume_pct.min(100) as f32) / 100.0
        } else {
            0.0
        };
        let sfx = if self.sfx_enabled {
            (self.sfx_volume_pct.min(100) as f32) / 100.0
        } else {
            0.0
        };
        (bgm, sfx)
    }

    pub fn reset_defaults(&mut self) {
        let was_open = self.open;
        *self = Self::default();
        self.open = was_open;
        self.battle_sync_dirty = true;
    }
}

/// Render the centered `系统设置（Alt+S）` modal (works identically in World & Battle modes).
pub fn show_system_settings_window(
    ctx: &egui::Context,
    settings: &mut SystemSettingsState,
    hotkey_help_open: &mut bool,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    in_battle: bool,
    actions: &mut Vec<WorldHudAction>,
) {
    if !settings.open {
        return;
    }
    let mut close_clicked = false;
    egui::Area::new(egui::Id::new("xm_rust_system_settings_modal"))
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            show_skinned_panel(
                ui,
                skin,
                catalog,
                "ui_login_card_frame",
                egui::Margin::symmetric(16, 14),
                |ui, skin| {
                    ui.set_width(468.0);
                    ui.horizontal(|ui| {
                        paint_inline_emblem(ui, skin, catalog, "ui_emblem_lotus", 16.0);
                        ui.label(
                            egui::RichText::new("仙盟斩道 · 系统设置（Alt+S）")
                                .size(14.5)
                                .strong()
                                .color(GOLD_HI),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if skinned_button(
                                ui, skin, catalog, "ui_btn_jade_9slice", None, None,
                                "关闭", egui::vec2(56.0, 24.0), TEXT_PRIMARY, 11.0, true,
                            )
                            .clicked()
                            {
                                close_clicked = true;
                            }
                        });
                    });
                    ui.add_space(4.0);
                    paint_skinned_divider(ui, skin, catalog, 468.0);
                    ui.add_space(6.0);

                    // 1. Audio Section
                    boxed_frame(BG_CARD, BORDER_SUBTLE, 0.9, 6, 10, 8).show(ui, |ui| {
                        ui.set_width(446.0);
                        ui.label(egui::RichText::new("声音与音乐").size(12.0).strong().color(GOLD_HI));
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut settings.bgm_enabled, "背景音乐 (BGM)");
                            ui.add_enabled(
                                settings.bgm_enabled,
                                egui::Slider::new(&mut settings.bgm_volume_pct, 0..=100).suffix("%"),
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut settings.sfx_enabled, "战斗与界面音效");
                            ui.add_enabled(
                                settings.sfx_enabled,
                                egui::Slider::new(&mut settings.sfx_volume_pct, 0..=100).suffix("%"),
                            );
                        });
                    });

                    ui.add_space(7.0);

                    // 2. Display & Battle Presentation Section
                    boxed_frame(BG_CARD, BORDER_SUBTLE, 0.9, 6, 10, 8).show(ui, |ui| {
                        ui.set_width(446.0);
                        ui.label(egui::RichText::new("画面与战斗演出").size(12.0).strong().color(JADE_HI));
                        ui.add_space(5.0);
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("战斗镜头：").size(11.0).color(TEXT_SECONDARY));
                            for (idx, lbl) in [(0u8, "标准动感"), (1, "柔和减震"), (2, "静止护眼")] {
                                let sel = settings.camera_preset == idx;
                                let bg = if sel { "ui_btn_chip_active_9slice" } else { "ui_btn_jade_9slice" };
                                if skinned_button(
                                    ui, skin, catalog, bg, None, None, lbl,
                                    egui::vec2(82.0, 24.0), if sel { GOLD_HI } else { TEXT_PRIMARY }, 10.5, true,
                                ).clicked() {
                                    settings.camera_preset = idx;
                                    settings.battle_sync_dirty = true;
                                }
                            }
                        });
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("PVE 倍速：").size(11.0).color(TEXT_SECONDARY));
                            for (idx, lbl) in [(0u8, "1.0x 经典"), (1, "1.35x 轻快"), (2, "1.75x 疾速")] {
                                let sel = settings.battle_speed == idx;
                                let bg = if sel { "ui_btn_chip_active_9slice" } else { "ui_btn_jade_9slice" };
                                if skinned_button(
                                    ui, skin, catalog, bg, None, None, lbl,
                                    egui::vec2(82.0, 24.0), if sel { GOLD_HI } else { TEXT_PRIMARY }, 10.5, true,
                                ).clicked() {
                                    settings.battle_speed = idx;
                                    settings.battle_sync_dirty = true;
                                }
                            }
                        });
                        ui.label(
                            egui::RichText::new("说明：PVP 切磋与帮战由服务端权威锁定 1.0x 公平演出速率。")
                                .size(9.5)
                                .color(TEXT_SECONDARY),
                        );
                        if !in_battle {
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new("场景视距：").size(11.0).color(TEXT_SECONDARY));
                                if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, None, "拉近", egui::vec2(58.0, 23.0), TEXT_PRIMARY, 10.5, true).clicked() {
                                    actions.push(WorldHudAction::ZoomDelta(-0.9));
                                }
                                if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, None, "拉远", egui::vec2(58.0, 23.0), TEXT_PRIMARY, 10.5, true).clicked() {
                                    actions.push(WorldHudAction::ZoomDelta(0.9));
                                }
                                if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, None, "默认视距", egui::vec2(76.0, 23.0), JADE_HI, 10.5, true).clicked() {
                                    actions.push(WorldHudAction::ZoomReset);
                                }
                            });
                        }
                    });

                    ui.add_space(6.0);
                    boxed_frame(BG_CARD, BORDER_SUBTLE, 0.9, 6, 10, 8).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(egui::RichText::new("账号与登录").size(12.0).strong().color(GOLD_HI));
                                ui.label(
                                    egui::RichText::new("安全退出当前角色并返回登录界面，可随时切换其他账号。")
                                        .size(9.8)
                                        .color(TEXT_SECONDARY),
                                );
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if skinned_button(
                                    ui, skin, catalog, "ui_btn_jade_9slice", None, Some("ui_emblem_back"),
                                    "退出登录 / 切换账号", egui::vec2(142.0, 28.0), PVP_HI, 11.0, true,
                                ).clicked() {
                                    actions.push(WorldHudAction::LogoutToLogin);
                                    close_clicked = true;
                                }
                            });
                        });
                    });

                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if skinned_button(
                            ui, skin, catalog, "ui_btn_jade_9slice", None, None,
                            "神武快捷键一览 (Alt+H)", egui::vec2(168.0, 26.0), GOLD_HI, 11.0, true,
                        ).clicked() {
                            *hotkey_help_open = true;
                            close_clicked = true;
                        }
                        if skinned_button(
                            ui, skin, catalog, "ui_btn_jade_9slice", None, None,
                            "恢复默认", egui::vec2(84.0, 26.0), TEXT_SECONDARY, 11.0, true,
                        ).clicked() {
                            settings.reset_defaults();
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if skinned_button(
                                ui, skin, catalog, "ui_btn_cta_gold_9slice", None, None,
                                "确定", egui::vec2(76.0, 26.0), GOLD_HI, 11.5, true,
                            ).clicked() {
                                close_clicked = true;
                            }
                        });
                    });
                },
            );
        });
    if close_clicked {
        settings.open = false;
    }
}
