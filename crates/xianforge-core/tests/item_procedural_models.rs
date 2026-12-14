//! Geometry, bounding-box, and 128×128 / 64×64 software-rasterized icon framing tests
//! for all 15 new XianItem 3D procedural material, elixir, medicine, book & pouch shapes.

use xianforge_core::{compile_procedural_blueprint, parse_yaml, AssetModel, RgbaImage};

const ALL_NEW_ITEM_TYPES: &[(&str, &str, &str, &str)] = &[
    // 7 crafting materials & enlightenment orb
    ("spirit_wood", "#2D6A4F", "#B7E4C7", "#52B788"),
    ("cloud_silk", "#5B8FB9", "#EEF7FF", "#9BE8FF"),
    ("ore_ingot", "#3D4C5E", "#C9D6E8", "#F4B942"),
    ("amber_shard", "#6C3BB8", "#E6D6FF", "#7EE8FA"),
    ("spirit_essence", "#1E3A8A", "#DBEAFE", "#38BDF8"),
    ("salvage_dust", "#3B4A6B", "#E2E8F0", "#FDE047"),
    ("enlighten_orb", "#9E2A2B", "#FFE5B4", "#FF8C42"),
    // 8 elixirs, medicine vessels, skill books & gem pouch
    ("burn_renewal_elixir", "#B91C1C", "#FEE2E2", "#F97316"),
    ("pet_upgrade_pill", "#7E22CE", "#F3E8FF", "#FACC15"),
    ("pet_wash_pill", "#0F766E", "#CCFBF1", "#5EEAD4"),
    ("elixir_vial", "#1D4ED8", "#DBEAFE", "#60A5FA"),
    ("pill_casket", "#854D0E", "#FEF3C7", "#4ADE80"),
    ("jade_censer", "#065F46", "#D1FAE5", "#34D399"),
    ("skill_book", "#7C2D12", "#FEF3C7", "#FB923C"),
    ("gem_pouch", "#9D174D", "#FCE7F3", "#FBBF24"),
    // 3 Pet Realm capture & lure tools
    ("capture_rope", "#B45309", "#FDE68A", "#FCD34D"),
    ("capture_jade_net", "#0369A1", "#BAE6FD", "#7DD3FC"),
    ("lure_incense", "#15803D", "#BBF7D0", "#6EE7B7"),
];

/// Compute axis-aligned bounding box of all vertices in `model`.
fn model_aabb(model: &AssetModel) -> ([f32; 3], [f32; 3]) {
    let mut mn = [f32::INFINITY; 3];
    let mut mx = [f32::NEG_INFINITY; 3];
    for part in &model.parts {
        for v in &part.vertices {
            let p = [v.x, v.y, v.z];
            for k in 0..3 {
                assert!(p[k].is_finite(), "non-finite vertex coordinate in {}", model.asset_id);
                mn[k] = mn[k].min(p[k]);
                mx[k] = mx[k].max(p[k]);
            }
        }
    }
    (mn, mx)
}

/// Pure software orthographic icon rasterizer (matches XianForge item framing bounds) to assert
/// non-blank visibility, perceptual brightness, and zero border edge clipping at 128×128 & 64×64.
fn rasterize_icon_check(model: &AssetModel, size: u32) -> RgbaImage {
    let mut img = RgbaImage::new(size, size);
    let mut zbuf = vec![f32::NEG_INFINITY; (size * size) as usize];
    let half_extent = 0.56f32; // standard item icon ortho framing radius with safety margin
    let (mn, mx) = model_aabb(model);
    let cx = 0.5 * (mn[0] + mx[0]);
    let cy = 0.5 * (mn[1] + mx[1]);

    let project = |vx: f32, vy: f32, vz: f32| -> (f32, f32, f32) {
        let sx = ((vx - cx) / (2.0 * half_extent) + 0.5) * (size as f32 - 1.0);
        let sy = (0.5 - (vy - cy) / (2.0 * half_extent)) * (size as f32 - 1.0);
        (sx, sy, vz)
    };

    for part in &model.parts {
        for tri in &part.faces {
            let vc = part.colors.get(tri[0] as usize).copied().unwrap_or(xianforge_core::core::math3d::Vec3::ONE);
            let base_r = (vc.x.clamp(0.0, 1.0) * 255.0) as u8;
            let base_g = (vc.y.clamp(0.0, 1.0) * 255.0) as u8;
            let base_b = (vc.z.clamp(0.0, 1.0) * 255.0) as u8;
            let a = part.vertices[tri[0] as usize];
            let b = part.vertices[tri[1] as usize];
            let c = part.vertices[tri[2] as usize];
            let (ax, ay, az) = project(a.x, a.y, a.z);
            let (bx, by, bz) = project(b.x, b.y, b.z);
            let (cxp, cyp, cz) = project(c.x, c.y, c.z);

            let min_x = ax.min(bx).min(cxp).floor().max(0.0) as u32;
            let max_x = ax.max(bx).max(cxp).ceil().min((size - 1) as f32) as u32;
            let min_y = ay.min(by).min(cyp).floor().max(0.0) as u32;
            let max_y = ay.max(by).max(cyp).ceil().min((size - 1) as f32) as u32;

            let denom = (by - cyp) * (ax - cxp) + (cxp - bx) * (ay - cyp);
            if denom.abs() < 1e-6 {
                continue;
            }
            for py in min_y..=max_y {
                for px in min_x..=max_x {
                    let fx = px as f32 + 0.5;
                    let fy = py as f32 + 0.5;
                    let w0 = ((by - cyp) * (fx - cxp) + (cxp - bx) * (fy - cyp)) / denom;
                    let w1 = ((cyp - ay) * (fx - cxp) + (ax - cxp) * (fy - cyp)) / denom;
                    let w2 = 1.0 - w0 - w1;
                    if w0 >= -1e-4 && w1 >= -1e-4 && w2 >= -1e-4 {
                        let z = w0 * az + w1 * bz + w2 * cz;
                        let idx = (py * size + px) as usize;
                        if z > zbuf[idx] {
                            zbuf[idx] = z;
                            let shade = (0.65 + 0.35 * (z + 0.5).clamp(0.0, 1.0)).clamp(0.4, 1.0);
                            img.set_pixel(
                                px as i32,
                                py as i32,
                                [
                                    (base_r as f32 * shade) as u8,
                                    (base_g as f32 * shade) as u8,
                                    (base_b as f32 * shade) as u8,
                                    255,
                                ],
                            );
                        }
                    }
                }
            }
        }
    }
    img
}

