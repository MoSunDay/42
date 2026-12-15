//! Pure-Rust WASM/Native `egui 0.36` Stage 2 Declarative-Skinned 3D Wanderer Creator & Face Sculptor.
//!
//! Renders four floating declarative-skinned Guofeng overlays framing the center 3D plain-robe turntable:
//! - Top camera toolbar (`ui_creator_bar_frame` + jade buttons + procedural dice/reset/rotate emblems)
//! - Left body rail (`ui_creator_rail_frame` + male/female emblems + active gold chips + pigment swatches)
//! - Right face rail (`ui_creator_rail_frame` + cloud dividers + 5 fine sliders)
//! - Bottom confirm bar (`ui_creator_bar_frame` + back emblem + inkstone name input + gilded CTA button)
//!
//! Zero static PNGs, zero `?` tofu glyphs!

use shared_proto::{default_appearance_for_gender, ClientMsg, HeroGender};

use crate::assets::catalog::AssetCatalog;
use crate::ui::ui_auth_creator::AuthCreatorUiState;
use crate::ui::ui_creator_scenery::paint_creator_foreground_atmosphere;
use xianforge_core::builders::actors::appearance_custom::lip_color_for_index;
use xianforge_core::builders::actors::face_canvas::{
    rasterize_gongbi_face_rgba, FaceCanvasSpec, FaceExpressionKind, HuadianStyle,
};
use xianforge_core::core::palette::hex_to_rgb;

use crate::ui::ui_face_presets::{
    chip_grid, parse_hex_rgb, swatch_row, BROW_STYLES, EYE_COLORS, EYE_STYLES, FACE_SHAPES,
    HAIR_COLORS, HAIR_STYLES, HUADIAN_STYLES, LIP_HUES, MOUTH_STYLES, SKIN_TONES,
};
use crate::ui::ui_skin::{
    paint_inline_emblem, paint_skinned_divider, show_skinned_panel, skinned_button,
    skinned_text_edit,
};
use crate::ui::ui_theme::{
    BG_INSET, BORDER_SUBTLE, GOLD_HI, JADE_HI, PVP_HI, TEXT_PRIMARY, TEXT_SECONDARY,
};

/// Render all four floating Pure-Rust Stage 2 Plain-Robe Creator overlays using declarative UI skins.
pub(crate) fn render_creator_overlays(
    ctx: &egui::Context,
    state: &mut AuthCreatorUiState,
    catalog: Option<&AssetCatalog>,
    ws_connected: bool,
    showcase_yaw_deg: &mut f32,
    outbound: &mut Vec<ClientMsg>,
) {
    let screen = ctx.content_rect();
    let fg_painter = ctx.layer_painter(egui::LayerId::background());
    paint_creator_foreground_atmosphere(
        &fg_painter,
        screen,
        state.last_frame_sec as f32,
        state.creator_zoom,
    );
    render_top_toolbar(ctx, state, catalog, showcase_yaw_deg);
    render_left_body_rail(ctx, state, catalog);
    render_right_face_rail(ctx, state, catalog);
    render_bottom_confirm_bar(ctx, state, catalog, ws_connected, outbound);
}

fn render_top_toolbar(
    ctx: &egui::Context,
    state: &mut AuthCreatorUiState,
    catalog: Option<&AssetCatalog>,
    yaw_deg: &mut f32,
) {
    egui::Area::new(egui::Id::new("xm_rust_creator_toolbar"))
        .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 14.0))
        .show(ctx, |ui| {
            let mut skin = std::mem::take(&mut state.skin);
            show_skinned_panel(
                ui,
                &mut skin,
                catalog,
                "ui_creator_bar_frame",
                egui::Margin::symmetric(14, 9),
                |ui, skin| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let body_bg = if !state.closeup { "ui_btn_chip_active_9slice" } else { "ui_btn_jade_9slice" };
                        if skinned_button(ui, skin, catalog, body_bg, None, None, "远景全身", egui::vec2(78.0, 28.0), if !state.closeup { GOLD_HI } else { TEXT_PRIMARY }, 11.5, true).on_hover_text("切换远景全身视角（滚轮向下 / 双击角色 / 按 Z）").clicked() {
                            state.set_closeup(false);
                        }
                        let face_bg = if state.closeup { "ui_btn_chip_active_9slice" } else { "ui_btn_jade_9slice" };
                        if skinned_button(ui, skin, catalog, face_bg, None, None, "近景捏脸", egui::vec2(78.0, 28.0), if state.closeup { GOLD_HI } else { TEXT_PRIMARY }, 11.5, true).on_hover_text("切换近景面部特写（滚轮向上 / 双击角色 / 按 Z）").clicked() {
                            state.set_closeup(true);
                        }
                        ui.separator();
                        if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, Some("ui_emblem_dice"), "随机捏脸", egui::vec2(92.0, 28.0), TEXT_PRIMARY, 11.5, true).clicked() {
                            state.randomize_appearance();
                        }
                        if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, Some("ui_emblem_reset"), "重置默认", egui::vec2(92.0, 28.0), TEXT_PRIMARY, 11.5, true).clicked() {
                            state.appearance = default_appearance_for_gender(state.appearance.gender);
                        }
                        if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, Some("ui_emblem_rotate"), "摆正视角", egui::vec2(92.0, 28.0), TEXT_PRIMARY, 11.5, true).clicked() {
                            *yaw_deg = 0.0;
                        }
                        ui.separator();
                        ui.label(egui::RichText::new("旋转").size(11.0).color(TEXT_SECONDARY));
                        circular_yaw_dial(ui, yaw_deg);
                    });
                },
            );
            state.skin = skin;
        });
}

