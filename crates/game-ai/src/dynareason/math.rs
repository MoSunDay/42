//! High-speed pure-Rust (runtime-dispatched AVX2+FMA with portable safe fallback) neural math
//! primitives matching PyTorch `dynareason/core/*` & `nvllm-dynareason` bit-for-bit (`< 1e-5` FP32).

use crate::dynareason::codec::{EncCfg, ModelCfg, SYM_DIM};
use crate::dynareason::weights::LoadedCoreParams;

const FOURIER_FREQS: [f32; 5] = [0.25, 0.5, 1.0, 2.0, 4.0];

#[inline(always)]
pub fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x).exp())
}

#[inline(always)]
pub fn silu(x: f32) -> f32 {
    x / (1.0 + (-x).exp())
}

#[inline(always)]
pub fn softplus(x: f32) -> f32 {
    if x > 20.0 {
        x
    } else if x < -20.0 {
        x.exp()
    } else {
        x.max(0.0) + (-x.abs()).exp().ln_1p()
    }
}

/// Exact `erf(x)` via Abramowitz & Stegun 7.1.26 in fast `f32` (max error `< 1.5e-7`).
#[inline(always)]
pub fn erff_exact(x: f32) -> f32 {
    let s = if x < 0.0 { -1.0f32 } else { 1.0f32 };
    let ax = x.abs();
    let t = 1.0f32 / (1.0f32 + 0.3275911f32 * ax);
    let poly = (((((1.0614054f32 * t - 1.453152f32) * t) + 1.4214138f32) * t - 0.28449672f32) * t
        + 0.2548296f32)
        * t;
    s * (1.0f32 - poly * (-ax * ax).exp())
}

#[inline(always)]
pub fn gelu_erf(x: f32) -> f32 {
    0.5 * x * (1.0 + erff_exact(x * std::f32::consts::FRAC_1_SQRT_2))
}

#[inline(always)]
pub fn signed_log1p(x: f32) -> f32 {
    x.signum() * x.abs().ln_1p()
}

pub use crate::dynareason::gemm::sgemm_nt;

pub fn linear_alloc(a: &[f32], m: usize, core: &LoadedCoreParams, w_name: &str, b_name: Option<&str>) -> Result<Vec<f32>, String> {
    let wp = core.get(w_name)?;
    let (n, k) = (wp.shape[0], wp.shape[1]);
    let bp = match b_name {
        Some(bn) => Some(core.get(bn)?.data.as_slice()),
        None => None,
    };
    let mut out = vec![0.0f32; m * n];
    sgemm_nt(a, &wp.data, bp, m, k, n, &mut out);
    Ok(out)
}

/// Row-wise RMSNorm (`eps = 1e-6`).
pub fn rms_norm_rows(x: &[f32], rows: usize, d: usize, w: &[f32], out: &mut [f32]) {
    for r in 0..rows {
        let base = r * d;
        let xr = &x[base..base + d];
        let mut ss = 0.0f32;
        for &v in xr {
            ss += v * v;
        }
        let inv = 1.0f32 / (ss / d as f32 + 1e-6).sqrt();
        let or = &mut out[base..base + d];
        for j in 0..d {
            or[j] = xr[j] * inv * w[j];
        }
    }
}

/// Multi-Scale Tanh + Dyadic Fourier numeric encoder (`[rows, f] -> [rows, f*(6+2*nf)]`).
pub fn encode_numeric_flat(vals: &[f32], num_freqs: usize) -> Vec<f32> {
    let per_s = 6 + 2 * num_freqs;
    let mut freqs = [0.0f32; 8];
    for (i, fr) in freqs.iter_mut().enumerate().take(num_freqs) {
        *fr = if i < FOURIER_FREQS.len() { FOURIER_FREQS[i] } else { 0.25 * (2.0f32).powi(i as i32) };
    }
    let mut out = Vec::with_capacity(vals.len() * per_s);
    for &x in vals {
        let sl = signed_log1p(x);
        out.push(sl * 0.125);
        out.push(x.tanh());
        out.push((x * 0.1).tanh());
        out.push((x * 0.01).tanh());
        out.push((x * 0.001).tanh());
        out.push((x * 0.0001).tanh());
        for &fr in &freqs[..num_freqs] { out.push((sl * fr).sin()); }
        for &fr in &freqs[..num_freqs] { out.push((sl * fr).cos()); }
    }
    out
}

