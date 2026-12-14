// 《仙盟斩道》 2.5D Guofeng Procedural Real-Time WGSL Shader (v2 — Production Map & Environment Edition)
// Supports Native wgpu (Vulkan/Metal/DX12) & WASM (WebGPU/WebGL2):
// - 2.5D orthographic isometric projection + GPU FK skeletal animation (up to 32 bones)
// - 6 character/prop shaders (0: Cloth 3-band cel, 1: Skin SSS, 2: Hair angel-ring,
//   3: Metal/Gold env, 4: Jade Fresnel, 5: Enhanced Emissive Core VFX)
// - 4 dedicated skill VFX shaders (Pass 5 Additive + Pass 4 Translucent):
//   9: Ink-wash sword slash ribbon & procedural fbm noise dissolve
//   12: Fresnel spirit barrier / hexagonal runic seal dome
//   13: Procedural ground magic circle decal (Bagua / Lotus / Thunder / Sword / Afterglow)
//   14: Single draw-call GPU instant burst impact particles (sparks / petals / thunder / shards / feathers / heal)
// - 6 environment shaders:
//   6: Hand-painted procedural Guofeng continuous terrain (soft biome edge feathering + cliff-base AO)
//   7: 3D stratified cliff & terrace stone walls
//   8: Animated glowing molten lava rivers
//   9: Translucent animated portal ascending spirit light pillars & waterfall mist cascades
//   10: Translucent animated spirit water with dual-wave caustics, sun specular glints & shoreline foam
//   11: GPU-animated ambient weather particles (petals / snow / embers / fireflies / bubbles / wisps / thunder)
// - Smooth atmospheric distance fog, 4x4 Bayer character occlusion dither fade, hue-tinted ink outline pass & soft elliptical contact shadows

struct CameraUniform {
    view_proj: mat4x4<f32>,
    view_rot: mat4x4<f32>,
    // x = time_sec, y = viewport_w, z = viewport_h, w = outline_px
    params: vec4<f32>,
    // rgb = biome atmospheric fog color, w = fog strength (0..1)
    fog_color_density: vec4<f32>,
    // xyz = camera focus world pos (for radial atmospheric haze), w = world_half_height
    cam_target: vec4<f32>,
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

struct MaterialAtlasUniform {
    // x = grid_cols, y = grid_rows, z = tile_px, w = pad_px
    grid_params: vec4<f32>,
    // x = enabled (1.0/0.0), y = normal_strength, z = ao_strength, w = max_slot
    flags: vec4<f32>,
};

struct ShadowLightUniform {
    light_view_proj: mat4x4<f32>,
    light_dir_bias: vec4<f32>,
    shadow_tint_strength: vec4<f32>,
    texel_and_ssao: vec4<f32>,
    ssao_tint_bias: vec4<f32>,
};

struct GpuPointLight {
    pos_radius: vec4<f32>,
    color_intensity: vec4<f32>,
};

struct PointLightUniform {
    // x = active_count (0..=24), y = diffuse_gain, z = specular_gain, w = time_sec
    params: vec4<f32>,
    lights: array<GpuPointLight, 24>,
};

@group(0) @binding(0) var<uniform> cam: CameraUniform;
@group(1) @binding(0) var<uniform> entity: EntityUniform;
@group(1) @binding(1) var<uniform> palette: BonePalette;
@group(2) @binding(0) var<uniform> mat_atlas: MaterialAtlasUniform;
@group(2) @binding(1) var mat_albedo_tex: texture_2d<f32>;
@group(2) @binding(2) var mat_normal_tex: texture_2d<f32>;
@group(2) @binding(3) var mat_orm_tex: texture_2d<f32>;
@group(2) @binding(4) var mat_emissive_tex: texture_2d<f32>;
@group(2) @binding(5) var mat_sampler: sampler;
@group(3) @binding(0) var<uniform> shadow_uni: ShadowLightUniform;
@group(3) @binding(1) var shadow_depth_tex: texture_depth_2d;
@group(3) @binding(2) var shadow_cmp_sampler: sampler_comparison;
@group(3) @binding(3) var<uniform> point_lights: PointLightUniform;

struct VertexIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
    // x = metallic / pattern_id / shore_factor, y = roughness / local_u, z = emissive / weather_mode, w = opacity
    @location(3) mat_params: vec4<f32>,
    // bits 0..3: shader_id, bit 4: unlit, bit 5: outline, bit 6: occluder, bits 8..15: bone, bits 16..31: mat_slot
    @location(4) flags_and_bone: u32,
    @location(12) uv: vec2<f32>,
    @location(13) tangent: vec4<f32>,
    @location(14) skin_joints: u32,
    @location(15) skin_weights: u32,
};