fn render_left_body_rail(
    ctx: &egui::Context,
    state: &mut AuthCreatorUiState,
    catalog: Option<&AssetCatalog>,
) {
    egui::Area::new(egui::Id::new("xm_rust_creator_left"))
        .anchor(egui::Align2::LEFT_CENTER, egui::vec2(16.0, 0.0))
        .show(ctx, |ui| {
            let mut skin = std::mem::take(&mut state.skin);
            show_skinned_panel(
                ui,
                &mut skin,
                catalog,
                "ui_creator_rail_frame",
                egui::Margin::symmetric(16, 14),
                |ui, skin| {
                    ui.set_width(268.0);
                    ui.horizontal(|ui| {
                        paint_inline_emblem(ui, skin, catalog, "ui_emblem_lotus", 16.0);
                        ui.label(egui::RichText::new("素衣塑形 · 性别与发式").size(13.5).strong().color(GOLD_HI));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(egui::RichText::new("散修白衣").size(10.5).color(JADE_HI));
                        });
                    });
                    paint_skinned_divider(ui, skin, catalog, 268.0);
                    ui.label(egui::RichText::new("身姿性别").size(11.5).color(TEXT_SECONDARY));
                    ui.add_space(2.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let is_m = state.appearance.gender == HeroGender::Male;
                        let m_bg = if is_m { "ui_btn_chip_active_9slice" } else { "ui_btn_jade_9slice" };
                        if skinned_button(ui, skin, catalog, m_bg, None, Some("ui_emblem_gender_male"), "男侠 · 直裰", egui::vec2(131.0, 28.0), if is_m { GOLD_HI } else { TEXT_PRIMARY }, 11.5, true).clicked() {
                            state.switch_gender(HeroGender::Male);
                        }
                        let f_bg = if !is_m { "ui_btn_chip_active_9slice" } else { "ui_btn_jade_9slice" };
                        if skinned_button(ui, skin, catalog, f_bg, None, Some("ui_emblem_gender_female"), "女侠 · 襦裙", egui::vec2(131.0, 28.0), if !is_m { GOLD_HI } else { TEXT_PRIMARY }, 11.5, true).clicked() {
                            state.switch_gender(HeroGender::Female);
                        }
                    });
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new("国风发式（6 款）").size(11.5).color(TEXT_SECONDARY));
                    if let Some(h) = chip_grid(ui, skin, catalog, 2, HAIR_STYLES, &state.appearance.hair_style) {
                        state.appearance.hair_style = h;
                    }
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new("发色染韵").size(11.5).color(TEXT_SECONDARY));
                    if let Some(c) = swatch_row(ui, HAIR_COLORS, &state.appearance.hair_color) {
                        state.appearance.hair_color = c;
                    }
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new("肌理肤色").size(11.5).color(TEXT_SECONDARY));
                    if let Some(s) = swatch_row(ui, SKIN_TONES, &state.appearance.skin_tone) {
                        state.appearance.skin_tone = s;
                    }
                    ui.add_space(8.0);
                    egui::Frame::new()
                        .fill(BG_INSET.gamma_multiply(0.92))
                        .stroke(egui::Stroke::new(0.8, BORDER_SUBTLE))
                        .corner_radius(egui::CornerRadius::same(5))
                        .inner_margin(egui::Margin::same(7))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                paint_inline_emblem(ui, skin, catalog, "ui_emblem_sword_crest", 16.0);
                                ui.label(
                                    egui::RichText::new("创角不锁门派！素白中衣入城，自由体验后再拜入四大仙门。")
                                        .size(10.5)
                                        .color(JADE_HI),
                                );
                            });
                        });
                },
            );
            state.skin = skin;
        });
}

