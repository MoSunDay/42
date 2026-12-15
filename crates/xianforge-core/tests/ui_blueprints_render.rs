//! Coverage, determinism, and zero-bloat size budget tests for `assets/ui/*.yaml` blueprints.

use std::fs;
use std::path::PathBuf;

use xianforge_core::{
    parse_ui_blueprint_yaml, render_ui_blueprint, scaffold_ui_blueprint_yaml, validate_ui_blueprint,
    UiAssetKind, UiGlyphKind,
};

fn ui_assets_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .join("assets/ui")
}

#[test]
fn all_declarative_ui_blueprints_validate_render_and_stay_compact() {
    let dir = ui_assets_dir();
    let entries: Vec<PathBuf> = fs::read_dir(&dir)
        .expect("read assets/ui")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("yaml") && p.file_name().and_then(|s| s.to_str()) != Some("tokens.yaml"))
        .collect();
    assert!(
        entries.len() >= 19,
        "expected >= 19 declarative Login/CreateChar UI blueprints, found {}",
        entries.len()
    );

    let mut total_bytes = 0usize;
    let mut ids = std::collections::BTreeSet::new();
    for path in entries {
        let yaml = fs::read_to_string(&path).expect("read yaml");
        total_bytes += yaml.len();
        let bp = parse_ui_blueprint_yaml(&yaml)
            .unwrap_or_else(|e| panic!("parse {}: {e}", path.display()));
        let errs = validate_ui_blueprint(&bp);
        assert!(errs.is_empty(), "validation errors in {}: {:?}", bp.id, errs);

        let rendered_a = render_ui_blueprint(&bp);
        let rendered_b = render_ui_blueprint(&bp);
        assert_eq!(rendered_a.image.width, bp.width);
        assert_eq!(rendered_a.image.height, bp.height);
        assert_eq!(
            rendered_a.image.data, rendered_b.image.data,
            "UI blueprint {} must render 100% deterministically",
            bp.id
        );
        let non_empty = rendered_a
            .image
            .data
            .as_chunks::<4>().0.iter()
            .filter(|px| px[3] > 20)
            .count();
        assert!(
            non_empty > 24,
            "UI blueprint {} rendered nearly blank ({non_empty} visible pixels)",
            bp.id
        );
        ids.insert(bp.id);
    }

    for required in [
        "ui_login_plaque_banner",
        "ui_login_card_frame",
        "ui_creator_rail_frame",
        "ui_creator_bar_frame",
        "ui_input_slot_9slice",
        "ui_input_slot_focus_9slice",
        "ui_btn_cta_gold_9slice",
        "ui_btn_cta_gold_hover_9slice",
        "ui_btn_jade_9slice",
        "ui_btn_chip_active_9slice",
        "ui_divider_cloud",
        "ui_emblem_sword_crest",
        "ui_emblem_dice",
        "ui_emblem_reset",
        "ui_emblem_rotate",
        "ui_emblem_gender_male",
        "ui_emblem_gender_female",
        "ui_emblem_back",
        "ui_emblem_lotus",
        "ui_star_tier_wu_minus",
        "ui_star_tier_wu",
        "ui_star_tier_ding",
        "ui_star_tier_bing",
        "ui_star_tier_yi",
        "ui_star_tier_jia",
        "ui_star_tier_jia_plus",
    ] {
        assert!(ids.contains(required), "missing required UI blueprint '{required}'");
    }

    assert!(
        total_bytes <= 24 * 1024 && total_bytes / ids.len().max(1) <= 640,
        "Declarative UI blueprints must remain ultra-compact (<= 24 KiB raw total & <= 640 B/blueprint), got {total_bytes} B across {} blueprints",
        ids.len()
    );
}

#[test]
fn scaffold_ui_blueprint_roundtrips_cleanly() {
    for (kind, glyph) in [
        (UiAssetKind::Panel9Slice, UiGlyphKind::None),
        (UiAssetKind::PlaqueBanner, UiGlyphKind::None),
        (UiAssetKind::Button9Slice, UiGlyphKind::None),
        (UiAssetKind::Input9Slice, UiGlyphKind::None),
        (UiAssetKind::DividerOrnament, UiGlyphKind::None),
        (UiAssetKind::EmblemIcon, UiGlyphKind::Lotus),
    ] {
        let yaml = scaffold_ui_blueprint_yaml("ui_test_probe", "测试部件", "login", kind, glyph);
        let bp = parse_ui_blueprint_yaml(&yaml).expect("parse scaffolded yaml");
        assert!(validate_ui_blueprint(&bp).is_empty());
        let rendered = render_ui_blueprint(&bp);
        assert_eq!(rendered.image.width, bp.width);
    }
}
