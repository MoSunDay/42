//! Pure-Rust WASM/Native `egui 0.36` floating 2.5D nameplates & pre-battle confirmation
//! dialog for hourly visible guaranteed Bing+ summons (`L01` 万灵栖境).

use game_data::Grade;
use shared_proto::{ClientMsg, PetRealmSpawnState, PetRealmSpawnView};
use xianforge_core::core::math3d::Vec3;
use xianforge_core::MapData;

use crate::assets::catalog::AssetCatalog;
use crate::render_core::Camera25D;
use crate::scene_layout::{hourly_spawn_world_pos, is_spawn_visible_in_scene};
use crate::ui::ui_pet_realm_hud::{format_countdown_mm_ss, grade_zh_tag, PetRealmHudState};
use crate::ui::ui_skin::{
    paint_inline_emblem, paint_skinned_divider, show_skinned_panel, skinned_button, UiSkinCache,
};
use crate::ui::ui_theme::{
    BG_INSET, BORDER_GOLD, EMBER_HI, GOLD_HI, JADE_HI, SAFE_HI, TEXT_PRIMARY, TEXT_SECONDARY,
};

/// Screen-projected overhead nameplate anchor for one visible hourly Bing+ summon.
#[derive(Debug, Clone)]
pub struct ProjectedPetRealmSpawn {
    pub spawn: PetRealmSpawnView,
    pub screen_pos: egui::Pos2,
    pub world_pos: [f32; 3],
}

/// Interactive user intent emitted by hourly spawn floating nameplates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PetRealmSpawnOverlayAction {
    /// Walk to the spawn's interaction radius and present the pre-battle confirmation popup.
    WalkAndEngage {
        spawn_id: u64,
        label: String,
        pos_x: u16,
        pos_y: u16,
    },
}

/// Exact Tiangan-grade accent color for hourly Bing+ spawn nameplates:
/// - 丙 (`Bing`): `#60A5FA`
/// - 乙 (`Yi`):   `#C084FC`
/// - 甲 (`Jia`):  `#FBBF24`
pub const fn hourly_spawn_grade_color(grade: Grade) -> egui::Color32 {
    match grade {
        Grade::Bing => egui::Color32::from_rgb(0x60, 0xA5, 0xFA),
        Grade::Yi => egui::Color32::from_rgb(0xC0, 0x84, 0xFC),
        Grade::Jia => egui::Color32::from_rgb(0xFB, 0xBF, 0x24),
        Grade::Ding => SAFE_HI,
        Grade::Wu => TEXT_SECONDARY,
    }
}

/// Project all visible (`Available` | `Engaged`) hourly spawns to logical `egui` screen coordinates.
#[allow(clippy::too_many_arguments)]
pub fn project_pet_realm_spawns(
    spawns: &[PetRealmSpawnView],
    map: &MapData,
    camera: &Camera25D,
    phys_w: u32,
    phys_h: u32,
    pixels_per_point: f32,
    time_sec: f32,
) -> Vec<ProjectedPetRealmSpawn> {
    let ppp = pixels_per_point.max(0.5);
    let logical_w = (phys_w.max(1) as f32) / ppp;
    let logical_h = (phys_h.max(1) as f32) / ppp;
    let mut out = Vec::new();
    for spawn in spawns {
        if !is_spawn_visible_in_scene(spawn.state) {
            continue;
        }
        let world_pos = hourly_spawn_world_pos(map, spawn, time_sec);
        let head = Vec3::new(world_pos[0], world_pos[1] + 2.05, world_pos[2]);
        let Some([u, v]) = camera.project_to_norm(head, phys_w, phys_h) else {
            continue;
        };
        if !(-0.08..=1.08).contains(&u) || !(-0.08..=1.08).contains(&v) {
            continue;
        }
        out.push(ProjectedPetRealmSpawn {
            spawn: spawn.clone(),
            screen_pos: egui::pos2(u * logical_w, v * logical_h),
            world_pos,
        });
    }
    out
}

