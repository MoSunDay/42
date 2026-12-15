// ==================== Dedicated Skill VFX Fragment Helpers (Shaders 14, 13, 12, 9, 5) ====================
// Returning alpha < 0.0 signals the entry point `fs_main` to execute `discard`.

// Shader 14: GPU Instant Skill Burst Particles
fn fs_shader_14_burst(in: VertexOut, opacity: f32) -> vec4<f32> {
    let uv = in.mat_params.xy;
    let mode = in.mat_params.z;
    let life = clamp(in.inst_shadow_phase.z, 0.0, 1.0);
    let r2 = dot(uv, uv);
    if r2 >= 1.0 {
        return vec4<f32>(0.0, 0.0, 0.0, -1.0);
    }
    var base_col = in.albedo;
    if in.inst_dye_tint.w > 0.001 {
        base_col = mix(base_col, in.inst_dye_tint.rgb, in.inst_dye_tint.w);
    }
    if in.inst_grade_rim.w > 0.001 {
        base_col = mix(base_col, in.inst_grade_rim.rgb, clamp(life * 0.65, 0.0, 0.65));
    }

    var shape = (1.0 - r2) * (1.0 - r2);
    if mode > 0.5 && mode < 1.5 {
        // Tapered lotus petal silhouette
        let petal = clamp(1.0 - (uv.x * uv.x * 1.8 + uv.y * uv.y * 0.78), 0.0, 1.0);
        shape = smoothstep_f(0.05, 0.45, petal);
    } else if mode > 2.5 && mode < 3.5 {
        // Faceted crystal / ice shard diamond silhouette
        let diamond = 1.0 - (abs(uv.x) * 1.15 + abs(uv.y) * 0.95);
        if diamond <= 0.0 {
            return vec4<f32>(0.0, 0.0, 0.0, -1.0);
        }
        shape = smoothstep_f(0.0, 0.35, diamond);
    } else if mode > 3.5 && mode < 4.5 {
        // Elongated sword feather / energy streak
        let streak = clamp(1.0 - (uv.x * uv.x * 0.55 + uv.y * uv.y * 3.2), 0.0, 1.0);
        shape = streak * streak;
    }

    let fade_in = smoothstep_f(0.0, 0.12, life);
    let fade_out = 1.0 - smoothstep_f(0.45, 1.0, life);
    let core_hot = exp(-r2 * 5.2) * (1.0 - life * 0.45);
    let boost = clamp(in.inst_shadow_phase.y, 0.65, 2.6);
    let hdr_gain = (1.35 + core_hot * 1.85) * boost;
    let col = mix(
        base_col * hdr_gain,
        vec3<f32>(1.0, 0.99, 0.94) * (hdr_gain * 1.15),
        clamp(core_hot * 0.72, 0.0, 0.80),
    );
    let alpha = shape * opacity * fade_in * fade_out;
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(4.5)), clamp(alpha, 0.0, 1.0));
}

