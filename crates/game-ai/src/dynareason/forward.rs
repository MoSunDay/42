//! Pure-Rust Tier-0 Frozen `LoopedReasoningCore` + Tier-1 `min-AND` Sparse `DynFFN` / `SkillOp`
//! + Tier-2 Delta-Rule `EpisodeFastWeights` inference engine (`DynaReasonEngine`).
//!
//! Bit-exact (`< 1e-4` FP32 / `< 2e-3` FP16) against PyTorch & `nvllm-dynareason`,
//! zero external ML dependencies, and designed for high-concurrency 1,000-agent server execution.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::dynareason::codec::ModelCfg;
use crate::dynareason::math::{
    add_hyperlora_layer, compile_hyperlora, encode_entity_tokens, encode_global_token, gelu_erf,
    linear_alloc, rms_norm_rows, sigmoid, silu, HyperLoraState,
};
use crate::dynareason::hotswap::{DynamicKbSlot, FileKbWatcher, HotSwapResult};
use crate::dynareason::weights::{load_and_verify_core, load_and_verify_dkw_file, KbWeights, LoadedCoreParams};

/// Tier-2 per-episode Delta-Rule fast weights `S_t [H, d_v, d_k]` for within-battle Fog-of-War memory.
#[derive(Debug, Clone)]
pub struct EpisodeFastWeights {
    pub episode_id: u64,
    pub num_heads: usize,
    pub d_k: usize,
    pub d_v: usize,
    pub s_mat: Vec<f32>, // [H, d_v, d_k]
    pub turn: u32,
    pub events_written: u32,
}

impl EpisodeFastWeights {
    pub fn new(episode_id: u64, num_heads: usize, d_k: usize, d_v: usize) -> Self {
        Self { episode_id, num_heads, d_k, d_v, s_mat: vec![0.0f32; num_heads * d_v * d_k], turn: 0, events_written: 0 }
    }

    /// Pure-functional Delta-Rule update: `S_t = decay * S_{t-1} + eta * (v - S_{t-1} k_hat) k_hat^T`.
    pub fn delta_rule_update(&self, k: &[f32], v: &[f32], eta: f32, decay: f32) -> Self {
        let mut s_next = self.s_mat.clone();
        for h in 0..self.num_heads {
            let kh_raw = &k[h * self.d_k..(h + 1) * self.d_k];
            let vh = &v[h * self.d_v..(h + 1) * self.d_v];
            let norm = kh_raw.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-12);
            let inv = 1.0 / norm;
            let s_off = h * self.d_v * self.d_k;
            for r in 0..self.d_v {
                let row = &mut s_next[s_off + r * self.d_k..s_off + (r + 1) * self.d_k];
                let mut pred = 0.0f32;
                for c in 0..self.d_k {
                    pred += row[c] * (kh_raw[c] * inv);
                }
                let err = eta * (vh[r] - pred);
                for c in 0..self.d_k {
                    row[c] = row[c] * decay + err * (kh_raw[c] * inv);
                }
            }
        }
        Self {
            episode_id: self.episode_id, num_heads: self.num_heads, d_k: self.d_k, d_v: self.d_v,
            s_mat: s_next, turn: self.turn + 1, events_written: self.events_written + 1,
        }
    }

    pub fn reset(&self, next_episode_id: u64) -> Self {
        Self::new(next_episode_id, self.num_heads, self.d_k, self.d_v)
    }

    fn read_into_slots(&self, slots: &[f32], n_slots: usize, d: usize, core: &LoadedCoreParams) -> Result<Vec<f32>, String> {
        let mut norm_s = vec![0.0f32; n_slots * d];
        rms_norm_rows(slots, n_slots, d, &core.get("bb.fw.norm.w")?.data, &mut norm_s);
        let q_all = linear_alloc(&norm_s, n_slots, core, "bb.fw.q.w", None)?; // [M, H*d_k]
        let mut v_all = vec![0.0f32; n_slots * self.num_heads * self.d_v];
        for m in 0..n_slots {
            for h in 0..self.num_heads {
                let q_off = m * self.num_heads * self.d_k + h * self.d_k;
                let qh = &q_all[q_off..q_off + self.d_k];
                let inv = 1.0 / qh.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-6);
                let s_off = h * self.d_v * self.d_k;
                let v_off = m * self.num_heads * self.d_v + h * self.d_v;
                for r in 0..self.d_v {
                    let row = &self.s_mat[s_off + r * self.d_k..s_off + (r + 1) * self.d_k];
                    let mut acc = 0.0f32;
                    for c in 0..self.d_k {
                        acc += row[c] * (qh[c] * inv);
                    }
                    v_all[v_off + r] = acc;
                }
            }
        }
        linear_alloc(&v_all, n_slots, core, "bb.fw.out.w", None)
    }
}

