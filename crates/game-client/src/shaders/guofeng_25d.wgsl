// 《仙盟问道》 2.5D Guofeng Procedural Real-Time WGSL Shader
// Ported & enhanced from xianforge-core deferred Guofeng lighting:
// - 2.5D orthographic isometric projection (25 deg Xianxia camera lock)
// - GPU FK skeletal animation (up to 32 bone matrices per entity)
// - 6 material shaders: Cloth 3-band cel, Skin warm peach SSS, Hair angel-ring,
//   Metal/Gold sky-horizon env, Jade translucent Fresnel, Emissive VFX
// - Dynamic dye tinting, Lv7+ Potential Ignited flame aura, C/B/A/S quality rim
// - Hue-tinted Guofeng ink outline pass & soft elliptical ground contact shadow

struct CameraUniform {
    view_proj: mat4x4<f32>,
    view_rot: mat4x4<f32>,
    // x = time_sec, y = viewport_w, z = viewport_h, w = outline_px
    params: vec4<f32>,
};

struct EntityUniform {
    model: mat4x4<f32>,
    // rgb = dynamic dye multiplier (1,1,1 = identity), w = dye blend strength (0..1)
    dye_tint: vec4<f32>,
    // rgb = Lv7+ potential flame glow color, w = ignited intensity (0 = off, >0 = pulsing flame)
    potential_glow: vec4<f32>,
    // rgb = C/B/A/S rarity rim color, w = rim intensity
    grade_rim: vec4<f32>,
    // x = ground_y, y = shadow_radius, z = shadow_alpha, w = phase_time
    shadow_and_phase: vec4<f32>,
};

struct BonePalette {
    bones: array<mat4x4<f32>, 32>,
};

@group(0) @binding(0) var<uniform> cam: CameraUniform;
@group(1) @binding(0) var<uniform> entity: EntityUniform;
@group(1) @binding(1) var<uniform> palette: BonePalette;

struct VertexIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
    // x = metallic, y = roughness, z = emissive, w = opacity
    @location(3) mat_params: vec4<f32>,
    // bits 0..3: shader_id (0..5), bit 4: unlit, bit 5: outline, bits 8..15: bone_index (0..31)
    @location(4) flags_and_bone: u32,
};

struct VertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) view_normal: vec3<f32>,
    @location(1) albedo: vec3<f32>,
    @location(2) mat_params: vec4<f32>,
    @location(3) @interpolate(flat) flags: u32,
    @location(4) world_pos: vec3<f32>,
};