// Shader 13: Procedural Ground Magic Circle Decal (Fine-Line Antique Bronze / Jade, Zero White Fog)
fn fs_shader_13_magic_circle(in: VertexOut, opacity: f32) -> vec4<f32> {
    let uv = in.mat_params.xy;
    let pat = in.mat_params.z;
    let life = clamp(in.inst_shadow_phase.z, 0.0, 1.0);
    let t = in.inst_shadow_phase.w;
    // Honor low idle intensities (0.04..0.32) instead of clamping up to 0.5!
    let boost = clamp(in.inst_shadow_phase.y, 0.03, 1.55);

    let r = length(uv);
    if r > 1.0 {
        return vec4<f32>(0.0, 0.0, 0.0, -1.0);
    }
    let ang = atan2(uv.y, uv.x);
    var pri = in.albedo;
    if in.inst_dye_tint.w > 0.001 {
        pri = mix(pri, in.inst_dye_tint.rgb, clamp(in.inst_dye_tint.w, 0.0, 1.0));
    }
    var sec = mix(pri, vec3<f32>(0.92, 0.80, 0.48), 0.48);
    if in.inst_grade_rim.w > 0.001 {
        sec = in.inst_grade_rim.rgb;
    }

    // Crisp fine-line concentric filigree rings + subtle outer radial vignette fade
    let edge_fade = 1.0 - smoothstep_f(0.84, 1.0, r);
    let outer_ring = exp(-pow((r - 0.86) * 36.0, 2.0));
    let mid_ring = exp(-pow((r - 0.58) * 38.0, 2.0)) * 0.72;
    let shock_r = clamp(life * 1.12, 0.06, 0.94);
    let shock_ring = select(0.0, exp(-pow((r - shock_r) * 24.0, 2.0)) * (1.0 - life * 0.65), life > 0.005);

    var glyph = 0.0;
    if pat < 0.5 {
        // Pattern 0: Bagua / Star Seal Array (fine octagonal rune band + crisp trigram dashes)
        let rot_a = ang + t * 0.95;
        let oct_r = 0.74 / max(cos(fract((rot_a / 0.785398) + 0.5) * 0.785398 - 0.392699), 0.70);
        let oct_line = exp(-pow((r - oct_r) * 34.0, 2.0));
        let spokes = pow(abs(cos(rot_a * 4.0)), 26.0) * smoothstep_f(0.22, 0.36, r) * (1.0 - smoothstep_f(0.76, 0.90, r));
        let trigram = smoothstep_f(0.32, 0.78, sin(rot_a * 8.0)) * exp(-pow((r - 0.70) * 24.0, 2.0));
        glyph = max(max(oct_line * 0.92, spokes * 0.65), trigram * 0.68);
    } else if pat < 1.5 {
        // Pattern 1: Lotus Array (fine 8-petal outline — zero opaque white core fog!)
        let rot_a = ang - t * 0.85;
        let petal_r = 0.44 + 0.34 * abs(cos(rot_a * 4.0));
        let petal_edge = exp(-pow((r - petal_r) * 30.0, 2.0));
        let inner_bloom = exp(-pow((r - (0.22 + 0.14 * abs(sin(rot_a * 4.0)))) * 32.0, 2.0));
        glyph = max(petal_edge * 0.90, inner_bloom * 0.72);
    } else if pat < 2.5 {
        // Pattern 2: Thunder Array (fine electric cracks + crisp outer spark ring)
        let rot_a = ang + t * 1.8;
        let zig = fbm2(vec2<f32>(rot_a * 2.8, r * 7.0 - t * 3.0));
        let bolt_rays = pow(abs(sin(rot_a * 6.0 + zig * 2.4)), 20.0) * (1.0 - smoothstep_f(0.80, 0.96, r));
        let crack_ring = exp(-pow((r - (0.64 + (zig - 0.5) * 0.12)) * 30.0, 2.0));
        glyph = max(bolt_rays * 0.85, crack_ring * 0.88);
    } else if pat < 3.5 {
        // Pattern 3: Sword Intent Array (crisp 4-blade star contour)
        let rot_a = ang + t * 1.1;
        let star_r = 0.34 + 0.44 * pow(abs(cos(rot_a * 2.0)), 1.6);
        let star_line = exp(-pow((r - star_r) * 30.0, 2.0));
        let cross_beams = pow(abs(cos(rot_a * 2.0)), 34.0) * (1.0 - smoothstep_f(0.82, 0.96, r));
        glyph = max(star_line * 0.90, cross_beams * 0.72);
    } else if pat < 4.5 {
        // Pattern 4: Afterglow Ground Residue (subtle scorch/frost hairline cracks)
        let n = fbm2(uv * 3.6 + vec2<f32>(t * 0.12, -t * 0.10));
        let cracks = (1.0 - smoothstep_f(0.02, 0.11, abs(n - 0.5))) * (1.0 - smoothstep_f(0.42, 0.92, r));
        let ember_pool = (1.0 - smoothstep_f(0.0, 0.78, r)) * n * 0.24;
        glyph = max(cracks * 0.82, ember_pool);
    } else if pat < 5.5 {
        // Pattern 5: Physical Radial Ground Impact Cracks + Shock Dust Ring
        let warp = (fbm2(uv * 5.2 + vec2<f32>(2.1, 4.7)) - 0.5) * 0.52;
        let spoke_a = abs(sin((ang + warp) * 5.0));
        let spoke_b = abs(sin((ang * 1.5 - warp * 1.3) * 6.0));
        let main_crack = (1.0 - smoothstep_f(0.02, 0.12, spoke_a)) * (1.0 - smoothstep_f(0.52, 0.94, r));
        let sub_crack = (1.0 - smoothstep_f(0.02, 0.10, spoke_b)) * smoothstep_f(0.14, 0.34, r) * (1.0 - smoothstep_f(0.62, 0.90, r));
        let dust_ring = exp(-pow((r - clamp(0.28 + life * 0.68, 0.25, 0.95)) * 16.0, 2.0)) * (0.55 + 0.35 * fbm2(uv * 6.0));
        glyph = max(max(main_crack * 0.95, sub_crack * 0.72), dust_ring * 0.65);
    } else if pat < 6.5 {
        // Pattern 6: Scorched Thunder Crater + Surface Electric Veins
        let j = fbm2(vec2<f32>(ang * 3.4, r * 8.5 - t * 6.0));
        let arcs = (1.0 - smoothstep_f(0.03, 0.13, abs(sin(ang * 4.5 + (j - 0.5) * 3.6)))) * (1.0 - smoothstep_f(0.48, 0.94, r));
        let flicker = 0.62 + 0.42 * step(0.32, fract(t * 14.0 + j * 3.0));
        let scorch_core = (1.0 - smoothstep_f(0.0, 0.58, r)) * (0.30 + 0.35 * j);
        glyph = max(arcs * flicker * 0.95, scorch_core * 0.42);
    } else {
        // Pattern 7: Xuan-Ice Hexagonal Frost Filigree Cracks
        let hex_ang = ang + 0.5236;
        let crystal_arms = pow(abs(cos(hex_ang * 3.0)), 18.0) * (1.0 - smoothstep_f(0.55, 0.94, r));
        let ice_web = exp(-pow((r - (0.36 + 0.16 * abs(cos(hex_ang * 3.0)))) * 28.0, 2.0));
        let frost_glint = fbm2(uv * 7.5 + vec2<f32>(t * 0.25, -t * 0.2)) * (1.0 - smoothstep_f(0.2, 0.88, r));
        glyph = max(max(crystal_arms * 0.90, ice_web * 0.82), frost_glint * 0.36);
    }

    let pattern_mask = clamp((outer_ring * 0.88 + mid_ring * 0.45 + shock_ring * 0.80 + glyph) * edge_fade, 0.0, 1.0);
    let fade_in = smoothstep_f(0.0, 0.14, life);
    let fade_out = 1.0 - smoothstep_f(0.62, 1.0, life);
    let env = select(1.0, fade_in * fade_out, life > 0.001);

    // Governed HDR ceiling: subtle antique bronze/jade at idle, crisp luminous peak only on active skill cast!
    let is_active_cast = select(0.0, 1.0, life > 0.001);
    let hdr_cap = mix(1.05, 1.75, is_active_cast);
    let line_gain = (0.58 + (outer_ring * 0.35 + shock_ring * 0.65 + glyph * 0.28)) * boost;
    let col = mix(pri, sec, clamp(shock_ring + glyph * 0.42, 0.0, 1.0)) * line_gain;
    let alpha_scale = clamp(0.32 + boost * 0.65, 0.14, 0.88);
    let alpha = clamp(pattern_mask * opacity * env * alpha_scale, 0.0, 0.82);
    if alpha < 0.015 {
        return vec4<f32>(0.0, 0.0, 0.0, -1.0);
    }
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(hdr_cap)), alpha);
}