struct VertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) view_normal: vec3<f32>,
    @location(1) albedo: vec3<f32>,
    @location(2) mat_params: vec4<f32>,
    @location(3) @interpolate(flat) flags: u32,
    @location(4) world_pos: vec3<f32>,
    @location(5) inst_dye_tint: vec4<f32>,
    @location(6) inst_grade_rim: vec4<f32>,
    @location(7) inst_shadow_phase: vec4<f32>,
    @location(8) uv: vec2<f32>,
    @location(9) view_tangent: vec4<f32>,
};

struct SkinnedVertex {
    pos: vec4<f32>,
    normal: vec3<f32>,
    tangent: vec3<f32>,
};

fn compute_skinned_vertex(in: VertexIn) -> SkinnedVertex {
    var sv: SkinnedVertex;
    if in.skin_weights == 0u {
        let bidx = min((in.flags_and_bone >> 8u) & 0xFFu, 31u);
        let bm = palette.bones[bidx];
        sv.pos = bm * vec4<f32>(in.pos, 1.0);
        sv.normal = (bm * vec4<f32>(in.normal, 0.0)).xyz;
        sv.tangent = (bm * vec4<f32>(in.tangent.xyz, 0.0)).xyz;
        return sv;
    }
    let j0 = min(in.skin_joints & 0xFFu, 31u);
    let j1 = min((in.skin_joints >> 8u) & 0xFFu, 31u);
    let j2 = min((in.skin_joints >> 16u) & 0xFFu, 31u);
    let j3 = min((in.skin_joints >> 24u) & 0xFFu, 31u);
    let w0 = f32(in.skin_weights & 0xFFu) / 255.0;
    let w1 = f32((in.skin_weights >> 8u) & 0xFFu) / 255.0;
    let w2 = f32((in.skin_weights >> 16u) & 0xFFu) / 255.0;
    let w3 = f32((in.skin_weights >> 24u) & 0xFFu) / 255.0;

    let m0 = palette.bones[j0];
    let m1 = palette.bones[j1];
    let m2 = palette.bones[j2];
    let m3 = palette.bones[j3];
    let p4 = vec4<f32>(in.pos, 1.0);
    let n4 = vec4<f32>(in.normal, 0.0);
    let t4 = vec4<f32>(in.tangent.xyz, 0.0);

    sv.pos = (m0 * p4) * w0 + (m1 * p4) * w1 + (m2 * p4) * w2 + (m3 * p4) * w3;
    sv.normal = ((m0 * n4) * w0 + (m1 * n4) * w1 + (m2 * n4) * w2 + (m3 * n4) * w3).xyz;
    sv.tangent = ((m0 * t4) * w0 + (m1 * t4) * w1 + (m2 * t4) * w2 + (m3 * t4) * w3).xyz;
    return sv;
}

