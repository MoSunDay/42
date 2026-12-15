//! Pure-functional Procedural GPU Backdrop Texture Baker for Three-Realms Xianxia Cartography.
//!
//! Bakes high-detail 640×400 museum-grade paintings once per realm into `egui::TextureHandle`:
//! - `MortalKyushu`: Warm antique Qinglv Shanshui (`千里江山图` 石青/石绿/赭石), organic FBM-meandered
//!   jade rivers, woodblock coastal wave ripples, misty valleys, and subtle topographic ink contours.
//! - `NineHeavens`: Luminous 3-stratum sunlit golden cloud sea, organic floating immortal crags with
//!   misty tapering silk waterfalls, anti-aliased Gaussian starfield, and golden armillary rings.
//! - `EighteenHells`: High-contrast 3-stratum subterranean cross-section (Spectral Naihe mist ->
//!   Blade/Frost/Oil iron chasms -> Molten Blood/Magma Abyss) with glowing Six-Path Samsara mandala.

use std::f32::consts::TAU;

use game_data::RealmPlane;

use crate::ui::world_map::noise_field::{
    dist_to_polyline, fbm, gauss_blob, lerp, mix_rgb, ridged_fbm, scroll_vignette,
    silk_paper_grain, smooth_starfield, smoothstep, warped_fbm, write_rgba,
};

pub const BACKDROP_W: usize = 640;
pub const BACKDROP_H: usize = 400;

/// Public pure pixel baker returning `w * h * 4` RGBA8 bytes (also used by visual CI tests).
pub fn bake_realm_backdrop_rgba(plane: RealmPlane, w: usize, h: usize) -> Vec<u8> {
    match plane {
        RealmPlane::MortalKyushu => bake_kyushu_rgba(w, h),
        RealmPlane::NineHeavens => bake_heavens_rgba(w, h),
        RealmPlane::EighteenHells => bake_hells_rgba(w, h),
    }
}

/// Ensure cached `egui::TextureHandle` exists in egui temp data for `plane`.
pub fn ensure_realm_backdrop_texture(
    ctx: &egui::Context,
    plane: RealmPlane,
) -> egui::TextureHandle {
    let key = match plane {
        RealmPlane::MortalKyushu => "xm_realm_backdrop_kyushu_v2",
        RealmPlane::NineHeavens => "xm_realm_backdrop_heavens_v2",
        RealmPlane::EighteenHells => "xm_realm_backdrop_hells_v2",
    };
    if let Some(handle) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(egui::Id::new(key))) {
        return handle;
    }
    let rgba = bake_realm_backdrop_rgba(plane, BACKDROP_W, BACKDROP_H);
    let image = egui::ColorImage::from_rgba_unmultiplied([BACKDROP_W, BACKDROP_H], &rgba);
    let handle = ctx.load_texture(key, image, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(key), handle.clone()));
    handle
}

fn kyushu_height(nx: f32, ny: f32) -> f32 {
    let wx = nx + (fbm(nx * 3.4, ny * 3.4, 3, 11) - 0.5) * 0.08;
    let wy = ny + (fbm(nx * 3.4 + 7.1, ny * 3.4 + 2.9, 3, 29) - 0.5) * 0.08;

    let coast_line = 0.78 + 0.05 * ((wy - 0.12) * 5.0).sin() - 0.07 * gauss_blob(wx, wy, 0.86, 0.56, 0.16, 0.25);
    let sea_falloff = smoothstep(coast_line - 0.075, coast_line + 0.055, wx);
    // Tiny poetic sea archipelago around Canglan Palace (0.86, 0.56)
    let sea_isles = gauss_blob(wx, wy, 0.87, 0.56, 0.048, 0.036) * 0.44
        + gauss_blob(wx, wy, 0.91, 0.36, 0.034, 0.028) * 0.36;

    let kunlun = gauss_blob(wx, wy, 0.14, 0.19, 0.17, 0.16) * 0.70;
    let sword_ridge = gauss_blob(wx, wy, 0.44, 0.16, 0.18, 0.12) * 0.55;
    let volcano = gauss_blob(wx, wy, 0.14, 0.49, 0.14, 0.15) * 0.58;
    let thunder_cape = gauss_blob(wx, wy, 0.76, 0.21, 0.11, 0.10) * 0.38;
    let bamboo_hills = gauss_blob(wx, wy, 0.26, 0.72, 0.16, 0.14) * 0.34;
    let herb_hills = gauss_blob(wx, wy, 0.64, 0.74, 0.15, 0.13) * 0.32;
    let peach_hills = gauss_blob(wx, wy, 0.68, 0.37, 0.11, 0.10) * 0.26;
    let nether_basin = gauss_blob(wx, wy, 0.45, 0.87, 0.15, 0.11) * 0.34;

    let macro_ridge = ridged_fbm(wx * 4.8, wy * 3.6, 4, 73) * 0.38;
    let rolling = fbm(wx * 5.8, wy * 4.2, 4, 151) * 0.28;
    let land = 0.16
        + kunlun
        + sword_ridge
        + volcano
        + thunder_cape
        + bamboo_hills
        + herb_hills
        + peach_hills
        + macro_ridge * (0.40 + kunlun + sword_ridge + volcano)
        + rolling
        - nether_basin * 0.50;

    lerp(land, -0.34 + rolling * 0.20 + sea_isles, sea_falloff)
}

