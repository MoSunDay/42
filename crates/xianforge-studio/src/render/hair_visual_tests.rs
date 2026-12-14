//! Visual quality & regression tests for Guofeng 3D hairstyles (all 7 styles x 4 views + 6 colors).

use std::path::PathBuf;

use xianforge_core::builders::actors::appearance_custom::{apply_hero_appearance_patch, HeroAppearancePatch};
use xianforge_core::core::math3d::Vec3;
use xianforge_core::image::RgbaImage;
use xianforge_core::parse_yaml;

use crate::builders::compile_blueprint;
use super::{render_model_frame, CameraFraming, RenderOptions};

fn hair_closeup_framing(model: &xianforge_core::core::ir::AssetModel) -> CameraFraming {
    let mats = model.evaluate_bone_matrices(None);
    let head_y = mats.get("head").map(|m| m.m[1][3]).unwrap_or(1.08);
    CameraFraming {
        target: Vec3::new(0.0, head_y + 0.08, -0.02),
        half_extent: 0.44,
        ground_y: -10.0,
        shadow_radius: 0.0,
    }
}

fn fill_bg(tile: &RgbaImage, bg: [u8; 4]) -> RgbaImage {
    let mut out = RgbaImage::new(tile.width, tile.height);
    for y in 0..tile.height {
        for x in 0..tile.width {
            let fg = tile.get_pixel(x, y);
            let a = fg[3] as f32 / 255.0;
            let r = (fg[0] as f32 * a + bg[0] as f32 * (1.0 - a)).round() as u8;
            let g = (fg[1] as f32 * a + bg[1] as f32 * (1.0 - a)).round() as u8;
            let b = (fg[2] as f32 * a + bg[2] as f32 * (1.0 - a)).round() as u8;
            out.set_pixel(x as i32, y as i32, [r, g, b, 255]);
        }
    }
    out
}

fn blit_tile(sheet: &mut RgbaImage, tile: &RgbaImage, ox: u32, oy: u32) {
    for y in 0..tile.height {
        for x in 0..tile.width {
            sheet.set_pixel((ox + x) as i32, (oy + y) as i32, tile.get_pixel(x, y));
        }
    }
}

fn make_patch(is_female: bool, style: &str, color: &str) -> HeroAppearancePatch {
    HeroAppearancePatch {
        is_female,
        hair_style: style.into(),
        hair_color: color.into(),
        skin_tone: if is_female { "#FDE2CC" } else { "#FBD6B9" }.into(),
        face_shape: if is_female { "slender" } else { "heroic" }.into(),
        eye_style: if is_female { "bright" } else { "sharp" }.into(),
        eye_color: if is_female { "#6D3B8E" } else { "#2A568C" }.into(),
        brow_style: if is_female { "gentle" } else { "heroic" }.into(),
        mouth_style: if is_female { "smile" } else { "calm" }.into(),
        face_width_pct: 100,
        chin_length_pct: 100,
        eye_scale_pct: 100,
        eye_spacing_pct: 100,
        brow_tilt_pct: 100,
        lip_hue_idx: if is_female { 1 } else { 0 },
    }
}

