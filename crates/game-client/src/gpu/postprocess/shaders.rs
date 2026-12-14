//! WGSL fullscreen post-processing shaders for 4-level Dual Kawase Bloom,
//! Guofeng-softened ACES tone mapping, and true screen-space UV vignette.

/// Shared 4-level Dual Kawase Bloom pass shader (prefilter + downsample + upsample).
pub const POSTPROCESS_BLOOM_WGSL: &str = r#"
struct PostProcessUniform {
    // x = bloom_threshold, y = bloom_knee, z = bloom_strength, w = vignette_strength
    params0: vec4<f32>,
    // x = exposure, y = bloom_scatter, z = kawase_offset, w = hdr_enabled (1.0 / 0.0)
    params1: vec4<f32>,
    // x = chromatic_px, y = radial_blur, z = impact_flash_alpha, w = impact_flash_style (0=Ink, 1=Gold)
    params2: vec4<f32>,
    // rgb = vignette/tint color, w = time_sec
    tint_color: vec4<f32>,
    // xy = focus_uv, z = viewport_w, w = viewport_h
    screen_focus: vec4<f32>,
    // Up to 4 concurrent radial shockwaves: xy = center_uv, z = radius, w = distortion_strength
    shockwaves: array<vec4<f32>, 4>,
    // Ring width for each of the 4 shockwave slots
    shockwave_widths: vec4<f32>,
    // x = lut_strength, y = paper_grain_strength
    color_grade_params: vec4<f32>,
};

@group(0) @binding(0) var<uniform> pp: PostProcessUniform;
@group(0) @binding(1) var src_tex: texture_2d<f32>;
@group(0) @binding(2) var linear_sampler: sampler;

struct FsVertOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_fullscreen(@builtin(vertex_index) vid: u32) -> FsVertOut {
    let x = f32((vid & 1u) << 2u) - 1.0;
    let y = f32((vid & 2u) << 1u) - 1.0;
    var out: FsVertOut;
    out.clip_pos = vec4<f32>(x, y, 0.0, 1.0);
    out.uv = vec2<f32>(x * 0.5 + 0.5, 0.5 - y * 0.5);
    return out;
}

fn karis_weight(c: vec3<f32>) -> f32 {
    let luma = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
    return 1.0 / (1.0 + luma);
}

fn selective_bloom_extract(rgb: vec3<f32>, threshold: f32, knee: f32, is_hdr: f32) -> vec3<f32> {
    // Energy-conserving firefly clamp
    let safe = clamp(rgb, vec3<f32>(0.0), vec3<f32>(4.5));
    let br = max(max(safe.r, safe.g), safe.b);
    let lo = min(min(safe.r, safe.g), safe.b);
    let soft = clamp(br - threshold + knee, 0.0, 2.0 * knee);
    let soft_contrib = (soft * soft) / max(4.0 * knee, 1e-4);
    let contrib = max(soft_contrib, br - threshold) / max(br, 1e-4);
    var extracted = safe * max(contrib, 0.0);
    if is_hdr < 0.5 {
        // WebGL2/LDR selectivity: spare desaturated white robes/stone while blooming vivid emissives
        let sat = (br - lo) / max(br, 1e-4);
        let sat_gate = clamp((sat - 0.10) / 0.20, 0.0, 1.0);
        let peak_gate = clamp((br - 0.95) / 0.045, 0.0, 1.0);
        extracted = extracted * clamp(sat_gate * 0.95 + peak_gate * 0.65, 0.0, 1.0);
    }
    return extracted;
}