fn bake_kyushu_rgba(w: usize, h: usize) -> Vec<u8> {
    let mut out = vec![0u8; w * h * 4];
    let main_river: &[(f32, f32)] = &[
        (0.18, 0.25), (0.28, 0.34), (0.37, 0.43), (0.48, 0.53),
        (0.57, 0.56), (0.68, 0.59), (0.79, 0.55),
    ];
    let south_trib: &[(f32, f32)] = &[
        (0.30, 0.72), (0.41, 0.67), (0.52, 0.66), (0.62, 0.69), (0.70, 0.60),
    ];
    let eps_x = 2.2 / w as f32;
    let eps_y = 2.2 / h as f32;

    for py in 0..h {
        let ny = (py as f32 + 0.5) / h as f32;
        for px in 0..w {
            let nx = (px as f32 + 0.5) / w as f32;
            let elev = kyushu_height(nx, ny);
            let gx = (kyushu_height(nx + eps_x, ny) - kyushu_height(nx - eps_x, ny)) / (2.0 * eps_x);
            let gy = (kyushu_height(nx, ny + eps_y) - kyushu_height(nx, ny - eps_y)) / (2.0 * eps_y);

            let inv_len = 1.0 / (gx * gx * 0.55 + gy * gy * 0.55 + 1.0).sqrt();
            let shade = ((-gx * 0.44 - gy * 0.42 + 0.72) * inv_len).clamp(0.0, 1.0);
            let relief = 0.72 + shade * 0.46;

            let mut rgb = if elev < 0.02 {
                let depth = (-elev * 3.0).clamp(0.0, 1.0);
                let deep_sea = [0.07, 0.18, 0.28];
                let shallow_jade = [0.16, 0.38, 0.44];
                let mut sea = mix_rgb(shallow_jade, deep_sea, smoothstep(0.0, 0.85, depth));
                let wave_band = (depth * 40.0 + fbm(nx * 13.0, ny * 10.0, 2, 311) * 2.5).sin();
                let wave_mask = smoothstep(0.76, 0.96, wave_band) * (1.0 - depth * 0.58);
                sea = mix_rgb(sea, [0.42, 0.68, 0.70], wave_mask * 0.34);
                let rim = 1.0 - smoothstep(0.0, 0.09, depth);
                mix_rgb(sea, [0.58, 0.64, 0.50], rim * 0.46)
            } else {
                // Warm antique silk & mineral Qinglv Shanshui palette (赭石 + 石绿 + 石青)
                let ochre_plain = [0.30, 0.30, 0.22];
                let malachite = [0.20, 0.39, 0.31];
                let azurite_peak = [0.18, 0.31, 0.42];
                let mist_crest = [0.54, 0.62, 0.60];

                let mut col = mix_rgb(ochre_plain, malachite, smoothstep(0.14, 0.42, elev));
                col = mix_rgb(col, azurite_peak, smoothstep(0.42, 0.76, elev));
                col = mix_rgb(col, mist_crest, smoothstep(0.70, 1.00, elev) * 0.56);

                let kunlun_w = gauss_blob(nx, ny, 0.15, 0.20, 0.16, 0.15);
                col = mix_rgb(col, [0.74, 0.84, 0.90], kunlun_w * smoothstep(0.42, 0.84, elev) * 0.72);

                let volc_w = gauss_blob(nx, ny, 0.15, 0.49, 0.14, 0.15);
                col = mix_rgb(col, [0.44, 0.22, 0.16], volc_w * 0.72);
                let caldera = gauss_blob(nx, ny, 0.15, 0.49, 0.036, 0.036);
                col = mix_rgb(col, [0.90, 0.42, 0.16], caldera * 0.64);

                let sword_w = gauss_blob(nx, ny, 0.44, 0.18, 0.15, 0.11);
                col = mix_rgb(col, [0.19, 0.23, 0.32], sword_w * 0.48);

                let thunder_w = gauss_blob(nx, ny, 0.78, 0.21, 0.12, 0.11);
                col = mix_rgb(col, [0.26, 0.23, 0.38], thunder_w * 0.50);

                let peach_w = gauss_blob(nx, ny, 0.69, 0.37, 0.11, 0.09);
                col = mix_rgb(col, [0.44, 0.34, 0.36], peach_w * 0.46);

                let nether_w = gauss_blob(nx, ny, 0.45, 0.86, 0.16, 0.11);
                col = mix_rgb(col, [0.18, 0.12, 0.28], nether_w * 0.80);
                let rift_glow = gauss_blob(nx, ny, 0.45, 0.86, 0.044, 0.030);
                col = mix_rgb(col, [0.56, 0.24, 0.62], rift_glow * 0.46);

                col = [col[0] * relief, col[1] * relief, col[2] * relief];

                // Ink-wash contour strokes (`水墨皴线`)
                let c_phase = (elev * 12.5).fract();
                let c_line = (1.0 - smoothstep(0.0, 0.085, c_phase)) * smoothstep(0.18, 0.38, elev);
                col = mix_rgb(col, [0.09, 0.12, 0.16], c_line * 0.24);

                // Warm gilt highlight on sunlit ridge crests (`泥金描峰`)
                let ridge_glint = smoothstep(0.76, 0.94, shade) * smoothstep(0.38, 0.78, elev);
                col = mix_rgb(col, [0.84, 0.72, 0.48], ridge_glint * 0.24);

                // Organically meandering ink-jade river (domain-warped BEFORE spline distance!)
                let rwx = nx + (fbm(nx * 9.5, ny * 9.5, 3, 419) - 0.5) * 0.042;
                let rwy = ny + (fbm(nx * 9.5 + 5.2, ny * 9.5 + 3.1, 3, 439) - 0.5) * 0.042;
                let width_scale = lerp(0.75, 1.35, smoothstep(0.18, 0.80, nx));
                let rd = dist_to_polyline(rwx, rwy, main_river)
                    .min(dist_to_polyline(rwx, rwy, south_trib) * 1.32)
                    / width_scale;
                if rd < 0.022 {
                    let bank = 1.0 - smoothstep(0.009, 0.022, rd);
                    let water_body = 1.0 - smoothstep(0.003, 0.011, rd);
                    let sheen = 1.0 - smoothstep(0.0, 0.004, rd);
                    col = mix_rgb(col, [0.46, 0.52, 0.40], bank * 0.36);
                    col = mix_rgb(col, [0.14, 0.38, 0.48], water_body * 0.86);
                    col = mix_rgb(col, [0.42, 0.68, 0.74], sheen * 0.28);
                }
                col
            };

            let mist = warped_fbm(nx * 4.0, ny * 3.0, 1.35, 521);
            rgb = mix_rgb(rgb, [0.64, 0.70, 0.68], smoothstep(0.62, 0.85, mist) * 0.24);

            let grain = silk_paper_grain(px, py, 701);
            let vig = scroll_vignette(nx, ny);
            write_rgba(&mut out, py * w + px, [rgb[0] * grain * vig, rgb[1] * grain * vig, rgb[2] * grain * vig]);
        }
    }
    out
}

