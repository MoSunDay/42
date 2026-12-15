//! Automated 3D Paper-Doll, 52-Set / 4-Weapon Parity & Anti-Clipping Quality Gate for `xianforge audit`.
//!
//! Validates all 4 plain-robe base heroes, all 52 Guofeng equipment sets (312 appearances,
//! strictly locked to 剑/枪/珠/折扇 with 1:1 TOML parity), anti-clipping underlayer culling,
//! 32-bone binding integrity, `+10%` Burn VFX toggle/wither, and front/back rendered framing.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use xianforge_core::{
    builtin_appearances, builtin_style_set, builtin_style_sets, compose_character_with_equipment,
    find_builtin_appearance, PaperDollSlot, PaperDollTier, PaperDollWeaponType,
};

use crate::core::blueprint::load_blueprint;
use crate::render::audit::AuditItemResult;
use crate::render::rasterizer::{compute_camera_framing, render_model_frame, RenderOptions};

const FOUR_HEROES: &[&str] = &[
    "hero_jianxiake",
    "hero_xuancaie",
    "hero_longtaizi",
    "hero_lingxugong",
];

const REPRESENTATIVE_SETS: &[&str] = &[
    "qingyun",
    "xuantie",
    "zixiao",
    "chiyan",
    "mozhu",
    "bingxue",
    "taixu",
    "canglan",
];

const FORBIDDEN_UNDER_WITH_ARMOR: &[&str] = &[
    "plain_under_hem",
    "plain_collar_l",
    "plain_collar_r",
    "plain_shoulder_l",
    "plain_shoulder_r",
    "plain_inner_tie",
];

const FORBIDDEN_UNDER_WITH_BOOTS: &[&str] = &[
    "leg_l_plain_calf",
    "leg_r_plain_calf",
    "leg_l_plain_slipper",
    "leg_r_plain_slipper",
];

