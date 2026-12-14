// ==================== Environment Fragment Helpers (Shaders 11, 9, 10, 8, 6, 7) ====================

// Shader 11: Ambient Weather Particles
fn fs_shader_11_weather(in: VertexOut, opacity: f32) -> vec4<f32> {
    let uv = in.mat_params.xy;
    let mode = in.mat_params.z;
    let r2 = dot(uv, uv);
    if r2 >= 1.0 {
        return vec4<f32>(0.0, 0.0, 0.0, -1.0);
    }
    var alpha = (1.0 - r2) * (1.0 - r2) * opacity;
    var col = in.albedo;
    if mode < 0.5 {
        // Tapered blossom petal shape
        let petal = clamp(1.0 - (uv.x * uv.x * 1.6 + uv.y * uv.y * 0.85), 0.0, 1.0);
        alpha = smoothstep_f(0.05, 0.45, petal) * opacity;
    } else if mode > 1.5 && mode < 6.5 {
        // Glowing embers / fireflies / bubbles / soul wisps
        col = col * (1.25 + 0.5 * (1.0 - r2));
    }
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), clamp(alpha, 0.0, 1.0));
}

// Shader 15: Portal Ascending Light Pillars & Waterfall Cascades (split from Shader 9 Slash Ribbon)
fn fs_shader_15_portal_waterfall(in: VertexOut, opacity: f32) -> vec4<f32> {
    let t = cam.params.x;
    let u = in.mat_params.x; // angular/horizontal wrap 0..1
    let v = clamp(in.mat_params.y, 0.0, 1.0); // vertical height 0 (bottom) .. 1 (top)
    let kind = in.mat_params.z; // 0 = portal light beam, 1 = waterfall cascade
    var alpha = 0.0;
    var col = in.albedo;
    if kind < 0.5 {
        // Dual-frequency spiralling spirit energy ribbons rising smoothly upward
        let spiral1 = sin((u * 6.28318 * 3.0) + v * 7.5 - t * 3.2) * 0.5 + 0.5;
        let spiral2 = sin((u * 6.28318 * 5.0) - v * 5.0 - t * 2.4) * 0.5 + 0.5;
        let ribbon = pow(spiral1 * 0.62 + spiral2 * 0.38, 1.5);
        let vertical_fade = smoothstep_f(0.0, 0.14, v) * pow(1.0 - v, 1.35);
        let core_boost = (1.0 - v) * 0.45;
        alpha = (0.24 + 0.76 * ribbon) * vertical_fade * opacity;
        col = mix(in.albedo, vec3<f32>(1.0, 0.99, 0.94), ribbon * 0.45 + core_boost * 0.4);
    } else {
        // Sparkling falling waterfall cascade & mist spray
        let flow1 = fbm2(vec2<f32>(u * 6.0, v * 5.0 + t * 2.4));
        let flow2 = value_noise(vec2<f32>(u * 14.0, v * 10.0 + t * 4.2));
        let streak = smoothstep_f(0.28, 0.82, flow1 * 0.65 + flow2 * 0.35);
        let edge = smoothstep_f(0.0, 0.18, u) * smoothstep_f(0.0, 0.18, 1.0 - u);
        let splash = smoothstep_f(0.75, 1.0, 1.0 - v) * 0.45;
        alpha = clamp((0.35 + 0.65 * streak + splash) * edge * opacity, 0.0, 0.92);
        col = mix(in.albedo, vec3<f32>(0.94, 0.99, 1.0), streak * 0.6 + splash);
    }
    if alpha <= 0.01 {
        return vec4<f32>(0.0, 0.0, 0.0, -1.0);
    }
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), clamp(alpha, 0.0, 0.95));
}

fn height_blend_4(w: vec4<f32>, h: vec4<f32>, depth: f32) -> vec4<f32> {
    let wh = w + h * step(vec4<f32>(0.005), w);
    let ma = max(max(wh.x, wh.y), max(wh.z, wh.w)) - max(depth, 0.04);
    let b = max(wh - vec4<f32>(ma), vec4<f32>(0.0));
    let sum = b.x + b.y + b.z + b.w;
    return select(vec4<f32>(1.0, 0.0, 0.0, 0.0), b / sum, sum > 1e-4);
}