fn bake_heavens_rgba(w: usize, h: usize) -> Vec<u8> {
    let mut out = vec![0u8; w * h * 4];
    // Distant misty Qinglv immortal mountain ranges framing the three heavenly tiers
    let ranges: &[(f32, f32, u32, [f32; 3], f32)] = &[
        (0.32, 0.085, 921, [0.24, 0.22, 0.40], 0.48),
        (0.61, 0.095, 947, [0.18, 0.30, 0.44], 0.56),
        (0.88, 0.090, 971, [0.14, 0.34, 0.42], 0.64),
    ];

    for py in 0..h {
        let ny = (py as f32 + 0.5) / h as f32;
        for px in 0..w {
            let nx = (px as f32 + 0.5) / w as f32;

            // Luminous 4-stop heavenly vault: Azure-jade mist -> Twilight Danxia -> Imperial Violet -> Daluo Gold
            let lower_sky = [0.13, 0.28, 0.40];
            let mid_sky = [0.22, 0.19, 0.38];
            let upper_sky = [0.13, 0.13, 0.30];
            let zenith_gold = [0.36, 0.26, 0.36];
            let mut rgb = if ny > 0.56 {
                mix_rgb(mid_sky, lower_sky, smoothstep(0.56, 0.96, ny))
            } else if ny > 0.24 {
                mix_rgb(upper_sky, mid_sky, smoothstep(0.24, 0.56, ny))
            } else {
                mix_rgb(zenith_gold, upper_sky, smoothstep(0.0, 0.24, ny))
            };

            // Poetic celestial aurora & nebula washes around key heavenly domains
            rgb = mix_rgb(rgb, [0.64, 0.32, 0.25], gauss_blob(nx, ny, 0.22, 0.48, 0.22, 0.15) * 0.46);
            rgb = mix_rgb(rgb, [0.34, 0.22, 0.54], gauss_blob(nx, ny, 0.49, 0.50, 0.18, 0.13) * 0.40);
            rgb = mix_rgb(rgb, [0.16, 0.46, 0.44], gauss_blob(nx, ny, 0.79, 0.74, 0.20, 0.14) * 0.44);
            rgb = mix_rgb(rgb, [0.86, 0.66, 0.30], gauss_blob(nx, ny, 0.51, 0.14, 0.28, 0.18) * 0.56);

            // Delicate concentric gilded armillary star-tracks centered on Daluo Apex (0.51, 0.14)
            let dx_a = (nx - 0.51) * 1.48;
            let dy_a = ny - 0.14;
            let dist_a = (dx_a * dx_a + dy_a * dy_a).sqrt();
            for &rad in &[0.18f32, 0.35, 0.56, 0.78] {
                let ring = 1.0 - smoothstep(0.0, 0.0036, (dist_a - rad).abs());
                let dash = 0.52 + 0.48 * (dy_a.atan2(dx_a) * 22.0).sin();
                rgb = mix_rgb(rgb, [0.95, 0.84, 0.52], ring * dash * 0.28);
            }

            // Crisp pinpoint starfield (zero square clipping artifacts)
            let star_a = smooth_starfield(nx, ny, 24.0, 15.0, 0.26, 811) * (1.0 - smoothstep(0.45, 0.82, ny));
            let star_b = smooth_starfield(nx, ny, 44.0, 28.0, 0.18, 853) * (1.0 - smoothstep(0.55, 0.90, ny)) * 0.65;
            rgb = mix_rgb(rgb, [1.0, 0.96, 0.84], (star_a + star_b).min(1.0) * 0.86);

            // Soft layered Chinese shanshui immortal mountain silhouettes rising out of the clouds
            for &(base_y, amp, seed, tint, alpha) in ranges {
                let ridge_y = base_y
                    - ridged_fbm(nx * 5.2, base_y * 3.0, 4, seed) * amp
                    - (nx * 9.0 + seed as f32).sin() * 0.015;
                if ny > ridge_y && ny < base_y + 0.12 {
                    let depth = smoothstep(ridge_y, ridge_y + 0.014, ny)
                        * (1.0 - smoothstep(base_y + 0.01, base_y + 0.11, ny));
                    let crest = (1.0 - smoothstep(ridge_y, ridge_y + 0.022, ny)) * 0.55;
                    let mtn = mix_rgb(tint, [0.88, 0.82, 0.66], crest);
                    rgb = mix_rgb(rgb, mtn, depth * alpha);
                }
            }

            // Billowing sculpted multi-layer golden-rimmed cloud seas (`九霄云海`)
            let cloud_a = warped_fbm(nx * 4.4, ny * 3.8, 1.55, 907);
            let cloud_a_top = warped_fbm(nx * 4.4, ny * 3.8 - 0.075, 1.55, 907);
            let band_mask = gauss_blob(nx, ny, 0.5, 0.94, 0.95, 0.11) * 0.92
                + gauss_blob(nx, ny, 0.5, 0.64, 0.95, 0.075) * 0.68
                + gauss_blob(nx, ny, 0.5, 0.34, 0.95, 0.068) * 0.60;
            let cloud_d = smoothstep(0.40, 0.74, cloud_a + band_mask * 0.36);
            let cloud_lit = ((cloud_a - cloud_a_top) * 5.6 + 0.58).clamp(0.0, 1.0);
            let cloud_col = mix_rgb([0.22, 0.28, 0.44], [0.94, 0.88, 0.76], cloud_lit);
            rgb = mix_rgb(rgb, cloud_col, cloud_d * 0.54);

            let grain = silk_paper_grain(px, py, 941);
            let vig = scroll_vignette(nx, ny);
            write_rgba(&mut out, py * w + px, [rgb[0] * grain * vig, rgb[1] * grain * vig, rgb[2] * grain * vig]);
        }
    }
    out
}

