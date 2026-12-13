//! Verify `CombatMotionSpec` overrides flow cleanly into `game-client` VFX choreography (TODO 1.1).

use game_client::catalog::AssetCatalog;
use game_client::vfx_choreo::{apply_motion_spec_to_recipe, recipe_for_skill};
use game_data::SkillKind;
use xianforge_core::{parse_combat_motion_spec, parse_yaml};

#[test]
fn motion_spec_overrides_propagate_into_client_choreography_recipe() {
    let catalog = AssetCatalog::load_embedded().expect("load embedded catalog");
    let bp = catalog
        .resolve_visual("vfx_triple_slash")
        .expect("embedded vfx_triple_slash exists");
    let default_spec = parse_combat_motion_spec(&bp).expect("parse default spec");
    assert_eq!(default_spec.spec_id, "vfx_triple_slash");
    assert_eq!(default_spec.hit_count, 3);

    let tuned_bp = parse_yaml(
        r#"
id: vfx_triple_slash
name: 剑气三叠调优
category: vfx
vfx:
  type: triple_slash
  frames: 20
  fps: 20
  duration: 1.35
  scale: 1.50
  glow_intensity: 1.80
  particle_density: 1.70
  shake_amp: 0.18
"#,
    )
    .expect("parse tuned");
    let tuned_spec = parse_combat_motion_spec(&tuned_bp).expect("parse tuned spec");
    let base_recipe = recipe_for_skill(
        "tianjian_triple_slash",
        "vfx_triple_slash",
        SkillKind::PhysicalAttack,
    );
    let tuned_recipe = apply_motion_spec_to_recipe(&base_recipe, &tuned_spec);

    assert!(tuned_recipe.impact_scale > base_recipe.impact_scale * 1.45);
    assert!(tuned_recipe.impact_duration > base_recipe.impact_duration * 1.25);
    assert!((tuned_spec.glow_intensity - 1.80).abs() < 1e-4);
    assert!((tuned_spec.particle_density - 1.70).abs() < 1e-4);
    assert!((tuned_spec.feel.shake_amp - 0.18).abs() < 1e-4);
}
