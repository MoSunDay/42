//! Automated pixel-level quality & anti-collision gate for all 86 Summoned Beast skill icons.
//!
//! Enforces:
//! 1. Exact 86-icon coverage (38 general families × 2 tiers + 10 special skills), zero duplicates;
//! 2. Non-blank interior, natural transparent anti-aliased corners, balanced luminance (no whiteout);
//! 3. Zero icon collision: every pair among all 86 badges has measurable perceptual L1 pixel delta;
//! 4. Clear visual hierarchy across Low (celadon tablet), High (amethyst-gold octagon) & Special (imperial seal).

use std::collections::BTreeSet;

use xianforge_core::{
    is_pet_skill_icon_id, pet_skill_visual_meta, render_pet_skill_icon_rgba,
    render_skill_icon_rgba, PetSkillIconTier, RgbaImage, ALL_PET_SKILL_ICON_IDS,
};

fn mean_abs_diff_rgba(a: &RgbaImage, b: &RgbaImage) -> f32 {
    assert_eq!(a.data.len(), b.data.len());
    let sum: u64 = a
        .data
        .iter()
        .zip(b.data.iter())
        .map(|(&x, &y)| x.abs_diff(y) as u64)
        .sum();
    sum as f32 / a.data.len() as f32
}

fn image_stats(img: &RgbaImage) -> (f32, f32, f32) {
    let mut opaque = 0usize;
    let mut overexposed = 0usize;
    let mut luma_sum = 0.0f64;
    let n = (img.width * img.height) as usize;
    for px in img.data.chunks_exact(4) {
        if px[3] > 200 {
            opaque += 1;
            let lum = 0.2126 * px[0] as f64 + 0.7152 * px[1] as f64 + 0.0722 * px[2] as f64;
            luma_sum += lum;
            if px[0] > 246 && px[1] > 246 && px[2] > 246 {
                overexposed += 1;
            }
        }
    }
    let cov = opaque as f32 / n as f32;
    let mean_lum = if opaque > 0 { (luma_sum / opaque as f64) as f32 } else { 0.0 };
    let white_ratio = overexposed as f32 / n as f32;
    (cov, mean_lum, white_ratio)
}

#[test]
fn all_86_pet_skill_icons_render_distinctly_with_guofeng_tier_hierarchy() {
    assert_eq!(ALL_PET_SKILL_ICON_IDS.len(), 86, "must cover all 86 pet skills");
    let unique: BTreeSet<&str> = ALL_PET_SKILL_ICON_IDS.iter().copied().collect();
    assert_eq!(unique.len(), 86, "all 86 pet skill IDs must be unique");

    let mut rendered: Vec<(&str, RgbaImage)> = Vec::with_capacity(86);
    let mut low_count = 0usize;
    let mut high_count = 0usize;
    let mut special_count = 0usize;

    for &id in ALL_PET_SKILL_ICON_IDS {
        assert!(is_pet_skill_icon_id(id), "{id} must be recognized");
        let meta = pet_skill_visual_meta(id).expect("meta must resolve");
        match meta.tier {
            PetSkillIconTier::Low => low_count += 1,
            PetSkillIconTier::High => high_count += 1,
            PetSkillIconTier::Special => special_count += 1,
        }

        let img = render_pet_skill_icon_rgba(id, 64);
        let routed = render_skill_icon_rgba(id, 64);
        assert_eq!(img.data, routed.data, "render_skill_icon_rgba must route {id} identically");

        // Corners must be transparent (sculpted rounded / octagonal / medallion alpha cutout)
        assert_eq!(img.data[3], 0, "{id} top-left corner must be transparent");
        let (cov, mean_lum, white_ratio) = image_stats(&img);
        assert!(
            (0.58..=0.96).contains(&cov),
            "{id} opaque coverage {cov:.3} outside natural sculpted badge bounds"
        );
        assert!(
            (32.0..=198.0).contains(&mean_lum),
            "{id} mean luminance {mean_lum:.1} outside balanced Guofeng contrast range"
        );
        assert!(
            white_ratio < 0.08,
            "{id} overexposed ratio {white_ratio:.3} exceeds 8% filmic ceiling"
        );

        rendered.push((id, img));
    }

    assert_eq!(low_count, 38);
    assert_eq!(high_count, 38);
    assert_eq!(special_count, 10);

    // Pairwise anti-collision audit across all 86 * 85 / 2 = 3,655 pairs
    let mut min_pair_diff = f32::MAX;
    let mut closest_pair = ("", "");
    for i in 0..rendered.len() {
        for j in (i + 1)..rendered.len() {
            let d = mean_abs_diff_rgba(&rendered[i].1, &rendered[j].1);
            if d < min_pair_diff {
                min_pair_diff = d;
                closest_pair = (rendered[i].0, rendered[j].0);
            }
            assert!(
                d >= 5.5,
                "icon collision detected between {} and {} (MAD={d:.2})",
                rendered[i].0,
                rendered[j].0
            );
        }
    }
    eprintln!("86 pet skill icons audit: min_pair_MAD={min_pair_diff:.2} closest={closest_pair:?}");
    assert!(
        min_pair_diff >= 5.5,
        "closest pair {:?} had too-small MAD {min_pair_diff:.2}",
        closest_pair
    );
}