fn smoothstep_f(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = clamp((x - edge0) / max(edge1 - edge0, 1e-5), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

@vertex
fn vs_main(in: VertexIn) -> VertexOut {
    let bone_idx = min((in.flags_and_bone >> 8u) & 0xFFu, 31u);
    let bone_mat = palette.bones[bone_idx];
    let skinned_pos = bone_mat * vec4<f32>(in.pos, 1.0);
    let world_pos4 = entity.model * skinned_pos;

    let skinned_nrm = (bone_mat * vec4<f32>(in.normal, 0.0)).xyz;
    let world_nrm = (entity.model * vec4<f32>(skinned_nrm, 0.0)).xyz;
    let view_nrm = normalize((cam.view_rot * vec4<f32>(world_nrm, 0.0)).xyz + vec3<f32>(0.0, 0.0, 1e-6));

    var out: VertexOut;
    out.clip_pos = cam.view_proj * world_pos4;
    out.view_normal = view_nrm;
    out.albedo = in.color;
    out.mat_params = in.mat_params;
    out.flags = in.flags_and_bone & 0xFFu;
    out.world_pos = world_pos4.xyz;
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let shader_id = in.flags & 0x0Fu;
    let unlit = ((in.flags >> 4u) & 1u) != 0u;

    let metallic = in.mat_params.x;
    let roughness = in.mat_params.y;
    let emissive = in.mat_params.z;
    let opacity = in.mat_params.w;

    // Dynamic shader-driven cloth/robe dye tinting (zero extra textures!)
    var alb = in.albedo;
    if shader_id == 0u && entity.dye_tint.w > 0.001 {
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
            // Skin: soft porcelain peach SSS wrap + subtle cheek scatter
            let wrap = clamp((ndotl + 0.46) / 1.46, 0.0, 1.0);
            let lit = 0.64 + 0.38 * smoothstep_f(0.12, 0.88, wrap);
            let sss_d = (ndotl - 0.06) / 0.34;
            let sss_band = exp(-(sss_d * sss_d));
            let peach_sss = vec3<f32>(0.98, 0.60, 0.55) * (sss_band * 0.13);
            let spec = pow(ndoth, 26.0) * 0.09;
            let rim_c = vec3<f32>(1.0, 0.94, 0.86) * (rim * 0.14);
            col = alb * lit + peach_sss + vec3<f32>(spec) + rim_c;
        } else if shader_id == 2u {
            // Hair: silky anisotropic angel-ring highlight + cool ink ambient
            let band = 0.44 + 0.56 * smoothstep_f(-0.18, 0.62, ndotl);
            let shadow_tint = mix(vec3<f32>(0.76, 0.78, 0.92), vec3<f32>(1.04, 1.01, 0.97), band);
            let ny_shift = abs(n.y - 0.34) / 0.17;
            let angel_ring = exp(-(ny_shift * ny_shift)) * (0.38 + 0.62 * max(ndotl, 0.0)) * pow(ndotv, 0.4);
            let ring_col = mix(alb, vec3<f32>(0.92, 0.95, 1.0), 0.65) * (angel_ring * 0.38);
            let rim_c = vec3<f32>(0.76, 0.88, 1.0) * (rim * 0.24);
            col = alb * shadow_tint + ring_col + rim_c;
        } else if shader_id == 3u {
            // Metal / Gold: sky-horizon environment reflection + crisp specular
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
            // Jade / Porcelain: luminous translucent Fresnel + glaze highlight
            let wrap = clamp((ndotl + 0.35) / 1.35, 0.0, 1.0);
            let diff = 0.52 + 0.52 * smoothstep_f(0.10, 0.85, wrap);
            let fresnel = pow(1.0 - ndotv, 2.2);
            let spec = pow(ndoth, 48.0) * 0.38;
            col = alb * diff + mix(alb, vec3<f32>(0.75, 1.0, 0.96), 0.5) * (fresnel * 0.30) + vec3<f32>(spec);
        } else {
            // Cloth / Silk: 3-band Guofeng cel-paint with warm sunlit / cool shadow harmony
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

    // Dynamic Lv7+ Potential Ignited flame aura + C/B/A/S quality rim (zero extra images!)
    let ndotv_all = clamp(dot(n, view_v), 0.0, 1.0);
    let edge_fresnel = pow(1.0 - ndotv_all, 2.0);
    if entity.potential_glow.w > 0.001 {
        let wave = 0.72 + 0.28 * sin(cam.params.x * 5.2 + in.world_pos.y * 6.5);
        col = col + entity.potential_glow.rgb * (edge_fresnel * entity.potential_glow.w * wave * 0.95);
    }
    if entity.grade_rim.w > 0.001 {
        col = col + entity.grade_rim.rgb * (edge_fresnel * entity.grade_rim.w * 0.45);
    }

    // Soft ACES-inspired filmic saturation curve (prevents harsh clipping on emissive bloom)
    let mapped = col / (vec3<f32>(1.0) + col * 0.16);
    return vec4<f32>(clamp(mapped, vec3<f32>(0.0), vec3<f32>(1.0)), clamp(opacity, 0.0, 1.0));
}

// ==================== Hue-Tinted Guofeng Ink Outline Pass ====================

struct OutlineOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) ink_color: vec3<f32>,
};

@vertex
fn vs_outline(in: VertexIn) -> OutlineOut {
    let has_outline = ((in.flags_and_bone >> 5u) & 1u) != 0u;
    var out: OutlineOut;
    if !has_outline || cam.params.w <= 0.01 {
        out.clip_pos = vec4<f32>(0.0, 0.0, 2.0, 1.0);
        out.ink_color = vec3<f32>(0.0);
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
    // Slight depth bias behind main surface so silhouette wraps cleanly without z-fighting
    clip.z = min(clip.z + 0.0015, 0.9999);

    // Hue-tinted warm-indigo Guofeng ink (never harsh pitch-black!)
    let tinted_ink = in.color * 0.24 + vec3<f32>(0.06, 0.05, 0.11);
    out.clip_pos = clip;
    out.ink_color = clamp(tinted_ink, vec3<f32>(0.04), vec3<f32>(0.32));
    return out;
}

@fragment
fn fs_outline(in: OutlineOut) -> @location(0) vec4<f32> {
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
    let gy = entity.shadow_and_phase.x + 0.003;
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