/// Run the complete XianEquip paper-doll, 52-set parity & anti-clipping audit gate.
pub fn run_paperdoll_quality_gate(assets_dir: &Path) -> AuditItemResult {
    let mut errs: Vec<String> = Vec::new();
    let mut warns: Vec<String> = Vec::new();
    let mut combos_checked = 0usize;
    let mut toml_checked = 0usize;

    let all_apps = builtin_appearances();
    let all_sets = builtin_style_sets();
    if all_sets.len() < 50 {
        errs.push(format!("Expected >= 50 builtin equipment sets, found {}", all_sets.len()));
    }
    if all_apps.len() != all_sets.len() * 6 {
        errs.push(format!("Expected {} appearances (6 per set), found {}", all_sets.len() * 6, all_apps.len()));
    }
    for wt in [PaperDollWeaponType::Sword, PaperDollWeaponType::Spear, PaperDollWeaponType::Orb, PaperDollWeaponType::Fan] {
        let cnt = all_sets.iter().filter(|s| s.weapon_type == wt).count();
        if cnt < 12 {
            errs.push(format!("Weapon type {:?} has only {cnt} sets (expected >= 12)", wt));
        }
    }

    // 1. 1:1 TOML parity check against crates/game-data/data/equipment_appearances.toml
    if let Some(workspace_root) = assets_dir.parent() {
        let toml_path = workspace_root.join("crates/game-data/data/equipment_appearances.toml");
        if toml_path.is_file() {
            match fs::read_to_string(&toml_path) {
                Ok(src) => toml_checked = check_toml_parity(&src, all_apps.len(), &mut errs),
                Err(e) => warns.push(format!("Could not read TOML for parity: {e}")),
            }
        }
    }

    // 2. Load all 4 default heroes and verify clean plain-robe (`素白中衣`) baseline
    let mut hero_bps = Vec::new();
    for &hid in FOUR_HEROES {
        match load_blueprint(hid, assets_dir) {
            Ok((bp, _)) => {
                match compose_character_with_equipment(&bp, &[]) {
                    Ok(plain) => {
                        if plain.bones.len() != 32 {
                            errs.push(format!("{hid} plain rig has {} bones (expected 32)", plain.bones.len()));
                        }
                        if !plain.parts.iter().any(|p| p.name == "plain_under_hem") {
                            errs.push(format!("{hid} missing plain_under_hem on default plain-robe"));
                        }
                        if plain.parts.iter().any(|p| p.bone == "weapon_r" || p.name.starts_with("eq_")) {
                            errs.push(format!("{hid} leaked pre-equipped outer gear onto plain-robe base"));
                        }
                        verify_model_geometry(hid, &plain, &mut errs);
                        combos_checked += 1;
                    }
                    Err(e) => errs.push(format!("{hid} plain-robe compose failed: {e}")),
                }
                hero_bps.push((hid, bp));
            }
            Err(e) => errs.push(format!("Missing hero blueprint '{hid}': {e}")),
        }
    }

    // 3. Verify all 312 individual pieces build cleanly with 100% unique visual signature and >= 8 silhouettes/slot
    if let Some((_, ref jian_bp)) = hero_bps.first() {
        for slot in [
            PaperDollSlot::Armor,
            PaperDollSlot::Helmet,
            PaperDollSlot::Weapon,
            PaperDollSlot::Belt,
            PaperDollSlot::Boots,
            PaperDollSlot::Necklace,
        ] {
            let mut visual_sigs = BTreeSet::new();
            let mut geom_sigs = BTreeSet::new();
            for def in all_apps.iter().filter(|a| a.slot == slot) {
                let piece = def.to_piece(PaperDollTier::Bing, false);
                match compose_character_with_equipment(jian_bp, &[piece]) {
                    Ok(model) => {
                        verify_model_geometry(def.id, &model, &mut errs);
                        let eq_names: Vec<String> = model
                            .parts
                            .iter()
                            .filter(|p| p.name.starts_with("eq_") || p.bone == "weapon_r")
                            .map(|p| p.name.clone())
                            .collect();
                        let v_cnt: usize = model.parts.iter().map(|p| p.vertices.len()).sum();
                        let f_cnt: usize = model.parts.iter().map(|p| p.faces.len()).sum();
                        if eq_names.is_empty() {
                            errs.push(format!("{} generated zero equipment parts", def.id));
                        } else {
                            geom_sigs.insert((eq_names.clone(), v_cnt, f_cnt));
                            if !visual_sigs.insert((
                                eq_names,
                                v_cnt,
                                f_cnt,
                                def.primary_color,
                                def.secondary_color,
                                def.accent_color,
                            )) {
                                errs.push(format!("{} duplicated another {slot:?} appearance visual signature", def.id));
                            }
                        }
                    }
                    Err(e) => errs.push(format!("{} compose failed: {e}", def.id)),
                }
            }
            if geom_sigs.len() < 8 {
                errs.push(format!("Slot {slot:?} has only {} distinct 3D silhouettes (expected >= 8)", geom_sigs.len()));
            }
        }
    }

    // 4. Verify 4 heroes × 8 representative Guofeng sets (32 full combos across sword/spear/orb/fan) + Burn toggle
    for (h_idx, (hid, bp)) in hero_bps.iter().enumerate() {
        for (s_idx, &style) in REPRESENTATIVE_SETS.iter().enumerate() {
            let burn = (h_idx + s_idx) % 2 == 0;
            let tier = if burn { PaperDollTier::Jia } else { PaperDollTier::Yi };
            let pieces = builtin_style_set(style, tier, burn);
            let label = format!("{hid}+{style}({:?},burn={burn})", tier);
            match compose_character_with_equipment(bp, &pieces) {
                Ok(model) => {
                    verify_model_geometry(&label, &model, &mut errs);
                    for &bad in FORBIDDEN_UNDER_WITH_ARMOR {
                        if model.parts.iter().any(|p| p.name == bad) {
                            errs.push(format!("{label} anti-clip violation: '{bad}' not culled under Armor"));
                        }
                    }
                    for &bad in FORBIDDEN_UNDER_WITH_BOOTS {
                        if model.parts.iter().any(|p| p.name == bad) {
                            errs.push(format!("{label} anti-clip violation: '{bad}' not culled under Boots"));
                        }
                    }
                    let burn_parts = model.parts.iter().filter(|p| p.name.starts_with("eq_burn_")).count();
                    if burn && burn_parts < 8 {
                        errs.push(format!("{label} missing burn VFX overlay parts (got {burn_parts})"));
                    } else if !burn && burn_parts > 0 {
                        errs.push(format!("{label} leaked {burn_parts} burn VFX parts when burn_active=false"));
                    }
                    if s_idx == h_idx {
                        check_rendered_framing(&label, &model, &mut errs, &mut warns);
                    }
                    combos_checked += 1;
                }
                Err(e) => errs.push(format!("{label} compose failed: {e}")),
            }
        }
    }

    let ok = errs.is_empty();
    AuditItemResult {
        id: "paperdoll_52sets_anticlip_gate".into(),
        modality: "visual".into(),
        ok,
        metrics: format!(
            "heroes={} sets={} styles={} toml_parity={}/{} combos_checked={} zero_clip={}",
            hero_bps.len(),
            all_sets.len(),
            all_apps.len(),
            toml_checked,
            all_apps.len(),
            combos_checked,
            ok
        ),
        errors: errs,
        warnings: warns,
    }
}