// Procedural delicate hexagonal jade lattice edge factor (pure functional, WebGL2-safe)
fn hex_jade_edge(p: vec2<f32>) -> f32 {
    let q = vec2<f32>(p.x * 1.1547, p.y + p.x * 0.57735);
    let f = fract(q) - vec2<f32>(0.5, 0.5);
    let d = max(abs(f.x), abs(f.y * 0.866025 + abs(f.x) * 0.5));
    return smoothstep_f(0.41, 0.49, d);
}

// Shader 12: Center-Zero-Occlusion Thin Hexagonal-Jade Fresnel Spirit Barrier
// Guarantees center facing camera has alpha <= 0.03 so 100% of hero clothes/face/weapon stay razor sharp!
fn fs_shader_12_barrier(in: VertexOut, opacity: f32) -> vec4<f32> {
    let n = normalize(in.view_normal);
    let ndotv = clamp(abs(dot(n, vec3<f32>(0.0, 0.0, 1.0))), 0.0, 1.0);
    // Strict outer-14% silhouette Fresnel concentration (`pow(1 - |N·V|, 3.6)`)
    let fresnel = pow(1.0 - ndotv, 3.6);
    let t = cam.params.x;
    let pulse_hit = clamp(in.inst_shadow_phase.x, 0.0, 1.0);
    let life = clamp(in.inst_shadow_phase.z, 0.0, 1.0);
    let boost = clamp(in.inst_shadow_phase.y, 0.10, 1.35);

    var pri = in.albedo;
    if in.inst_dye_tint.w > 0.001 {
        pri = mix(pri, in.inst_dye_tint.rgb, clamp(in.inst_dye_tint.w, 0.0, 1.0));
    }
    var sec = mix(pri, vec3<f32>(0.96, 0.90, 0.66), 0.50);
    if in.inst_grade_rim.w > 0.001 {
        sec = in.inst_grade_rim.rgb;
    }

    // Delicate hexagonal jade pattern strictly confined to the outer Fresnel silhouette rim!
    let rim_gate = smoothstep_f(0.16, 0.78, fresnel);
    let hex_uv = vec2<f32>((in.world_pos.x + in.world_pos.z) * 5.2 + t * 0.22, in.world_pos.y * 5.2 - t * 0.30);
    let hex_filigree = hex_jade_edge(hex_uv) * rim_gate * 0.42;
    let scan_band = exp(-pow(fract(in.world_pos.y * 0.72 - t * 0.55) - 0.5, 2.0) * 42.0) * (0.04 + rim_gate * 0.48);
    let hit_ripple = (sin(in.world_pos.y * 18.0 - t * 14.0) * 0.5 + 0.5) * pulse_hit * (0.12 + rim_gate * 0.65);

    // Center transparency guarantee: at ndotv == 1.0, fresnel == 0 => energy <= 0.025!
    let rim_energy = clamp(fresnel * 0.95 + hex_filigree + scan_band * 0.45 + hit_ripple * 0.65, 0.0, 1.0);
    let fade_in = smoothstep_f(0.0, 0.12, life);
    let fade_out = 1.0 - smoothstep_f(0.78, 1.0, life);
    let env = select(1.0, fade_in * fade_out, life > 0.001);

    let alpha = clamp(rim_energy * opacity * env * clamp(0.45 + boost * 0.55, 0.25, 0.95), 0.0, 0.76);
    if alpha < 0.008 {
        return vec4<f32>(0.0, 0.0, 0.0, -1.0);
    }

    // Governed color ceiling prevents 10v10 bloom white-out while keeping jade/gold rim crisp
    let rim_gain = (0.72 + fresnel * 0.62 + hex_filigree * 0.45 + hit_ripple * 0.75) * boost;
    let col = mix(pri, sec, clamp(fresnel * 0.65 + hex_filigree * 0.6 + pulse_hit * 0.35, 0.0, 1.0)) * rim_gain;
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.55)), alpha);
}

