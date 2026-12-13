// ==================== Main Fragment Entry, Character Shaders (0..4), Ink Outline & Contact Shadow ====================

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let shader_id = in.flags & 0x0Fu;
    let unlit = ((in.flags >> 4u) & 1u) != 0u;

    let metallic = in.mat_params.x;
    let roughness = in.mat_params.y;
    let emissive = in.mat_params.z;
    let opacity = in.mat_params.w;

    if shader_id == 14u {
        let out = fs_shader_14_burst(in, opacity);
        if out.a < 0.0 { discard; }
        return out;
    }
    if shader_id == 13u {
        let out = fs_shader_13_magic_circle(in, opacity);
        if out.a < 0.0 { discard; }
        return out;
    }
    if shader_id == 12u {
        return fs_shader_12_barrier(in, opacity);
    }
    if shader_id == 9u {
        let out = fs_shader_9_slash(in, opacity);
        if out.a < 0.0 { discard; }
        return out;
    }
    if shader_id == 5u {
        return fs_shader_5_vfx_core(in, emissive, opacity);
    }
    if shader_id == 11u {
        let out = fs_shader_11_weather(in, opacity);
        if out.a < 0.0 { discard; }
        return out;
    }
    if shader_id == 15u {
        let out = fs_shader_15_portal_waterfall(in, opacity);
        if out.a < 0.0 { discard; }
        return out;
    }
    if shader_id == 10u {
        return fs_shader_10_water(in, metallic, opacity);
    }
    if shader_id == 8u {
        return fs_shader_8_lava(in);
    }
    if shader_id == 6u {
        return fs_shader_6_terrain(in, metallic, roughness, emissive, opacity);
    }
    if shader_id == 7u {
        return fs_shader_7_cliff(in);
    }

    // ==================== Standard Character / Architecture / Prop Shaders (0..4) ====================
    // 4x4 Bayer ordered dither transparency when a tall scene prop stands directly between camera & hero
    if ((in.flags >> 6u) & 1u) != 0u && should_dither_occluder(in.world_pos, in.clip_pos.xy) {
        discard;
    }

    var alb = in.albedo;
    if shader_id == 0u && entity.dye_tint.w > 0.001 && entity.dye_tint.w <= 1.001 {
        let tinted = clamp(alb * entity.dye_tint.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
        alb = mix(alb, tinted, entity.dye_tint.w);
    }

    let n = normalize(in.view_normal);
    let key_l = normalize(vec3<f32>(0.42, 0.72, 0.56));
    let rim_l = normalize(vec3<f32>(-0.55, 0.34, -0.76));
    let view_v = vec3<f32>(0.0, 0.0, 1.0);
    let half_key = normalize(key_l + view_v);

    var col: vec3<f32>;
    if unlit {
        col = alb * (1.0 + emissive * 0.42);
    } else {
        let ndotl = dot(n, key_l);
        let ndotv = clamp(dot(n, view_v), 0.0, 1.0);
        let ndoth = clamp(dot(n, half_key), 0.0, 1.0);
        let rim = pow(1.0 - ndotv, 2.6) * (0.45 + 0.55 * max(dot(n, rim_l), 0.0));
        let sky_bounce = clamp(n.y * 0.5 + 0.5, 0.0, 1.0);

        if shader_id == 1u {
            let wrap = clamp((ndotl + 0.46) / 1.46, 0.0, 1.0);
            let lit = 0.64 + 0.38 * smoothstep_f(0.12, 0.88, wrap);
            let sss_d = (ndotl - 0.06) / 0.34;
            let sss_band = exp(-(sss_d * sss_d));
            let peach_sss = vec3<f32>(0.98, 0.60, 0.55) * (sss_band * 0.13);
            let spec = pow(ndoth, 26.0) * 0.09;
            let rim_c = vec3<f32>(1.0, 0.94, 0.86) * (rim * 0.14);
            col = alb * lit + peach_sss + vec3<f32>(spec) + rim_c;
        } else if shader_id == 2u {
            let band = 0.44 + 0.56 * smoothstep_f(-0.18, 0.62, ndotl);
            let shadow_tint = mix(vec3<f32>(0.76, 0.78, 0.92), vec3<f32>(1.04, 1.01, 0.97), band);
            let ny_shift = abs(n.y - 0.34) / 0.17;
            let angel_ring = exp(-(ny_shift * ny_shift)) * (0.38 + 0.62 * max(ndotl, 0.0)) * pow(ndotv, 0.4);
            let ring_col = mix(alb, vec3<f32>(0.92, 0.95, 1.0), 0.65) * (angel_ring * 0.38);
            let rim_c = vec3<f32>(0.76, 0.88, 1.0) * (rim * 0.24);
            col = alb * shadow_tint + ring_col + rim_c;
        } else if shader_id == 3u {
            let refl_y = clamp(2.0 * ndotv * n.y, -1.0, 1.0);
            var env: vec3<f32>;
            if refl_y > 0.15 {
                env = mix(vec3<f32>(0.96, 0.94, 0.86), vec3<f32>(0.66, 0.84, 1.0), clamp((refl_y - 0.15) / 0.85, 0.0, 1.0));
            } else if refl_y > -0.15 {
                env = vec3<f32>(1.0, 0.90, 0.68);
            } else {
                env = vec3<f32>(0.24, 0.22, 0.34);
            }
            let shininess = max(96.0 * clamp(1.15 - roughness, 0.2, 1.0), 12.0);
            let spec = pow(ndoth, shininess) * (0.48 + 0.52 * metallic);
            let diff = 0.36 + 0.64 * max(ndotl, 0.0);
            let base_m = alb * diff * (1.0 - 0.36 * metallic) + (alb * env) * (0.58 * metallic);
            let spec_c = mix(alb, vec3<f32>(1.0), 0.55) * spec;
            let rim_c = vec3<f32>(1.0, 0.94, 0.78) * (rim * 0.28);
            col = base_m + spec_c + rim_c;
        } else if shader_id == 4u {
            let wrap = clamp((ndotl + 0.35) / 1.35, 0.0, 1.0);
            let diff = 0.52 + 0.52 * smoothstep_f(0.10, 0.85, wrap);
            let fresnel = pow(1.0 - ndotv, 2.2);
            let spec = pow(ndoth, 48.0) * 0.38;
            col = alb * diff + mix(alb, vec3<f32>(0.75, 1.0, 0.96), 0.5) * (fresnel * 0.30) + vec3<f32>(spec);
        } else {
            let band1 = smoothstep_f(-0.14, 0.08, ndotl);
            let band2 = smoothstep_f(0.36, 0.58, ndotl);
            let cool_shadow = vec3<f32>(0.62, 0.64, 0.78);
            let mid_tone = vec3<f32>(0.92, 0.91, 0.93);
            let sun_lit = vec3<f32>(1.07, 1.04, 0.98);
            let shade = mix(mix(cool_shadow, mid_tone, band1), sun_lit, band2 * 0.78);
            let bounce = vec3<f32>(0.05, 0.06, 0.09) * sky_bounce;
            let silk_sheen = pow(ndoth, 18.0) * max(1.0 - roughness, 0.0) * 0.24;
            let rim_c = vec3<f32>(0.84, 0.93, 1.0) * (rim * 0.20);
            col = alb * shade + bounce + mix(alb, vec3<f32>(1.0), 0.5) * silk_sheen + rim_c;
        }

        if emissive > 0.0 {
            col = col + alb * (emissive * 0.65);
        }
    }

    let ndotv_all = clamp(dot(n, view_v), 0.0, 1.0);
    let edge_fresnel = pow(1.0 - ndotv_all, 2.0);
    if entity.potential_glow.w > 0.001 {
        let wave = 0.72 + 0.28 * sin(cam.params.x * 5.2 + in.world_pos.y * 6.5);
        col = col + entity.potential_glow.rgb * (edge_fresnel * entity.potential_glow.w * wave * 0.95);
    }
    if entity.grade_rim.w > 0.001 {
        col = col + entity.grade_rim.rgb * (edge_fresnel * entity.grade_rim.w * 0.45);
    }
    // Two-stage Hit-Flash encoded in `dye_tint.w`:
    // - (2.0, 3.0]: Stage 1 (1-2 frame high-contrast pure-white / molten-gold full silhouette flash!)
    // - (1.0, 2.0]: Stage 2 (elemental Fresnel rim afterglow decay)
    if entity.dye_tint.w > 2.001 {
        let sil = clamp(entity.dye_tint.w - 2.0, 0.0, 1.0);
        let hot_sil = entity.dye_tint.rgb * (1.85 + 0.45 * edge_fresnel);
        col = mix(col, hot_sil, clamp(0.88 * sil + 0.08, 0.0, 0.96));
    } else if entity.dye_tint.w > 1.001 {
        let flash = clamp(entity.dye_tint.w - 1.0, 0.0, 1.0);
        col = mix(col, entity.dye_tint.rgb * 1.28, flash * 0.42)
            + entity.dye_tint.rgb * (edge_fresnel * flash * 0.95);
    }

    var out_alpha = clamp(opacity, 0.0, 1.0);
    var is_phantom = false;
    if entity.dye_tint.w < -0.01 {
        // Stealth translucent phantom mode (`dye_tint.w = -0.38` => 38% body alpha + eerie cyan-blue Fresnel rim)
        is_phantom = true;
        let phantom_alpha = clamp(-entity.dye_tint.w, 0.18, 0.82);
        let ghost_rim = pow(1.0 - ndotv_all, 1.85);
        col = mix(col * 0.58, entity.dye_tint.rgb * 1.18, 0.34 + 0.46 * ghost_rim)
            + entity.dye_tint.rgb * (ghost_rim * 0.92);
        out_alpha = clamp(phantom_alpha + ghost_rim * 0.34, 0.26, 0.84);
    }

    let has_hdr_overdrive = emissive > 0.35 || entity.potential_glow.w > 0.001 || entity.dye_tint.w > 1.001 || is_phantom;
    let base_tone = select(col / (vec3<f32>(1.0) + col * 0.16), col, has_hdr_overdrive);
    let mapped = apply_distance_fog(base_tone, in.world_pos);
    let max_rad = select(1.0, 2.8, has_hdr_overdrive);
    return vec4<f32>(clamp(mapped, vec3<f32>(0.0), vec3<f32>(max_rad)), out_alpha);
}

