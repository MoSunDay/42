//! Tier-1 exact `min-AND` sparse DynFFN, deduplicated FiLM+Low-Rank `SkillOp`,
//! factored intra-unit recurrent candidate elimination (`hd.cref.*`), and readout head.

use std::collections::HashMap;

use crate::dynareason::codec::{ModelCfg, SYM_DIM};
use crate::dynareason::forward::{TurnInputs, TurnOutput};
use crate::dynareason::math::{gelu_erf, linear_alloc, observable_uv_row, sgemm_nt, sigmoid, signed_log1p, softplus};
use crate::dynareason::weights::{KbWeights, LoadedCoreParams};

const D_REL_KEY: usize = 48;

#[inline(always)]
fn dot24(a: &[f32], b: &[f32]) -> f32 {
    let mut s = 0.0f32;
    for i in 0..SYM_DIM {
        s += a[i] * b[i];
    }
    s
}

fn query_rel_dynffn_flat(
    ent_tags2: &[f32], n_ent: usize, kb: &KbWeights, flat_cands: &[(usize, usize, usize)], core: &LoadedCoreParams,
) -> Result<Vec<f32>, String> {
    let bk = flat_cands.len();
    let n_af = kb.active_facts.len();
    let tau = softplus(core.get("t1.rel_log_tau")?.data[0]) + 23.0;
    let bias = core.get("t1.rel_bias")?.data[0].clamp(-24.0, -16.0);
    let mut out = vec![0.0f32; bk * 10];
    if n_af == 0 || bk == 0 {
        return Ok(out);
    }

    // Exact algebraic factorization: max_{a in A, b in B} min(f(a), g(b)) == min(max_A f, max_B g)!
    // Precomputes entity & unique-card tag dots once per turn (~90x fewer dot24 calls, 0.0 exact!).
    let mut ent_ks = vec![f32::NEG_INFINITY; n_ent * n_af];
    let mut ent_ko = vec![f32::NEG_INFINITY; n_ent * n_af];
    let mut ent_self = vec![f32::NEG_INFINITY; n_ent * n_af];
    for e in 0..n_ent {
        let eb = e * 3 * SYM_DIM;
        let t0 = &ent_tags2[eb..eb + SYM_DIM];
        let t1 = &ent_tags2[eb + SYM_DIM..eb + 2 * SYM_DIM];
        let t2 = &ent_tags2[eb + 2 * SYM_DIM..eb + 3 * SYM_DIM];
        for (fi, &r) in kb.active_facts.iter().enumerate() {
            let rf = &kb.kb_facts[r * 54..(r + 1) * 54];
            let (ks, ko) = (&rf[0..SYM_DIM], &rf[SYM_DIM..D_REL_KEY]);
            let (s0, s1, s2) = (dot24(t0, ks), dot24(t1, ks), dot24(t2, ks));
            let (o0, o1, o2) = (dot24(t0, ko), dot24(t1, ko), dot24(t2, ko));
            ent_ks[e * n_af + fi] = s0.max(s1).max(s2);
            ent_ko[e * n_af + fi] = o0.max(o1).max(o2);
            ent_self[e * n_af + fi] = s0.min(o0).max(s1.min(o1)).max(s2.min(o2));
        }
    }

    let mut card_map: HashMap<usize, usize> = HashMap::with_capacity(24);
    let mut card_ks: Vec<f32> = Vec::new();
    let mut card_ko: Vec<f32> = Vec::new();
    let mut card_self: Vec<f32> = Vec::new();
    let mut cand_cid_idx = Vec::with_capacity(bk);
    for &(_, ci_raw, _) in flat_cands {
        let ci = ci_raw.min(kb.num_cards.saturating_sub(1));
        let u = if let Some(&id) = card_map.get(&ci) {
            id
        } else {
            let id = card_map.len();
            card_map.insert(ci, id);
            let ct = &kb.raw_card_tag[ci * SYM_DIM..(ci + 1) * SYM_DIM];
            for &r in &kb.active_facts {
                let rf = &kb.kb_facts[r * 54..(r + 1) * 54];
                let ds = dot24(ct, &rf[0..SYM_DIM]);
                let do_ = dot24(ct, &rf[SYM_DIM..D_REL_KEY]);
                card_ks.push(ds);
                card_ko.push(do_);
                card_self.push(ds.min(do_));
            }
            id
        };
        cand_cid_idx.push(u);
    }

    for (idx, &(ai, _, ti)) in flat_cands.iter().enumerate() {
        let uc = cand_cid_idx[idx];
        let (a_off, t_off, c_off) = (ai * n_af, ti * n_af, uc * n_af);
        let (mut max_g, mut max_ga) = ([0.0f32; 5], [0.0f32; 5]);
        for (fi, &r) in kb.active_facts.iter().enumerate() {
            let rf = &kb.kb_facts[r * 54..(r + 1) * 54];
            let amp = rf[D_REL_KEY + 5];
            if rf[D_REL_KEY] > 0.0 || rf[D_REL_KEY + 1] > 0.0 {
                let best = ent_ks[a_off + fi].max(card_ks[c_off + fi]).min(ent_ko[t_off + fi]) * tau + bias;
                if best > -2.0 {
                    let gate = sigmoid(best);
                    for pid in 0..2 {
                        let gp = gate * rf[D_REL_KEY + pid];
                        if gp > max_g[pid] { max_g[pid] = gp; }
                        if gp * amp > max_ga[pid] { max_ga[pid] = gp * amp; }
                    }
                }
            }
            if rf[D_REL_KEY + 2] > 0.0 {
                let best = ent_ks[t_off + fi].min(ent_ko[a_off + fi].max(card_ko[c_off + fi])) * tau + bias;
                if best > -2.0 {
                    let gp = sigmoid(best) * rf[D_REL_KEY + 2];
                    if gp > max_g[2] { max_g[2] = gp; }
                    if gp * amp > max_ga[2] { max_ga[2] = gp * amp; }
                }
            }
            if rf[D_REL_KEY + 3] > 0.0 {
                let best = ent_self[a_off + fi].max(card_self[c_off + fi]) * tau + bias;
                if best > -2.0 {
                    let gp = sigmoid(best) * rf[D_REL_KEY + 3];
                    if gp > max_g[3] { max_g[3] = gp; }
                    if gp * amp > max_ga[3] { max_ga[3] = gp * amp; }
                }
            }
            if rf[D_REL_KEY + 4] > 0.0 {
                let best = ent_self[t_off + fi] * tau + bias;
                if best > -2.0 {
                    let gp = sigmoid(best) * rf[D_REL_KEY + 4];
                    if gp > max_g[4] { max_g[4] = gp; }
                    if gp * amp > max_ga[4] { max_ga[4] = gp * amp; }
                }
            }
        }
        for p in 0..5 {
            out[idx * 10 + 2 * p] = max_g[p];
            out[idx * 10 + 2 * p + 1] = max_ga[p];
        }
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn run_tier1_and_readout(
    core: &LoadedCoreParams,
    cfg: &ModelCfg,
    kb: &KbWeights,
    inp: &TurnInputs,
    ent_steps: &[Vec<f32>],
    pool_steps: &[Vec<f32>],
    flat_cands: &[(usize, usize, usize)],
    unit_ranges: &[(usize, usize)],
    steps_exec: usize,
    value: f32,
) -> Result<TurnOutput, String> {
    let (dp, n_ent, bk) = (cfg.d_ptr, inp.n_ent, flat_cands.len());
        // 2. Tier-1 exact min-AND DynFFN + deduplicated SkillOp
        let rf_flat = query_rel_dynffn_flat(&inp.ent_tags2, n_ent, kb, flat_cands, core)?;
        let gn_s: [f32; 14] = std::array::from_fn(|i| signed_log1p(inp.glob_num[i]));
        let mut key_map: HashMap<(usize, [u32; 10]), usize> = HashMap::with_capacity(bk.min(64));
        let mut unique_inp = Vec::with_capacity(bk.min(64) * 43);
        let mut cand_to_u = Vec::with_capacity(bk);
        let mut row_f = [0.0f32; 43];
        row_f[19..33].copy_from_slice(&gn_s);
        for (idx, &(_, ci, _)) in flat_cands.iter().enumerate() {
            let mut rb = [0u32; 10];
            for j in 0..10 { rb[j] = rf_flat[idx * 10 + j].to_bits(); }
            let uid = if let Some(&u) = key_map.get(&(ci, rb)) { u } else {
                let u = key_map.len();
                key_map.insert((ci, rb), u);
                for i in 0..19 {
                    let mut v = kb.raw_card_num[ci * 19 + i];
                    if i == 4 { v *= 0.01; }
                    row_f[i] = signed_log1p(v);
                }
                row_f[33..43].copy_from_slice(&rf_flat[idx * 10..(idx + 1) * 10]);
                unique_inp.extend_from_slice(&row_f);
                u
            };
            cand_to_u.push(uid);
        }
        let n_u = key_map.len();
        let mut op_h = linear_alloc(&unique_inp, n_u, core, "t1.op.w1", Some("t1.op.b1"))?;
        for v in &mut op_h { *v = gelu_erf(*v); }
        let op_h2 = linear_alloc(&op_h, n_u, core, "t1.op.w2", Some("t1.op.b2"))?;
        for i in 0..op_h.len() { op_h[i] += gelu_erf(op_h2[i]); }
        let op_h3 = linear_alloc(&op_h, n_u, core, "t1.op.w3", Some("t1.op.b3"))?;
        for i in 0..op_h.len() { op_h[i] += gelu_erf(op_h3[i]); }

        let film_u = linear_alloc(&op_h, n_u, core, "t1.op.film.w", Some("t1.op.film.b"))?;
        let a_u = linear_alloc(&op_h, n_u, core, "t1.op.A.w", Some("t1.op.A.b"))?;
        let b_u = linear_alloc(&op_h, n_u, core, "t1.op.B.w", Some("t1.op.B.b"))?;

        // Factor static_c ONLY over unique active cards in this turn (~10 cards instead of 202!)
        let d_m = kb.d_model;
        let mut uniq_card_map: HashMap<usize, usize> = HashMap::with_capacity(24);
        let mut uniq_card_emb = Vec::with_capacity(24 * d_m);
        let mut cand_to_uc = Vec::with_capacity(bk);
        for &(_, ci_raw, _) in flat_cands {
            let ci = ci_raw.min(kb.num_cards.saturating_sub(1));
            let uc = if let Some(&u) = uniq_card_map.get(&ci) {
                u
            } else {
                let u = uniq_card_map.len();
                uniq_card_map.insert(ci, u);
                uniq_card_emb.extend_from_slice(&kb.card_emb[ci * d_m..(ci + 1) * d_m]);
                u
            };
            cand_to_uc.push(uc);
        }
        let static_c_u = linear_alloc(&uniq_card_emb, uniq_card_map.len(), core, "hd.cref.c.w", Some("hd.cref.ev.b"))?;
        let mut phi_all = vec![0.0f32; bk * 62];
        for (idx, &(ai, _, ti)) in flat_cands.iter().enumerate() {
            let mut r62 = [0.0f32; 62];
            observable_uv_row(&inp.ent_num[ai * 16..(ai + 1) * 16], &inp.ent_num[ti * 16..(ti + 1) * 16], &mut r62);
            phi_all[idx * 62..(idx + 1) * 62].copy_from_slice(&r62);
        }
        let mut base_ev = linear_alloc(&phi_all, bk, core, "t1.op.uv.w", Some("t1.op.uv.b"))?;
        let op_r = cfg.op_rank;
        let mut mid = vec![0.0f32; op_r];
        for idx in 0..bk {
            let uid = cand_to_u[idx];
            let uc = cand_to_uc[idx];
            let phi = &phi_all[idx * 62..(idx + 1) * 62];
            let ab = uid * op_r * 62;
            for ri in 0..op_r {
                let row = &a_u[ab + ri * 62..ab + (ri + 1) * 62];
                let mut acc = 0.0f32;
                for j in 0..62 { acc += row[j] * phi[j]; }
                mid[ri] = acc;
            }
            let bb = uid * dp * op_r;
            let dst = idx * dp;
            let sc = &static_c_u[uc * dp..(uc + 1) * dp];
            for di in 0..dp {
                let row = &b_u[bb + di * op_r..bb + (di + 1) * op_r];
                let mut acc = 0.0f32;
                for ri in 0..op_r { acc += row[ri] * mid[ri]; }
                base_ev[dst + di] += sc[di] + acc;
            }
        }

        // 3. Factored ha/ht/pe projections + intra-unit recurrent candidate elimination & readout
        let mut ha_steps = Vec::with_capacity(steps_exec);
        let mut ht_steps = Vec::with_capacity(steps_exec);
        let mut pe_steps = Vec::with_capacity(steps_exec);
        for t in 0..steps_exec {
            ha_steps.push(linear_alloc(&ent_steps[t], n_ent, core, "hd.cref.a.w", None)?);
            ht_steps.push(linear_alloc(&ent_steps[t], n_ent, core, "hd.cref.t.w", None)?);
            pe_steps.push(linear_alloc(&pool_steps[t], 1, core, "hd.cref.p.w", None)?);
        }

        let alpha = sigmoid(core.get("hd.cref.alpha")?.data[0]) * 0.24 + 0.08;
        let one_m_a = 1.0 - alpha;
        let (w1_ev, w1_cs_sum, w1_dmax, w1_dmean, b1) = (
            &core.get("hd.cref.w1_ev")?.data,
            &core.get("hd.cref.w1_cs_sum")?.data,
            &core.get("hd.cref.w1_dmax")?.data,
            &core.get("hd.cref.w1_dmean")?.data,
            &core.get("hd.cref.b1")?.data,
        );
        let (w2, b2) = (&core.get("hd.cref.w2")?.data, &core.get("hd.cref.b2")?.data);
        let mut cs = vec![0.0f32; bk * dp];
        let mut ev = vec![0.0f32; bk * dp];
        let mut h1 = vec![0.0f32; bk * dp];
        let mut h1_tmp = vec![0.0f32; bk * dp];
        let mut c_new = vec![0.0f32; bk * dp];
        let n_units = unit_ranges.len();
        let mut u_max = vec![0.0f32; n_units * dp];
        let mut u_mean = vec![0.0f32; n_units * dp];
        let mut u_off_max = vec![0.0f32; n_units * dp];
        let mut u_off_mean = vec![0.0f32; n_units * dp];

        for t in 0..steps_exec {
            let (ha, ht, pe) = (&ha_steps[t], &ht_steps[t], &pe_steps[t]);
            for (idx, &(ai, _, ti)) in flat_cands.iter().enumerate() {
                let uid = cand_to_u[idx];
                let fb = uid * 4 * dp;
                let dst = idx * dp;
                for j in 0..dp {
                    let s = base_ev[dst + j] + ha[ai * dp + j] + ht[ti * dp + j] + pe[j];
                    ev[dst + j] = gelu_erf(s * (film_u[fb + j] + 1.0) + film_u[fb + dp + j]);
                }
            }
            if t == 0 {
                sgemm_nt(&ev, w1_ev, Some(b1), bk, dp, dp, &mut h1);
            } else {
                // Exact algebraic factorization: W@[cs,ev,cs-max,cs-mean]+b1 ==
                //   cs@(W0+W2+W3)^T + ev@W1^T + b1 - max_u@W2^T - mean_u@W3^T (2x fewer FLOPs!)
                sgemm_nt(&ev, w1_ev, Some(b1), bk, dp, dp, &mut h1);
                sgemm_nt(&cs, w1_cs_sum, None, bk, dp, dp, &mut h1_tmp);
                for (u_idx, &(s0, ku)) in unit_ranges.iter().enumerate() {
                    let um = &mut u_max[u_idx * dp..(u_idx + 1) * dp];
                    let un = &mut u_mean[u_idx * dp..(u_idx + 1) * dp];
                    um.fill(f32::NEG_INFINITY);
                    un.fill(0.0);
                    if ku == 0 {
                        um.fill(0.0);
                        continue;
                    }
                    let inv_k = 1.0 / ku as f32;
                    for i in s0..s0 + ku {
                        let ci_s = &cs[i * dp..(i + 1) * dp];
                        for j in 0..dp {
                            if ci_s[j] > um[j] { um[j] = ci_s[j]; }
                            un[j] += ci_s[j] * inv_k;
                        }
                    }
                }
                sgemm_nt(&u_max, w1_dmax, None, n_units, dp, dp, &mut u_off_max);
                sgemm_nt(&u_mean, w1_dmean, None, n_units, dp, dp, &mut u_off_mean);
                for (u_idx, &(s0, ku)) in unit_ranges.iter().enumerate() {
                    let om = &u_off_max[u_idx * dp..(u_idx + 1) * dp];
                    let on = &u_off_mean[u_idx * dp..(u_idx + 1) * dp];
                    for i in s0..s0 + ku {
                        let base = i * dp;
                        for j in 0..dp {
                            h1[base + j] += h1_tmp[base + j] - om[j] - on[j];
                        }
                    }
                }
            }
            for idx in 0..bk {
                let fb = cand_to_u[idx] * 4 * dp;
                let dst = idx * dp;
                for j in 0..dp {
                    h1[dst + j] = gelu_erf(h1[dst + j] * (film_u[fb + 2 * dp + j] + 1.0) + film_u[fb + 3 * dp + j]);
                }
            }
            sgemm_nt(&h1, w2, Some(b2), bk, dp, dp, &mut c_new);
            if t == 0 {
                for i in 0..bk * dp { cs[i] = c_new[i] * alpha; }
            } else {
                for i in 0..bk * dp { cs[i] = cs[i] * one_m_a + c_new[i] * alpha; }
            }
        }

        // 4. Mechanism-boosted readout head
        let mut lh = linear_alloc(&cs, bk, core, "hd.aux.lethal1.w", Some("hd.aux.lethal1.b"))?;
        for v in &mut lh { *v = gelu_erf(*v); }
        let lethal = linear_alloc(&lh, bk, core, "hd.aux.lethal2.w", Some("hd.aux.lethal2.b"))?;
        let counter = linear_alloc(&cs, bk, core, "hd.aux.counter.w", Some("hd.aux.counter.b"))?;
        let shd_brk = linear_alloc(&cs, bk, core, "hd.aux_shd.w", Some("hd.aux_shd.b"))?;
        let dmg_p = linear_alloc(&cs, bk, core, "hd.aux_dmg_s.w", Some("hd.aux_dmg_s.b"))?;
        let sc_p = linear_alloc(&cs, bk, core, "hd.aux_sc.w", Some("hd.aux_sc.b"))?;
        let base_l = linear_alloc(&cs, bk, core, "hd.cref.out.w", Some("hd.cref.out.b"))?;
        let dmg_d = dmg_p.len() / bk;
        let mech_d = 3 + dmg_d + 1;
        let mut mech = Vec::with_capacity(bk * mech_d);
        for i in 0..bk {
            mech.push(sigmoid(lethal[i]));
            mech.push(sigmoid(counter[i]));
            mech.push(sigmoid(shd_brk[i]));
            mech.extend_from_slice(&dmg_p[i * dmg_d..(i + 1) * dmg_d]);
            mech.push(sc_p[i]);
        }
        let boost = linear_alloc(&mech, bk, core, "hd.mech_boost.w", Some("hd.mech_boost.b"))?;

        let mut unit_logits = Vec::with_capacity(unit_ranges.len());
        let mut unit_probs = Vec::with_capacity(unit_ranges.len());
        for &(s0, ku) in unit_ranges {
            let mut lg = Vec::with_capacity(ku);
            let mut mx = f32::NEG_INFINITY;
            for i in s0..s0 + ku {
                let v = base_l[i] + boost[i];
                if v > mx { mx = v; }
                lg.push(v);
            }
            let mut pr = Vec::with_capacity(ku);
            let mut den = 0.0f32;
            for &v in &lg {
                let e = (v - mx).exp();
                pr.push(e);
                den += e;
            }
            let inv = 1.0 / den.max(1e-12);
            for p in &mut pr { *p *= inv; }
            unit_logits.push(lg);
            unit_probs.push(pr);
        }

        Ok(TurnOutput { unit_logits, unit_probs, value, steps_executed: steps_exec })
  }