#[test]
fn render_all_hairstyles_four_angles_and_palette_audit() {
    let male_bp = parse_yaml(include_str!("../../../../assets/characters/hero_plain_male.yaml")).unwrap();
    let female_bp = parse_yaml(include_str!("../../../../assets/characters/hero_plain_female.yaml")).unwrap();

    let cases: &[(&str, bool, &str)] = &[
        ("high_ponytail", false, "#252130"),
        ("flowing_long", true, "#2B1F33"),
        ("twin_buns", true, "#3B2820"),
        ("taoist_bun", false, "#D6DEEC"),
        ("side_braid", true, "#6E2C3E"),
        ("noble_knot", false, "#1F3C64"),
        ("dragon_crown", false, "#B59052"),
    ];
    let yaws = [0.0f32, 34.0, 90.0, 180.0];
    let tile_sz = 220u32;
    let out_dir = std::env::var("XIANFORGE_HAIR_SHEET_DIR").ok().map(PathBuf::from);
    if let Some(dir) = &out_dir {
        let _ = std::fs::create_dir_all(dir);
    }

    let mut sheet = RgbaImage::new(tile_sz * yaws.len() as u32, tile_sz * cases.len() as u32);
    let bg = [28, 34, 48, 255];

    for (row, &(style, is_female, color)) in cases.iter().enumerate() {
        let base = if is_female { &female_bp } else { &male_bp };
        let patched = apply_hero_appearance_patch(base, &make_patch(is_female, style, color));
        let model = compile_blueprint(&patched).expect("compile hero hair model");
        let hair_parts: Vec<_> = model
            .parts
            .iter()
            .filter(|p| p.material.shader == xianforge_core::core::ir::ShaderType::Hair)
            .collect();
        assert!(
            !hair_parts.is_empty(),
            "style {style} must contain hair-shader parts"
        );
        for p in &hair_parts {
            assert!(
                model.bones.contains_key(&p.bone),
                "hair part {} references unknown bone {}",
                p.name,
                p.bone
            );
            for v in &p.vertices {
                assert!(v.x.is_finite() && v.y.is_finite() && v.z.is_finite());
            }
        }
        eprintln!(
            "[hair_audit] style={:<14} hair_parts={:<3} hair_verts={:<5} hair_tris={:<5} total_tris={}",
            style,
            hair_parts.len(),
            hair_parts.iter().map(|p| p.vertices.len()).sum::<usize>(),
            hair_parts.iter().map(|p| p.faces.len()).sum::<usize>(),
            model.triangle_count(),
        );

        if out_dir.is_some() {
            let framing = hair_closeup_framing(&model);
            for (col, &yaw) in yaws.iter().enumerate() {
                let opts = RenderOptions {
                    width: tile_sz,
                    height: tile_sz,
                    yaw_deg: yaw,
                    pitch_deg: 10.0,
                    ssaa: 2,
                    outline_px: 1.05,
                    shadow: false,
                    bloom: false,
                };
                let tile = render_model_frame(&model, Some("idle"), 0, framing, opts);
                let flat = fill_bg(&tile, bg);
                blit_tile(&mut sheet, &flat, col as u32 * tile_sz, row as u32 * tile_sz);
            }
        }
    }

    if let Some(dir) = &out_dir {
        sheet.save_png(&dir.join("hair_styles_4views.png")).unwrap();

        let colors = [
            "#252130", "#3B2820", "#D6DEEC", "#1F3C64", "#6E2C3E", "#B59052",
        ];
        let mut pal_sheet = RgbaImage::new(tile_sz * colors.len() as u32, tile_sz * 2);
        for (row, &(style, is_female)) in [("flowing_long", true), ("high_ponytail", false)].iter().enumerate() {
            let base = if is_female { &female_bp } else { &male_bp };
            for (col, &hex) in colors.iter().enumerate() {
                let patched = apply_hero_appearance_patch(base, &make_patch(is_female, style, hex));
                let model = compile_blueprint(&patched).unwrap();
                let framing = hair_closeup_framing(&model);
                let opts = RenderOptions {
                    width: tile_sz,
                    height: tile_sz,
                    yaw_deg: 22.0,
                    pitch_deg: 9.0,
                    ssaa: 2,
                    outline_px: 1.05,
                    shadow: false,
                    bloom: false,
                };
                let tile = render_model_frame(&model, Some("idle"), 0, framing, opts);
                blit_tile(&mut pal_sheet, &fill_bg(&tile, bg), col as u32 * tile_sz, row as u32 * tile_sz);
            }
        }
        pal_sheet.save_png(&dir.join("hair_colors_6.png")).unwrap();
    }
}