/// Shared turn-level feature inputs (1 shared board + variable per-unit legal action lists).
pub struct TurnInputs {
    pub n_ent: usize,
    pub ent_sym: Vec<f32>,   // [N, 24]
    pub ent_tag: Vec<f32>,   // [N, 24]
    pub ent_tags2: Vec<f32>, // [N, 3, 24]
    pub ent_num: Vec<f32>,   // [N, 16]
    pub glob_num: [f32; 14],
    /// Per-unit candidate tuples `(a_idx, c_idx, t_idx)` (variable `K_u` per unit, zero padding waste!).
    pub unit_cands: Vec<Vec<(usize, usize, usize)>>,
}

/// Forward pass output for one multi-unit team turn.
pub struct TurnOutput {
    pub unit_logits: Vec<Vec<f32>>,
    pub unit_probs: Vec<Vec<f32>>,
    pub value: f32,
    pub steps_executed: usize,
}

fn joint_self_attention(x: &[f32], seq: usize, d: usize, n_heads: usize, pre: &str, core: &LoadedCoreParams) -> Result<Vec<f32>, String> {
    let d_head = d / n_heads;
    let mut h = vec![0.0f32; seq * d];
    rms_norm_rows(x, seq, d, &core.get(&format!("{pre}norm_attn.w"))?.data, &mut h);
    let qkv = linear_alloc(&h, seq, core, &format!("{pre}qkv.w"), None)?;
    let qn_w = &core.get(&format!("{pre}q_norm.w"))?.data;
    let kn_w = &core.get(&format!("{pre}k_norm.w"))?.data;
    let scale = 1.0f32 / (d_head as f32).sqrt();

    let mut q_buf = vec![0.0f32; seq * d_head];
    let mut k_buf = vec![0.0f32; seq * d_head];
    let mut sc_buf = vec![0.0f32; seq];
    let mut out_v = vec![0.0f32; seq * d];

    for hd in 0..n_heads {
        let h_off = hd * d_head;
        for s in 0..seq {
            let sq = s * 3 * d + h_off;
            let sk = sq + d;
            let (mut qss, mut kss) = (0.0f32, 0.0f32);
            for j in 0..d_head {
                let (qx, kx) = (qkv[sq + j], qkv[sk + j]);
                qss += qx * qx;
                kss += kx * kx;
            }
            let qinv = 1.0f32 / (qss / d_head as f32 + 1e-6).sqrt();
            let kinv = 1.0f32 / (kss / d_head as f32 + 1e-6).sqrt();
            let dst = s * d_head;
            for j in 0..d_head {
                q_buf[dst + j] = qkv[sq + j] * qinv * qn_w[j];
                k_buf[dst + j] = qkv[sk + j] * kinv * kn_w[j];
            }
        }
        for i in 0..seq {
            let qi = &q_buf[i * d_head..(i + 1) * d_head];
            let mut mx = f32::NEG_INFINITY;
            for t in 0..seq {
                let kt = &k_buf[t * d_head..(t + 1) * d_head];
                let mut dot = 0.0f32;
                for j in 0..d_head { dot += qi[j] * kt[j]; }
                let v = dot * scale;
                sc_buf[t] = v;
                if v > mx { mx = v; }
            }
            let mut denom = 0.0f32;
            for t in 0..seq {
                let e = (sc_buf[t] - mx).exp();
                sc_buf[t] = e;
                denom += e;
            }
            let inv_d = 1.0f32 / denom.max(1e-12);
            let od = i * d + h_off;
            for t in 0..seq {
                let w = sc_buf[t] * inv_d;
                let sv = t * 3 * d + 2 * d + h_off;
                for j in 0..d_head { out_v[od + j] += w * qkv[sv + j]; }
            }
        }
    }
    linear_alloc(&out_v, seq, core, &format!("{pre}o.w"), None)
}

