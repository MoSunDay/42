//! REST API handlers for XianForge Studio's "素衣底模 + 6 部位自由混搭试衣台" (Paper-Doll Dressing Room).
//!
//! Endpoints:
//! - `GET  /api/paperdoll/catalog` — 4 plain-robe heroes, 6 slots, 312 Guofeng appearances, 52 full sets (sword/spear/orb/fan), 5 tiers
//! - `POST /api/paperdoll/compose` — live 6-slot mix-and-match composition returning WebGL2 3D IR + stats
//! - `POST /api/paperdoll/render`  — high-quality 2x SSAA Guofeng deferred PNG snapshot of any combination

use std::sync::{Arc, Mutex};

use xianforge_core::{
    builtin_appearances, builtin_style_sets, compose_character_with_equipment, paperdoll_cache_key,
    resolve_builtin_appearance, tier_visual_profile, PaperDollPieceSpec, PaperDollSlot,
    PaperDollTier, PaperDollWeaponType,
};

use crate::core::blueprint::load_blueprint;
use crate::core::data::{parse_json, Value};
use crate::render::rasterizer::{compute_camera_framing, render_model_frame, RenderOptions};

use super::http::{json_err, json_ok, HttpRequest};
use super::ConsoleState;

const STUDIO_HEROES: &[(&str, &str)] = &[
    ("hero_jianxiake", "天剑阁 · 剑侠客"),
    ("hero_xuancaie", "济世谷 · 玄彩娥"),
    ("hero_longtaizi", "玄雷殿 · 龙太子"),
    ("hero_lingxugong", "灵虚宫 · 灵虚公"),
];

const STUDIO_SLOTS: &[(&str, &str)] = &[
    ("armor", "铠甲 / 衣袍"),
    ("helmet", "头冠 / 头盔"),
    ("weapon", "手持武器"),
    ("belt", "腰带 / 腰封"),
    ("boots", "战靴 / 云履"),
    ("necklace", "项链 / 披帛"),
];

fn parse_pieces_from_payload(payload: &Value) -> Vec<PaperDollPieceSpec> {
    let mut out = Vec::new();
    let Some(list) = payload.get("pieces").and_then(|v| v.as_seq()) else {
        return out;
    };
    for item in list {
        let app_id = item.get_str("appearance_id", "").trim().to_string();
        if app_id.is_empty() || app_id == "none" {
            continue;
        }
        let tier = PaperDollTier::from_str_flex(&item.get_str("grade", "Bing"));
        let burn = item.get_bool("burn_active", false);
        if let Some(mut spec) = resolve_builtin_appearance(&app_id, tier, burn) {
            if let Some(slot) = PaperDollSlot::from_str_flex(&item.get_str("slot", "")) {
                spec.slot = slot;
            }
            out.push(spec);
        }
    }
    out
}

fn compose_for_studio(
    hero_id: &str,
    pieces: &[PaperDollPieceSpec],
    state: &Arc<Mutex<ConsoleState>>,
) -> Result<(String, xianforge_core::AssetModel), String> {
    let assets_dir = state.lock().unwrap().assets_dir.clone();
    let (resolved, _) = load_blueprint(hero_id, &assets_dir)?;
    let key = paperdoll_cache_key(hero_id, pieces);
    let model = compose_character_with_equipment(&resolved, pieces)?;
    Ok((key, model))
}