fn encode_factorized(
    prefix: &str,
    sym_cat: &[f32],
    nums: &[f32],
    rows: usize,
    cfg: &EncCfg,
    core: &LoadedCoreParams,
) -> Result<Vec<f32>, String> {
    let slog: Vec<f32> = nums.iter().map(|&x| signed_log1p(x) * 0.125).collect();
    let mut lh = linear_alloc(&slog, rows, core, &format!("enc.{prefix}log.w1"), Some(&format!("enc.{prefix}log.b1")))?;
    for v in &mut lh { *v = gelu_erf(*v); }
    let log2 = linear_alloc(&lh, rows, core, &format!("enc.{prefix}log.w2"), Some(&format!("enc.{prefix}log.b2")))?;
    let mut out: Vec<f32> = lh.iter().zip(&log2).map(|(a, b)| a + b).collect();

    let four_feat = encode_numeric_flat(nums, cfg.num_freqs);
    let mut fh = linear_alloc(&four_feat, rows, core, &format!("enc.{prefix}four.w1"), Some(&format!("enc.{prefix}four.b1")))?;
    for v in &mut fh { *v = gelu_erf(*v); }
    let four_out = linear_alloc(&fh, rows, core, &format!("enc.{prefix}four.w2"), Some(&format!("enc.{prefix}four.b2")))?;
    let sym_out = linear_alloc(sym_cat, rows, core, &format!("enc.{prefix}sym.w"), Some(&format!("enc.{prefix}sym.b")))?;

    let fg = core.get(&format!("enc.{prefix}four.gate"))?.data[0].tanh();
    let ss = core.get(&format!("enc.{prefix}sym.scale"))?.data[0].tanh();
    for i in 0..out.len() {
        out[i] += four_out[i] * fg + sym_out[i] * ss;
    }
    Ok(out)
}

pub fn encode_entity_tokens(
    ent_sym: &[f32], // [N, 24]
    ent_tag: &[f32], // [N, 24]
    ent_num: &[f32], // [N, 16]
    n_ent: usize,
    cfg: &EncCfg,
    core: &LoadedCoreParams,
) -> Result<Vec<f32>, String> {
    let mut sym_cat = Vec::with_capacity(n_ent * 2 * SYM_DIM);
    for i in 0..n_ent {
        sym_cat.extend_from_slice(&ent_sym[i * SYM_DIM..(i + 1) * SYM_DIM]);
        sym_cat.extend_from_slice(&ent_tag[i * SYM_DIM..(i + 1) * SYM_DIM]);
    }
    encode_factorized("ent.", &sym_cat, ent_num, n_ent, cfg, core)
}

pub fn encode_global_token(
    glob_sym: &[f32; SYM_DIM],
    glob_num: &[f32; 14],
    cfg: &EncCfg,
    core: &LoadedCoreParams,
) -> Result<Vec<f32>, String> {
    encode_factorized("glob.", glob_sym, glob_num, 1, cfg, core)
}

pub struct HyperLoraState {
    pub gates: Vec<f32>, // [L, r]
    pub n_layers: usize,
    pub rank: usize,
}

