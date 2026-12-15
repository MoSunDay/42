// XianArtis · 42 Guofeng Dynamic UI FX Shader (egui-wgpu Paint Callback + 1/4-Res Backdrop Blur)
// 100% WebGPU & WebGL2 compatible (1 bind group, zero vertex buffers, 64-byte uniform struct).

struct UiFxUniform {
    // rect_px: [min_x, min_y, width, height] in physical pixels
    rect_px: vec4<f32>,
    // params: [mode_id (0=blur,1=sheen,2=ink_reveal,3=jade_ripple), time_sec, radius_px, progress]
    params: vec4<f32>,
    // tint: rgba base tint (e.g. frosted dark ink or sheen gold)
    tint: vec4<f32>,
    // accent: rgb accent color + w = screen_w_over_h / intensity packed; screen_px holds [w, h, intensity, blur_ready]
    accent: vec4<f32>,
    screen_px: vec4<f32>,
};

@group(0) @binding(0) var<uniform> fx: UiFxUniform;
@group(0) @binding(1) var backdrop_tex: texture_2d<f32>;
@group(0) @binding(2) var backdrop_samp: sampler;

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) local_uv: vec2<f32>,
};

// Full-viewport quad for egui-wgpu PaintCallback (viewport already set to callback rect!)
@vertex
fn vs_ui_fx(@builtin(vertex_index) vid: u32) -> VsOut {
    var pos = array<vec2<f32>, 6>(
        vec2<f32>(-1.0,  1.0),
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 1.0, -1.0),
        vec2<f32>(-1.0,  1.0),
        vec2<f32>( 1.0, -1.0),
        vec2<f32>( 1.0,  1.0),
    );
    var uv = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(1.0, 0.0),
    );
    var out: VsOut;
    out.clip_pos = vec4<f32>(pos[vid], 0.0, 1.0);
    out.local_uv = uv[vid];
    return out;
}

fn sdf_rounded_box(p: vec2<f32>, half_sz: vec2<f32>, r: f32) -> f32 {
    let rad = min(r, min(half_sz.x, half_sz.y));
    let q = abs(p) - (half_sz - vec2<f32>(rad, rad));
    return length(max(q, vec2<f32>(0.0, 0.0))) + min(max(q.x, q.y), 0.0) - rad;
}

fn hash21(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(123.34, 456.21));
    let d = dot(q, q + vec2<f32>(45.32, 45.32));
    return fract((q.x + d) * (q.y + d));
}

