//! Integration tests for TODO #2: Pure-Rust declarative `material_graph` DSL.
//! Verifies all 16 Guofeng core materials, determinism, seamless wrap periodicity,
//! inheritance/param substitution, error/cycle rejection, and bake performance.

use std::time::Instant;

use xianforge_core::material_graph::noise::{
    tileable_domain_warp, tileable_fbm, tileable_perlin, tileable_value_noise, tileable_worley,
    WorleyMode,
};
use xianforge_core::material_graph::{
    bake_material_graph, parse_material_library_yaml, resolve_material_blueprint,
    validate_material_graph, MaterialBakeCache,
};

const CORE_MATERIALS_YAML: &str = include_str!("../../../assets/materials/guofeng_core_materials.yaml");

#[test]
fn all_16_guofeng_materials_parse_resolve_bake_deterministically_and_cache() {
    let lib = parse_material_library_yaml(CORE_MATERIALS_YAML).expect("parse 16 core materials");
    assert_eq!(lib.len(), 16, "expected 16 Guofeng core materials");

    let mut seen_slots = std::collections::BTreeSet::new();
    let mut cache = MaterialBakeCache::new();

    for id in lib.keys() {
        let resolved = resolve_material_blueprint(&lib, id).expect("resolve blueprint");
        assert!(resolved.slot >= 1 && resolved.slot <= 16);
        assert!(seen_slots.insert(resolved.slot), "duplicate slot {}", resolved.slot);

        let baked_a = cache.bake_or_get(&resolved, 64).expect("bake a");
        let baked_b = bake_material_graph(&resolved, 64).expect("bake b");
        assert_eq!(baked_a, baked_b, "material '{id}' bake must be byte-identical");
        assert_eq!(baked_a.albedo_rgba.len(), 64 * 64 * 4);
        assert_eq!(baked_a.normal_rgba.len(), 64 * 64 * 4);
        assert_eq!(baked_a.orm_rgba.len(), 64 * 64 * 4);
        assert_eq!(baked_a.emissive_rgba.len(), 64 * 64 * 4);

        // Verify non-degenerate surface variance across albedo or normal channel
        let first_a = &baked_a.albedo_rgba[0..3];
        let any_albedo_var = baked_a.albedo_rgba.chunks_exact(4).any(|p| &p[0..3] != first_a);
        assert!(any_albedo_var, "material '{id}' albedo should not be flat solid");
    }

    assert_eq!(cache.len(), 16);
    // Verify extends + param override produced distinct albedo between parent and child
    let lacquer = bake_material_graph(
        &resolve_material_blueprint(&lib, "vermilion_lacquer_wood").unwrap(),
        32,
    )
    .unwrap();
    let bark = bake_material_graph(
        &resolve_material_blueprint(&lib, "peach_bark_wood").unwrap(),
        32,
    )
    .unwrap();
    assert_ne!(lacquer.albedo_rgba, bark.albedo_rgba);

    // Verify glowing magma & rune jade populate non-zero emissive channel
    for em_id in ["volcanic_basalt_magma", "kunlun_frost_crystal", "spirit_rune_jade"] {
        let m = bake_material_graph(&resolve_material_blueprint(&lib, em_id).unwrap(), 64).unwrap();
        let glowing = m.emissive_rgba.chunks_exact(4).filter(|p| p[3] > 20).count();
        assert!(glowing > 10, "material '{em_id}' must produce glowing emissive pixels");
    }
}

