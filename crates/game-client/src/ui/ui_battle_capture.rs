//! Pure-Rust WASM/Native `egui 0.36` In-Battle Pet Capture UI:
//! - Lightweight capture tool picker (`徒手` / `缚灵索 ×N` / `玄玉捕灵网 ×N`)
//! - Authoritative deterministic live capture-rate preview via `game_core::compute_capture_rate_bps`
//! - Blinking overhead `野生可捕` / `丙+/需全歼护灵生效` badges & live aiming `%`
//! - Top-center hourly victory-escrow reminder banner.

use game_core::battle::capture::compute_capture_rate_bps;
use game_core::battle::status::StatusEffect;
use game_data::{GameData, Grade};
use shared_proto::{BattleContext, BattleUnitSnapshot, CharSnapshot, ItemContainer};

use crate::assets::catalog::AssetCatalog;
use crate::battle_scene::{format_captured_pet_label, BattleClientState};
use crate::ui::item_icon_cache::ItemIconCache;
use crate::ui::ui_battle_target::PendingBattleAction;
use crate::ui::ui_pet_realm_spawns::hourly_spawn_grade_color;
use crate::ui::ui_theme::{
    boxed_frame, grade_color, grade_seal_bg, paint_tex_tile, BG_CARD, BG_INSET, BORDER_GOLD,
    BORDER_SUBTLE, EMBER_HI, GOLD_HI, JADE_HI, SAFE_HI, TEXT_SECONDARY,
};

pub const CAPTURE_TOOL_ROPE_ID: &str = "item_pet_capture_rope";
pub const CAPTURE_TOOL_JADE_NET_ID: &str = "item_pet_capture_jade_net";

/// Pure display descriptor for one capture tool option inside the battle capture drawer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureToolOption {
    pub item_def_id: Option<&'static str>,
    pub label: &'static str,
    pub asset_id: &'static str,
    pub grade: Grade,
    /// `None` means unlimited (barehand); `Some(n)` is live Bag stock count.
    pub stock: Option<u32>,
    pub bonus_summary: &'static str,
}

impl CaptureToolOption {
    #[inline]
    pub const fn enabled(&self) -> bool {
        match self.stock {
            None => true,
            Some(n) => n > 0,
        }
    }
}

/// True when the active battle takes place inside `L01` Pet Progression Realm.
pub fn is_pet_realm_battle(battle: &BattleClientState) -> bool {
    battle
        .snapshot
        .as_ref()
        .is_some_and(|s| matches!(s.context, BattleContext::PetRealm { .. }))
}

/// True when `u` is a live enemy unit flagged `wild_capture.capturable == true`.
pub fn is_unit_capturable_enemy(battle: &BattleClientState, u: &BattleUnitSnapshot) -> bool {
    u.unit_ref.side != battle.self_unit_ref.side
        && u.alive
        && u.pet_meta
            .as_ref()
            .and_then(|m| m.wild_capture.as_ref())
            .is_some_and(|w| w.capturable)
}

/// True if at least one enemy unit on the battlefield is alive and capturable.
pub fn has_alive_capturable_enemy(battle: &BattleClientState) -> bool {
    battle.snapshot.as_ref().is_some_and(|snap| {
        snap.units
            .iter()
            .any(|u| is_unit_capturable_enemy(battle, u))
    })
}

/// True when the right-hand battle rail 「捕捉」 button should be highlighted and interactive.
pub fn can_use_capture_rail(battle: &BattleClientState) -> bool {
    is_pet_realm_battle(battle) && has_alive_capturable_enemy(battle)
}

/// Count usable stacks of `item_def_id` currently inside the player's Bag container.
pub fn capture_tool_bag_count(char_snap: Option<&CharSnapshot>, item_def_id: &str) -> u32 {
    let Some(snap) = char_snap else {
        return 0;
    };
    snap.inventory
        .stacks
        .iter()
        .filter(|s| s.container == ItemContainer::Bag && s.item_def_id == item_def_id)
        .map(|s| s.count)
        .sum()
}

/// Build the canonical 3-option capture tool list: Barehand / 缚灵索 / 玄玉捕灵网.
pub fn build_capture_tool_options(char_snap: Option<&CharSnapshot>) -> Vec<CaptureToolOption> {
    vec![
        CaptureToolOption {
            item_def_id: None,
            label: "徒手驭灵",
            asset_id: "pet_paopao",
            grade: Grade::Wu,
            stock: None,
            bonus_summary: "无消耗 · 基础捕获率",
        },
        CaptureToolOption {
            item_def_id: Some(CAPTURE_TOOL_ROPE_ID),
            label: "缚灵索",
            asset_id: CAPTURE_TOOL_ROPE_ID,
            grade: Grade::Bing,
            stock: Some(capture_tool_bag_count(char_snap, CAPTURE_TOOL_ROPE_ID)),
            bonus_summary: "捕获率 +15% · 万灵栖境专用",
        },
        CaptureToolOption {
            item_def_id: Some(CAPTURE_TOOL_JADE_NET_ID),
            label: "玄玉捕灵网",
            asset_id: CAPTURE_TOOL_JADE_NET_ID,
            grade: Grade::Yi,
            stock: Some(capture_tool_bag_count(char_snap, CAPTURE_TOOL_JADE_NET_ID)),
            bonus_summary: "捕获率 +20% · 丙+额外 +15%",
        },
    ]
}