/// `GET /api/paperdoll/catalog` — complete metadata powering the Studio Dressing Room UI.
pub(super) fn api_paperdoll_catalog() -> (u16, &'static str, Vec<u8>) {
    let heroes: Vec<Value> = STUDIO_HEROES
        .iter()
        .map(|(id, name)| {
            let mut m = Value::empty_map();
            m.insert("id", Value::Str((*id).to_string()));
            m.insert("name", Value::Str((*name).to_string()));
            m
        })
        .collect();
    let slots: Vec<Value> = STUDIO_SLOTS
        .iter()
        .map(|(id, name)| {
            let mut m = Value::empty_map();
            m.insert("id", Value::Str((*id).to_string()));
            m.insert("name", Value::Str((*name).to_string()));
            m
        })
        .collect();
    let styles: Vec<Value> = builtin_style_sets()
        .iter()
        .map(|s| {
            let mut m = Value::empty_map();
            m.insert("id", Value::Str(s.style_tag.to_string()));
            m.insert("name", Value::Str(s.set_name.to_string()));
            m.insert("weapon_type", Value::Str(s.weapon_type.as_str().to_string()));
            m.insert("weapon_zh", Value::Str(s.weapon_type.zh_name().to_string()));
            m.insert("primary_color", Value::Str(s.primary_color.to_string()));
            m.insert("weapon_id", Value::Str(s.weapon_id.to_string()));
            m.insert("accent_color", Value::Str(s.accent_color.to_string()));
            m
        })
        .collect();
    let weapon_types: Vec<Value> = [
        PaperDollWeaponType::Sword,
        PaperDollWeaponType::Spear,
        PaperDollWeaponType::Orb,
        PaperDollWeaponType::Fan,
    ]
    .iter()
    .map(|wt| {
        let mut m = Value::empty_map();
        m.insert("id", Value::Str(wt.as_str().to_string()));
        m.insert("name", Value::Str(wt.zh_name().to_string()));
        m
    })
    .collect();
    let tiers: Vec<Value> = [
        PaperDollTier::Wu,
        PaperDollTier::Ding,
        PaperDollTier::Bing,
        PaperDollTier::Yi,
        PaperDollTier::Jia,
    ]
    .iter()
    .map(|&t| {
        let p = tier_visual_profile(t);
        let mut m = Value::empty_map();
        m.insert("code", Value::Str(t.code().to_string()));
        m.insert("label", Value::Str(p.label_zh.to_string()));
        m.insert("seal_hex", Value::Str(p.seal_hex.to_string()));
        m.insert("tradable", Value::Bool(t.tier_index() >= 3));
        m
    })
    .collect();
    let appearances: Vec<Value> = builtin_appearances()
        .iter()
        .map(|a| {
            let mut m = Value::empty_map();
            m.insert("id", Value::Str(a.id.to_string()));
            m.insert("slot", Value::Str(a.slot.as_str().to_string()));
            m.insert("name", Value::Str(a.name.to_string()));
            m.insert("style_tag", Value::Str(a.style_tag.to_string()));
            m.insert("set_name", Value::Str(a.set_name.to_string()));
            if let Some(wt) = a.weapon_type {
                m.insert("weapon_type", Value::Str(wt.as_str().to_string()));
                m.insert("weapon_zh", Value::Str(wt.zh_name().to_string()));
            }
            m.insert("visual_preset", Value::Str(a.visual_preset.to_string()));
            m.insert("primary_color", Value::Str(a.primary_color.to_string()));
            m.insert("secondary_color", Value::Str(a.secondary_color.to_string()));
            m.insert("accent_color", Value::Str(a.accent_color.to_string()));
            m
        })
        .collect();

    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(true));
    out.insert("heroes", Value::Seq(heroes));
    out.insert("slots", Value::Seq(slots));
    out.insert("styles", Value::Seq(styles));
    out.insert("weapon_types", Value::Seq(weapon_types));
    out.insert("tiers", Value::Seq(tiers));
    out.insert("appearances", Value::Seq(appearances));
    json_ok(out)
}

/// `POST /api/paperdoll/compose` — live 6-slot mix-and-match IR composer for interactive WebGL2 viewport.
pub(super) fn api_paperdoll_compose(
    req: &HttpRequest,
    state: &Arc<Mutex<ConsoleState>>,
) -> (u16, &'static str, Vec<u8>) {
    let body_str = String::from_utf8_lossy(&req.body);
    let payload = match parse_json(&body_str) {
        Ok(v) => v,
        Err(e) => return json_err(400, format!("Invalid JSON body: {e}")),
    };
    let hero_id = payload.get_str("hero_id", "hero_jianxiake").to_string();
    let pieces = parse_pieces_from_payload(&payload);
    let (cache_key, model) = match compose_for_studio(&hero_id, &pieces, state) {
        Ok(pair) => pair,
        Err(e) => return json_err(400, e),
    };

    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(true));
    out.insert("hero_id", Value::Str(hero_id));
    out.insert("cache_key", Value::Str(cache_key));
    out.insert("equipped_count", Value::Int(pieces.len() as i64));
    out.insert("ir", model.to_ir_value());
    out.insert("stats", model.stats_value());
    json_ok(out)
}

/// `POST /api/paperdoll/render` — deferred 2x SSAA Guofeng PNG snapshot of any hero + 6-slot mix.
pub(super) fn api_paperdoll_render(
    req: &HttpRequest,
    state: &Arc<Mutex<ConsoleState>>,
) -> (u16, &'static str, Vec<u8>) {
    let body_str = String::from_utf8_lossy(&req.body);
    let payload = match parse_json(&body_str) {
        Ok(v) => v,
        Err(e) => return json_err(400, format!("Invalid JSON body: {e}")),
    };
    let hero_id = payload.get_str("hero_id", "hero_jianxiake").to_string();
    let anim = payload.get_str("anim", "idle").to_string();
    let frame_idx = payload.get_i64("frame", 0).max(0) as usize;
    let yaw_deg = payload.get_f32("yaw_deg", 16.0);
    let size = (payload.get_i64("size", 280).clamp(96, 512)) as u32;
    let pieces = parse_pieces_from_payload(&payload);
    let (_, model) = match compose_for_studio(&hero_id, &pieces, state) {
        Ok(pair) => pair,
        Err(e) => return json_err(400, e),
    };
    let framing = compute_camera_framing(&model, 18.0);
    let opts = RenderOptions {
        width: size,
        height: size,
        yaw_deg,
        pitch_deg: 18.0,
        ssaa: 2,
        outline_px: 1.1,
        shadow: true,
        bloom: true,
    };
    let img = render_model_frame(&model, Some(&anim), frame_idx, framing, opts);
    match img.to_png_bytes() {
        Ok(bytes) => (200, "image/png", bytes),
        Err(e) => json_err(500, e),
    }
}