fn hell_height(nx: f32, ny: f32) -> f32 {
    let wx = nx + (fbm(nx * 4.2, ny * 3.6, 3, 1103) - 0.5) * 0.075;
    let wy = ny + (fbm(nx * 4.2 + 5.1, ny * 3.6 + 2.7, 3, 1129) - 0.5) * 0.075;
    let ridge = ridged_fbm(wx * 5.6, wy * 4.6, 4, 1151);
    let wall_a = (1.0 - smoothstep(0.0, 0.08, (wy - 0.33).abs())) * 0.36;
    let wall_b = (1.0 - smoothstep(0.0, 0.08, (wy - 0.66).abs())) * 0.36;
    (ridge * 0.68 + fbm(wx * 7.0, wy * 5.0, 3, 1181) * 0.32 + wall_a + wall_b).clamp(0.0, 1.3)
}

fn bake_hells_rgba(w: usize, h: usize) -> Vec<u8> {
    let mut out = vec![0u8; w * h * 4];
    let naihe_river: &[(f32, f32)] = &[
        (0.04, 0.16), (0.18, 0.19), (0.31, 0.24), (0.45, 0.17), (0.59, 0.24), (0.74, 0.18), (0.94, 0.25),
    ];
    let blood_magma_river: &[(f32, f32)] = &[
        (0.05, 0.77), (0.19, 0.80), (0.34, 0.86), (0.48, 0.78), (0.63, 0.86), (0.78, 0.80), (0.94, 0.85),
    ];
    let eps_x = 2.0 / w as f32;
    let eps_y = 2.0 / h as f32;

    for py in 0..h {
        let ny = (py as f32 + 0.5) / h as f32;
        for px in 0..w {
            let nx = (px as f32 + 0.5) / w as f32;
            let elev = hell_height(nx, ny);
            let gx = (hell_height(nx + eps_x, ny) - hell_height(nx - eps_x, ny)) / (2.0 * eps_x);
            let gy = (hell_height(nx, ny + eps_y) - hell_height(nx, ny - eps_y)) / (2.0 * eps_y);
            let inv_len = 1.0 / (gx * gx * 0.45 + gy * gy * 0.45 + 1.0).sqrt();
            let shade = ((-gx * 0.42 - gy * 0.46 + 0.74) * inv_len).clamp(0.0, 1.0);
            let relief = 0.58 + shade * 0.66;

            // Organic sculpted cavern rock transitioning naturally across the 3 underworld depths
            let wave_y = ny + (fbm(nx * 4.5, ny * 3.0, 2, 1193) - 0.5) * 0.08;
            let upper_rock = [0.14, 0.28, 0.32];
            let mid_rock = [0.25, 0.17, 0.23];
            let abyss_rock = [0.20, 0.09, 0.18];
            let mut rgb = if wave_y < 0.35 {
                mix_rgb(upper_rock, mid_rock, smoothstep(0.24, 0.42, wave_y))
            } else if wave_y < 0.67 {
                mix_rgb(mid_rock, abyss_rock, smoothstep(0.56, 0.74, wave_y))
            } else {
                abyss_rock
            };

            // Biome color pockets: Ghost Gate Jade, Frost Abyss, Oil Cauldron Fire, Blood Pool, Volcano
            rgb = mix_rgb(rgb, [0.22, 0.56, 0.58], gauss_blob(nx, ny, 0.16, 0.15, 0.14, 0.11) * 0.52);
            rgb = mix_rgb(rgb, [0.34, 0.64, 0.88], gauss_blob(nx, ny, 0.71, 0.54, 0.13, 0.10) * 0.72);
            rgb = mix_rgb(rgb, [0.76, 0.36, 0.16], gauss_blob(nx, ny, 0.57, 0.45, 0.11, 0.09) * 0.56);
            rgb = mix_rgb(rgb, [0.68, 0.14, 0.22], gauss_blob(nx, ny, 0.16, 0.76, 0.14, 0.10) * 0.62);
            rgb = mix_rgb(rgb, [0.88, 0.36, 0.14], gauss_blob(nx, ny, 0.58, 0.85, 0.15, 0.10) * 0.66);

            // Apply 3D cavern cliff relief + dark ink rock contour lines
            rgb = [rgb[0] * relief, rgb[1] * relief, rgb[2] * relief];
            let c_phase = (elev * 11.0).fract();
            let c_line = (1.0 - smoothstep(0.0, 0.09, c_phase)) * smoothstep(0.28, 0.56, elev);
            rgb = mix_rgb(rgb, [0.05, 0.04, 0.08], c_line * 0.34);

            // Organically warped Spectral Naihe River (Upper 6 Hells) & Blood-Magma River (Abyssal 6)
            let rwx = nx + (fbm(nx * 9.0, ny * 9.0, 3, 1217) - 0.5) * 0.045;
            let rwy = ny + (fbm(nx * 9.0 + 4.1, ny * 9.0 + 2.3, 3, 1231) - 0.5) * 0.045;
            let dn = dist_to_polyline(rwx, rwy, naihe_river);
            if dn < 0.025 {
                let bank = 1.0 - smoothstep(0.008, 0.025, dn);
                let core = 1.0 - smoothstep(0.002, 0.011, dn);
                rgb = mix_rgb(rgb, [0.16, 0.46, 0.50], bank * 0.58);
                rgb = mix_rgb(rgb, [0.46, 0.82, 0.84], core * 0.58);
            }
            let db = dist_to_polyline(rwx, rwy, blood_magma_river);
            if db < 0.026 {
                let bank = 1.0 - smoothstep(0.008, 0.026, db);
                let core = 1.0 - smoothstep(0.002, 0.011, db);
                rgb = mix_rgb(rgb, [0.72, 0.14, 0.18], bank * 0.64);
                rgb = mix_rgb(rgb, [0.96, 0.52, 0.20], core * 0.56);
            }

            // Softly glowing Six-Path Samsara Mandala watermark behind N18 Avici Abyss
            let sx = (nx - 0.85) * 1.48;
            let sy = ny - 0.84;
            let sr = (sx * sx + sy * sy).sqrt();
            let s_ang = sy.atan2(sx);
            let aura = gauss_blob(nx, ny, 0.85, 0.84, 0.11, 0.09);
            rgb = mix_rgb(rgb, [0.58, 0.14, 0.28], aura * 0.42);
            let wheel_ring = (1.0 - smoothstep(0.0, 0.0045, (sr - 0.14).abs()))
                .max(1.0 - smoothstep(0.0, 0.0040, (sr - 0.078).abs()));
            let spoke = if sr < 0.14 && sr > 0.026 {
                let sector = ((s_ang / TAU + 1.0) * 6.0).fract();
                1.0 - smoothstep(0.0, 0.045, sector.min(1.0 - sector))
            } else {
                0.0
            };
            let wheel_a = (wheel_ring + spoke * 0.65).min(1.0);
            rgb = mix_rgb(rgb, [0.94, 0.44, 0.46], wheel_a * 0.44);

            // Drifting ethereal subterranean mist wisps
            let mist = warped_fbm(nx * 4.4, ny * 3.5, 1.4, 1301);
            let mist_col = if wave_y < 0.40 { [0.34, 0.64, 0.66] } else { [0.54, 0.24, 0.40] };
            rgb = mix_rgb(rgb, mist_col, smoothstep(0.58, 0.85, mist) * 0.30);

            let grain = silk_paper_grain(px, py, 1361);
            let vig = scroll_vignette(nx, ny);
            write_rgba(&mut out, py * w + px, [rgb[0] * grain * vig, rgb[1] * grain * vig, rgb[2] * grain * vig]);
        }
    }
    out
}
