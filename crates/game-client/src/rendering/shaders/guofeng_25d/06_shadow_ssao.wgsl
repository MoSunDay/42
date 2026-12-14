// 《仙盟斩道》 2.5D Real-Time Orthographic Shadow Map (4-Bone Skinned) & Lightweight Depth SSAO
// WebGPU + WebGL2 + Native Vulkan/Metal/DX12 compliant.

struct ShadowLightUniform {
    light_view_proj: mat4x4<f32>,
    // xyz = normalized sun direction (surface -> sun), w = depth_bias
    light_dir_bias: vec4<f32>,
    // rgb = cool Guofeng shadow tint, w = shadow_strength (0 = disabled)
    shadow_tint_strength: vec4<f32>,
    // x = inv_shadow_map_size, y = ssao_strength, z = ssao_radius_px, w = ortho_depth_range (far - near)
    texel_and_ssao: vec4<f32>,
    // rgb = Guofeng contact AO tint, w = ssao_bias_world
    ssao_tint_bias: vec4<f32>,
};

struct EntityUniform {
    model: mat4x4<f32>,
    dye_tint: vec4<f32>,
    potential_glow: vec4<f32>,
    grade_rim: vec4<f32>,
    shadow_and_phase: vec4<f32>,
};

struct BonePalette {
    bones: array<mat4x4<f32>, 32>,
};

@group(0) @binding(0) var<uniform> shadow_uni: ShadowLightUniform;
@group(0) @binding(1) var scene_depth_tex: texture_2d<f32>;
@group(1) @binding(0) var<uniform> entity: EntityUniform;
@group(1) @binding(1) var<uniform> palette: BonePalette;

struct ShadowVertIn {
    @location(0) pos: vec3<f32>,
    @location(4) flags_and_bone: u32,
    @location(14) skin_joints: u32,
    @location(15) skin_weights: u32,
};

@vertex
fn vs_shadow_depth(in: ShadowVertIn) -> @builtin(position) vec4<f32> {
    var skinned: vec4<f32>;
    if in.skin_weights == 0u {
        let bidx = min((in.flags_and_bone >> 8u) & 0xFFu, 31u);
        skinned = palette.bones[bidx] * vec4<f32>(in.pos, 1.0);
    } else {
        let j0 = min(in.skin_joints & 0xFFu, 31u);
        let j1 = min((in.skin_joints >> 8u) & 0xFFu, 31u);
        let j2 = min((in.skin_joints >> 16u) & 0xFFu, 31u);
        let j3 = min((in.skin_joints >> 24u) & 0xFFu, 31u);
        let w0 = f32(in.skin_weights & 0xFFu) / 255.0;
        let w1 = f32((in.skin_weights >> 8u) & 0xFFu) / 255.0;
        let w2 = f32((in.skin_weights >> 16u) & 0xFFu) / 255.0;
        let w3 = f32((in.skin_weights >> 24u) & 0xFFu) / 255.0;
        let p4 = vec4<f32>(in.pos, 1.0);
        skinned = (palette.bones[j0] * p4) * w0
                + (palette.bones[j1] * p4) * w1
                + (palette.bones[j2] * p4) * w2
                + (palette.bones[j3] * p4) * w3;
    }
    let world_p = entity.model * skinned;
    return shadow_uni.light_view_proj * world_p;
}

// ==================== Lightweight Orthographic 6-Tap Contact SSAO Pass ====================

struct SsaoVertOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_ssao_fullscreen(@builtin(vertex_index) vid: u32) -> SsaoVertOut {
    let x = f32((vid & 1u) << 2u) - 1.0;
    let y = f32((vid & 2u) << 1u) - 1.0;
    var out: SsaoVertOut;
    out.clip_pos = vec4<f32>(x, y, 0.0, 1.0);
    out.uv = vec2<f32>(x * 0.5 + 0.5, 0.5 - y * 0.5);
    return out;
}

fn load_depth_clamped(px: vec2<i32>, dims: vec2<i32>) -> f32 {
    let c = clamp(px, vec2<i32>(0, 0), dims - vec2<i32>(1, 1));
    return textureLoad(scene_depth_tex, c, 0).x;
}

@fragment
fn fs_ssao_contact(in: SsaoVertOut) -> @location(0) vec4<f32> {
    let strength = shadow_uni.texel_and_ssao.y;
    if strength <= 0.001 {
        return vec4<f32>(1.0, 1.0, 1.0, 1.0);
    }
    let dims = vec2<i32>(textureDimensions(scene_depth_tex));
    let center_px = clamp(vec2<i32>(in.clip_pos.xy), vec2<i32>(0, 0), dims - vec2<i32>(1, 1));
    let d0 = load_depth_clamped(center_px, dims);
    if d0 >= 0.9998 {
        return vec4<f32>(1.0, 1.0, 1.0, 1.0);
    }

    let z_range = max(shadow_uni.texel_and_ssao.w, 1.0);
    let z0 = d0 * z_range;
    let radius = max(shadow_uni.texel_and_ssao.z, 2.0);
    let bias = max(shadow_uni.ssao_tint_bias.w, 0.04);

    // Interleaved 4x4 screen-space rotation suppresses banding with zero noise texture
    let rot_idx = f32((center_px.x & 3) + ((center_px.y & 3) * 4));
    let base_ang = rot_idx * 0.3926991; // pi / 8

    var occ = 0.0;
    let range_cap = 1.65;
    for (var i = 0; i < 6; i = i + 1) {
        let ang = base_ang + f32(i) * 1.0471976; // 60 deg steps
        let ring = select(0.58, 1.0, (i & 1) == 1);
        let off = vec2<i32>(round(vec2<f32>(cos(ang), sin(ang)) * (radius * ring)));
        let ds = load_depth_clamped(center_px + off, dims);
        if ds < 0.9998 {
            let zs = ds * z_range;
            // Closer neighbor (zs < z0) occludes center; bilateral cap suppresses silhouette halos
            let delta = z0 - zs;
            if delta > bias && delta < range_cap {
                let w = 1.0 - smoothstep(range_cap * 0.45, range_cap, delta);
                occ = occ + clamp((delta - bias) / 0.55, 0.0, 1.0) * w;
            }
        }
    }

    let ao_amt = clamp((occ / 6.0) * strength * 1.35, 0.0, 0.58);
    let tint = mix(vec3<f32>(1.0, 1.0, 1.0), shadow_uni.ssao_tint_bias.rgb, ao_amt);
    return vec4<f32>(tint, 1.0);
}