// Shader 10: Crystal Guofeng Bathymetric Water (Shallow Amber-Jade -> Deep Song Indigo + Reflections + Lapping Foam)
fn fs_shader_10_water(in: VertexOut, metallic: f32, opacity: f32) -> vec4<f32> {
    let flow_speed = clamp(select(1.0, in.view_tangent.w, in.view_tangent.w > 0.1), 0.4, 2.5);
    let t = cam.params.x * 1.10 * flow_speed;
    let wp = in.world_pos.xz;
    let shore = clamp(max(in.uv.x, metallic), 0.0, 1.0);
    let depth = clamp(select(1.0 - shore, in.uv.y, in.uv.x + in.uv.y > 0.01), 0.0, 1.0);
    let shore_dir = normalize(in.view_tangent.xy + vec2<f32>(1e-4, 0.0));
    let refl_warmth = clamp(in.view_tangent.z, 0.25, 1.0);

    // Dual-layer wind ripple fields & finite-difference surface normal perturbation
    let w1 = fbm2(wp * 0.88 + vec2<f32>(t * 0.26, -t * 0.18));
    let w2 = fbm2(wp * 1.95 + vec2<f32>(-t * 0.21, t * 0.30));
    let wx_d = fbm2((wp + vec2<f32>(0.12, 0.0)) * 1.65 + vec2<f32>(t * 0.22, t * 0.14)) - w2;
    let wz_d = fbm2((wp + vec2<f32>(0.0, 0.12)) * 1.65 + vec2<f32>(t * 0.22, t * 0.14)) - w2;
    let ripple_n = normalize(vec3<f32>(wx_d * 1.9, 1.0, wz_d * 1.9));
    let ripple = w1 * 0.56 + w2 * 0.44;

    // Bathymetric color ramp: translucent amber-jade shallow shelf -> cerulean mid -> Song indigo basin
    let shallow_c = mix(vec3<f32>(0.24, 0.64, 0.56), vec3<f32>(0.42, 0.76, 0.64), smoothstep_f(0.25, 0.80, w2));
    let mid_c = mix(in.albedo * 0.92, vec3<f32>(0.18, 0.62, 0.72), 0.36);
    let deep_c = mix(in.albedo * 0.46, vec3<f32>(0.07, 0.22, 0.36), 0.48);
    var col = mix(shallow_c, mid_c, smoothstep_f(0.08, 0.52, depth));
    col = mix(col, deep_c, smoothstep_f(0.45, 0.95, depth));
    col = col * (0.90 + 0.20 * ripple);

    // Dual caustic lattice strongest on crystal shallow shelves
    let caust = smoothstep_f(0.58, 0.84, abs(w1 - w2) * 1.65 + ripple * 0.48);
    let shallow_caust = (1.0 - depth * 0.55) * caust;
    col = col + vec3<f32>(0.34, 0.58, 0.56) * (shallow_caust * 0.58);

    // Approximate planar sky + distant pavilion silhouette reflection modulated by Fresnel
    let view_n = normalize(in.view_normal + vec3<f32>(ripple_n.x * 0.22, 0.0, ripple_n.z * 0.22));
    let fresnel = pow(1.0 - clamp(abs(view_n.z), 0.0, 1.0), 2.1) * 0.46 + 0.12;
    let sky_refl = mix(cam.fog_color_density.rgb * 1.25 + vec3<f32>(0.08, 0.12, 0.18), vec3<f32>(0.78, 0.88, 0.98), 0.35);
    let eave_glow = vec3<f32>(0.96, 0.74, 0.46) * (refl_warmth * smoothstep_f(0.48, 0.85, w1) * 0.34);
    col = mix(col, sky_refl + eave_glow, clamp(fresnel * (0.45 + 0.55 * depth), 0.0, 0.55));

    // Sun broken-gold specular glints (`碎金波光`)
    let glint = pow(smoothstep_f(0.70, 0.92, w2 * 0.62 + w1 * 0.38 + ripple_n.x * 0.18), 2.6);
    col = col + vec3<f32>(1.0, 0.92, 0.72) * (glint * 0.58);

    // Directional concentric shoreline foam lapping gently against curved stone embankments
    let lap_phase = dot(wp, shore_dir) * 2.4 + shore * 11.0 - t * 3.1 + w2 * 3.8;
    let foam_wave = sin(lap_phase) * 0.5 + 0.5;
    let foam_edge = smoothstep_f(0.56, 0.94, shore) * (0.42 + 0.58 * foam_wave);
    let foam_line = smoothstep_f(0.80, 0.97, shore) * 0.65;
    let foam = clamp(max(foam_edge, foam_line), 0.0, 0.88);
    col = mix(col, vec3<f32>(0.92, 0.98, 1.0), foam * 0.78);
    col = col + evaluate_point_lights(in.world_pos, view_n, in.albedo, 0.24) * 0.72;

    let out_alpha = clamp(mix(0.48, max(opacity, 0.82), smoothstep_f(0.05, 0.78, depth)) + foam * 0.16, 0.44, 0.95);
    let final_c = apply_distance_fog(col / (vec3<f32>(1.0) + col * 0.14), in.world_pos);
    return vec4<f32>(clamp(final_c, vec3<f32>(0.0), vec3<f32>(0.90)), out_alpha);
}