pub fn compile_hyperlora(
    glob_num: &[f32; 14],
    core: &LoadedCoreParams,
    cfg: &ModelCfg,
) -> Result<HyperLoraState, String> {
    let g_s: Vec<f32> = glob_num.iter().map(|&v| signed_log1p(v)).collect();
    let mut h = linear_alloc(&g_s, 1, core, "t1.lora_enc.w1", Some("t1.lora_enc.b1"))?;
    for v in &mut h { *v = gelu_erf(*v); }
    let mut gates = linear_alloc(&h, 1, core, "t1.lora_gate.w", Some("t1.lora_gate.b"))?;
    for v in &mut gates { *v = v.tanh(); }
    Ok(HyperLoraState {
        gates,
        n_layers: cfg.bb.n_unique_layers,
        rank: cfg.lora_rank,
    })
}

/// Add HyperLoRA delta `((h @ V_l) * g_l) @ U_l^T * tanh(alpha_l)` in-place onto `out [seq, d]`.
pub fn add_hyperlora_layer(
    h: &[f32],
    seq_len: usize,
    d: usize,
    lora: &HyperLoraState,
    layer_idx: usize,
    core: &LoadedCoreParams,
    out: &mut [f32],
) -> Result<(), String> {
    if layer_idx >= lora.n_layers {
        return Ok(());
    }
    let r = lora.rank;
    let u_all = &core.get("t1.lora.U")?.data; // [L, d, r]
    let v_all = &core.get("t1.lora.V")?.data; // [L, d, r]
    let alpha = core.get("t1.lora.alpha")?.data[layer_idx].tanh();
    let u_l = &u_all[layer_idx * d * r..(layer_idx + 1) * d * r];
    let v_l = &v_all[layer_idx * d * r..(layer_idx + 1) * d * r];
    let g_l = &lora.gates[layer_idx * r..(layer_idx + 1) * r];

    let mut proj = vec![0.0f32; r];
    for s in 0..seq_len {
        let hs = &h[s * d..(s + 1) * d];
        proj.fill(0.0);
        for j in 0..d {
            let x = hs[j];
            let vr = &v_l[j * r..(j + 1) * r];
            for ri in 0..r {
                proj[ri] += x * vr[ri];
            }
        }
        for ri in 0..r {
            proj[ri] *= g_l[ri] * alpha;
        }
        let os = &mut out[s * d..(s + 1) * d];
        for j in 0..d {
            let ur = &u_l[j * r..(j + 1) * r];
            let mut acc = 0.0f32;
            for ri in 0..r {
                acc += ur[ri] * proj[ri];
            }
            os[j] += acc;
        }
    }
    Ok(())
}

/// Exact 62-dim strictly rule-free observable pairwise feature vector `phi(u, v)`.
pub fn observable_uv_row(ur: &[f32], vr: &[f32], out: &mut [f32; 62]) {
    for i in 0..16 {
        out[i] = signed_log1p(ur[i]) * 0.25;
        out[16 + i] = signed_log1p(vr[i]) * 0.25;
    }
    let u_mhp = ur[1].max(1.0);
    let v_mhp = vr[1].max(1.0);
    let u_atk = ur[4].max(1.0);
    let v_med = vr[15];
    let ratios = [
        ur[0] / u_mhp, ur[7] / u_mhp, ur[4] / 1000.0, ur[5] / 1000.0,
        ur[6] / 400.0, ur[8] / 100.0, ur[9], ur[12], ur[13], ur[15] / 3.0,
        vr[0] / v_mhp, (v_mhp - vr[0]) / v_mhp, vr[7] / v_mhp, vr[4] / 1000.0,
        vr[5] / 1000.0, vr[6] / 400.0, vr[8] / 100.0, vr[9], vr[12],
        vr[14], v_med / 3.0,
        ur[4] / v_mhp, vr[5] / v_mhp, vr[4] / u_atk,
        (ur[6] - vr[6]) / 400.0, (vr[0] + vr[7]) / v_mhp,
        if v_med < 0.5 { 1.0 } else { 0.0 },
        if (0.5..1.5).contains(&v_med) { 1.0 } else { 0.0 },
        if (1.5..2.5).contains(&v_med) { 1.0 } else { 0.0 },
        if v_med >= 2.5 { 1.0 } else { 0.0 },
    ];
    out[32..62].copy_from_slice(&ratios);
}
