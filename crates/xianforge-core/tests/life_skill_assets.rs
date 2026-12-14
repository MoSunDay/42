//! Comprehensive XianForge compile, render, audio synthesis & zero-warning audit gate
//! for all 26 XianLife declarative assets (9 items + 9 UI emblems + 4 VFX + 4 SFX).

use std::path::Path;

use xianforge_core::audio::resolve_vfx_sfx;
use xianforge_core::{
    compile_procedural_blueprint, parse_ui_blueprint_yaml, parse_yaml, render_ui_blueprint,
    synthesize_audio_blueprint, validate_ui_blueprint,
};

fn workspace_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
}

#[test]
fn xianlife_nine_ui_emblems_and_rank_seals_validate_and_render_deterministically() {
    let ids = [
        "ui_life_emblem_forge",
        "ui_life_emblem_alchemy",
        "ui_life_emblem_artifact",
        "ui_life_emblem_taming",
        "ui_life_seal_gold_sovereign",
        "ui_life_seal_purple_sage",
        "ui_life_seal_cinnabar_virtuoso",
        "ui_life_seal_cyan_jade",
        "ui_life_seal_ink_jade",
    ];
    for id in ids {
        let path = workspace_root().join(format!("assets/ui/{id}.yaml"));
        let yaml = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {id}: {e}"));
        let bp = parse_ui_blueprint_yaml(&yaml).unwrap_or_else(|e| panic!("parse {id}: {e}"));
        let errs = validate_ui_blueprint(&bp);
        assert!(errs.is_empty(), "{id} validation errors: {errs:?}");
        let r1 = render_ui_blueprint(&bp);
        let r2 = render_ui_blueprint(&bp);
        assert_eq!(r1.image.data, r2.image.data, "{id} render must be deterministic");
        let lit = r1
            .image
            .data
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[3] > 20)
            .count();
        assert!(lit > 100, "{id} rendered too few visible pixels ({lit})");
    }
}

#[test]
fn xianlife_nine_item_blueprints_compile_cleanly_with_valid_3d_meshes() {
    let ids = [
        "item_vigor_talisman",
        "mat_spirit_herb_dew",
        "mat_phoenix_ash_petal",
        "item_artifact_essence_minor",
        "item_artifact_essence_major",
        "med_heal_lingzhi_bing",
        "med_mp_qingquan_bing",
        "med_cleanse_seal_mingxin_bing",
        "med_cleanse_debuff_yulou_bing",
    ];
    for id in ids {
        let path = workspace_root().join(format!("assets/items/{id}.yaml"));
        let raw = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {id}: {e}"));
        let val = parse_yaml(&raw).unwrap_or_else(|e| panic!("parse {id}: {e}"));
        let model = compile_procedural_blueprint(&val).unwrap_or_else(|e| panic!("compile {id}: {e}"));
        assert_eq!(model.asset_id, id);
        assert!(!model.parts.is_empty(), "{id} must emit 3D parts");
    }
}

#[test]
fn xianlife_four_vfx_and_four_sfx_compile_synthesize_and_bind_cleanly() {
    let pairs = [
        ("vfx_life_forge_jia", "sfx_life_forge_hammer"),
        ("vfx_life_alchemy_double", "sfx_life_alchemy_bell"),
        ("vfx_life_artifact_cast", "sfx_life_artifact_resonate"),
        ("vfx_life_taming_guard", "sfx_life_jia_celebrate"),
    ];
    for (vfx_id, sfx_id) in pairs {
        assert_eq!(resolve_vfx_sfx(vfx_id), sfx_id);

        let vfx_raw = std::fs::read_to_string(workspace_root().join(format!("assets/vfx/{vfx_id}.yaml")))
            .expect("read vfx");
        let vfx_val = parse_yaml(&vfx_raw).expect("parse vfx");
        let vfx_model = compile_procedural_blueprint(&vfx_val).expect("compile vfx");
        assert!(!vfx_model.parts.is_empty());
        let clip = vfx_model.animations.get("play").expect("play clip");
        assert_eq!(clip.frames, 16);

        let sfx_raw = std::fs::read_to_string(workspace_root().join(format!("assets/audio/sfx/{sfx_id}.yaml")))
            .expect("read sfx");
        let sfx_val = parse_yaml(&sfx_raw).expect("parse sfx");
        let pcm = synthesize_audio_blueprint(&sfx_val, 0).expect("synth sfx");
        assert!(!pcm.left.is_empty());
        assert_eq!(pcm.left.len(), pcm.right.len());
        let peak = pcm
            .left
            .iter()
            .chain(pcm.right.iter())
            .fold(0.0_f32, |m, &s| m.max(s.abs()));
        assert!(peak > 0.05 && peak <= 1.0, "{sfx_id} peak {peak} out of safe audible range");
    }
}