fn render_right_face_rail(
    ctx: &egui::Context,
    state: &mut AuthCreatorUiState,
    catalog: Option<&AssetCatalog>,
) {
    egui::Area::new(egui::Id::new("xm_rust_creator_right"))
        .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-16.0, 60.0))
        .show(ctx, |ui| {
            let mut skin = std::mem::take(&mut state.skin);
            show_skinned_panel(
                ui,
                &mut skin,
                catalog,
                "ui_creator_rail_frame",
                egui::Margin::symmetric(16, 12),
                |ui, skin| {
                    ui.set_width(292.0);
                    ui.horizontal(|ui| {
                        paint_inline_emblem(ui, skin, catalog, "ui_emblem_lotus", 16.0);
                        ui.label(egui::RichText::new("3D 精细捏脸工坊 · 实时渲染").size(13.5).strong().color(GOLD_HI));
                    });
                    paint_skinned_divider(ui, skin, catalog, 292.0);
                    let scroll_h = (ctx.content_rect().height() - 134.0).clamp(400.0, 560.0);
                    egui::ScrollArea::vertical()
                        .max_height(scroll_h)
                        .min_scrolled_height(scroll_h)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        ui.label(egui::RichText::new("脸型轮廓").size(11.0).color(TEXT_SECONDARY));
                        if let Some(v) = chip_grid(ui, skin, catalog, 4, FACE_SHAPES, &state.appearance.face_shape) {
                            state.appearance.face_shape = v;
                        }
                        ui.add_space(2.0);
                        ui.label(egui::RichText::new("眼眸神韵").size(11.0).color(TEXT_SECONDARY));
                        if let Some(v) = chip_grid(ui, skin, catalog, 2, EYE_STYLES, &state.appearance.eye_style) {
                            state.appearance.eye_style = v;
                        }
                        ui.add_space(2.0);
                        ui.label(egui::RichText::new("灵瞳色泽").size(11.0).color(TEXT_SECONDARY));
                        if let Some(v) = swatch_row(ui, EYE_COLORS, &state.appearance.eye_color) {
                            state.appearance.eye_color = v;
                        }
                        ui.add_space(2.0);
                        ui.label(egui::RichText::new("眉形与神情").size(11.0).color(TEXT_SECONDARY));
                        if let Some(v) = chip_grid(ui, skin, catalog, 4, BROW_STYLES, &state.appearance.brow_style) {
                            state.appearance.brow_style = v;
                        }
                        ui.add_space(2.0);
                        if let Some(v) = chip_grid(ui, skin, catalog, 3, MOUTH_STYLES, &state.appearance.mouth_style) {
                            state.appearance.mouth_style = v;
                        }
                        ui.add_space(2.0);
                        ui.label(egui::RichText::new("点绛唇色").size(11.0).color(TEXT_SECONDARY));
                        ui.horizontal(|ui| {
                            for &(idx, hex, name) in LIP_HUES {
                                let sel = state.appearance.lip_hue_idx == idx;
                                let (rect, resp) = ui.allocate_exact_size(egui::vec2(26.0, 20.0), egui::Sense::click());
                                ui.painter().rect_filled(rect, 4.0, parse_hex_rgb(hex));
                                ui.painter().rect_stroke(
                                    rect,
                                    4.0,
                                    egui::Stroke::new(if sel { 2.0 } else { 1.0 }, if sel { GOLD_HI } else { BORDER_SUBTLE }),
                                    egui::StrokeKind::Inside,
                                );
                                if resp.on_hover_text(name).clicked() {
                                    state.appearance.lip_hue_idx = idx;
                                }
                            }
                        });
                        ui.add_space(4.0);
                        ui.label(egui::RichText::new("五官精调滑杆").size(11.0).strong().color(GOLD_HI));
                        ui.add(egui::Slider::new(&mut state.appearance.face_width_pct, 85..=115).text("脸颊宽窄").suffix("%"));
                        ui.add(egui::Slider::new(&mut state.appearance.chin_length_pct, 85..=115).text("下颌修长").suffix("%"));
                        ui.add(egui::Slider::new(&mut state.appearance.eye_scale_pct, 82..=122).text("眼眸大小").suffix("%"));
                        ui.add(egui::Slider::new(&mut state.appearance.eye_spacing_pct, 85..=115).text("双眸间距").suffix("%"));
                        ui.add(egui::Slider::new(&mut state.appearance.brow_tilt_pct, 70..=130).text("眉峰扬度").suffix("%"));
                        ui.add_space(4.0);
                        ui.label(egui::RichText::new("眉心花钿 · 工笔妆容").size(11.0).strong().color(GOLD_HI));
                        egui::Grid::new("xm_huadian_grid").num_columns(3).spacing([4.0, 4.0]).show(ui, |ui| {
                            for (i, &(hid, hname)) in HUADIAN_STYLES.iter().enumerate() {
                                let sel = state.huadian_style == hid;
                                let bg = if sel { "ui_btn_chip_active_9slice" } else { "ui_btn_jade_9slice" };
                                if skinned_button(ui, skin, catalog, bg, None, None, hname, egui::vec2(86.0, 22.0), if sel { GOLD_HI } else { TEXT_PRIMARY }, 10.5, true).clicked() {
                                    state.huadian_style = hid;
                                }
                                if (i + 1) % 3 == 0 { ui.end_row(); }
                            }
                        });
                        render_live_gongbi_face_preview(ui, state);
                    });
                },
            );
            state.skin = skin;
        });
}