// Pass A: Selective Emissive Extraction + Karis-Average 5-tap anti-flicker Dual Kawase downsample
@fragment
fn fs_bloom_prefilter(in: FsVertOut) -> @location(0) vec4<f32> {
    let dims = max(vec2<f32>(textureDimensions(src_tex)), vec2<f32>(1.0));
    let halfpixel = (vec2<f32>(0.5) / dims) * max(pp.params1.z, 0.5);
    let thr = pp.params0.x;
    let knee = max(pp.params0.y, 0.05);
    let is_hdr = pp.params1.w;

    let c0 = selective_bloom_extract(textureSample(src_tex, linear_sampler, in.uv).rgb, thr, knee, is_hdr);
    let c1 = selective_bloom_extract(textureSample(src_tex, linear_sampler, in.uv + vec2<f32>(-halfpixel.x, -halfpixel.y)).rgb, thr, knee, is_hdr);
    let c2 = selective_bloom_extract(textureSample(src_tex, linear_sampler, in.uv + vec2<f32>( halfpixel.x,  halfpixel.y)).rgb, thr, knee, is_hdr);
    let c3 = selective_bloom_extract(textureSample(src_tex, linear_sampler, in.uv + vec2<f32>( halfpixel.x, -halfpixel.y)).rgb, thr, knee, is_hdr);
    let c4 = selective_bloom_extract(textureSample(src_tex, linear_sampler, in.uv + vec2<f32>(-halfpixel.x,  halfpixel.y)).rgb, thr, knee, is_hdr);

    let w0 = karis_weight(c0) * 0.5;
    let w1 = karis_weight(c1) * 0.125;
    let w2 = karis_weight(c2) * 0.125;
    let w3 = karis_weight(c3) * 0.125;
    let w4 = karis_weight(c4) * 0.125;
    let w_sum = max(w0 + w1 + w2 + w3 + w4, 1e-4);
    let avg = (c0 * w0 + c1 * w1 + c2 * w2 + c3 * w3 + c4 * w4) / w_sum;
    return vec4<f32>(avg, 1.0);
}

// Pass B: Dual Kawase 5-tap downsample (1/2 -> 1/4 -> 1/8 -> 1/16)
@fragment
fn fs_bloom_downsample(in: FsVertOut) -> @location(0) vec4<f32> {
    let dims = max(vec2<f32>(textureDimensions(src_tex)), vec2<f32>(1.0));
    let halfpixel = (vec2<f32>(0.5) / dims) * max(pp.params1.z, 0.5);

    let c0 = textureSample(src_tex, linear_sampler, in.uv).rgb;
    let c1 = textureSample(src_tex, linear_sampler, in.uv + vec2<f32>(-halfpixel.x, -halfpixel.y)).rgb;
    let c2 = textureSample(src_tex, linear_sampler, in.uv + vec2<f32>( halfpixel.x,  halfpixel.y)).rgb;
    let c3 = textureSample(src_tex, linear_sampler, in.uv + vec2<f32>( halfpixel.x, -halfpixel.y)).rgb;
    let c4 = textureSample(src_tex, linear_sampler, in.uv + vec2<f32>(-halfpixel.x,  halfpixel.y)).rgb;

    let sum = c0 * 0.5 + (c1 + c2 + c3 + c4) * 0.125;
    return vec4<f32>(sum, 1.0);
}

// Pass C: Dual Kawase 8-tap upsample (additive blend onto higher-res mip)
@fragment
fn fs_bloom_upsample(in: FsVertOut) -> @location(0) vec4<f32> {
    let dims = max(vec2<f32>(textureDimensions(src_tex)), vec2<f32>(1.0));
    let hp = (vec2<f32>(0.5) / dims) * max(pp.params1.z, 0.5);

    let s0 = textureSample(src_tex, linear_sampler, in.uv + vec2<f32>(-hp.x * 2.0, 0.0)).rgb;
    let s1 = textureSample(src_tex, linear_sampler, in.uv + vec2<f32>(-hp.x,  hp.y)).rgb * 2.0;
    let s2 = textureSample(src_tex, linear_sampler, in.uv + vec2<f32>(0.0,  hp.y * 2.0)).rgb;
    let s3 = textureSample(src_tex, linear_sampler, in.uv + vec2<f32>( hp.x,  hp.y)).rgb * 2.0;
    let s4 = textureSample(src_tex, linear_sampler, in.uv + vec2<f32>( hp.x * 2.0, 0.0)).rgb;
    let s5 = textureSample(src_tex, linear_sampler, in.uv + vec2<f32>( hp.x, -hp.y)).rgb * 2.0;
    let s6 = textureSample(src_tex, linear_sampler, in.uv + vec2<f32>(0.0, -hp.y * 2.0)).rgb;
    let s7 = textureSample(src_tex, linear_sampler, in.uv + vec2<f32>(-hp.x, -hp.y)).rgb * 2.0;

    let blurred = (s0 + s1 + s2 + s3 + s4 + s5 + s6 + s7) / 12.0;
    let scatter = clamp(pp.params1.y, 0.2, 1.25);
    return vec4<f32>(blurred * scatter, 1.0);
}
"#;