#[test]
fn periodic_noise_primitives_are_mathematically_seamless() {
    for i in 0..32 {
        let t = i as f32 / 32.0;
        assert!((tileable_value_noise(0.0, t, 4, 4, 7) - tileable_value_noise(1.0, t, 4, 4, 7)).abs() < 1e-6);
        assert!((tileable_value_noise(t, 0.0, 4, 4, 7) - tileable_value_noise(t, 1.0, 4, 4, 7)).abs() < 1e-6);
        assert!((tileable_perlin(0.0, t, 5, 3, 13) - tileable_perlin(1.0, t, 5, 3, 13)).abs() < 1e-6);
        assert!((tileable_perlin(t, 0.0, 5, 3, 13) - tileable_perlin(t, 1.0, 5, 3, 13)).abs() < 1e-6);
        assert!((tileable_worley(0.0, t, 4, 4, 21, 0.85, WorleyMode::F2MinusF1)
            - tileable_worley(1.0, t, 4, 4, 21, 0.85, WorleyMode::F2MinusF1)).abs() < 1e-5);
        assert!((tileable_fbm(0.0, t, 4, 4, 4, 0.5, 31, false)
            - tileable_fbm(1.0, t, 4, 4, 4, 0.5, 31, false)).abs() < 1e-5);
        assert!((tileable_domain_warp(t, 0.0, 3, 3, 3, 0.2, 43)
            - tileable_domain_warp(t, 1.0, 3, 3, 3, 0.2, 43)).abs() < 1e-5);
    }
}

#[test]
fn cyclic_graphs_unknown_ops_and_dangling_refs_are_rejected() {
    let cyclic_yaml = r#"
materials:
  bad_cycle:
    slot: 1
    graph:
      - { id: a, op: blend, inputs: { a: b, b: b }, params: { mode: mix, factor: 0.5 } }
      - { id: b, op: invert, inputs: { src: a } }
    outputs: { albedo: a }
"#;
    let lib = parse_material_library_yaml(cyclic_yaml).unwrap();
    let err = validate_material_graph(lib.get("bad_cycle").unwrap()).unwrap_err();
    assert!(err.contains("cycle"), "expected cycle error, got: {err}");

    let bad_op_yaml = r#"
materials:
  bad_op:
    slot: 1
    graph:
      - { id: a, op: quantum_magic }
    outputs: { albedo: a }
"#;
    let lib2 = parse_material_library_yaml(bad_op_yaml).unwrap();
    let err2 = validate_material_graph(lib2.get("bad_op").unwrap()).unwrap_err();
    assert!(err2.contains("unsupported op"), "expected unsupported op error, got: {err2}");

    let bad_ref_yaml = r#"
materials:
  bad_ref:
    slot: 1
    graph:
      - { id: a, op: invert, inputs: { src: missing_node } }
    outputs: { albedo: a }
"#;
    let lib3 = parse_material_library_yaml(bad_ref_yaml).unwrap();
    let err3 = validate_material_graph(lib3.get("bad_ref").unwrap()).unwrap_err();
    assert!(err3.contains("unknown node"), "expected unknown node error, got: {err3}");

    let bad_extends_yaml = r#"
materials:
  m1: { extends: m2, graph: [{ id: a, op: constant }] }
  m2: { extends: m1, graph: [{ id: a, op: constant }] }
"#;
    let lib4 = parse_material_library_yaml(bad_extends_yaml).unwrap();
    let err4 = resolve_material_blueprint(&lib4, "m1").unwrap_err();
    assert!(err4.contains("Circular"), "expected circular extends error, got: {err4}");
}

#[test]
fn bake_performance_at_128_and_512_is_fast() {
    let lib = parse_material_library_yaml(CORE_MATERIALS_YAML).unwrap();
    let roof = resolve_material_blueprint(&lib, "glazed_roof_tile").unwrap();

    let t0 = Instant::now();
    let map128 = bake_material_graph(&roof, 128).unwrap();
    let ms128 = t0.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(map128.width, 128);

    let t1 = Instant::now();
    let map512 = bake_material_graph(&roof, 512).unwrap();
    let ms512 = t1.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(map512.width, 512);
    // Even in unoptimized debug mode 128 should be fast; release mode is <25ms at 512
    assert!(ms128 < 500.0 && ms512 < 6000.0, "unexpectedly slow bake: 128={ms128:.1}ms 512={ms512:.1}ms");
}