// Shader 8: Animated Molten Lava River
fn fs_shader_8_lava(in: VertexOut) -> vec4<f32> {
    let t = cam.params.x * 0.55;
    let wp = in.world_pos.xz;
    let n1 = fbm2(wp * 0.95 + vec2<f32>(t * 0.35, t * 0.18));
    let n2 = fbm2(wp * 2.15 + vec2<f32>(-t * 0.25, t * 0.42));
    let heat = clamp(n1 * 0.55 + n2 * 0.55, 0.0, 1.0);

    let crust = vec3<f32>(0.18, 0.07, 0.06);
    let magma = vec3<f32>(0.96, 0.30, 0.04);
    let core = vec3<f32>(1.0, 0.86, 0.34);

    var col = mix(crust, magma, smoothstep_f(0.30, 0.62, heat));
    col = mix(col, core, smoothstep_f(0.66, 0.88, heat));
    let pulse = 0.90 + 0.12 * sin(cam.params.x * 2.6 + wp.x * 0.9);
    col = col * pulse;
    let mapped = apply_distance_fog(col / (vec3<f32>(1.0) + col * 0.14), in.world_pos);
    return vec4<f32>(clamp(mapped, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}

// Shader 6: Guofeng Hand-Painted Continuous Terrain with 4-Channel Height-Blend Splatting,
// Urban District Hierarchy (Imperial Axis / Cloud Plaza / Mossy Alley / Blossom Verge) & Wet Shoreline
fn fs_shader_6_terrain(in: VertexOut, metallic: f32, roughness: f32, emissive: f32, opacity: f32) -> vec4<f32> {
    let wp = in.world_pos.xz;
    let pat = u32(round(metallic * 15.0));
    let edge_soft = clamp(roughness, 0.0, 1.0);
    let corner_ao = clamp(opacity, 0.65, 1.0);
    let shore_prox = clamp(in.uv.x, 0.0, 1.0);
    let zone_id = clamp(in.uv.y, 0.0, 1.0);

    let n_macro = fbm2(wp * 0.36);
    let n_brush = fbm2(wp * 1.75);
    let n_micro = value_noise(wp * 3.4);
    let seam_damp = 1.0 - edge_soft * 0.55;
    let brush_warp = (n_brush - 0.5) * edge_soft * 0.16;
    var alb = in.albedo * (0.89 + 0.22 * n_macro + brush_warp);

    // Compute per-channel micro height maps for organic Height-Blend Splatting:
    // Channel 0 (Stone): high on stone slabs, deep recessed mortar seams so moss creeps into cracks!
    let st_s = wp * 1.48;
    let st_row = floor(st_s.y);
    let st_fx = fract(st_s.x + fract(st_row * 0.5));
    let st_fy = fract(st_s.y);
    let st_edge = min(min(st_fx, 1.0 - st_fx), min(st_fy, 1.0 - st_fy));
    let mortar = 1.0 - smoothstep_f(0.022, 0.068, st_edge);
    let block_var = (hash21(vec2<f32>(floor(st_s.x + fract(st_row * 0.5)), st_row)) - 0.5) * 0.12;
    let h_stone = clamp(0.68 - mortar * 0.52 + (n_micro - 0.5) * 0.14, 0.05, 0.95);
    let col_stone = alb * (1.0 + block_var * seam_damp) * (1.0 - mortar * 0.24);

    // Channel 1 (Moss & Brush Grass): tall organic ink-wash tufts that naturally invade mortar seams
    let strokes = value_noise(vec2<f32>(wp.x * 5.2, wp.y * 2.2) + vec2<f32>(n_macro * 2.2));
    let h_moss = clamp(0.42 + strokes * 0.36 + (n_brush - 0.5) * 0.28, 0.10, 0.96);
    let col_moss = mix(alb, vec3<f32>(0.24, 0.44, 0.28), 0.22) * (0.88 + 0.22 * strokes);

    // Channel 2 (Imperial White-Jade / Snow): broad carved marble slabs + subtle gold-vein relief
    let jd_s = wp * 0.92;
    let jd_fx = fract(jd_s.x);
    let jd_fy = fract(jd_s.y);
    let jd_edge = min(min(jd_fx, 1.0 - jd_fx), min(jd_fy, 1.0 - jd_fy));
    let jd_seam = 1.0 - smoothstep_f(0.018, 0.050, jd_edge);
    let vein = 1.0 - smoothstep_f(0.0, 0.11, abs(fbm2(wp * 1.4) - 0.52));
    let h_jade = clamp(0.72 - jd_seam * 0.44 + vein * 0.08, 0.12, 0.96);
    let col_jade = alb * (1.0 - jd_seam * 0.18) + vec3<f32>(0.08, 0.065, 0.03) * (vein * 0.6 + (1.0 - jd_seam) * 0.22 * n_micro);

    // Channel 3 (Earth / Gravel / Timber): fine warm mineral path grain
    let gravel = value_noise(wp * 6.4);
    let h_earth = clamp(0.46 + gravel * 0.28 + (n_macro - 0.5) * 0.16, 0.08, 0.90);
    let col_earth = alb * (0.90 + 0.18 * gravel);

    // Apply true 4-channel Height-Blend Splatting when multi-channel weights are present
    let splat_raw = max(in.view_tangent, vec4<f32>(0.0));
    let splat_sum = splat_raw.x + splat_raw.y + splat_raw.z + splat_raw.w;
    if splat_sum > 0.25 && pat != 14u && pat != 15u && pat != 3u && pat != 4u && pat != 5u && pat != 12u {
        let sw = splat_raw / splat_sum;
        let hb = height_blend_4(sw, vec4<f32>(h_stone, h_moss, h_jade, h_earth), 0.24);
        alb = col_stone * hb.x + col_moss * hb.y + col_jade * hb.z + col_earth * hb.w;
        // Crevice moss creeps organically into stone joints near grass, water, or mossy alleys
        let moss_crevice = mortar * clamp(sw.y * 1.35 + shore_prox * 0.85 + select(0.0, 0.48, zone_id > 0.18 && zone_id < 0.38), 0.0, 0.92);
        alb = mix(alb, vec3<f32>(0.22, 0.42, 0.24) * (0.85 + 0.25 * n_micro), moss_crevice * 0.72);
    } else if pat == 3u {
        let t = cam.params.x;
        let caust = fbm2(wp * 1.35 + vec2<f32>(t * 0.24, -t * 0.18));
        alb = alb + vec3<f32>(0.18, 0.36, 0.44) * smoothstep_f(0.58, 0.82, caust);
    } else if pat == 4u {
        let drift = fbm2(wp * 0.9 + vec2<f32>(0.0, wp.x * 0.25));
        let sparkle = smoothstep_f(0.87, 0.96, value_noise(wp * 7.5));
        alb = alb * (0.90 + 0.16 * drift) + vec3<f32>(0.24, 0.30, 0.36) * sparkle;
    } else if pat == 5u || pat == 12u {
        let crack = abs(value_noise(wp * 2.2) - 0.5) * 2.0;
        let fissure = (1.0 - smoothstep_f(0.0, 0.08, crack)) * seam_damp;
        let vein_col = select(vec3<f32>(0.95, 0.32, 0.06), vec3<f32>(0.36, 0.92, 0.78), pat == 12u);
        alb = alb * (0.88 + 0.20 * n_micro) + vein_col * (fissure * 0.34);
    } else if pat == 14u {
        let rot = vec2<f32>(wp.x + wp.y, wp.y - wp.x) * 0.52;
        let cell = floor(rot);
        let f = fract(rot);
        let edge = min(min(f.x, 1.0 - f.x), min(f.y, 1.0 - f.y));
        let grout = (1.0 - smoothstep_f(0.018, 0.052, edge)) * seam_damp;
        let slab_hash = hash21(cell);
        let vein = (1.0 - smoothstep_f(0.0, 0.12, abs(fbm2(rot * 1.9 + vec2<f32>(slab_hash * 7.3, slab_hash * 3.1)) - 0.52))) * 0.10 * seam_damp;
        alb = alb * (1.0 + (slab_hash - 0.5) * 0.085 * seam_damp) * (1.0 - grout * 0.24) + vec3<f32>(0.07, 0.065, 0.05) * vein;
    } else if pat == 15u {
        let plank = fract(wp.x * 3.2 + wp.y * 3.2);
        let gap = (1.0 - smoothstep_f(0.04, 0.10, min(plank, 1.0 - plank))) * seam_damp;
        alb = alb * (0.94 + 0.10 * n_micro) * (1.0 - gap * 0.28);
    }

    // District visual accents: Cloud-Bronze Sanctuary Plaza / Imperial Jade Axis / Blossom Garden Verge
    if zone_id > 0.44 && zone_id < 0.64 {
        let stud_uv = fract(wp * 0.42) - vec2<f32>(0.5);
        let ring = exp(-pow((length(stud_uv) - 0.34) * 18.0, 2.0));
        alb = mix(alb, vec3<f32>(0.78, 0.64, 0.36), ring * 0.32);
    } else if zone_id > 0.68 && zone_id < 0.86 {
        let runner_inlay = 1.0 - smoothstep_f(0.03, 0.08, abs(fract(wp.x * 0.28) - 0.5));
        alb = mix(alb, vec3<f32>(0.88, 0.76, 0.46), runner_inlay * 0.22);
    } else if zone_id > 0.88 || pat == 10u {
        let speck = smoothstep_f(0.82, 0.94, value_noise(wp * 4.4));
        alb = mix(alb, vec3<f32>(0.96, 0.68, 0.80), speck * 0.58);
    }

    // Damp shoreline darkening + emerald water-moss patina within ~1.4m of curved embankments
    if shore_prox > 0.05 {
        let wet = smoothstep_f(0.15, 0.92, shore_prox);
        alb = alb * mix(1.0, 0.76, wet);
        alb = mix(alb, vec3<f32>(0.18, 0.34, 0.24), wet * 0.26 * (0.4 + 0.6 * n_brush));
    }

    let n = normalize(in.view_normal);
    let key_l = normalize(vec3<f32>(0.42, 0.78, 0.46));
    let ndotl = dot(n, key_l);
    let shade = (0.66 + 0.38 * smoothstep_f(-0.15, 0.78, ndotl)) * corner_ao;
    let sky = clamp(n.y * 0.5 + 0.5, 0.0, 1.0);
    let wet_spec = select(0.0, pow(clamp(dot(n, normalize(key_l + vec3<f32>(0.0, 0.0, 1.0))), 0.0, 1.0), 22.0) * shore_prox * 0.16, shore_prox > 0.1);
    var col = alb * shade + vec3<f32>(0.04, 0.05, 0.08) * sky * corner_ao + vec3<f32>(0.78, 0.88, 0.96) * wet_spec;
    col = apply_guofeng_shadow(col, in.world_pos);
    col = col + evaluate_point_lights(in.world_pos, n, alb, mix(0.74, 0.34, shore_prox));
    if emissive > 0.01 {
        col = col + alb * (emissive * 0.55);
    }
    let terrain_cap = select(0.90, 1.45, emissive > 0.35);
    let mapped = apply_distance_fog(col / (vec3<f32>(1.0) + col * 0.14), in.world_pos);
    return vec4<f32>(clamp(mapped, vec3<f32>(0.0), vec3<f32>(terrain_cap)), 1.0);
}

// Shader 7: 3D Stratified Cliff & Terrace Wall
fn fs_shader_7_cliff(in: VertexOut) -> vec4<f32> {
    let wp = in.world_pos;
    let strata = fbm2(vec2<f32>(wp.x * 0.9 + wp.z * 0.9, wp.y * 4.5));
    let band = sin(wp.y * 14.0 + strata * 3.0) * 0.5 + 0.5;
    let n = normalize(in.view_normal);
    let key_l = normalize(vec3<f32>(0.42, 0.78, 0.46));
    let ndotl = dot(n, key_l);
    let shade = 0.48 + 0.52 * smoothstep_f(-0.20, 0.75, ndotl);
    let alb = in.albedo * (0.80 + 0.24 * band) * (0.86 + 0.22 * strata);
    let col = apply_guofeng_shadow(alb * shade, in.world_pos)
        + evaluate_point_lights(in.world_pos, n, alb, 0.80);
    let mapped = apply_distance_fog(col / (vec3<f32>(1.0) + col * 0.14), in.world_pos);
    return vec4<f32>(clamp(mapped, vec3<f32>(0.0), vec3<f32>(0.90)), 1.0);
}