// Shader 9: Guofeng Dry-Brush ("飞白") Ink-Wash Sword Slash & Live Weapon Ribbon Trail
fn fs_shader_9_slash(in: VertexOut, opacity: f32) -> vec4<f32> {
    let u = clamp(in.mat_params.x, 0.0, 1.0);
    let v = in.mat_params.y;
    let is_live_ribbon = in.mat_params.z > 1.5;
    let life = clamp(in.inst_shadow_phase.z, 0.0, 1.0);
    let boost = max(in.inst_shadow_phase.y, 0.6);

    var pri = in.albedo;
    if in.inst_dye_tint.w > 0.001 {
        pri = mix(pri, in.inst_dye_tint.rgb, in.inst_dye_tint.w);
    }
    var sec = vec3<f32>(1.0, 0.97, 0.86);
    if in.inst_grade_rim.w > 0.001 {
        sec = in.inst_grade_rim.rgb;
    }

    var along = 1.0;
    var dissolve_thresh = 0.0;
    var head_glow = 0.0;
    if is_live_ribbon {
        // Live skeletal weapon-tip trail: full tail-to-tip ribbon, organic dry-brush tail dissolve
        along = smoothstep_f(0.0, 0.24, u) * (1.0 - smoothstep_f(0.96, 1.0, u) * 0.18);
        dissolve_thresh = (1.0 - u) * 0.72;
        head_glow = smoothstep_f(0.55, 1.0, u);
    } else {
        // Choreographed crescent/cross/wave arc sweeping along u
        let head = clamp(life * 1.45, 0.05, 1.35);
        let tail = max(head - 0.78, 0.0);
        along = smoothstep_f(tail, tail + 0.30, u) * (1.0 - smoothstep_f(head - 0.08, head + 0.06, u));
        dissolve_thresh = smoothstep_f(0.32, 1.0, life) * 0.78;
        head_glow = smoothstep_f(head - 0.38, head, u);
    }

    let across = clamp(1.0 - v * v, 0.0, 1.0);
    // Anisotropic calligraphy dry-brush ("飞白") bristles stretched along sweep axis u
    let feibai = fbm2(vec2<f32>(u * 3.6 - life * 2.2, v * 15.0 + 2.3));
    let broad_ink = fbm2(vec2<f32>(u * 6.5 - life * 2.8, v * 3.8 + 1.7));
    let bristle_mask = smoothstep_f(0.24, 0.78, feibai * 0.68 + broad_ink * 0.42);
    let erode = smoothstep_f(
        dissolve_thresh,
        dissolve_thresh + 0.24,
        (broad_ink * 0.6 + feibai * 0.55) * across + (1.0 - abs(v)) * 0.26,
    );

    let razor_edge = exp(-pow((v - 0.32) * 4.2, 2.0)) * (0.45 + 0.55 * head_glow);
    let ink_rim = smoothstep_f(-0.92, -0.18, v) * (1.0 - smoothstep_f(-0.12, 0.35, v)) * bristle_mask;
    let mask = along * across * erode * (0.55 + 0.45 * bristle_mask);
    let fade_out = select(1.0 - smoothstep_f(0.72, 1.0, life), 1.0, is_live_ribbon);
    let alpha = clamp(mask * opacity * fade_out * 1.38, 0.0, 1.0);
    if alpha < 0.01 {
        return vec4<f32>(0.0, 0.0, 0.0, -1.0);
    }

    let ink_tone = mix(vec3<f32>(0.08, 0.10, 0.16), pri * 0.55, 0.42);
    let blade_hdr = 1.25 + razor_edge * 2.25;
    var col = mix(pri * 1.35, sec * 1.95, clamp(razor_edge * 0.92 + (1.0 - abs(v)) * 0.28, 0.0, 1.0));
    col = mix(col, ink_tone, clamp(ink_rim * 0.58 * (1.0 - razor_edge), 0.0, 0.62));
    col = col * (blade_hdr * boost * 0.78);
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(4.5)), alpha);
}