/// Deterministically preview the exact capture success rate (in basis points `0..=10000`)
/// for a capturable unit using the exact server formula `game_core::compute_capture_rate_bps`.
pub fn preview_unit_capture_rate_bps(
    data: &GameData,
    u: &BattleUnitSnapshot,
    tool_item_def_id: Option<&str>,
) -> Option<u16> {
    let meta = u.pet_meta.as_ref()?;
    let wild = meta.wild_capture.as_ref()?;
    if !wild.capturable || !u.alive {
        return None;
    }
    let grade = wild
        .revealed_grade
        .or(meta.grade)
        .unwrap_or(Grade::Ding);
    let statuses: Vec<StatusEffect> = u
        .statuses
        .iter()
        .map(|s| StatusEffect::new(s.key.clone(), s.remaining_turns, s.value))
        .collect();
    Some(compute_capture_rate_bps(
        data,
        u.hp,
        u.max_hp,
        grade,
        &statuses,
        tool_item_def_id,
    ))
}

/// Render the lightweight capture tool drawer inside the right battle popover.
/// Returns `Some((tool_item_def_id, display_name))` when the player clicks a tool to start aiming.
pub fn render_capture_tool_drawer(
    ui: &mut egui::Ui,
    battle: &BattleClientState,
    char_snap: Option<&CharSnapshot>,
    catalog: Option<&AssetCatalog>,
    mut icon_cache: Option<&mut ItemIconCache>,
) -> Option<(Option<String>, String)> {
    let tools = build_capture_tool_options(char_snap);
    let capturables: Vec<&BattleUnitSnapshot> = battle
        .snapshot
        .as_ref()
        .map(|s| {
            s.units
                .iter()
                .filter(|u| is_unit_capturable_enemy(battle, u))
                .collect()
        })
        .unwrap_or_default();

    ui.label(
        egui::RichText::new("选择捕灵器具后点击战场中的野生召唤兽（压低血量或封印可显著提升捕获率）")
            .size(10.5)
            .color(TEXT_SECONDARY),
    );
    ui.add_space(5.0);

    let mut picked: Option<(Option<String>, String)> = None;
    for opt in &tools {
        let enabled = opt.enabled() && !capturables.is_empty();
        let stroke = if enabled {
            grade_color(opt.grade)
        } else {
            BORDER_SUBTLE
        };
        let qty_txt = match opt.stock {
            None => "无限".to_string(),
            Some(n) => format!("×{n}"),
        };
        let resp = boxed_frame(
            if enabled { BG_CARD } else { BG_INSET },
            stroke,
            1.0,
            6,
            8,
            5,
        )
        .show(ui, |ui| {
            ui.set_min_size(egui::vec2(436.0, 38.0));
            ui.horizontal(|ui| {
                let (ir, _) = ui.allocate_exact_size(egui::vec2(30.0, 30.0), egui::Sense::hover());
                let tid = match (icon_cache.as_deref_mut(), catalog) {
                    (Some(c), Some(cat)) => {
                        c.ensure_asset_icon(ui.ctx(), cat, opt.asset_id, opt.grade, 60)
                    }
                    _ => None,
                };
                paint_tex_tile(
                    ui.painter(),
                    ir,
                    tid,
                    grade_seal_bg(opt.grade),
                    stroke,
                    4.0,
                    "捕",
                    10.5,
                    stroke,
                );
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(format!("{} {qty_txt}", opt.label))
                                .size(12.0)
                                .strong()
                                .color(if enabled { grade_color(opt.grade) } else { TEXT_SECONDARY }),
                        );
                        ui.label(
                            egui::RichText::new(opt.bonus_summary)
                                .size(10.0)
                                .color(TEXT_SECONDARY),
                        );
                    });
                    if let Some(first_t) = capturables.first() {
                        if let Some(bps) =
                            preview_unit_capture_rate_bps(&battle.data, first_t, opt.item_def_id)
                        {
                            let hp_pct = (first_t.hp as f32 / first_t.max_hp.max(1) as f32 * 100.0)
                                .round() as u32;
                            ui.label(
                                egui::RichText::new(format!(
                                    "当前预估 → {}：{:.1}%（HP {}%）",
                                    first_t.name,
                                    f32::from(bps) / 100.0,
                                    hp_pct
                                ))
                                .size(10.0)
                                .color(if bps >= 5000 { SAFE_HI } else { GOLD_HI }),
                            );
                        }
                    }
                });
            });
        })
        .response
        .interact(if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        });

        let tip = if opt.enabled() {
            "点击选择后，在战场点击目标召唤兽即可投掷捕获"
        } else {
            "行囊中该捕灵道具库存不足"
        };
        if resp.on_hover_text(tip).clicked() && enabled {
            picked = Some((
                opt.item_def_id.map(str::to_string),
                opt.label.to_string(),
            ));
        }
        ui.add_space(4.0);
    }

    picked
}