/// Render projected Guofeng overhead nameplates for every visible hourly Bing+ spawn on `L01`.
pub fn render_pet_realm_spawn_nameplates(
    ctx: &egui::Context,
    projected: &[ProjectedPetRealmSpawn],
    now_ms: u64,
    actions: &mut Vec<PetRealmSpawnOverlayAction>,
) {
    for item in projected {
        let sp = &item.spawn;
        let g_tag = grade_zh_tag(sp.grade);
        let g_col = hourly_spawn_grade_color(sp.grade);
        let avail = sp.state == PetRealmSpawnState::Available;
        let (status_txt, status_col) = match sp.state {
            PetRealmSpawnState::Available => ("可挑战".to_string(), SAFE_HI),
            PetRealmSpawnState::Engaged => {
                let who = sp.engaged_by_name.as_deref().unwrap_or("道友");
                (format!("激战中·{who}"), EMBER_HI)
            }
            _ => continue,
        };
        let rem_txt = format_countdown_mm_ss(sp.expires_at_ms, now_ms);
        let plate_w = 216.0_f32;
        let anchor = egui::pos2(item.screen_pos.x - plate_w * 0.5, item.screen_pos.y - 44.0);

        egui::Area::new(egui::Id::new(("xm_pet_realm_spawn_plate", sp.spawn_id)))
            .fixed_pos(anchor)
            .order(egui::Order::Background)
            .show(ctx, |ui| {
                let frame_stroke = if avail {
                    egui::Stroke::new(1.2, g_col.linear_multiply(0.90))
                } else {
                    egui::Stroke::new(1.2, EMBER_HI.linear_multiply(0.90))
                };
                let resp = egui::Frame::new()
                    .fill(BG_INSET.gamma_multiply(0.90))
                    .stroke(frame_stroke)
                    .corner_radius(egui::CornerRadius::same(6))
                    .inner_margin(egui::Margin::symmetric(8, 5))
                    .show(ui, |ui| {
                        ui.set_width(plate_w - 16.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                egui::RichText::new(format!(
                                    "[整点明雷 · {g_tag}] {}",
                                    sp.pet_name
                                ))
                                .size(11.5)
                                .strong()
                                .color(g_col),
                            );
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(&status_txt)
                                        .size(10.0)
                                        .strong()
                                        .color(status_col),
                                );
                                ui.label(
                                    egui::RichText::new(format!("· 剩余 {rem_txt}"))
                                        .size(10.0)
                                        .color(TEXT_SECONDARY),
                                );
                            });
                        });
                    })
                    .response
                    .interact(egui::Sense::click());

                let tip = if avail {
                    "点击自动寻路接近并迎战整点丙+明雷与护灵使团"
                } else {
                    "其他道友正与护灵使团激战中"
                };
                if resp.on_hover_text(tip).clicked() && avail {
                    actions.push(PetRealmSpawnOverlayAction::WalkAndEngage {
                        spawn_id: sp.spawn_id,
                        label: format!("[{g_tag}] {}", sp.pet_name),
                        pos_x: sp.pos_x,
                        pos_y: sp.pos_y,
                    });
                }
            });
    }
}