fn value_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash21(i + vec2<f32>(0.0, 0.0));
    let b = hash21(i + vec2<f32>(1.0, 0.0));
    let c = hash21(i + vec2<f32>(0.0, 1.0));
    let d = hash21(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

@fragment
fn fs_ui_fx(in: VsOut) -> @location(0) vec4<f32> {
    let rect_sz = max(fx.rect_px.zw, vec2<f32>(2.0, 2.0));
    let local_px = (in.local_uv - vec2<f32>(0.5, 0.5)) * rect_sz;
    let half_sz = rect_sz * 0.5;
    let d_sdf = sdf_rounded_box(local_px, half_sz - vec2<f32>(1.0, 1.0), fx.params.z);
    let aa_mask = clamp(0.65 - d_sdf, 0.0, 1.3) / 1.3;
    if aa_mask <= 0.001 {
        discard;
    }

    let mode = u32(fx.params.x + 0.5);
    let t = fx.params.y;
    let progress = clamp(fx.params.w, 0.0, 1.0);
    let intensity = fx.screen_px.z;
    let screen_sz = max(fx.screen_px.xy, vec2<f32>(1.0, 1.0));
    let screen_uv = clamp((fx.rect_px.xy + in.local_uv * rect_sz) / screen_sz, vec2<f32>(0.002), vec2<f32>(0.998));

    // Mode 0: Real 1/4-res Frosted Guofeng Backdrop Blur + Xuan-paper micro-grain + gilt rim
    if mode == 0u {
        let texel = vec2<f32>(2.2, 2.2) / screen_sz;
        var blurred = textureSample(backdrop_tex, backdrop_samp, screen_uv).rgb * 0.36;
        blurred += textureSample(backdrop_tex, backdrop_samp, clamp(screen_uv + vec2<f32>( texel.x,  texel.y), vec2<f32>(0.002), vec2<f32>(0.998))).rgb * 0.16;
        blurred += textureSample(backdrop_tex, backdrop_samp, clamp(screen_uv + vec2<f32>(-texel.x,  texel.y), vec2<f32>(0.002), vec2<f32>(0.998))).rgb * 0.16;
        blurred += textureSample(backdrop_tex, backdrop_samp, clamp(screen_uv + vec2<f32>( texel.x, -texel.y), vec2<f32>(0.002), vec2<f32>(0.998))).rgb * 0.16;
        blurred += textureSample(backdrop_tex, backdrop_samp, clamp(screen_uv + vec2<f32>(-texel.x, -texel.y), vec2<f32>(0.002), vec2<f32>(0.998))).rgb * 0.16;

        let grain = (value_noise(in.local_uv * rect_sz * 0.18) - 0.5) * 0.032;
        let tinted = mix(blurred, fx.tint.rgb, clamp(fx.tint.a, 0.25, 0.92)) + vec3<f32>(grain);
        let rim = smoothstep(-2.4, -0.2, d_sdf) * (1.0 - smoothstep(-0.2, 1.0, d_sdf));
        let top_sheen = pow(max(1.0 - in.local_uv.y * 2.2, 0.0), 2.0) * 0.08 * intensity;
        let col = clamp(tinted + fx.accent.rgb * (rim * 0.42 * intensity + top_sheen), vec3<f32>(0.0), vec3<f32>(1.0));
        let out_a = clamp((0.74 + 0.24 * fx.tint.a) * progress, 0.0, 0.98) * aa_mask;
        return vec4<f32>(col, out_a);
    }

    // Mode 1: 45-degree Periodic Flowing Gold Sheen Sweep (3.5s cycle) + subtle breathing border
    if mode == 1u {
        let cycle = fract(t / 3.5);
        // Active sweep occupies 0.00..0.34 of each 3.5s period (restrained, noble cadence)
        let sweep_pos = -0.45 + (cycle / 0.34) * 2.15;
        let sweep_active = step(cycle, 0.34);
        let diag = in.local_uv.x * 0.78 + in.local_uv.y * 0.42;
        let dist_band = abs(diag - sweep_pos);
        let main_beam = exp(-(dist_band * dist_band) / 0.011) * sweep_active;
        let thin_glint = exp(-((dist_band - 0.055) * (dist_band - 0.055)) / 0.0022) * sweep_active * 0.55;
        let breath = (0.55 + 0.45 * sin(t * 2.4)) * smoothstep(-3.0, -0.3, d_sdf) * 0.35;
        let energy = clamp((main_beam * 0.72 + thin_glint + breath) * intensity, 0.0, 0.85);
        let col = mix(fx.tint.rgb, fx.accent.rgb, clamp(main_beam + 0.25, 0.0, 1.0));
        return vec4<f32>(col, energy * aa_mask);
    }

    // Mode 2: Guofeng Ink-Wash Noise Edge Reveal (Modal/Scroll Unfurl)
    if mode == 2u {
        let n1 = value_noise(in.local_uv * vec2<f32>(9.0, 6.0));
        let n2 = value_noise(in.local_uv * vec2<f32>(22.0, 16.0)) * 0.45;
        let ink_noise = (n1 + n2) / 1.45;
        let horiz_dist = abs(in.local_uv.x - 0.5) * 2.0;
        let threshold = progress * 1.32 - 0.16;
        let edge_val = horiz_dist + (ink_noise - 0.5) * 0.26;
        let reveal_mask = 1.0 - smoothstep(threshold - 0.10, threshold + 0.04, edge_val);
        let fringe = smoothstep(threshold - 0.12, threshold - 0.02, edge_val) * reveal_mask;
        let col = mix(fx.tint.rgb, fx.accent.rgb, fringe * 0.65);
        let alpha = reveal_mask * fx.tint.a * aa_mask * intensity;
        return vec4<f32>(col, clamp(alpha, 0.0, 0.96));
    }

    // Mode 3: Carved-Jade Concentric Shimmer Ripple (Active selection / Click pulse)
    let center_d = length((in.local_uv - vec2<f32>(0.5, 0.5)) * vec2<f32>(rect_sz.x / max(rect_sz.y, 1.0), 1.0));
    let ring_r = progress * 0.85;
    let ring = exp(-((center_d - ring_r) * (center_d - ring_r)) / 0.008) * (1.0 - progress);
    let edge_glow = smoothstep(-4.0, -0.2, d_sdf) * (0.28 + 0.22 * sin(t * 3.1));
    let alpha = clamp((ring * 0.72 + edge_glow) * intensity, 0.0, 0.80) * aa_mask;
    let col = mix(fx.tint.rgb, fx.accent.rgb, clamp(ring + 0.2, 0.0, 1.0));
    return vec4<f32>(col, alpha);
}

// 9-tap soft Kawase 1/4-resolution downsample blur pass for real-time scene backdrop capture
@fragment
fn fs_backdrop_blur(in: VsOut) -> @location(0) vec4<f32> {
    let texel = vec2<f32>(1.5, 1.5) / max(fx.screen_px.xy, vec2<f32>(1.0, 1.0));
    let uv = in.local_uv;
    var acc = textureSample(backdrop_tex, backdrop_samp, uv).rgb * 0.24;
    acc += textureSample(backdrop_tex, backdrop_samp, clamp(uv + vec2<f32>( texel.x,  0.0), vec2<f32>(0.0), vec2<f32>(1.0))).rgb * 0.11;
    acc += textureSample(backdrop_tex, backdrop_samp, clamp(uv + vec2<f32>(-texel.x,  0.0), vec2<f32>(0.0), vec2<f32>(1.0))).rgb * 0.11;
    acc += textureSample(backdrop_tex, backdrop_samp, clamp(uv + vec2<f32>( 0.0,  texel.y), vec2<f32>(0.0), vec2<f32>(1.0))).rgb * 0.11;
    acc += textureSample(backdrop_tex, backdrop_samp, clamp(uv + vec2<f32>( 0.0, -texel.y), vec2<f32>(0.0), vec2<f32>(1.0))).rgb * 0.11;
    acc += textureSample(backdrop_tex, backdrop_samp, clamp(uv + vec2<f32>( texel.x,  texel.y), vec2<f32>(0.0), vec2<f32>(1.0))).rgb * 0.08;
    acc += textureSample(backdrop_tex, backdrop_samp, clamp(uv + vec2<f32>(-texel.x,  texel.y), vec2<f32>(0.0), vec2<f32>(1.0))).rgb * 0.08;
    acc += textureSample(backdrop_tex, backdrop_samp, clamp(uv + vec2<f32>( texel.x, -texel.y), vec2<f32>(0.0), vec2<f32>(1.0))).rgb * 0.08;
    acc += textureSample(backdrop_tex, backdrop_samp, clamp(uv + vec2<f32>(-texel.x, -texel.y), vec2<f32>(0.0), vec2<f32>(1.0))).rgb * 0.08;
    return vec4<f32>(acc, 1.0);
}