/// Render the glowing gold top-center victory-escrow reminder banner whenever an hourly Bing+
/// summon has been captured mid-battle and awaits clearing all guardian NPCs.
pub fn render_capture_escrow_banner(ctx: &egui::Context, battle: &BattleClientState) {
    let Some(latest) = battle.escrowed_captures.last() else {
        return;
    };
    let labeled = format_captured_pet_label(&latest.pet_name, latest.grade);
    let banner_txt = format!("已暂锁{labeled}，击败全部护灵 NPC 即可正式收归囊中！");

    egui::Area::new(egui::Id::new("xm_battle_capture_escrow_banner"))
        .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 118.0))
        .order(egui::Order::Foreground)
        .interactable(false)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(egui::Color32::from_rgba_unmultiplied(30, 22, 10, 236))
                .stroke(egui::Stroke::new(1.5, BORDER_GOLD))
                .corner_radius(egui::CornerRadius::same(8))
                .inner_margin(egui::Margin::symmetric(14, 6))
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(banner_txt)
                            .size(12.0)
                            .strong()
                            .color(GOLD_HI),
                    );
                });
        });
}

/// Pure helper returning `(text, color, font_size)` overhead badge lines for a capturable wild enemy unit.
pub fn capturable_overhead_badge_lines(
    battle: &BattleClientState,
    u: &BattleUnitSnapshot,
    pending_action: Option<&PendingBattleAction>,
    pulse: f32,
) -> Vec<(String, egui::Color32, f32)> {
    if !is_unit_capturable_enemy(battle, u) {
        return Vec::new();
    }
    let Some(wild) = u.pet_meta.as_ref().and_then(|m| m.wild_capture.as_ref()) else {
        return Vec::new();
    };
    let mut lines = Vec::with_capacity(2);
    let blink_alpha = (165.0 + pulse * 90.0).clamp(0.0, 255.0) as u8;
    let blink_gold = egui::Color32::from_rgba_unmultiplied(251, 191, 36, blink_alpha);

    if wild.is_hourly_boss {
        let g_col = wild.revealed_grade.map(hourly_spawn_grade_color).unwrap_or(GOLD_HI);
        let g_txt = wild.revealed_grade.map(|g| format!("{}品", g.zh_title())).unwrap_or_else(|| "丙+".to_string());
        let score_txt = wild.revealed_rating_score.map(|s| format!("·评{s}")).unwrap_or_default();
        lines.push((format!("[{g_txt}{score_txt} · 需全歼护灵生效]"), g_col, 9.0));
    } else {
        lines.push(("✦ 野生可捕".to_string(), blink_gold, 9.0));
    }

    if let Some(PendingBattleAction::CapturePet { tool_item_def_id, .. }) = pending_action {
        if let Some(bps) = preview_unit_capture_rate_bps(&battle.data, u, tool_item_def_id.as_deref()) {
            let hp_pct = (u.hp as f32 / u.max_hp.max(1) as f32 * 100.0).round() as u32;
            let rate_col = if bps >= 5500 { SAFE_HI } else if bps >= 3000 { JADE_HI } else { EMBER_HI };
            lines.push((format!("捕获 {:.1}% · HP {}%", f32::from(bps) / 100.0, hp_pct), rate_col, 9.5));
        }
    }
    lines
}

/// Paint blinking 「野生可捕」 / 「丙+/需全歼护灵生效」 badges and live aiming capture-rate `%`
/// inside a projected battlefield unit's overhead nameplate.
pub fn paint_capturable_overhead_badges(
    ui: &mut egui::Ui,
    battle: &BattleClientState,
    u: &BattleUnitSnapshot,
    pending_action: Option<&PendingBattleAction>,
    pulse: f32,
) {
    for (txt, col, sz) in capturable_overhead_badge_lines(battle, u, pending_action, pulse) {
        ui.label(egui::RichText::new(txt).size(sz).strong().color(col));
    }
}