#[test]
fn all_15_new_item_types_compile_with_valid_geometry_bounds_and_clean_128_64_icons() {
    for &(itype, pri, sec, glow) in ALL_NEW_ITEM_TYPES {
        let yaml = format!(
            "id: test_{itype}\n\
             name: 测试_{itype}\n\
             category: item\n\
             description: 程序化测试\n\
             palette: {{ primary: \"{pri}\", secondary: \"{sec}\", accent: \"#F5C242\", ribbon: \"#DC2626\", weapon_glow: \"{glow}\" }}\n\
             item: {{ type: {itype}, rarity: grade_a }}\n\
             animations: [idle]\n\
             render: {{ frame_size: 128, directions: 1, ssaa: 2 }}\n"
        );
        let bp = parse_yaml(&yaml).unwrap_or_else(|e| panic!("parse failed for {itype}: {e}"));
        let model = compile_procedural_blueprint(&bp)
            .unwrap_or_else(|e| panic!("compile failed for {itype}: {e}"));

        assert!(model.parts.len() >= 4, "{itype} too few parts: {}", model.parts.len());
        assert!(model.vertex_count() >= 120, "{itype} too few vertices: {}", model.vertex_count());
        assert!(model.triangle_count() >= 150, "{itype} too few triangles: {}", model.triangle_count());

        let (mn, mx) = model_aabb(&model);
        let span_x = mx[0] - mn[0];
        let span_y = mx[1] - mn[1];
        let span_z = mx[2] - mn[2];
        assert!(
            (0.25..=0.96).contains(&span_x) && (0.25..=0.96).contains(&span_y) && span_z >= 0.10,
            "{itype} abnormal AABB spans: x={span_x:.3}, y={span_y:.3}, z={span_z:.3}"
        );

        for size in [128u32, 64u32] {
            let img = rasterize_icon_check(&model, size);
            let total = (size * size) as usize;
            let opaque = img.non_transparent_pixels();
            let coverage = opaque as f32 / total as f32;
            assert!(
                (0.08..=0.88).contains(&coverage),
                "{itype}@{size} bad icon coverage: {:.1}%",
                coverage * 100.0
            );

            // Assert zero edge clipping along 1px outer frame border
            let mut border_hits = 0usize;
            for x in 0..size {
                if img.get_pixel(x, 0)[3] > 0 || img.get_pixel(x, size - 1)[3] > 0 {
                    border_hits += 1;
                }
            }
            for y in 0..size {
                if img.get_pixel(0, y)[3] > 0 || img.get_pixel(size - 1, y)[3] > 0 {
                    border_hits += 1;
                }
            }
            assert_eq!(
                border_hits, 0,
                "{itype}@{size} clipped against icon border ({border_hits} border pixels)"
            );

            // Assert non-black average brightness across opaque pixels
            let mut luma_sum = 0u64;
            for y in 0..size {
                for x in 0..size {
                    let px = img.get_pixel(x, y);
                    if px[3] > 0 {
                        luma_sum += (px[0] as u64 + px[1] as u64 + px[2] as u64) / 3;
                    }
                }
            }
            let avg_luma = luma_sum / (opaque as u64).max(1);
            assert!(
                avg_luma >= 30,
                "{itype}@{size} icon too dark (avg_luma={avg_luma}, suspected black frame)"
            );
        }
    }
}