/// Render the concise pre-battle confirmation modal once the player reaches an hourly Bing+ spawn.
pub fn render_pet_realm_engage_confirm_modal(
    ctx: &egui::Context,
    pet_state: &mut PetRealmHudState,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    outbound: &mut Vec<ClientMsg>,
) {
    let Some(target_id) = pet_state.pending_engage_spawn_id else {
        return;
    };
    let Some(spawn) = pet_state
        .active_spawns
        .iter()
        .find(|s| s.spawn_id == target_id)
        .cloned()
    else {
        pet_state.pending_engage_spawn_id = None;
        return;
    };

    let g_tag = grade_zh_tag(spawn.grade);
    let g_col = hourly_spawn_grade_color(spawn.grade);
    let avail = spawn.state == PetRealmSpawnState::Available;
    let rem_txt = format_countdown_mm_ss(spawn.expires_at_ms, pet_state.now_ms);
    let mut close_modal = false;

    let screen = ctx.content_rect();
    ctx.layer_painter(egui::LayerId::new(
        egui::Order::Middle,
        egui::Id::new("xm_pet_realm_engage_scrim"),
    ))
    .rect_filled(screen, 0.0, egui::Color32::from_rgba_unmultiplied(6, 10, 22, 115));

    egui::Area::new(egui::Id::new("xm_pet_realm_engage_confirm_modal"))
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            show_skinned_panel(
                ui,
                skin,
                catalog,
                "ui_login_card_frame",
                egui::Margin::symmetric(18, 14),
                |ui, skin| {
                    ui.set_width(406.0);
                    ui.horizontal(|ui| {
                        paint_inline_emblem(ui, skin, catalog, "ui_emblem_lotus", 16.0);
                        ui.label(
                            egui::RichText::new("整点明雷 · 护灵首领迎战确认")
                                .size(14.5)
                                .strong()
                                .color(GOLD_HI),
                        );
                    });
                    ui.add_space(4.0);
                    paint_skinned_divider(ui, skin, catalog, 406.0);
                    ui.add_space(6.0);

                    egui::Frame::new()
                        .fill(BG_INSET.gamma_multiply(0.92))
                        .stroke(egui::Stroke::new(1.0, BORDER_GOLD.linear_multiply(0.80)))
                        .corner_radius(egui::CornerRadius::same(6))
                        .inner_margin(egui::Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.set_width(386.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(format!("[{g_tag}] {}", spawn.pet_name))
                                        .size(14.0)
                                        .strong()
                                        .color(g_col),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "综合评分 {} · 剩余 {rem_txt}",
                                                spawn.rating_score
                                            ))
                                            .size(11.0)
                                            .color(JADE_HI),
                                        );
                                    },
                                );
                            });
                            ui.add_space(4.0);
                            ui.label(
                                egui::RichText::new(
                                    "本次明雷保底丙+且由精英护灵使团镇守，捕获后需全歼护灵 NPC 生效。",
                                )
                                .size(11.5)
                                .color(TEXT_PRIMARY),
                            );
                            if !avail {
                                ui.add_space(3.0);
                                ui.label(
                                    egui::RichText::new("该明雷当前正被其他道友挑战，请稍候或等待下一轮整点刷新。")
                                        .size(11.0)
                                        .strong()
                                        .color(EMBER_HI),
                                );
                            }
                        });

                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if skinned_button(
                                ui,
                                skin,
                                catalog,
                                "ui_btn_cta_gold_9slice",
                                Some("ui_btn_cta_gold_hover_9slice"),
                                None,
                                "择星迎战明雷",
                                egui::vec2(128.0, 28.0),
                                GOLD_HI,
                                12.0,
                                avail,
                            )
                            .clicked()
                            {
                                outbound.push(crate::ui::challenge_tier_state::build_open_dialogue_msg(
                                    game_data::DialogueChallengeKind::PetRealmHourlyBoss,
                                    "L01",
                                    Some(spawn.spawn_id),
                                    None,
                                ));
                                close_modal = true;
                            }
                            ui.add_space(8.0);
                            if skinned_button(
                                ui,
                                skin,
                                catalog,
                                "ui_btn_jade_9slice",
                                None,
                                None,
                                "暂且退避",
                                egui::vec2(88.0, 28.0),
                                TEXT_SECONDARY,
                                11.5,
                                true,
                            )
                            .clicked()
                            {
                                close_modal = true;
                            }
                        });
                    });
                },
            );
        });

    if close_modal {
        pet_state.pending_engage_spawn_id = None;
    }
}