fn swiglu_ffn(
    x: &[f32], seq: usize, d: usize, pre: &str, lora: &HyperLoraState, layer_idx: usize, core: &LoadedCoreParams,
) -> Result<Vec<f32>, String> {
    let mut h = vec![0.0f32; seq * d];
    rms_norm_rows(x, seq, d, &core.get(&format!("{pre}norm_ffn.w"))?.data, &mut h);
    let gu = linear_alloc(&h, seq, core, &format!("{pre}ffn_gate_up.w"), None)?;
    let d_ff = gu.len() / (seq * 2);
    let mut act = vec![0.0f32; seq * d_ff];
    for s in 0..seq {
        let g = &gu[s * 2 * d_ff..s * 2 * d_ff + d_ff];
        let u = &gu[s * 2 * d_ff + d_ff..(s + 1) * 2 * d_ff];
        let a = &mut act[s * d_ff..(s + 1) * d_ff];
        for j in 0..d_ff {
            a[j] = silu(g[j]) * u[j];
        }
    }
    let mut out = linear_alloc(&act, seq, core, &format!("{pre}ffn_down.w"), None)?;
    add_hyperlora_layer(&h, seq, d, lora, layer_idx, core, &mut out)?;
    Ok(out)
}

/// Shared, thread-safe DynaReason runtime holding immutable Tier-0 core + RCU `DynamicKbSlot`.
pub struct DynaReasonEngine {
    pub core: Arc<LoadedCoreParams>,
    pub kb_slot: DynamicKbSlot,
    pub watcher: Option<FileKbWatcher>,
}

impl DynaReasonEngine {
    pub fn load(
        core_dir: &Path,
        initial_dkw: &Path,
        expected_core_sha256: Option<&str>,
        watch_dkw_file: bool,
    ) -> Result<Arc<Self>, String> {
        let core = load_and_verify_core(core_dir, expected_core_sha256)?;
        let sha = core.manifest.core_sha256.clone();
        let kb = load_and_verify_dkw_file(initial_dkw, Some(&sha))?;
        let watcher = watch_dkw_file.then(|| FileKbWatcher::new(PathBuf::from(initial_dkw)));
        Ok(Arc::new(Self {
            core,
            kb_slot: DynamicKbSlot::new(kb, sha),
            watcher,
        }))
    }

    pub fn cfg(&self) -> &ModelCfg {
        self.core.cfg()
    }

    pub fn poll_hot_reload(&self) -> HotSwapResult {
        match &self.watcher {
            Some(w) => w.poll_and_swap(&self.kb_slot),
            None => HotSwapResult::Unchanged,
        }
    }