fn verify_model_geometry(label: &str, model: &xianforge_core::AssetModel, errs: &mut Vec<String>) {
    for part in &model.parts {
        if !model.bones.contains_key(&part.bone) {
            errs.push(format!("{label} part '{}' binds to missing bone '{}'", part.name, part.bone));
        }
        if part.vertices.iter().any(|v| !v.x.is_finite() || !v.y.is_finite() || !v.z.is_finite()) {
            errs.push(format!("{label} part '{}' contains non-finite vertex coords", part.name));
        }
    }
}

fn check_rendered_framing(
    label: &str,
    model: &xianforge_core::AssetModel,
    errs: &mut Vec<String>,
    warns: &mut Vec<String>,
) {
    let framing = compute_camera_framing(model, 18.0);
    for &(yaw, side) in &[(16.0f32, "front"), (196.0, "back")] {
        let img = render_model_frame(
            model,
            Some("idle"),
            0,
            framing,
            RenderOptions {
                width: 128,
                height: 128,
                yaw_deg: yaw,
                pitch_deg: 18.0,
                ssaa: 1,
                outline_px: 1.0,
                shadow: true,
                bloom: false,
            },
        );
        let cov = img.non_transparent_pixels() as f32 / (128.0 * 128.0) * 100.0;
        if cov < 6.0 {
            errs.push(format!("{label} ({side}) rendered under-filled silhouette ({cov:.1}%)"));
        }
        let mut border_hits = 0u32;
        for x in 0..img.width {
            if img.get_pixel(x, 0)[3] > 200 { border_hits += 1; }
            if img.get_pixel(x, img.height - 1)[3] > 200 { border_hits += 1; }
        }
        for y in 0..img.height {
            if img.get_pixel(0, y)[3] > 200 { border_hits += 1; }
            if img.get_pixel(img.width - 1, y)[3] > 200 { border_hits += 1; }
        }
        if border_hits > img.width / 2 {
            warns.push(format!("{label} ({side}) high border pixel touch ({border_hits} px)"));
        }
    }
}

fn check_toml_parity(src: &str, expected_count: usize, errs: &mut Vec<String>) -> usize {
    let mut count = 0usize;
    let mut cur_id = String::new();
    let mut cur_preset = String::new();
    let flush = |id: &str, preset: &str, errs: &mut Vec<String>, cnt: &mut usize| {
        if id.is_empty() {
            return;
        }
        match find_builtin_appearance(id) {
            Some(def) => {
                if def.visual_preset != preset {
                    errs.push(format!("TOML parity mismatch for '{id}': preset '{preset}' != '{}'", def.visual_preset));
                }
                *cnt += 1;
            }
            None => errs.push(format!("TOML appearance '{id}' missing from xianforge builtin catalog")),
        }
    };
    for raw in src.lines() {
        let line = raw.trim();
        if line == "[[appearances]]" {
            flush(&cur_id, &cur_preset, errs, &mut count);
            cur_id.clear();
            cur_preset.clear();
        } else if let Some((k, v)) = line.split_once('=') {
            let val = v.trim().trim_matches('"').to_string();
            match k.trim() {
                "id" => cur_id = val,
                "visual_preset" => cur_preset = val,
                _ => {}
            }
        }
    }
    flush(&cur_id, &cur_preset, errs, &mut count);
    if count != expected_count {
        errs.push(format!("equipment_appearances.toml has {count} entries (expected {expected_count})"));
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paperdoll_quality_gate_passes_all_4_heroes_52_sets_and_312_appearances() {
        let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let assets_dir = manifest_dir.parent().unwrap().parent().unwrap().join("assets");
        let res = run_paperdoll_quality_gate(&assets_dir);
        assert!(res.ok, "paperdoll audit gate failed: {:?} (metrics: {})", res.errors, res.metrics);
        assert!(res.metrics.contains("heroes=4 sets=52 styles=312 toml_parity=312/312"));
        assert!(res.metrics.contains("zero_clip=true"));
    }
}