#[test]
fn render_all_hairstyles_with_all_six_helmets_zero_clipping() {
    use xianforge_core::{
        compose_character_with_equipment, resolve_builtin_appearance, PaperDollTier,
    };

    let male_bp = parse_yaml(include_str!("../../../../assets/characters/hero_plain_male.yaml")).unwrap();
    let female_bp = parse_yaml(include_str!("../../../../assets/characters/hero_plain_female.yaml")).unwrap();
    let longtaizi_bp = parse_yaml(include_str!("../../../../assets/characters/hero_longtaizi.yaml")).unwrap();

    // Verify Longtaizi has zero dragon horns!
    let lt_model = compile_blueprint(&longtaizi_bp).expect("compile hero_longtaizi");
    assert!(
        !lt_model.parts.iter().any(|p| p.name.contains("dragon_horn")),
        "hero_longtaizi must have zero dragon_horn parts"
    );

    let styles: &[(&str, bool, &str)] = &[
        ("high_ponytail", false, "#252130"),
        ("flowing_long", true, "#2B1F33"),
        ("twin_buns", true, "#3B2820"),
        ("taoist_bun", false, "#D6DEEC"),
        ("side_braid", true, "#6E2C3E"),
        ("noble_knot", false, "#1F3C64"),
        ("dragon_crown", false, "#1E2B45"),
    ];
    let helmets: &[&str] = &[
        "app_helmet_qingyun_crown",
        "app_helmet_xuantie_helm",
        "app_helmet_zixiao_diadem",
        "app_helmet_chiyan_headband",
        "app_helmet_mozhu_hat",
        "app_helmet_bingxue_hairpin",
    ];

    let out_dir = std::env::var("XIANFORGE_HAIR_SHEET_DIR").ok().map(PathBuf::from);
    let tile_sz = 192u32;
    let mut sheet = RgbaImage::new(tile_sz * helmets.len() as u32, tile_sz * styles.len() as u32);
    let bg = [26, 32, 46, 255];

    for (row, &(style, is_female, color)) in styles.iter().enumerate() {
        let base = if is_female { &female_bp } else { &male_bp };
        let patched = apply_hero_appearance_patch(base, &make_patch(is_female, style, color));
        for (col, &hid) in helmets.iter().enumerate() {
            let piece = resolve_builtin_appearance(hid, PaperDollTier::Yi, false)
                .expect("resolve builtin helmet");
            let model = compose_character_with_equipment(&patched, &[piece])
                .expect("compose hero with helmet");
            assert!(
                !model.parts.iter().any(|p| p.name.contains("dragon_horn")),
                "{style}+{hid} must not contain dragon_horn"
            );
            if matches!(hid, "app_helmet_xuantie_helm" | "app_helmet_mozhu_hat") {
                for bad in ["taoist_bun", "noble_knot_bun", "hair_bun_l", "hair_bun_r", "ponytail_main"] {
                    assert!(
                        !model.parts.iter().any(|p| p.name == bad),
                        "{style}+{hid} must cull protruding hair part {bad}"
                    );
                }
            }
            if out_dir.is_some() {
                let framing = hair_closeup_framing(&model);
                let opts = RenderOptions {
                    width: tile_sz,
                    height: tile_sz,
                    yaw_deg: 24.0,
                    pitch_deg: 12.0,
                    ssaa: 2,
                    shadow: false,
                    ..RenderOptions::default()
                };
                let tile = fill_bg(&render_model_frame(&model, None, 0, framing, opts), bg);
                blit_tile(&mut sheet, &tile, col as u32 * tile_sz, row as u32 * tile_sz);
            }
        }
    }
    if let Some(dir) = &out_dir {
        let _ = std::fs::create_dir_all(dir);
        sheet.save_png(&dir.join("hair_helmets_matrix.png")).expect("save hair_helmets_matrix.png");
    }
}