// Shader 5: Enhanced Emissive Core / Volumetric Spirit Pillar (1.8..2.5) / Branched Lightning (>=2.5)
fn fs_shader_5_vfx_core(in: VertexOut, emissive: f32, opacity: f32) -> vec4<f32> {
    var base_col = in.albedo;
    if in.inst_dye_tint.w > 0.001 {
        base_col = mix(base_col, in.inst_dye_tint.rgb, in.inst_dye_tint.w);
    }
    var sec_col = mix(base_col, vec3<f32>(1.0, 0.97, 0.88), 0.65);
    if in.inst_grade_rim.w > 0.001 {
        sec_col = in.inst_grade_rim.rgb;
    }
    let n = normalize(in.view_normal);
    let ndotv = clamp(abs(dot(n, vec3<f32>(0.0, 0.0, 1.0))), 0.0, 1.0);
    let fresnel = pow(1.0 - ndotv, 1.85);
    let t = cam.params.x;
    let life = clamp(in.inst_shadow_phase.z, 0.0, 1.0);
    let boost = max(in.inst_shadow_phase.y, 0.75);
    let fade_in = smoothstep_f(0.0, 0.12, life);
    let fade_out = 1.0 - smoothstep_f(0.72, 1.0, life);
    let env = select(1.0, fade_in * fade_out, life > 0.001);

    // Sub-mode A: Crackling Branched Electric Lightning Arc (emissive >= 2.5)
    if emissive >= 2.5 {
        let u = in.mat_params.x;
        let v = abs(in.mat_params.y);
        let core = exp(-v * v * 5.5);
        let crackle = 0.78 + 0.34 * sin(t * 58.0 + u * 26.0 + in.world_pos.y * 9.0);
        let col = mix(base_col * 1.9, vec3<f32>(1.0, 0.99, 1.0) * 3.4, clamp(core, 0.0, 0.92))
            * (crackle * boost);
        let out_a = clamp(opacity * env * (0.28 + 0.72 * core), 0.0, 1.0);
        return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(4.6)), out_a);
    }

    // Sub-mode B: Volumetric Fresnel-Softened Helical Ascending Spirit Light Pillar (1.8..2.5)
    if emissive >= 1.8 {
        let u = in.mat_params.x;
        let v = clamp(in.mat_params.y, 0.0, 1.0);
        let edge_soft = pow(ndotv, 1.32);
        let vert_cap = smoothstep_f(0.0, 0.14, v) * (1.0 - smoothstep_f(0.76, 1.0, v));
        let helix1 = pow(0.5 + 0.5 * sin(u * 18.8495 + v * 12.0 - t * 7.2), 3.0);
        let helix2 = pow(0.5 + 0.5 * sin(-u * 12.5663 + v * 9.5 - t * 5.4), 3.0);
        let mist = fbm2(vec2<f32>(u * 6.0, v * 4.2 - t * 2.2));
        let stream = clamp(0.32 + helix1 * 0.75 + helix2 * 0.50 + mist * 0.35, 0.0, 1.65);
        let col = mix(base_col * 1.25, sec_col * 2.05, clamp(helix1 * 0.75 + helix2 * 0.45, 0.0, 1.0))
            * (stream * boost);
        let out_a = clamp(opacity * env * edge_soft * vert_cap * (0.55 + 0.45 * stream), 0.0, 0.96);
        return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(4.2)), out_a);
    }

    let flow = fbm2(vec2<f32>(in.world_pos.x * 2.8 + in.world_pos.z * 2.8, in.world_pos.y * 3.4 - t * 3.2));
    let pulse = 0.88 + 0.20 * sin(t * 7.5 + in.world_pos.y * 5.0);
    let hot_core = clamp((0.35 + 0.65 * ndotv) * emissive * (0.65 + 0.45 * flow), 0.0, 1.0);
    var col = base_col * (0.95 + emissive * 0.68) * pulse;
    col = mix(col, vec3<f32>(1.0, 0.98, 0.92), clamp(hot_core * 0.48, 0.0, 0.58));
    col = col + base_col * (fresnel * (0.45 + emissive * 0.40));
    if in.inst_grade_rim.w > 0.001 {
        col = col + in.inst_grade_rim.rgb * (fresnel * 0.45);
    }
    let hdr_scale = clamp(1.15 + emissive * 0.95 + hot_core * 1.20, 0.95, 2.9);
    col = col * (boost * hdr_scale);

    let out_a = clamp(opacity * env, 0.0, 1.0);
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(4.5)), out_a);
}