fn render_bottom_confirm_bar(
    ctx: &egui::Context,
    state: &mut AuthCreatorUiState,
    catalog: Option<&AssetCatalog>,
    ws_connected: bool,
    outbound: &mut Vec<ClientMsg>,
) {
    egui::Area::new(egui::Id::new("xm_rust_creator_bottom"))
        .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -16.0))
        .show(ctx, |ui| {
            let mut skin = std::mem::take(&mut state.skin);
            show_skinned_panel(
                ui,
                &mut skin,
                catalog,
                "ui_creator_bar_frame",
                egui::Margin::symmetric(16, 10),
                |ui, skin| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 7.0;
                        if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, Some("ui_emblem_back"), "返回登录", egui::vec2(92.0, 32.0), TEXT_PRIMARY, 11.5, true).clicked() {
                            state.reset_to_login(false, None);
                            state.logout_requested = true;
                        }
                        ui.separator();
                        ui.label(egui::RichText::new("道号").size(12.0).strong().color(GOLD_HI));
                        let name_resp = skinned_text_edit(
                            ui,
                            skin,
                            catalog,
                            &mut state.char_name,
                            176.0,
                            "起一个仙侠道号",
                            false,
                        );
                        if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, Some("ui_emblem_dice"), "随机", egui::vec2(72.0, 32.0), TEXT_PRIMARY, 11.5, true).clicked() {
                            state.char_name = state.generate_random_name();
                        }
                        let busy = state.pending == Some("create");
                        let lbl = if busy { "正在创建角色…" } else { "确认创角 · 素衣入世" };
                        let cta_btn = skinned_button(
                            ui,
                            skin,
                            catalog,
                            "ui_btn_cta_gold_9slice",
                            Some("ui_btn_cta_gold_hover_9slice"),
                            Some("ui_emblem_sword_crest"),
                            lbl,
                            egui::vec2(196.0, 34.0),
                            GOLD_HI,
                            12.5,
                            !busy,
                        );
                        let enter = name_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if cta_btn.clicked() || (enter && !busy) {
                            state.submit_create_wanderer(ws_connected, outbound);
                        }
                    });
                    if !state.status_text.is_empty() {
                        ui.add_space(3.0);
                        let c = if state.status_is_error { PVP_HI } else { TEXT_SECONDARY };
                        ui.label(egui::RichText::new(&state.status_text).size(10.5).color(c));
                    }
                },
            );
            state.skin = skin;
        });
}