fn smoothstep_f(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = clamp((x - edge0) / max(edge1 - edge0, 1e-5), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

fn hash21(p: vec2<f32>) -> f32 {
    let p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    let d = dot(p3, p3.yzx + vec3<f32>(33.33));
    return fract((p3.x + p3.y) * d);
}

fn value_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (vec2<f32>(3.0) - 2.0 * f);
    let a = hash21(i + vec2<f32>(0.0, 0.0));
    let b = hash21(i + vec2<f32>(1.0, 0.0));
    let c = hash21(i + vec2<f32>(0.0, 1.0));
    let d = hash21(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn fbm2(p: vec2<f32>) -> f32 {
    var v = 0.0;
    var amp = 0.55;
    var q = p;
    v += amp * value_noise(q);
    q = q * 2.07 + vec2<f32>(13.7, 7.3);
    amp *= 0.48;
    v += amp * value_noise(q);
    q = q * 2.03 + vec2<f32>(5.1, 19.4);
    amp *= 0.45;
    v += amp * value_noise(q);
    return v;
}

@vertex
fn vs_main(in: VertexIn) -> VertexOut {
    let shader_id = in.flags_and_bone & 0x0Fu;

    // Shader 14: GPU-animated instant skill burst / impact particles (48 particles in 1 draw call!)
    if shader_id == 14u {
        let life = clamp(entity.shadow_and_phase.z, 0.0, 1.0);
        let boost = max(entity.shadow_and_phase.y, 0.4);
        let dir_angle = in.normal.x;
        let speed_n = in.normal.y;
        let seed = in.normal.z;
        let local_uv = in.mat_params.xy;
        let mode = in.mat_params.z;

        let ca = cos(dir_angle);
        let sa = sin(dir_angle);
        let drag_t = 1.0 - pow(1.0 - life, 2.2);
        var px = 0.0;
        var py = 0.0;
        var pz = 0.0;
        var sz = 0.11;

        if mode < 0.5 {
            // Mode 0: Radial fiery/golden sparks with ballistic gravity arc
            let rad = (0.35 + speed_n * 1.15) * drag_t;
            px = ca * rad;
            pz = sa * rad;
            py = (0.55 + seed * 0.95) * life - 0.85 * life * life;
            sz = (0.11 + seed * 0.06) * (1.0 - life * 0.72) * boost;
        } else if mode < 1.5 {
            // Mode 1: Swirling lotus petals / spirit leaves
            let swirl = dir_angle + life * (2.6 + seed * 1.4);
            let rad = (0.25 + speed_n * 0.92) * drag_t;
            px = cos(swirl) * rad;
            pz = sin(swirl) * rad;
            py = 0.15 + (0.65 + seed * 0.85) * life + sin(life * 9.0 + seed * 6.28) * 0.08;
            sz = (0.13 + seed * 0.06) * sin(clamp(life, 0.02, 0.98) * 3.14159) * boost;
        } else if mode < 2.5 {
            // Mode 2: Jagged crackling thunder sparks
            let jitter = sin(life * 46.0 + seed * 31.0) * 0.09;
            let rad = (0.28 + speed_n * 1.25) * pow(life, 0.65);
            px = ca * rad + jitter;
            pz = sa * rad - jitter;
            py = 0.12 + (0.45 + seed * 1.1) * life;
            let flicker = 0.65 + 0.55 * step(0.35, fract(life * 11.0 + seed));
            sz = (0.10 + seed * 0.06) * (1.0 - life * 0.68) * flicker * boost;
        } else if mode < 3.5 {
            // Mode 3: Shattering ice / crystal shield shards
            let rad = (0.30 + speed_n * 1.05) * drag_t;
            px = ca * rad;
            pz = sa * rad;
            py = 0.35 + (0.50 + seed * 0.65) * life - 1.25 * life * life;
            sz = (0.12 + seed * 0.07) * (1.0 - life * 0.55) * boost;
        } else if mode < 4.5 {
            // Mode 4: High-velocity slashing sword feathers
            let rad = (0.45 + speed_n * 1.45) * pow(life, 0.72);
            px = ca * rad;
            pz = sa * rad;
            py = 0.20 + (seed - 0.35) * 0.85 * life;
            sz = (0.13 + seed * 0.05) * (1.0 - life * 0.78) * boost;
        } else {
            // Mode 5: Rising helical healing / spirit motes
            let swirl = dir_angle + life * 3.2;
            let rad = (0.22 + speed_n * 0.48) * (1.0 - life * 0.35);
            px = cos(swirl) * rad;
            pz = sin(swirl) * rad;
            py = 0.05 + (0.95 + seed * 0.95) * life;
            sz = (0.095 + seed * 0.05) * sin(clamp(life, 0.02, 0.98) * 3.14159) * boost;
        }

        let center_w = (entity.model * vec4<f32>(px, max(py, -0.05), pz, 1.0)).xyz;
        let right_w = vec3<f32>(cam.view_rot[0].x, cam.view_rot[1].x, cam.view_rot[2].x);
        let up_w = vec3<f32>(cam.view_rot[0].y, cam.view_rot[1].y, cam.view_rot[2].y);
        let world_p = center_w + right_w * (local_uv.x * sz) + up_w * (local_uv.y * sz);

        var out: VertexOut;
        out.clip_pos = cam.view_proj * vec4<f32>(world_p, 1.0);
        out.view_normal = vec3<f32>(0.0, 0.0, 1.0);
        out.albedo = in.color;
        out.mat_params = in.mat_params;
        out.flags = in.flags_and_bone & 0xFFu;
        out.world_pos = world_p;
        out.inst_dye_tint = entity.dye_tint;
        out.inst_grade_rim = entity.grade_rim;
        out.inst_shadow_phase = entity.shadow_and_phase;
        out.uv = in.uv;
        out.view_tangent = vec4<f32>(1.0, 0.0, 0.0, 1.0);
        return out;
    }

    // Shader 11: GPU-animated ambient weather particles orbiting camera target!
    if shader_id == 11u {
        let t = cam.params.x;
        let seed = in.normal; // (sx, sy, sz) in [0, 1]
        let local_uv = in.mat_params.xy; // (-1..1, -1..1) quad corner
        let mode = in.mat_params.z; // 0=petals, 1=snow, 2=embers, 3=fireflies, 4=bubbles, 5=wisps, 6=thunder, 7=mist

        let vol_xz = 20.0;
        let vol_y = 6.8;
        var px = 0.0;
        var py = 0.0;
        var pz = 0.0;
        var sz = 0.10;

        if mode < 0.5 {
            // Falling swirling peach blossom petals
            let fall = fract(seed.y - t * (0.09 + seed.x * 0.05));
            px = (fract(seed.x + t * 0.032 + sin(t * 1.4 + seed.z * 6.28) * 0.025) - 0.5) * vol_xz;
            py = fall * vol_y + 0.15;
            pz = (fract(seed.z + t * 0.022 + cos(t * 1.2 + seed.x * 6.28) * 0.025) - 0.5) * vol_xz;
            sz = 0.095 + seed.x * 0.05;
        } else if mode < 1.5 {
            // Kunlun drifting snow
            let fall = fract(seed.y - t * (0.14 + seed.z * 0.06));
            px = (fract(seed.x + t * 0.045 + sin(t * 1.8 + seed.y * 6.28) * 0.015) - 0.5) * vol_xz;
            py = fall * vol_y + 0.1;
            pz = (fract(seed.z + t * 0.018) - 0.5) * vol_xz;
            sz = 0.075 + seed.z * 0.045;
        } else if mode < 2.5 {
            // Rising volcanic embers
            let rise = fract(seed.y + t * (0.16 + seed.x * 0.09));
            px = (fract(seed.x + sin(t * 2.2 + seed.z * 6.28) * 0.02) - 0.5) * vol_xz;
            py = rise * vol_y + 0.08;
            pz = (fract(seed.z + cos(t * 1.9 + seed.x * 6.28) * 0.02) - 0.5) * vol_xz;
            sz = 0.08 + (1.0 - rise) * 0.05;
        } else if mode < 3.5 {
            // Wandering emerald/gold bamboo fireflies
            px = (seed.x - 0.5) * vol_xz + sin(t * 0.9 + seed.z * 6.28) * 1.4;
            py = 0.45 + seed.y * 2.8 + sin(t * 1.7 + seed.x * 6.28) * 0.42;
            pz = (seed.z - 0.5) * vol_xz + cos(t * 0.8 + seed.y * 6.28) * 1.4;
            sz = 0.095 * (0.65 + 0.35 * sin(t * 3.8 + seed.x * 12.0));
        } else if mode < 4.5 {
            // Rising aquatic crystal bubbles
            let rise = fract(seed.y + t * (0.11 + seed.z * 0.05));
            px = (fract(seed.x + sin(t * 1.6 + seed.y * 6.28) * 0.018) - 0.5) * vol_xz;
            py = rise * vol_y + 0.12;
            pz = (fract(seed.z + cos(t * 1.5 + seed.x * 6.28) * 0.018) - 0.5) * vol_xz;
            sz = 0.08 + seed.x * 0.06;
        } else if mode < 5.5 {
            // Underworld floating soul wisps
            px = (seed.x - 0.5) * vol_xz + sin(t * 0.7 + seed.y * 6.28) * 1.6;
            py = 0.55 + seed.y * 3.2 + sin(t * 1.3 + seed.z * 6.28) * 0.55;
            pz = (seed.z - 0.5) * vol_xz + cos(t * 0.65 + seed.x * 6.28) * 1.6;
            sz = 0.14 * (0.7 + 0.3 * sin(t * 2.6 + seed.z * 9.0));
        } else if mode < 6.5 {
            // Thunder sparks & storm rain
            let fall = fract(seed.y - t * (0.34 + seed.x * 0.14));
            px = (fract(seed.x + t * 0.05) - 0.5) * vol_xz;
            py = fall * vol_y + 0.1;
            pz = (fract(seed.z + t * 0.02) - 0.5) * vol_xz;
            sz = 0.09 + 0.05 * step(0.86, sin(t * 9.0 + seed.x * 31.0));
        } else {
            // Soft drifting mountain mist motes
            px = (fract(seed.x + t * 0.018) - 0.5) * vol_xz;
            py = 0.6 + seed.y * 2.6 + sin(t * 0.6 + seed.z * 6.28) * 0.3;
            pz = (fract(seed.z + t * 0.010) - 0.5) * vol_xz;
            sz = 0.28 + seed.z * 0.22;
        }

        let center_w = (entity.model * vec4<f32>(px, py, pz, 1.0)).xyz;
        // Screen-aligned billboard offset in world space via inverse view rotation transpose
        let right_w = vec3<f32>(cam.view_rot[0].x, cam.view_rot[1].x, cam.view_rot[2].x);
        let up_w = vec3<f32>(cam.view_rot[0].y, cam.view_rot[1].y, cam.view_rot[2].y);
        let world_p = center_w + right_w * (local_uv.x * sz) + up_w * (local_uv.y * sz);

        var out: VertexOut;
        out.clip_pos = cam.view_proj * vec4<f32>(world_p, 1.0);
        out.view_normal = vec3<f32>(0.0, 0.0, 1.0);
        out.albedo = in.color;
        out.mat_params = in.mat_params;
        out.flags = in.flags_and_bone & 0xFFu;
        out.world_pos = world_p;
        out.inst_dye_tint = entity.dye_tint;
        out.inst_grade_rim = entity.grade_rim;
        out.inst_shadow_phase = entity.shadow_and_phase;
        out.uv = in.uv;
        out.view_tangent = vec4<f32>(1.0, 0.0, 0.0, 1.0);
        return out;
    }

    let sv = compute_skinned_vertex(in);
    var world_pos4 = entity.model * sv.pos;

    // Gentle vertical wave motion on animated water vertices
    if shader_id == 10u {
        let wave = sin(world_pos4.x * 1.8 + cam.params.x * 2.1) * 0.018
                 + cos(world_pos4.z * 1.5 - cam.params.x * 1.7) * 0.014;
        world_pos4.y = world_pos4.y + wave * (1.0 - in.mat_params.x * 0.65);
    }

    let world_nrm = (entity.model * vec4<f32>(sv.normal, 0.0)).xyz;
    let view_nrm = normalize((cam.view_rot * vec4<f32>(world_nrm, 0.0)).xyz + vec3<f32>(0.0, 0.0, 1e-6));
    let world_tan = (entity.model * vec4<f32>(sv.tangent, 0.0)).xyz;
    let view_tan = normalize((cam.view_rot * vec4<f32>(world_tan, 0.0)).xyz + vec3<f32>(1e-6, 0.0, 0.0));

    var out: VertexOut;
    out.clip_pos = cam.view_proj * world_pos4;
    out.view_normal = view_nrm;
    out.albedo = in.color;
    out.mat_params = in.mat_params;
    // Keep low 8 flag bits + high 16 material_slot bits in flat vertex output
    out.flags = in.flags_and_bone & 0xFFFF00FFu;
    out.world_pos = world_pos4.xyz;
    out.inst_dye_tint = entity.dye_tint;
    out.inst_grade_rim = entity.grade_rim;
    out.inst_shadow_phase = entity.shadow_and_phase;
    out.uv = in.uv;
    let is_env_splat = shader_id == 6u || shader_id == 10u;
    out.view_tangent = select(
        vec4<f32>(view_tan, select(1.0, in.tangent.w, abs(in.tangent.w) > 0.1)),
        in.tangent,
        is_env_splat,
    );
    return out;
}

fn sample_pcf_shadow(world_pos: vec3<f32>) -> f32 {
    if shadow_uni.shadow_tint_strength.w <= 0.001 {
        return 1.0;
    }
    let lclip = shadow_uni.light_view_proj * vec4<f32>(world_pos, 1.0);
    let lndc = lclip.xyz / max(lclip.w, 1e-5);
    let uv = vec2<f32>(lndc.x * 0.5 + 0.5, 0.5 - lndc.y * 0.5);
    let z_ref = lndc.z - shadow_uni.light_dir_bias.w;
    if uv.x <= 0.005 || uv.x >= 0.995 || uv.y <= 0.005 || uv.y >= 0.995 || z_ref <= 0.0 || z_ref >= 0.999 {
        return 1.0;
    }
    let texel = shadow_uni.texel_and_ssao.x * 1.35;
    var offsets = array<vec2<f32>, 9>(
        vec2<f32>( 0.0,   0.0),
        vec2<f32>(-0.92, -0.38),
        vec2<f32>( 0.38, -0.92),
        vec2<f32>( 0.92,  0.38),
        vec2<f32>(-0.38,  0.92),
        vec2<f32>(-0.68,  0.68),
        vec2<f32>( 0.68, -0.68),
        vec2<f32>(-1.32,  0.22),
        vec2<f32>( 1.32, -0.22),
    );
    var vis = 0.0;
    for (var i = 0; i < 9; i = i + 1) {
        vis = vis + textureSampleCompareLevel(
            shadow_depth_tex,
            shadow_cmp_sampler,
            uv + offsets[i] * texel,
            z_ref,
        );
    }
    let pcf = vis / 9.0;
    let edge = min(min(uv.x, 1.0 - uv.x), min(uv.y, 1.0 - uv.y));
    let fade = smoothstep_f(0.005, 0.075, edge);
    return mix(1.0, pcf, fade);
}

fn apply_guofeng_shadow(col: vec3<f32>, world_pos: vec3<f32>) -> vec3<f32> {
    let strength = shadow_uni.shadow_tint_strength.w;
    if strength <= 0.001 {
        return col;
    }
    let vis = sample_pcf_shadow(world_pos);
    let shadow_amt = (1.0 - vis) * strength;
    let shaded = col * shadow_uni.shadow_tint_strength.rgb;
    return mix(col, shaded, clamp(shadow_amt, 0.0, 0.72));
}

fn evaluate_point_lights(
    world_pos: vec3<f32>,
    view_n: vec3<f32>,
    alb: vec3<f32>,
    roughness: f32,
) -> vec3<f32> {
    let count = min(u32(max(point_lights.params.x + 0.5, 0.0)), 24u);
    if count == 0u {
        return vec3<f32>(0.0);
    }
    let world_n = normalize(vec3<f32>(
        dot(cam.view_rot[0].xyz, view_n),
        dot(cam.view_rot[1].xyz, view_n),
        dot(cam.view_rot[2].xyz, view_n),
    ) + vec3<f32>(0.0, 1e-5, 0.0));
    let world_v = normalize(vec3<f32>(
        cam.view_rot[0].z,
        cam.view_rot[1].z,
        cam.view_rot[2].z,
    ) + vec3<f32>(0.0, 0.0, 1e-5));
    let diff_gain = point_lights.params.y;
    let spec_gain = point_lights.params.z * clamp(1.05 - roughness, 0.08, 1.0);
    let shininess = mix(10.0, 36.0, clamp(1.0 - roughness, 0.0, 1.0));

    var accum = vec3<f32>(0.0);
    for (var i = 0u; i < count; i = i + 1u) {
        let lp = point_lights.lights[i];
        let radius = max(lp.pos_radius.w, 0.1);
        let to_l = lp.pos_radius.xyz - world_pos;
        let dist2 = dot(to_l, to_l);
        if dist2 < radius * radius {
            let dist = sqrt(max(dist2, 1e-6));
            let ldir = to_l / dist;
            // Smooth C1 physically-windowed falloff (exact zero at radius)
            let ratio = dist / radius;
            let r2 = ratio * ratio;
            let win = clamp(1.0 - r2 * r2, 0.0, 1.0);
            let atten = (win * win) / (dist2 * 0.45 + 0.42);
            // Soft Guofeng wrap diffuse + gentle glossy rim highlight
            let wrap = clamp((dot(world_n, ldir) + 0.42) / 1.42, 0.0, 1.0);
            let hvec = normalize(ldir + world_v);
            let spec = pow(max(dot(world_n, hvec), 0.0), shininess) * spec_gain;
            let rad = lp.color_intensity.rgb * (lp.color_intensity.w * atten);
            accum = accum + (alb * (wrap * diff_gain) + vec3<f32>(spec)) * rad;
        }
    }
    return min(accum, vec3<f32>(1.15));
}

fn apply_distance_fog(col: vec3<f32>, world_pos: vec3<f32>) -> vec3<f32> {
    let fog_d = cam.fog_color_density.w;
    if fog_d <= 0.001 {
        return col;
    }
    let delta = world_pos.xz - cam.cam_target.xz;
    let dist = length(delta);
    let start_r = max(cam.cam_target.w * 1.48, 8.5);
    let end_r = start_r + 22.0;
    let f = smoothstep_f(start_r, end_r, dist) * fog_d;
    return mix(col, cam.fog_color_density.rgb, clamp(f, 0.0, 0.78));
}

fn bayer4x4(p: vec2<u32>) -> f32 {
    let idx = (p.y & 3u) * 4u + (p.x & 3u);
    var m = array<f32, 16>(
         0.0,  8.0,  2.0, 10.0,
        12.0,  4.0, 14.0,  6.0,
         3.0, 11.0,  1.0,  9.0,
        15.0,  7.0, 13.0,  5.0,
    );
    return (m[idx] + 0.5) / 16.0;
}

fn should_dither_occluder(world_pos: vec3<f32>, clip_xy: vec2<f32>) -> bool {
    if cam.cam_target.w < 4.2 {
        return false;
    }
    let dz = world_pos.z - cam.cam_target.z;
    let dx = abs(world_pos.x - cam.cam_target.x);
    let dy = world_pos.y - (cam.cam_target.y - 0.55);
    if dz > 0.48 && dz < 2.5 && dx < 0.95 && dy > 0.65 {
        let occ = (1.0 - smoothstep_f(0.32, 0.95, dx))
                * smoothstep_f(0.48, 0.95, dz)
                * (1.0 - smoothstep_f(1.85, 2.5, dz));
        if occ > 0.04 {
            let threshold = bayer4x4(vec2<u32>(u32(max(clip_xy.x, 0.0)), u32(max(clip_xy.y, 0.0))));
            return threshold < occ * 0.62;
        }
    }
    return false;
}
