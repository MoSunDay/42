// ==================== Zero-Bone Instanced Static VFX Fast Path (No BonePalette / Group 1) ====================

struct VfxInstanceIn {
    @location(5) model_c0: vec4<f32>,
    @location(6) model_c1: vec4<f32>,
    @location(7) model_c2: vec4<f32>,
    @location(8) model_c3: vec4<f32>,
    @location(9) dye_tint: vec4<f32>,
    @location(10) grade_rim: vec4<f32>,
    @location(11) shadow_and_phase: vec4<f32>,
};

@vertex
fn vs_vfx_instanced(in: VertexIn, inst: VfxInstanceIn) -> VertexOut {
    let shader_id = in.flags_and_bone & 0x0Fu;
    let model = mat4x4<f32>(inst.model_c0, inst.model_c1, inst.model_c2, inst.model_c3);

    if shader_id == 14u {
        let life = clamp(inst.shadow_and_phase.z, 0.0, 1.0);
        let boost = max(inst.shadow_and_phase.y, 0.4);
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
            let rad = (0.35 + speed_n * 1.15) * drag_t;
            px = ca * rad;
            pz = sa * rad;
            py = (0.55 + seed * 0.95) * life - 0.85 * life * life;
            sz = (0.11 + seed * 0.06) * (1.0 - life * 0.72) * boost;
        } else if mode < 1.5 {
            let swirl = dir_angle + life * (2.6 + seed * 1.4);
            let rad = (0.25 + speed_n * 0.92) * drag_t;
            px = cos(swirl) * rad;
            pz = sin(swirl) * rad;
            py = 0.15 + (0.65 + seed * 0.85) * life + sin(life * 9.0 + seed * 6.28) * 0.08;
            sz = (0.13 + seed * 0.06) * sin(clamp(life, 0.02, 0.98) * 3.14159) * boost;
        } else if mode < 2.5 {
            let jitter = sin(life * 46.0 + seed * 31.0) * 0.09;
            let rad = (0.28 + speed_n * 1.25) * pow(life, 0.65);
            px = ca * rad + jitter;
            pz = sa * rad - jitter;
            py = 0.12 + (0.45 + seed * 1.1) * life;
            let flicker = 0.65 + 0.55 * step(0.35, fract(life * 11.0 + seed));
            sz = (0.10 + seed * 0.06) * (1.0 - life * 0.68) * flicker * boost;
        } else if mode < 3.5 {
            let rad = (0.30 + speed_n * 1.05) * drag_t;
            px = ca * rad;
            pz = sa * rad;
            py = 0.35 + (0.50 + seed * 0.65) * life - 1.25 * life * life;
            sz = (0.12 + seed * 0.07) * (1.0 - life * 0.55) * boost;
        } else if mode < 4.5 {
            let rad = (0.45 + speed_n * 1.45) * pow(life, 0.72);
            px = ca * rad;
            pz = sa * rad;
            py = 0.20 + (seed - 0.35) * 0.85 * life;
            sz = (0.13 + seed * 0.05) * (1.0 - life * 0.78) * boost;
        } else {
            let swirl = dir_angle + life * 3.2;
            let rad = (0.22 + speed_n * 0.48) * (1.0 - life * 0.35);
            px = cos(swirl) * rad;
            pz = sin(swirl) * rad;
            py = 0.05 + (0.95 + seed * 0.95) * life;
            sz = (0.095 + seed * 0.05) * sin(clamp(life, 0.02, 0.98) * 3.14159) * boost;
        }

        let center_w = (model * vec4<f32>(px, max(py, -0.05), pz, 1.0)).xyz;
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
        out.inst_dye_tint = inst.dye_tint;
        out.inst_grade_rim = inst.grade_rim;
        out.inst_shadow_phase = inst.shadow_and_phase;
        out.uv = in.uv;
        out.view_tangent = vec4<f32>(1.0, 0.0, 0.0, 1.0);
        return out;
    }

    let world_pos4 = model * vec4<f32>(in.pos, 1.0);
    let world_nrm = (model * vec4<f32>(in.normal, 0.0)).xyz;
    let view_nrm = normalize((cam.view_rot * vec4<f32>(world_nrm, 0.0)).xyz + vec3<f32>(0.0, 0.0, 1e-6));

    var out: VertexOut;
    out.clip_pos = cam.view_proj * world_pos4;
    out.view_normal = view_nrm;
    out.albedo = in.color;
    out.mat_params = in.mat_params;
    out.flags = in.flags_and_bone & 0xFFu;
    out.world_pos = world_pos4.xyz;
    out.inst_dye_tint = inst.dye_tint;
    out.inst_grade_rim = inst.grade_rim;
    out.inst_shadow_phase = inst.shadow_and_phase;
    out.uv = in.uv;
    out.view_tangent = vec4<f32>(1.0, 0.0, 0.0, 1.0);
    return out;
}

@fragment
fn fs_vfx_instanced(in: VertexOut) -> @location(0) vec4<f32> {
    let shader_id = in.flags & 0x0Fu;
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
    return fs_shader_5_vfx_core(in, emissive, opacity);
}