    /// Execute full shared-backbone + deduplicated Tier-1 SkillOp + intra-unit recurrent refinement.
    pub fn forward_turn(
        &self,
        kb: &KbWeights,
        inp: &TurnInputs,
        num_steps: usize,
        early_exit: bool,
        fast_weights: Option<&EpisodeFastWeights>,
    ) -> Result<TurnOutput, String> {
        let cfg = self.cfg();
        let core = self.core.as_ref();
        let (d, n_slots, n_ent) = (cfg.d_model, cfg.bb.n_slots, inp.n_ent);

        // Flatten variable-K candidates across active units (zero padding waste!)
        let mut flat_cands = Vec::new();
        let mut unit_ranges = Vec::with_capacity(inp.unit_cands.len());
        for uc in &inp.unit_cands {
            let s0 = flat_cands.len();
            flat_cands.extend_from_slice(uc);
            unit_ranges.push((s0, uc.len()));
        }
        let bk = flat_cands.len();

        // 1. Tier-0 Shared Encoders + HyperLoRA + Looped Backbone
        let e_tok = encode_entity_tokens(&inp.ent_sym, &inp.ent_tag, &inp.ent_num, n_ent, &cfg.enc, core)?;
        let g_tok = encode_global_token(&kb.glob_sym, &inp.glob_num, &cfg.enc, core)?;
        let lora = compile_hyperlora(&inp.glob_num, core, cfg)?;
        let n_tok = 1 + n_ent;
        let mut tok_init = Vec::with_capacity(n_tok * d);
        tok_init.extend_from_slice(&g_tok);
        tok_init.extend_from_slice(&e_tok);
        let inj_src = if num_steps > 1 {
            Some(linear_alloc(&tok_init, n_tok, core, "bb.inj.proj.w", None)?)
        } else {
            None
        };

        let mut cur_tokens = tok_init;
        let mut cur_slots = core.get("bb.slot_init")?.data.clone();
        let step_emb_all = &core.get("bb.step_emb")?.data;
        let max_s_emb = core.get("bb.step_emb")?.shape[0];
        let out_norm_w = &core.get("bb.out_norm.w")?.data;

        let mut ent_steps: Vec<Vec<f32>> = Vec::with_capacity(num_steps);
        let mut pool_steps: Vec<Vec<f32>> = Vec::with_capacity(num_steps);
        let (mut rem_p, mut cum_h, mut steps_exec) = (1.0f32, 0.0f32, 0usize);

        for t in 0..num_steps {
            let se = &step_emb_all[t.min(max_s_emb - 1) * d..(t.min(max_s_emb - 1) + 1) * d];
            let mut joint = vec![0.0f32; (n_slots + n_tok) * d];
            for s in 0..n_slots {
                for j in 0..d { joint[s * d + j] = cur_slots[s * d + j] + se[j]; }
            }
            if t > 0 {
                let src = inj_src.as_ref().unwrap();
                let mut cat = Vec::with_capacity(n_tok * 2 * d);
                for s in 0..n_tok {
                    cat.extend_from_slice(&cur_tokens[s * d..(s + 1) * d]);
                    cat.extend_from_slice(&src[s * d..(s + 1) * d]);
                }
                let gate = linear_alloc(&cat, n_tok, core, "bb.inj.gate.w", Some("bb.inj.gate.b"))?;
                for s in 0..n_tok {
                    for j in 0..d {
                        let idx = s * d + j;
                        joint[(n_slots + s) * d + j] = cur_tokens[idx] + sigmoid(gate[idx]) * src[idx] + se[j];
                    }
                }
            } else {
                for s in 0..n_tok {
                    for j in 0..d { joint[(n_slots + s) * d + j] = cur_tokens[s * d + j] + se[j]; }
                }
            }
            let seq = n_slots + n_tok;
            for l in 0..cfg.bb.n_unique_layers {
                let pre = format!("bb.layer{l}.");
                let attn = joint_self_attention(&joint, seq, d, cfg.bb.n_heads, &pre, core)?;
                let ls_a = &core.get(&format!("{pre}ls_attn"))?.data;
                for s in 0..seq { for j in 0..d { joint[s * d + j] += attn[s * d + j] * ls_a[j]; } }
                let ffn = swiglu_ffn(&joint, seq, d, &pre, &lora, l, core)?;
                let ls_f = &core.get(&format!("{pre}ls_ffn"))?.data;
                for s in 0..seq { for j in 0..d { joint[s * d + j] += ffn[s * d + j] * ls_f[j]; } }
            }

            let mut nxt_slots_in = joint[0..n_slots * d].to_vec();
            cur_tokens.copy_from_slice(&joint[n_slots * d..]);
            if let Some(fw) = fast_weights {
                let fw_out = fw.read_into_slots(&nxt_slots_in, n_slots, d, core)?;
                let fw_ls = &core.get("bb.fw.ls")?.data;
                for s in 0..n_slots { for j in 0..d { nxt_slots_in[s * d + j] += fw_out[s * d + j] * fw_ls[j]; } }
            }
            let cand_s = linear_alloc(&nxt_slots_in, n_slots, core, "bb.slot_upd.val.w", None)?;
            let mut scat = Vec::with_capacity(n_slots * 2 * d);
            for s in 0..n_slots {
                scat.extend_from_slice(&cur_slots[s * d..(s + 1) * d]);
                scat.extend_from_slice(&cand_s[s * d..(s + 1) * d]);
            }
            let zg = linear_alloc(&scat, n_slots, core, "bb.slot_upd.gate.w", Some("bb.slot_upd.gate.b"))?;
            for i in 0..n_slots * d {
                let z = sigmoid(zg[i]);
                cur_slots[i] = cur_slots[i] * (1.0 - z) + cand_s[i] * z;
            }
            steps_exec = t + 1;

            let mut ent_t = vec![0.0f32; n_ent * d];
            rms_norm_rows(&cur_tokens[d..], n_ent, d, out_norm_w, &mut ent_t);
            let mut slot_n = vec![0.0f32; n_slots * d];
            rms_norm_rows(&cur_slots, n_slots, d, out_norm_w, &mut slot_n);
            let mut pool_t = vec![0.0f32; d];
            for s in 0..n_slots { for j in 0..d { pool_t[j] += slot_n[s * d + j]; } }
            for v in &mut pool_t { *v /= n_slots as f32; }
            ent_steps.push(ent_t);
            pool_steps.push(pool_t);

            if early_exit && (t + 1 >= cfg.bb.min_steps) && (t + 1 < num_steps) {
                let mut sm = vec![0.0f32; d];
                for s in 0..n_slots { for j in 0..d { sm[j] += cur_slots[s * d + j] / n_slots as f32; } }
                let mut sp = vec![0.0f32; d];
                rms_norm_rows(&sm, 1, d, &core.get("bb.halt.norm.w")?.data, &mut sp);
                let mut hh = linear_alloc(&sp, 1, core, "bb.halt.w1", Some("bb.halt.b1"))?;
                for v in &mut hh { *v = silu(*v); }
                let lam = sigmoid(linear_alloc(&hh, 1, core, "bb.halt.w2", Some("bb.halt.b2"))?[0]);
                cum_h += rem_p * lam;
                rem_p *= 1.0 - lam;
                if cum_h >= cfg.bb.halt_threshold {
                    break;
                }
            }
        }

        // CTDE Value head
        let last_e = &ent_steps[steps_exec - 1];
        let mut ent_res = vec![0.0f32; n_ent * d];
        for i in 0..n_ent * d { ent_res[i] = last_e[i] + e_tok[i]; }
        let (mut mean_e, mut max_e) = (vec![0.0f32; d], vec![f32::NEG_INFINITY; d]);
        for i in 0..n_ent {
            for j in 0..d {
                let v = ent_res[i * d + j];
                mean_e[j] += v / n_ent.max(1) as f32;
                if v > max_e[j] { max_e[j] = v; }
            }
        }
        let vn = &core.get("hd.val.norm")?.data;
        let mut vf = vec![0.0f32; 3 * d];
        rms_norm_rows(&pool_steps[steps_exec - 1], 1, d, vn, &mut vf[0..d]);
        rms_norm_rows(&mean_e, 1, d, vn, &mut vf[d..2 * d]);
        rms_norm_rows(&max_e, 1, d, vn, &mut vf[2 * d..3 * d]);
        let mut vh = linear_alloc(&vf, 1, core, "hd.val.w1", Some("hd.val.b1"))?;
        for v in &mut vh { *v = gelu_erf(*v); }
        let value = linear_alloc(&vh, 1, core, "hd.val.w2", Some("hd.val.b2"))?[0].tanh();

        if bk == 0 {
            return Ok(TurnOutput { unit_logits: vec![], unit_probs: vec![], value, steps_executed: steps_exec });
        }

        crate::dynareason::tier1_head::run_tier1_and_readout(
            core, cfg, kb, inp, &ent_steps, &pool_steps, &flat_cands, &unit_ranges, steps_exec, value,
        )
    }
}
