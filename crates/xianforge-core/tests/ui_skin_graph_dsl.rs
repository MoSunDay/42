//! Verification gate for TODO #14:
//! Declarative Guofeng UI Design Tokens (`assets/ui/tokens.yaml`), Layered Vector + Material
//! `ui_skin_graph` DSL, 2× SSAA Bezier SVG Rasterizer, and Interactive State Machine.

use std::fs;
use std::path::PathBuf;

use xianforge_core::{
    default_embedded_ui_tokens, parse_ui_skin_graph_yaml, parse_ui_tokens_yaml,
    render_ui_blueprint_yaml_for_state, render_ui_skin_graph, validate_ui_skin_graph,
    UiInteractionState,
};

fn assets_ui_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .join("assets/ui")
}

#[test]
fn tokens_yaml_parses_resolves_colors_and_defines_four_guofeng_materials() {
    let raw = fs::read_to_string(assets_ui_dir().join("tokens.yaml")).expect("read tokens.yaml");
    let tokens = parse_ui_tokens_yaml(&raw).expect("parse tokens.yaml");
    assert_eq!(tokens.id, "ui_design_tokens");
    assert_eq!(tokens.resolve_color("$colors.gold_hi", "#000000"), "#FCE8A6");
    assert_eq!(tokens.resolve_color("$colors.jade_hi", "#000000"), "#5CE6C8");
    for preset in ["scroll_parchment", "lacquer_gilt", "jade_carved", "ink_mist"] {
        let m = tokens.material(preset).unwrap_or_else(|| panic!("missing material preset {preset}"));
        assert!(m.bg_top.starts_with('#') && m.bg_top.len() == 7);
        assert!(!m.material_ref.is_empty());
    }
    assert!(tokens.motion.fast_ms < tokens.motion.normal_ms && tokens.motion.normal_ms < tokens.motion.slow_ms);
    let embedded = default_embedded_ui_tokens();
    assert_eq!(embedded.colors.len(), tokens.colors.len());
}

#[test]
fn all_17_declarative_v2_skins_and_svg_icons_validate_and_render_1x_and_2x_deterministically() {
    let skins_dir = assets_ui_dir().join("skins");
    let entries: Vec<PathBuf> = fs::read_dir(&skins_dir)
        .expect("read assets/ui/skins")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("yaml"))
        .collect();
    assert!(
        entries.len() >= 17,
        "expected >= 17 v2 skins & SVG icons in assets/ui/skins/, got {}",
        entries.len()
    );

    let tokens = default_embedded_ui_tokens();
    for path in entries {
        let yaml = fs::read_to_string(&path).expect("read skin yaml");
        let graph = parse_ui_skin_graph_yaml(&yaml, Some(tokens))
            .unwrap_or_else(|e| panic!("parse {}: {e}", path.display()));
        let errs = validate_ui_skin_graph(&graph);
        assert!(errs.is_empty(), "schema validation errors in {}: {:?}", graph.id, errs);

        let r1a = render_ui_skin_graph(&graph, UiInteractionState::Idle, false);
        let r1b = render_ui_skin_graph(&graph, UiInteractionState::Idle, false);
        assert_eq!((r1a.image.width, r1a.image.height), (graph.width, graph.height));
        assert_eq!(r1a.image.data, r1b.image.data, "{} 1x render must be deterministic", graph.id);

        let r2 = render_ui_skin_graph(&graph, UiInteractionState::Idle, true);
        assert_eq!((r2.image.width, r2.image.height), (graph.width * 2, graph.height * 2));
        let vis_px = r1a.image.data.chunks_exact(4).filter(|p| p[3] > 24).count();
        assert!(vis_px > 60, "{} rendered too few visible pixels: {vis_px}", graph.id);

        // Stateful container skins must produce visually distinct Hover / Active / Disabled states
        if graph.id.starts_with("ui_skin_") {
            let hover = render_ui_skin_graph(&graph, UiInteractionState::Hover, false);
            let active = render_ui_skin_graph(&graph, UiInteractionState::Active, false);
            let disabled = render_ui_skin_graph(&graph, UiInteractionState::Disabled, false);
            assert_ne!(r1a.image.data, hover.image.data, "{} Hover must differ from Idle", graph.id);
            assert_ne!(r1a.image.data, active.image.data, "{} Active must differ from Idle", graph.id);
            assert_ne!(r1a.image.data, disabled.image.data, "{} Disabled must differ from Idle", graph.id);
        }
    }
}

#[test]
fn zero_rust_code_custom_yaml_skin_compiles_and_rejects_invalid_schema() {
    let custom_yaml = r##"
id: ui_custom_cloud_seal
category: ui
name: "纯文本自定义祥云朱印"
ui:
  kind: emblem_icon
  width: 48
  height: 48
layers:
  - { type: sdf_shape, shape: octagon, inset: 2.0, radius: 8.0, fill_top: "$colors.cinnabar", fill_bot: "#7E1C16", stroke: "$colors.gold_hi", stroke_width: 1.5 }
  - { type: material_fill, material_ref: xuan_paper_linen, clip_shape: octagon, inset: 3.0, radius: 7.0, opacity: 0.20, blend_mode: multiply }
  - { type: svg_path, view_box: [0, 0, 48, 48], pad: 6.0, d: "M 10 28 C 10 14 22 14 24 22 C 26 14 38 14 38 28 Q 24 38 10 28 Z", fill_top: "$colors.gold_hi", fill_bot: "$colors.border_gold", stroke: "#48260A", stroke_width: 1.2 }
states:
  hover: { brightness_mul: 1.18, border_color: "$colors.jade_hi" }
"##;
    let idle = render_ui_blueprint_yaml_for_state(custom_yaml, UiInteractionState::Idle, false)
        .expect("custom YAML skin must render with zero Rust changes");
    let hover = render_ui_blueprint_yaml_for_state(custom_yaml, UiInteractionState::Hover, false)
        .expect("custom YAML hover state must render");
    assert_eq!((idle.image.width, idle.image.height), (48, 48));
    assert_ne!(idle.image.data, hover.image.data);

    // Invalid SVG command & invalid hex must be cleanly rejected by schema validator
    let bad_yaml = r##"
id: ui_broken_probe
ui: { kind: emblem_icon, width: 48, height: 48 }
layers:
  - { type: svg_path, d: "X 10 20", fill_top: "#NOTHEX" }
"##;
    let bad_graph = parse_ui_skin_graph_yaml(bad_yaml, None).expect("parse structurally");
    let errs = validate_ui_skin_graph(&bad_graph);
    assert!(errs.len() >= 2, "expected invalid SVG + invalid hex errors, got {errs:?}");
}