/// Final HDR composite shader: combines scene HDR + Kawase Bloom, applies
/// Guofeng-softened ACES tone mapping (preserving crisp cel/jade/gold hues & dark ink outlines),
/// and renders true screen-space UV vignette over terrain, sky, characters, and VFX.
pub const POSTPROCESS_COMPOSITE_WGSL: &str = r#"
struct PostProcessUniform {
    // x = bloom_threshold, y = bloom_knee, z = bloom_strength, w = vignette_strength
    params0: vec4<f32>,
    // x = exposure, y = bloom_scatter, z = kawase_offset, w = hdr_enabled (1.0 / 0.0)
    params1: vec4<f32>,
    // x = chromatic_px, y = radial_blur, z = impact_flash_alpha, w = impact_flash_style (0=Ink, 1=Gold)
    params2: vec4<f32>,
    // rgb = vignette/tint color, w = time_sec
    tint_color: vec4<f32>,
    // xy = focus_uv, z = viewport_w, w = viewport_h
    screen_focus: vec4<f32>,
    // Up to 4 concurrent radial shockwaves: xy = center_uv, z = radius, w = distortion_strength
    shockwaves: array<vec4<f32>, 4>,
    // Ring width for each of the 4 shockwave slots
    shockwave_widths: vec4<f32>,
    // x = lut_strength, y = paper_grain_strength
    color_grade_params: vec4<f32>,
};

@group(0) @binding(0) var<uniform> pp: PostProcessUniform;
@group(0) @binding(1) var scene_tex: texture_2d<f32>;
@group(0) @binding(2) var bloom_tex: texture_2d<f32>;
@group(0) @binding(3) var linear_sampler: sampler;
@group(0) @binding(4) var lut_tex: texture_2d<f32>;

struct FsVertOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_fullscreen(@builtin(vertex_index) vid: u32) -> FsVertOut {
    let x = f32((vid & 1u) << 2u) - 1.0;
    let y = f32((vid & 2u) << 1u) - 1.0;
    var out: FsVertOut;
    out.clip_pos = vec4<f32>(x, y, 0.0, 1.0);
    out.uv = vec2<f32>(x * 0.5 + 0.5, 0.5 - y * 0.5);
    return out;
}

// Trilinear lookup into a 16x16x16 (256x16 2D-Strip) Guofeng Biome Color Grading LUT.
fn sample_lut_256x16(rgb: vec3<f32>) -> vec3<f32> {
    let c = clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0));
    let b_scaled = c.b * 15.0;
    let slice0 = floor(b_scaled);
    let slice1 = min(slice0 + 1.0, 15.0);
    let frac_b = b_scaled - slice0;
    let u_in_slice = (c.r * 15.0 + 0.5) / 16.0;
    let v = (c.g * 15.0 + 0.5) / 16.0;
    let u0 = (slice0 + u_in_slice) / 16.0;
    let u1 = (slice1 + u_in_slice) / 16.0;
    let s0 = textureSampleLevel(lut_tex, linear_sampler, vec2<f32>(u0, v), 0.0).rgb;
    let s1 = textureSampleLevel(lut_tex, linear_sampler, vec2<f32>(u1, v), 0.0).rgb;
    return mix(s0, s1, frac_b);
}

fn xuan_paper_grain(uv: vec2<f32>, dims: vec2<f32>) -> f32 {
    let p = uv * dims * 0.5;
    let h1 = fract(sin(dot(floor(p), vec2<f32>(127.1, 311.7))) * 43758.5453);
    let fiber = sin(p.x * 0.65 + h1 * 6.28318) * cos(p.y * 0.42 - h1 * 4.1);
    return (h1 - 0.5) * 0.65 + fiber * 0.35;
}