// ==================== Hue-Tinted Guofeng Ink Outline Pass ====================

struct OutlineOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) ink_color: vec3<f32>,
    @location(1) world_pos: vec3<f32>,
    @location(2) @interpolate(flat) is_occluder: u32,
};

@vertex
fn vs_outline(in: VertexIn) -> OutlineOut {
    let has_outline = ((in.flags_and_bone >> 5u) & 1u) != 0u;
    var out: OutlineOut;
    if !has_outline || cam.params.w <= 0.01 {
        out.clip_pos = vec4<f32>(0.0, 0.0, 2.0, 1.0);
        out.ink_color = vec3<f32>(0.0);
        out.world_pos = vec3<f32>(0.0);
        out.is_occluder = 0u;
        return out;
    }

    let bone_idx = min((in.flags_and_bone >> 8u) & 0xFFu, 31u);
    let bone_mat = palette.bones[bone_idx];
    let world_pos4 = entity.model * (bone_mat * vec4<f32>(in.pos, 1.0));
    let world_nrm = normalize((entity.model * (bone_mat * vec4<f32>(in.normal, 0.0))).xyz + vec3<f32>(0.0, 0.0, 1e-6));
    let view_nrm = normalize((cam.view_rot * vec4<f32>(world_nrm, 0.0)).xyz + vec3<f32>(0.0, 0.0, 1e-6));

    var clip = cam.view_proj * world_pos4;
    let px_x = (cam.params.w * 2.0) / max(cam.params.y, 1.0);
    let px_y = (cam.params.w * 2.0) / max(cam.params.z, 1.0);
    clip.x = clip.x + view_nrm.x * px_x * clip.w;
    clip.y = clip.y + view_nrm.y * px_y * clip.w;
    clip.z = min(clip.z + 0.0015, 0.9999);

    let tinted_ink = clamp(in.color * 0.24 + vec3<f32>(0.06, 0.05, 0.11), vec3<f32>(0.04), vec3<f32>(0.32));
    var final_ink = tinted_ink;
    if entity.dye_tint.w > 2.001 {
        // Stage 1 hit flash: outline flashes blazing pure white / molten gold alongside silhouette!
        let sil = clamp(entity.dye_tint.w - 2.0, 0.0, 1.0);
        final_ink = mix(tinted_ink, entity.dye_tint.rgb * 1.95, clamp(sil * 0.95, 0.0, 0.96));
    } else if entity.dye_tint.w > 1.001 {
        // Stage 2 hit flash: outline shimmers softly with elemental afterglow
        let fl = clamp(entity.dye_tint.w - 1.0, 0.0, 1.0);
        final_ink = mix(tinted_ink, entity.dye_tint.rgb * 0.95, clamp(fl * 0.42, 0.0, 0.48));
    }
    out.clip_pos = clip;
    out.ink_color = final_ink;
    out.world_pos = world_pos4.xyz;
    out.is_occluder = (in.flags_and_bone >> 6u) & 1u;
    return out;
}

