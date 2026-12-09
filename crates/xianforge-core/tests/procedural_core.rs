use xianforge_core::{
    analyze_map_connectivity, compile_procedural_blueprint, find_walkable_path,
    generate_xianmeng_ui_components, parse_yaml, synthesize_audio_blueprint,
};
use xianforge_core::maps_core::scaffold_map;

#[test]
fn core_compiles_hero_and_ui_and_map_without_fs() {
    let yaml = include_str!("../../../assets/characters/hero_jianxiake.yaml");
    let bp = parse_yaml(yaml).expect("parse hero yaml");
    let model = compile_procedural_blueprint(&bp).expect("compile hero IR");
    assert!(model.triangle_count() > 5000);
    assert!(model.bones.len() >= 10);

    let ui = generate_xianmeng_ui_components();
    assert_eq!(ui.len(), 20);

    let bgm_yaml = include_str!("../../../assets/audio/bgm/bgm_guild_war_battle.yaml");
    let bgm_bp = parse_yaml(bgm_yaml).expect("parse bgm yaml");
    let audio = synthesize_audio_blueprint(&bgm_bp, 0).expect("synth bgm");
    assert!(audio.duration_sec() > 10.0);

    let map = scaffold_map("mem_test", "内存测试图", 10, 10, "pvp", 5, "bgm_guild_war_battle");
    let conn = analyze_map_connectivity(&map);
    assert!(conn.errors.is_empty());
    assert!(find_walkable_path(&map, (2, 2), (7, 7)).is_some());
}