fn smoothstep_f(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = clamp((x - edge0) / max(edge1 - edge0, 1e-5), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

fn aces_narkowicz(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

// Guofeng-softened ACES tone mapper:
// - Strictly preserves cel-shaded albedos, jade/gold/indigo hues & crisp ink outlines below 0.78
// - C1-smooth highlight rolloff above 0.78 blended with filmic ACES & warm-ivory incandescence
//   for intense HDR VFX cores (1.2..4.5) so glows never band or clip into flat plastic white.
fn guofeng_aces_tonemap(hdr: vec3<f32>) -> vec3<f32> {
    let x = max(hdr, vec3<f32>(0.0));
    let peak = max(max(x.r, x.g), x.b);
    if peak <= 0.78 {
        return x;
    }
    let u = (peak - 0.78) / 0.22;
    let compressed_peak = 0.78 + 0.22 * (u * (1.0 + 0.35 * u)) / (1.0 + u + 0.35 * u * u);
    let hue_preserved = x * (compressed_peak / peak);

    // Hue-preserving Guofeng highlight rolloff: retains rich jade/azure/gold/violet pigment saturation
    let aces_col = aces_narkowicz(x * 0.92);
    let aces_blend = smoothstep_f(0.95, 2.8, peak) * 0.22;
    var mapped = mix(hue_preserved, aces_col, aces_blend);

    let core_white = clamp((peak - 1.55) / 3.4, 0.0, 0.36);
    let ivory_core = vec3<f32>(1.0, 0.985, 0.95) * compressed_peak;
    mapped = mix(mapped, ivory_core, core_white * core_white);
    return clamp(mapped, vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fs_composite(in: FsVertOut) -> @location(0) vec4<f32> {
    let vp_w = max(pp.screen_focus.z, 1.0);
    let vp_h = max(pp.screen_focus.w, 1.0);
    let aspect = vp_w / vp_h;

    // 1. Up to 4 concurrent aspect-corrected radial shockwave air-refraction rings
    var uv_offset = vec2<f32>(0.0, 0.0);
    var shock_crest_glint = 0.0;
    for (var i = 0u; i < 4u; i = i + 1u) {
        let sw = pp.shockwaves[i];
        let strength = sw.w;
        if strength > 0.0001 {
            let ring_w = max(pp.shockwave_widths[i], 0.015);
            let delta = in.uv - sw.xy;
            let aspect_delta = vec2<f32>(delta.x * aspect, delta.y);
            let dist = length(aspect_delta);
            let band = abs(dist - sw.z);
            if band < ring_w {
                let norm_b = band / ring_w;
                let ring = 0.5 + 0.5 * cos(norm_b * 3.14159265);
                let ring2 = ring * ring;
                let dir = aspect_delta / max(dist, 1e-4);
                let disp = vec2<f32>(dir.x / aspect, dir.y) * (ring2 * strength);
                uv_offset = uv_offset - disp;
                shock_crest_glint = shock_crest_glint + ring2 * strength * 4.2;
            }
        }
    }
    let base_uv = clamp(in.uv + uv_offset, vec2<f32>(0.001), vec2<f32>(0.999));

    // 2. Scene sampling with optional damped radial RGB chromatic aberration & focal radial micro-blur
    let scene_center = textureSampleLevel(scene_tex, linear_sampler, base_uv, 0.0);
    var hdr = max(scene_center.rgb, vec3<f32>(0.0));

    let chroma_px = clamp(pp.params2.x, 0.0, 8.0);
    let rad_blur = clamp(pp.params2.y, 0.0, 0.03);
    if chroma_px > 0.05 || rad_blur > 0.0002 {
        let from_focus = base_uv - pp.screen_focus.xy;
        let focus_dist = length(from_focus);
        let radial_dir = from_focus / max(focus_dist, 1e-4);
        if chroma_px > 0.05 {
            let px_uv = vec2<f32>(1.0 / vp_w, 1.0 / vp_h);
            let edge_gain = 0.35 + 0.85 * clamp(focus_dist * 1.4, 0.0, 1.0);
            let chroma_off = radial_dir * (chroma_px * edge_gain) * px_uv;
            let uv_r = clamp(base_uv + chroma_off, vec2<f32>(0.001), vec2<f32>(0.999));
            let uv_b = clamp(base_uv - chroma_off, vec2<f32>(0.001), vec2<f32>(0.999));
            let r_s = max(textureSampleLevel(scene_tex, linear_sampler, uv_r, 0.0).r, 0.0);
            let b_s = max(textureSampleLevel(scene_tex, linear_sampler, uv_b, 0.0).b, 0.0);
            hdr = vec3<f32>(r_s, hdr.g, b_s);
        }
        if rad_blur > 0.0002 {
            let step_uv = from_focus * rad_blur;
            let b1 = max(textureSampleLevel(scene_tex, linear_sampler, clamp(base_uv - step_uv * 0.5, vec2<f32>(0.001), vec2<f32>(0.999)), 0.0).rgb, vec3<f32>(0.0));
            let b2 = max(textureSampleLevel(scene_tex, linear_sampler, clamp(base_uv - step_uv, vec2<f32>(0.001), vec2<f32>(0.999)), 0.0).rgb, vec3<f32>(0.0));
            hdr = hdr * 0.54 + b1 * 0.28 + b2 * 0.18;
        }
    }

    // Subtle refraction wave crest highlight along shockwave rim
    if shock_crest_glint > 0.001 {
        hdr = hdr + vec3<f32>(0.85, 0.94, 1.0) * min(shock_crest_glint, 0.22);
    }

    // 3. Add energy-conserving Selective Kawase Bloom (capped to prevent 10v10 stacked white-out)
    let bloom_strength = max(pp.params0.z, 0.0);
    if bloom_strength > 0.0001 {
        let raw_bloom = max(textureSampleLevel(bloom_tex, linear_sampler, base_uv, 0.0).rgb, vec3<f32>(0.0));
        let safe_bloom = min(raw_bloom / (vec3<f32>(1.0) + raw_bloom * 0.52), vec3<f32>(0.85));
        hdr = hdr + safe_bloom * bloom_strength;
    }

    let exposure = max(pp.params1.x, 0.05);
    var col = guofeng_aces_tonemap(hdr * exposure);

    // 3.5 Biome 3D LUT Color Grading + Optional Subtle Xuan-Paper Fibrous Grain
    let lut_w = clamp(pp.color_grade_params.x, 0.0, 1.0);
    if lut_w > 0.001 {
        let graded = sample_lut_256x16(col);
        col = mix(col, graded, lut_w);
    }
    let grain_w = clamp(pp.color_grade_params.y, 0.0, 0.15);
    if grain_w > 0.0005 {
        let luma_g = dot(col, vec3<f32>(0.299, 0.587, 0.114));
        let mid_mask = smoothstep_f(0.06, 0.32, luma_g) * (1.0 - smoothstep_f(0.76, 0.98, luma_g));
        let g_val = xuan_paper_grain(in.uv, vec2<f32>(vp_w, vp_h));
        col = clamp(col + vec3<f32>(g_val * grain_w * 0.08 * mid_mask), vec3<f32>(0.0), vec3<f32>(1.0));
    }

    // 4. True screen-space UV vignette + center focus lift (affects sky, arena, characters & VFX evenly)
    let vig_strength = clamp(pp.params0.w, 0.0, 0.65);
    if vig_strength > 0.001 {
        let centered = in.uv - vec2<f32>(0.5, 0.5);
        let dist = length(centered * vec2<f32>(1.18, 1.06));
        let focus_lift = (1.0 - smoothstep_f(0.0, 0.44, dist)) * min(vig_strength, 0.45) * 0.10;
        let vig = smoothstep_f(0.32, 0.84, dist) * vig_strength;
        col = clamp(col * (1.0 + focus_lift), vec3<f32>(0.0), vec3<f32>(1.0));
        col = mix(col, pp.tint_color.rgb, vig);
    }

    // 5. 1-2 frame Guofeng Ink-Paper or Dark-Gold Impact Frame (zero ghosting when flash_alpha == 0)
    let flash_alpha = clamp(pp.params2.z, 0.0, 1.0);
    if flash_alpha > 0.001 {
        let luma = dot(col, vec3<f32>(0.299, 0.587, 0.114));
        let ink_split = smoothstep_f(0.27, 0.43, luma);
        var dark_tone = vec3<f32>(0.04, 0.04, 0.07);
        var light_tone = vec3<f32>(0.97, 0.94, 0.87);
        if pp.params2.w > 0.5 {
            dark_tone = vec3<f32>(0.06, 0.04, 0.07);
            light_tone = vec3<f32>(1.0, 0.82, 0.30);
        }
        let impact_col = mix(dark_tone, light_tone, ink_split);
        col = mix(col, impact_col, flash_alpha * 0.90);
    }

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), clamp(scene_center.a, 0.0, 1.0));
}

// Premultiplied alpha-over composite preserving a pre-painted painterly backdrop on output_view.
@fragment
fn fs_composite_over(in: FsVertOut) -> @location(0) vec4<f32> {
    let scene_center = textureSampleLevel(scene_tex, linear_sampler, in.uv, 0.0);
    let a = clamp(scene_center.a, 0.0, 1.0);
    let exposure = max(pp.params1.x, 0.05);
    let bloom_strength = max(pp.params0.z, 0.0);
    var bloom = vec3<f32>(0.0);
    if bloom_strength > 0.0001 {
        let raw_b = max(textureSampleLevel(bloom_tex, linear_sampler, in.uv, 0.0).rgb, vec3<f32>(0.0));
        bloom = min(raw_b / (vec3<f32>(1.0) + raw_b * 0.52), vec3<f32>(0.85));
    }

    var straight_rgb = vec3<f32>(0.0);
    if a > 0.001 {
        straight_rgb = max(scene_center.rgb, vec3<f32>(0.0)) / a;
    }
    let col_lit = guofeng_aces_tonemap((straight_rgb + bloom * bloom_strength) * exposure);
    let halo = guofeng_aces_tonemap(bloom * bloom_strength * exposure * 0.36) * (1.0 - a);
    let premul = clamp(col_lit * a + halo, vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(premul, a);
}
"#;