fn render_live_gongbi_face_preview(ui: &mut egui::Ui, state: &mut AuthCreatorUiState) {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let ap = &state.appearance;
    ap.gender.hash(&mut h);
    ap.skin_tone.hash(&mut h);
    ap.eye_color.hash(&mut h);
    ap.hair_color.hash(&mut h);
    ap.eye_style.hash(&mut h);
    ap.brow_style.hash(&mut h);
    ap.mouth_style.hash(&mut h);
    ap.eye_scale_pct.hash(&mut h);
    ap.eye_spacing_pct.hash(&mut h);
    ap.brow_tilt_pct.hash(&mut h);
    ap.lip_hue_idx.hash(&mut h);
    state.huadian_style.hash(&mut h);
    let sig = h.finish().max(1);
    if state.face_preview_sig != sig || state.face_preview_tex.0.is_none() {
        let is_female = ap.gender == HeroGender::Female;
        let spec = FaceCanvasSpec {
            skin_rgb: hex_to_rgb(&ap.skin_tone),
            eye_rgb: hex_to_rgb(&ap.eye_color),
            hair_rgb: hex_to_rgb(&ap.hair_color),
            blush_rgb: hex_to_rgb(if is_female { "#F499B2" } else { "#EB9C98" }),
            lip_rgb: lip_color_for_index(ap.lip_hue_idx, &ap.mouth_style),
            eye_style: ap.eye_style.to_lowercase(),
            brow_style: ap.brow_style.to_lowercase(),
            mouth_style: ap.mouth_style.to_lowercase(),
            eye_scale: (ap.eye_scale_pct as f32 / 100.0).clamp(0.82, 1.22),
            eye_spacing: (ap.eye_spacing_pct as f32 / 100.0).clamp(0.85, 1.15),
            brow_tilt: (ap.brow_tilt_pct as f32 / 100.0).clamp(0.70, 1.30),
            huadian: HuadianStyle::from_u8(state.huadian_style),
            expression: FaceExpressionKind::Normal,
            is_female,
        };
        let rgba = rasterize_gongbi_face_rgba(&spec, 128);
        let img = egui::ColorImage::from_rgba_unmultiplied([128, 128], &rgba);
        let tex = ui.ctx().load_texture("xm_gongbi_face_uv_preview", img, egui::TextureOptions::LINEAR);
        state.face_preview_tex.0 = Some(tex);
        state.face_preview_sig = sig;
    }
    if let Some(ref tex) = state.face_preview_tex.0 {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.image((tex.id(), egui::vec2(64.0, 64.0)));
            ui.vertical(|ui| {
                ui.label(egui::RichText::new("工笔五官 UV 实时预览").size(10.5).strong().color(GOLD_HI));
                ui.label(egui::RichText::new("滑动滑杆 / 切换花钿 60fps 增量重绘").size(9.5).color(TEXT_SECONDARY));
            });
        });
    }
}

/// Continuous 360-degree Guofeng turntable compass dial (zero 180-degree jump, endless circular drag).
fn circular_yaw_dial(ui: &mut egui::Ui, yaw_deg: &mut f32) {
    *yaw_deg = yaw_deg.rem_euclid(360.0);
    let dial_size = 30.0_f32;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(dial_size, dial_size), egui::Sense::click_and_drag());
    let center = rect.center();
    let radius = dial_size * 0.5 - 2.0;

    if resp.double_clicked() {
        *yaw_deg = 0.0;
    } else if resp.dragged() || resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let v = pos - center;
            if v.length_sq() > 4.0 {
                // 0 deg = top (front face), clockwise positive in [0, 360)
                *yaw_deg = v.x.atan2(-v.y).to_degrees().rem_euclid(360.0);
            }
        }
    }

    let p = ui.painter();
    p.circle_filled(center, radius, BG_INSET);
    p.circle_stroke(
        center,
        radius,
        egui::Stroke::new(
            1.3,
            if resp.hovered() || resp.dragged() {
                GOLD_HI
            } else {
                crate::ui::ui_theme::BORDER_GOLD
            },
        ),
    );
    p.circle_stroke(center, radius * 0.56, egui::Stroke::new(0.6, BORDER_SUBTLE));

    for k in 0..4 {
        let a = (k as f32) * std::f32::consts::FRAC_PI_2;
        let dir = egui::vec2(a.sin(), -a.cos());
        let tick_col = if k == 0 { GOLD_HI } else { BORDER_SUBTLE };
        p.line_segment(
            [center + dir * (radius - 3.5), center + dir * (radius - 0.8)],
            egui::Stroke::new(if k == 0 { 1.4 } else { 0.9 }, tick_col),
        );
    }

    let rad = yaw_deg.to_radians();
    let dir = egui::vec2(rad.sin(), -rad.cos());
    let tip = center + dir * (radius - 2.5);
    p.line_segment([center, tip], egui::Stroke::new(1.6, JADE_HI));
    p.circle_filled(center, 2.1, crate::ui::ui_theme::BORDER_GOLD);
    p.circle_filled(tip, 3.2, GOLD_HI);

    let disp_deg = yaw_deg.round().rem_euclid(360.0) as i32;
    ui.label(
        egui::RichText::new(format!("{disp_deg:>3}°"))
            .size(11.0)
            .monospace()
            .color(GOLD_HI),
    );
    resp.on_hover_text("360° 环形拖拽旋转角色（双击回正正面）");
}