@fragment
fn fs_outline(in: OutlineOut) -> @location(0) vec4<f32> {
    if in.is_occluder != 0u && should_dither_occluder(in.world_pos, in.clip_pos.xy) {
        discard;
    }
    return vec4<f32>(in.ink_color, 1.0);
}

// ==================== Soft Elliptical Ground Contact Shadow Pass ====================

struct ShadowOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_shadow(@builtin(vertex_index) vid: u32) -> ShadowOut {
    var quad = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 1.0, -1.0),
        vec2<f32>( 1.0,  1.0),
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 1.0,  1.0),
        vec2<f32>(-1.0,  1.0),
    );
    let q = quad[min(vid, 5u)];
    let r = entity.shadow_and_phase.y;
    let gy = entity.shadow_and_phase.x + 0.004;
    let local = vec4<f32>(q.x * r, gy, q.y * r, 1.0);

    var out: ShadowOut;
    out.clip_pos = cam.view_proj * (entity.model * local);
    out.uv = q;
    return out;
}

@fragment
fn fs_shadow(in: ShadowOut) -> @location(0) vec4<f32> {
    let d2 = dot(in.uv, in.uv);
    if d2 >= 1.0 {
        discard;
    }
    let falloff = (1.0 - d2) * (1.0 - d2);
    let alpha = falloff * entity.shadow_and_phase.z;
    return vec4<f32>(0.05, 0.06, 0.12, alpha);
}
