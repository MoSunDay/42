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

// Shader 10: Animated Spirit Water Surface
fn fs_shader_10_water(in: VertexOut, metallic: f32, opacity: f32) -> vec4<f32> {
    let t = cam.params.x * 1.15;
    let wp = in.world_pos.xz;
    let shore = clamp(metallic, 0.0, 1.0);

    let w1 = fbm2(wp * 0.85 + vec2<f32>(t * 0.28, -t * 0.19));
    let w2 = fbm2(wp * 1.75 + vec2<f32>(-t * 0.22, t * 0.31));
    let ripple = w1 * 0.58 + w2 * 0.42;

    let deep_c = in.albedo * mix(0.62, 0.84, shore);
    let bright_c = mix(in.albedo, vec3<f32>(0.55, 0.95, 1.0), 0.42);
    var col = mix(deep_c, bright_c, smoothstep_f(0.30, 0.74, ripple));

    // Dual caustic lattice + crisp directional sun specular glints on wave crests
    let crest = smoothstep_f(0.64, 0.84, w1 * 0.5 + w2 * 0.5);
    let glint = pow(smoothstep_f(0.72, 0.92, w2 * 0.65 + w1 * 0.35), 2.5);
    col = col + vec3<f32>(0.36, 0.54, 0.62) * crest + vec3<f32>(0.78, 0.92, 0.98) * (glint * 0.55);

    // Animated shoreline foam hugging islands, riverbanks & bridge piers
    let foam_wave = sin(shore * 14.0 - t * 3.4 + w2 * 5.0) * 0.5 + 0.5;
    let foam = smoothstep_f(0.40, 0.92, shore) * (0.48 + 0.52 * foam_wave);
    col = mix(col, vec3<f32>(0.90, 0.98, 1.0), clamp(foam * 0.80, 0.0, 0.85));

    let final_c = apply_distance_fog(col / (vec3<f32>(1.0) + col * 0.12), in.world_pos);
    return vec4<f32>(clamp(final_c, vec3<f32>(0.0), vec3<f32>(1.0)), clamp(opacity + foam * 0.14, 0.0, 0.96));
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

// Shader 6: Guofeng Hand-Painted Continuous Terrain
fn fs_shader_6_terrain(in: VertexOut, metallic: f32, roughness: f32, emissive: f32, opacity: f32) -> vec4<f32> {
    let wp = in.world_pos.xz;
    let pat = u32(round(metallic * 15.0));
    // roughness carries biome edge feathering [0 = interior, 1 = transition border]
    let edge_soft = clamp(roughness, 0.0, 1.0);
    // opacity carries pre-baked cliff/terrace-base ambient occlusion [0.72..1.0]
    let corner_ao = clamp(opacity, 0.65, 1.0);
    let n_macro = fbm2(wp * 0.36);
    let n_micro = value_noise(wp * 2.8);
    let seam_damp = 1.0 - edge_soft * 0.76;
    // Organic brushwork warp near biome boundaries eliminates hard grid squares
    let brush_warp = (fbm2(wp * 1.85) - 0.5) * edge_soft * 0.18;
    var alb = in.albedo * (0.88 + 0.24 * n_macro + brush_warp);

    if pat == 1u || pat == 8u {
        // Carved stone flagstone / imperial white-jade marble coursing
        let cell_scale = select(1.6, 1.15, pat == 8u);
        let st = wp * cell_scale;
        let row = floor(st.y);
        let fx = fract(st.x + fract(row * 0.5));
        let fy = fract(st.y);
        let seam_x = min(fx, 1.0 - fx);
        let seam_y = min(fy, 1.0 - fy);
        let mortar = (1.0 - smoothstep_f(0.025, 0.065, min(seam_x, seam_y))) * seam_damp;
        let block_var = (hash21(vec2<f32>(floor(st.x + fract(row * 0.5)), row)) - 0.5) * 0.10 * seam_damp;
        alb = alb * (1.0 + block_var) * (1.0 - mortar * 0.22);
        if pat == 8u {
            alb = alb + vec3<f32>(0.06, 0.05, 0.02) * (1.0 - mortar) * n_micro * seam_damp;
        }
    } else if pat == 2u || pat == 10u || pat == 11u {
        // Mineral-green Guofeng meadow / peach-blossom grass / bamboo moss brushwork
        let strokes = value_noise(vec2<f32>(wp.x * 5.2, wp.y * 2.1) + vec2<f32>(n_macro * 2.0));
        alb = alb * (0.90 + 0.18 * strokes);
        if pat == 10u {
            let speck = smoothstep_f(0.83, 0.94, value_noise(wp * 4.4)) * seam_damp;
            alb = mix(alb, vec3<f32>(0.97, 0.68, 0.80), speck * 0.65);
        } else if pat == 11u {
            let dapple = smoothstep_f(0.35, 0.72, value_noise(wp * 1.1));
            alb = alb * (0.82 + 0.24 * dapple);
        }
    } else if pat == 3u {
        // Underwater crystal palace tiles + drifting aqua caustics
        let t = cam.params.x;
        let caust = fbm2(wp * 1.35 + vec2<f32>(t * 0.24, -t * 0.18));
        let ribbon = smoothstep_f(0.58, 0.82, caust);
        alb = alb + vec3<f32>(0.18, 0.36, 0.44) * ribbon;
    } else if pat == 4u {
        // Kunlun snowdrifts + ice glint sparkles
        let drift = fbm2(wp * 0.9 + vec2<f32>(0.0, wp.x * 0.25));
        let sparkle = smoothstep_f(0.87, 0.96, value_noise(wp * 7.5));
        alb = alb * (0.90 + 0.16 * drift) + vec3<f32>(0.24, 0.30, 0.36) * sparkle;
    } else if pat == 5u || pat == 12u {
        // Volcanic basalt / underworld obsidian fractured stone with glowing micro-fissures
        let crack = abs(value_noise(wp * 2.2) - 0.5) * 2.0;
        let fissure = (1.0 - smoothstep_f(0.0, 0.08, crack)) * seam_damp;
        let vein_col = select(vec3<f32>(0.95, 0.32, 0.06), vec3<f32>(0.36, 0.92, 0.78), pat == 12u);
        alb = alb * (0.88 + 0.20 * n_micro) + vein_col * (fissure * 0.34);
    } else if pat == 9u {
        let gravel = value_noise(wp * 6.5);
        alb = alb * (0.90 + 0.18 * gravel);
    } else if pat == 15u {
        let plank = fract(wp.x * 3.2 + wp.y * 3.2);
        let gap = (1.0 - smoothstep_f(0.04, 0.10, min(plank, 1.0 - plank))) * seam_damp;
        alb = alb * (0.94 + 0.10 * n_micro) * (1.0 - gap * 0.28);
    }

    let n = normalize(in.view_normal);
    let key_l = normalize(vec3<f32>(0.42, 0.78, 0.46));
    let ndotl = dot(n, key_l);
    let shade = (0.66 + 0.38 * smoothstep_f(-0.15, 0.78, ndotl)) * corner_ao;
    let sky = clamp(n.y * 0.5 + 0.5, 0.0, 1.0);
    var col = alb * shade + vec3<f32>(0.04, 0.05, 0.08) * sky * corner_ao;
    if emissive > 0.01 {
        col = col + alb * (emissive * 0.45);
    }
    let mapped = apply_distance_fog(col / (vec3<f32>(1.0) + col * 0.14), in.world_pos);
    return vec4<f32>(clamp(mapped, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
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
    let col = alb * shade;
    let mapped = apply_distance_fog(col / (vec3<f32>(1.0) + col * 0.14), in.world_pos);
    return vec4<f32>(clamp(mapped, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
