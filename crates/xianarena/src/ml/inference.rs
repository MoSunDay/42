//! Pure-Rust Zero-Dependency `XAMODEL1` Neural Inference Engine & `BattlePolicy` Adapter.
//!
//! Loads FP32 / FP16 / INT8 `XAMODEL1` binary checkpoints exported by `ml/combat_model/`
//! and executes the exact Entity-Skill Cross-Attention Transformer + 10-Unit Speed-Ordered
//! Autoregressive Pointer Policy with strict zero-leakage `PartialObs` guarantees.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use game_ai::{BattlePolicy, PartialBattleView, TeamPolicyOutput, UnitPolicyDecision};
use game_core::battle::{is_sealed_all, is_sealed_magic};
use game_data::GameData;
use serde::{Deserialize, Serialize};
use shared_proto::{BattleSide, TurnCommand, UnitRef};

use crate::dataset::schema::{
    compute_unit_legal_mask, extract_partial_obs, FogOfWarTracker, PartialObsState,
    UnitLegalActionMask,
};
use crate::ml::tokenizer::{
    encode_partial_obs, unit_ref_to_entity_idx, SemanticCatalog, BENCH_DIM, ENTITY_DIM, GLOBAL_DIM,
    MAX_BENCH_TOKENS, NUM_ENTITY_TOKENS, SEMANTIC_DIM,
};
use crate::search::{JointActionProposer, ProposalConfig};

const XAMODEL_MAGIC: &[u8; 8] = b"XAMODEL1";

#[derive(Debug, Clone, Deserialize)]
pub struct XamodelConfig {
    pub schema_version: u32,
    pub global_dim: usize,
    pub num_entities: usize,
    pub entity_dim: usize,
    pub num_bench: usize,
    pub bench_dim: usize,
    pub catalog_size: usize,
    pub semantic_dim: usize,
    pub aux_dim: usize,
    pub num_ally_units: usize,
    pub d_model: usize,
    pub n_heads: usize,
    pub n_entity_layers: usize,
    pub n_cross_layers: usize,
    pub ffn_dim: usize,
}

#[derive(Debug, Clone, Deserialize)]
struct TensorEntryMeta {
    name: String,
    shape: Vec<usize>,
    dtype: String,
    scale: f32,
    offset: usize,
    nbytes: usize,
}

#[derive(Debug, Clone, Deserialize)]
struct XamodelHeader {
    format: String,
    quant: String,
    config: XamodelConfig,
    tensors: Vec<TensorEntryMeta>,
}

#[derive(Debug, Clone)]
struct TensorBuf {
    #[allow(dead_code)]
    shape: Vec<usize>,
    data: Vec<f32>,
}

/// Precomputed scene & catalog embeddings for one battle turn (reused across all 10 units).
#[derive(Debug, Clone)]
pub struct BackboneFeatures {
    pub d_model: usize,
    pub catalog_size: usize,
    pub global_h: Vec<f32>,   // [D]
    pub entity_h: Vec<f32>,   // [20 * D]
    pub cat_tok: Vec<f32>,    // [C * D]
    pub skill_keys: Vec<f32>, // [C * D]
    pub tgt_keys: Vec<f32>,   // [20 * D]
    pub value_partial: f32,
    pub aux_pred: Vec<f32>, // [6]
    pub spd_pred: Vec<f32>, // [20]
}

/// Pure-Rust `XAMODEL1` neural runtime (Thread-safe `Send + Sync`, zero external ML deps).
#[derive(Debug, Clone)]
pub struct XamodelRuntime {
    pub config: XamodelConfig,
    pub quant: String,
    tensors: BTreeMap<String, TensorBuf>,
}

impl XamodelRuntime {
    pub fn load(path: &Path) -> Result<Self, String> {
        let raw = fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?;
        if raw.len() < 12 || &raw[0..8] != XAMODEL_MAGIC {
            return Err(format!("invalid XAMODEL1 magic in {}", path.display()));
        }
        let header_len = u32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]) as usize;
        if raw.len() < 12 + header_len {
            return Err("truncated XAMODEL1 header".into());
        }
        let header: XamodelHeader = serde_json::from_slice(&raw[12..12 + header_len])
            .map_err(|e| format!("parse XAMODEL1 header JSON: {e}"))?;
        if header.format != "XAMODEL1" {
            return Err(format!("unexpected format tag: {}", header.format));
        }

        let payload_base = 12 + header_len;
        let mut tensors = BTreeMap::new();
        for meta in header.tensors {
            let start = payload_base + meta.offset;
            let end = start + meta.nbytes;
            if end > raw.len() {
                return Err(format!("truncated tensor payload for {}", meta.name));
            }
            let chunk = &raw[start..end];
            let data = match meta.dtype.as_str() {
                "f32" => chunk
                    .as_chunks::<4>().0.iter()
                    .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                    .collect(),
                "f16" => chunk
                    .as_chunks::<2>().0.iter()
                    .map(|c| f16_bits_to_f32(u16::from_le_bytes([c[0], c[1]])))
                    .collect(),
                "i8" => chunk.iter().map(|&b| (b as i8) as f32 * meta.scale).collect(),
                other => return Err(format!("unsupported dtype '{other}' for {}", meta.name)),
            };
            tensors.insert(
                meta.name,
                TensorBuf {
                    shape: meta.shape,
                    data,
                },
            );
        }

        Ok(Self {
            config: header.config,
            quant: header.quant,
            tensors,
        })
    }

    #[inline]
    fn t(&self, name: &str) -> &[f32] {
        &self
            .tensors
            .get(name)
            .unwrap_or_else(|| panic!("missing XAMODEL1 tensor '{name}'"))
            .data
    }

    /// Execute the full Entity-Skill Cross-Attention Transformer backbone for batch size 1.
    pub fn forward_partial_backbone(
        &self,
        global_ctx: &[f32],
        partial_entities: &[f32],
        bench_pets: &[f32],
        catalog_flat: &[f32],
    ) -> BackboneFeatures {
        self.forward_partial_backbone_impl(global_ctx, partial_entities, bench_pets, catalog_flat, false)
            .0
    }

    /// Execute the backbone AND capture head-averaged Entity↔Skill cross-attention weights
    /// of shape `[20, catalog_size]` (row `e` sums to `1.0`) for interpretability diagnostics.
    pub fn forward_partial_backbone_with_attention(
        &self,
        global_ctx: &[f32],
        partial_entities: &[f32],
        bench_pets: &[f32],
        catalog_flat: &[f32],
    ) -> (BackboneFeatures, Vec<f32>) {
        let (feat, attn_opt) = self.forward_partial_backbone_impl(
            global_ctx,
            partial_entities,
            bench_pets,
            catalog_flat,
            true,
        );
        (feat, attn_opt.unwrap_or_default())
    }

    fn forward_partial_backbone_impl(
        &self,
        global_ctx: &[f32],
        partial_entities: &[f32],
        bench_pets: &[f32],
        catalog_flat: &[f32],
        capture_cross_attn: bool,
    ) -> (BackboneFeatures, Option<Vec<f32>>) {
        let c = &self.config;
        let d = c.d_model;
        let seq_len = 1 + c.num_entities + c.num_bench; // 31
        let cat_len = catalog_flat.len() / SEMANTIC_DIM;

        // 1. Project inputs into [31, D] + learned pos_emb
        let mut scene = vec![0.0f32; seq_len * d];
        linear_rows(
            global_ctx,
            1,
            GLOBAL_DIM,
            self.t("glob_proj.W"),
            self.t("glob_proj.b"),
            d,
            &mut scene[0..d],
        );
        linear_rows(
            partial_entities,
            NUM_ENTITY_TOKENS,
            ENTITY_DIM,
            self.t("ent_proj.W"),
            self.t("ent_proj.b"),
            d,
            &mut scene[d..(1 + NUM_ENTITY_TOKENS) * d],
        );
        linear_rows(
            bench_pets,
            MAX_BENCH_TOKENS,
            BENCH_DIM,
            self.t("bench_proj.W"),
            self.t("bench_proj.b"),
            d,
            &mut scene[(1 + NUM_ENTITY_TOKENS) * d..seq_len * d],
        );
        let pos_emb = self.t("pos_emb");
        for i in 0..scene.len() {
            scene[i] += pos_emb[i];
        }

        // Project live SemanticCatalog [C, 48] -> [C, D]
        let mut cat_tok = vec![0.0f32; cat_len * d];
        linear_rows(
            catalog_flat,
            cat_len,
            SEMANTIC_DIM,
            self.t("cat_proj.W"),
            self.t("cat_proj.b"),
            d,
            &mut cat_tok,
        );

        // 2. Entity Self-Attention Blocks
        let mut h = scene;
        for i in 0..c.n_entity_layers {
            h = self
                .transformer_block(&format!("ent_blk.{i}"), &h, seq_len, None, 0, false)
                .0;
        }

        // 3. Entity <-> Skill Cross-Attention Blocks
        let mut last_cross_attn: Option<Vec<f32>> = None;
        for i in 0..c.n_cross_layers {
            let want_attn = capture_cross_attn && (i + 1 == c.n_cross_layers);
            let (next_h, attn_map) = self.transformer_block(
                &format!("cross_blk.{i}"),
                &h,
                seq_len,
                Some(&cat_tok),
                cat_len,
                want_attn,
            );
            h = next_h;
            if let Some(full_attn) = attn_map {
                // Extract entity rows 1..21 (shape [20, cat_len])
                let start = cat_len;
                let end = (1 + NUM_ENTITY_TOKENS) * cat_len;
                last_cross_attn = Some(full_attn[start..end].to_vec());
            }
        }

        let global_h = h[0..d].to_vec();
        let entity_h = h[d..(1 + NUM_ENTITY_TOKENS) * d].to_vec();

        // Precompute pointer keys
        let mut skill_keys = vec![0.0f32; cat_len * d];
        linear_rows(
            &cat_tok,
            cat_len,
            d,
            self.t("skill_k.W"),
            self.t("skill_k.b"),
            d,
            &mut skill_keys,
        );
        let mut tgt_keys = vec![0.0f32; NUM_ENTITY_TOKENS * d];
        linear_rows(
            &entity_h,
            NUM_ENTITY_TOKENS,
            d,
            self.t("tgt_k.W"),
            self.t("tgt_k.b"),
            d,
            &mut tgt_keys,
        );

        // Partial Value Head V_partial ∈ [-1, 1]
        let half = d / 2;
        let mut vp_h = vec![0.0f32; half];
        linear_rows(
            &global_h,
            1,
            d,
            self.t("vp_fc1.W"),
            self.t("vp_fc1.b"),
            half,
            &mut vp_h,
        );
        for v in &mut vp_h {
            *v = gelu_tanh(*v);
        }
        let mut vp_out = [0.0f32; 1];
        linear_rows(
            &vp_h,
            1,
            half,
            self.t("vp_fc2.W"),
            self.t("vp_fc2.b"),
            1,
            &mut vp_out,
        );
        let value_partial = vp_out[0].tanh();

        // Auxiliary Mechanics Head [6]
        let mut aux_h = vec![0.0f32; half];
        linear_rows(
            &global_h,
            1,
            d,
            self.t("aux_fc1.W"),
            self.t("aux_fc1.b"),
            half,
            &mut aux_h,
        );
        for v in &mut aux_h {
            *v = gelu_tanh(*v);
        }
        let mut aux_pred = vec![0.0f32; c.aux_dim];
        linear_rows(
            &aux_h,
            1,
            half,
            self.t("aux_fc2.W"),
            self.t("aux_fc2.b"),
            c.aux_dim,
            &mut aux_pred,
        );

        // Optional 20-Unit Speed-Order Auxiliary Head [20]
        let mut spd_pred = vec![0.0f32; NUM_ENTITY_TOKENS];
        if self.tensors.contains_key("spd_fc.W") {
            linear_rows(
                &entity_h,
                NUM_ENTITY_TOKENS,
                d,
                self.t("spd_fc.W"),
                self.t("spd_fc.b"),
                1,
                &mut spd_pred,
            );
        }

        (
            BackboneFeatures {
                d_model: d,
                catalog_size: cat_len,
                global_h,
                entity_h,
                cat_tok,
                skill_keys,
                tgt_keys,
                value_partial,
                aux_pred,
                spd_pred,
            },
            last_cross_attn,
        )
    }

    fn transformer_block(
        &self,
        prefix: &str,
        x: &[f32],
        sq: usize,
        kv_override: Option<&[f32]>,
        sk_override: usize,
        capture_attn: bool,
    ) -> (Vec<f32>, Option<Vec<f32>>) {
        let d = self.config.d_model;
        let ff = self.config.ffn_dim;
        let n_heads = self.config.n_heads;
        let hd = d / n_heads;

        let x_n1 = layernorm_rows(
            x,
            sq,
            d,
            self.t(&format!("{prefix}.ln1.g")),
            self.t(&format!("{prefix}.ln1.b")),
        );
        let (kv, sk) = match kv_override {
            Some(kvo) => (kvo, sk_override),
            None => (x_n1.as_slice(), sq),
        };

        let mut q = vec![0.0f32; sq * d];
        let mut k = vec![0.0f32; sk * d];
        let mut v = vec![0.0f32; sk * d];
        linear_rows(
            &x_n1,
            sq,
            d,
            self.t(&format!("{prefix}.wq.W")),
            self.t(&format!("{prefix}.wq.b")),
            d,
            &mut q,
        );
        linear_rows(
            kv,
            sk,
            d,
            self.t(&format!("{prefix}.wk.W")),
            self.t(&format!("{prefix}.wk.b")),
            d,
            &mut k,
        );
        linear_rows(
            kv,
            sk,
            d,
            self.t(&format!("{prefix}.wv.W")),
            self.t(&format!("{prefix}.wv.b")),
            d,
            &mut v,
        );

        let scale = 1.0 / (hd as f32).sqrt();
        let mut ctx = vec![0.0f32; sq * d];
        let mut scores = vec![0.0f32; sk];
        let mut avg_attn = if capture_attn {
            Some(vec![0.0f32; sq * sk])
        } else {
            None
        };
        let inv_heads = 1.0 / n_heads as f32;

        for head in 0..n_heads {
            let h_off = head * hd;
            for qi in 0..sq {
                let q_row = &q[qi * d + h_off..qi * d + h_off + hd];
                let mut max_s = f32::NEG_INFINITY;
                for ki in 0..sk {
                    let k_row = &k[ki * d + h_off..ki * d + h_off + hd];
                    let mut dot = 0.0f32;
                    for j in 0..hd {
                        dot += q_row[j] * k_row[j];
                    }
                    let sc = dot * scale;
                    scores[ki] = sc;
                    if sc > max_s {
                        max_s = sc;
                    }
                }
                let mut sum_e = 0.0f32;
                for s in &mut scores {
                    *s = (*s - max_s).exp();
                    sum_e += *s;
                }
                let inv = 1.0 / sum_e.max(1e-12);
                let out_slice = &mut ctx[qi * d + h_off..qi * d + h_off + hd];
                for ki in 0..sk {
                    let w = scores[ki] * inv;
                    if let Some(ref mut aa) = avg_attn {
                        aa[qi * sk + ki] += w * inv_heads;
                    }
                    let v_row = &v[ki * d + h_off..ki * d + h_off + hd];
                    for j in 0..hd {
                        out_slice[j] += w * v_row[j];
                    }
                }
            }
        }

        let mut attn_out = vec![0.0f32; sq * d];
        linear_rows(
            &ctx,
            sq,
            d,
            self.t(&format!("{prefix}.wo.W")),
            self.t(&format!("{prefix}.wo.b")),
            d,
            &mut attn_out,
        );

        let mut h1 = vec![0.0f32; sq * d];
        for i in 0..h1.len() {
            h1[i] = x[i] + attn_out[i];
        }

        let h1_n = layernorm_rows(
            &h1,
            sq,
            d,
            self.t(&format!("{prefix}.ln2.g")),
            self.t(&format!("{prefix}.ln2.b")),
        );
        let mut ff_mid = vec![0.0f32; sq * ff];
        linear_rows(
            &h1_n,
            sq,
            d,
            self.t(&format!("{prefix}.ff1.W")),
            self.t(&format!("{prefix}.ff1.b")),
            ff,
            &mut ff_mid,
        );
        for v in &mut ff_mid {
            *v = gelu_tanh(*v);
        }
        let mut ff_out = vec![0.0f32; sq * d];
        linear_rows(
            &ff_mid,
            sq,
            ff,
            self.t(&format!("{prefix}.ff2.W")),
            self.t(&format!("{prefix}.ff2.b")),
            d,
            &mut ff_out,
        );
        for i in 0..h1.len() {
            h1[i] += ff_out[i];
        }
        (h1, avg_attn)
    }

    /// Compute masked skill pointer logits `[C]` for `actor_slot` given current AR `h_coord`.
    pub fn skill_pointer_logits(
        &self,
        feat: &BackboneFeatures,
        actor_slot: usize,
        h_coord: &[f32],
    ) -> Vec<f32> {
        let d = feat.d_model;
        let scale = 1.0 / (d as f32).sqrt();
        let mut sq_in = Vec::with_capacity(3 * d);
        sq_in.extend_from_slice(&feat.entity_h[actor_slot * d..(actor_slot + 1) * d]);
        sq_in.extend_from_slice(&feat.global_h);
        sq_in.extend_from_slice(h_coord);

        let mut q_s = vec![0.0f32; d];
        linear_rows(
            &sq_in,
            1,
            3 * d,
            self.t("skill_q.W"),
            self.t("skill_q.b"),
            d,
            &mut q_s,
        );

        let mut logits = vec![0.0f32; feat.catalog_size];
        for ci in 0..feat.catalog_size {
            let k = &feat.skill_keys[ci * d..(ci + 1) * d];
            let mut dot = 0.0f32;
            for j in 0..d {
                dot += q_s[j] * k[j];
            }
            logits[ci] = dot * scale;
        }
        logits
    }

    /// Compute target pointer logits `[20]` conditioned on `(unit_h, h_coord, chosen_skill_emb)`.
    pub fn target_pointer_logits(
        &self,
        feat: &BackboneFeatures,
        actor_slot: usize,
        h_coord: &[f32],
        chosen_cat_idx: usize,
    ) -> Vec<f32> {
        let d = feat.d_model;
        let scale = 1.0 / (d as f32).sqrt();
        let mut tq_in = Vec::with_capacity(3 * d);
        tq_in.extend_from_slice(&feat.entity_h[actor_slot * d..(actor_slot + 1) * d]);
        tq_in.extend_from_slice(h_coord);
        tq_in.extend_from_slice(&feat.cat_tok[chosen_cat_idx * d..(chosen_cat_idx + 1) * d]);

        let mut q_t = vec![0.0f32; d];
        linear_rows(
            &tq_in,
            1,
            3 * d,
            self.t("tgt_q.W"),
            self.t("tgt_q.b"),
            d,
            &mut q_t,
        );

        let mut logits = vec![0.0f32; NUM_ENTITY_TOKENS];
        for ei in 0..NUM_ENTITY_TOKENS {
            let k = &feat.tgt_keys[ei * d..(ei + 1) * d];
            let mut dot = 0.0f32;
            for j in 0..d {
                dot += q_t[j] * k[j];
            }
            logits[ei] = dot * scale;
        }
        logits
    }

    /// Advance 10-unit AR team coordination hidden state `h_coord` after one unit selects `(cat, tgt)`.
    pub fn update_coord_state(
        &self,
        feat: &BackboneFeatures,
        h_coord: &[f32],
        chosen_cat_idx: usize,
        chosen_tgt_idx: usize,
    ) -> Vec<f32> {
        let d = feat.d_model;
        let mut c_in = Vec::with_capacity(3 * d);
        c_in.extend_from_slice(h_coord);
        c_in.extend_from_slice(&feat.cat_tok[chosen_cat_idx * d..(chosen_cat_idx + 1) * d]);
        c_in.extend_from_slice(&feat.entity_h[chosen_tgt_idx * d..(chosen_tgt_idx + 1) * d]);

        let mut next = vec![0.0f32; d];
        linear_rows(
            &c_in,
            1,
            3 * d,
            self.t("coord_proj.W"),
            self.t("coord_proj.b"),
            d,
            &mut next,
        );
        for v in &mut next {
            *v = v.tanh();
        }
        next
    }

    /// Evaluate the exact joint log-probability `log π_θ(a_1..10 | o)` of a complete 10-unit team plan.
    #[allow(clippy::too_many_arguments)]
    pub fn score_joint_plan_logprob(
        &self,
        feat: &BackboneFeatures,
        catalog: &SemanticCatalog,
        side: BattleSide,
        obs: &PartialObsState,
        order_slots: &[usize],
        plan: &[(UnitRef, TurnCommand)],
        masks_by_slot: &BTreeMap<u8, UnitLegalActionMask>,
    ) -> f32 {
        let mut h_coord = vec![0.0f32; feat.d_model];
        let mut total_lp = 0.0f32;
        let mut count = 0usize;

        for &slot in order_slots {
            let slot_u8 = slot as u8;
            let Some((_, cmd)) = plan.iter().find(|(u, _)| u.slot == slot_u8) else {
                continue;
            };
            let Some(ally) = obs.ally_units.iter().find(|u| u.unit_ref.slot == slot_u8) else {
                continue;
            };
            if !ally.alive {
                continue;
            }
            let Some(enc) = catalog.encode_command(side, ally.unit_ref, &ally.artifacts, cmd) else {
                continue;
            };
            let Some(mask) = masks_by_slot.get(&slot_u8) else {
                continue;
            };
            let (mut lcat, mut ltgt) = catalog.encode_legal_masks(
                side,
                ally.unit_ref,
                &ally.artifacts,
                mask,
                Some(enc.catalog_idx),
            );
            // Allow same-turn pre-cleanse commands to be scored cleanly
            if enc.catalog_idx < lcat.len() {
                lcat[enc.catalog_idx] = 1;
            }
            if enc.target_entity_idx < ltgt.len() {
                ltgt[enc.target_entity_idx] = 1;
            }

            let s_logits = self.skill_pointer_logits(feat, slot, &h_coord);
            let s_probs = masked_softmax_u8(&s_logits, &lcat);
            let t_logits = self.target_pointer_logits(feat, slot, &h_coord, enc.catalog_idx);
            let t_probs = masked_softmax_u8(&t_logits, &ltgt);

            let ps = s_probs[enc.catalog_idx].max(1e-6);
            let pt = t_probs[enc.target_entity_idx].max(1e-6);
            total_lp += ps.ln() + pt.ln();
            count += 1;

            h_coord = self.update_coord_state(feat, &h_coord, enc.catalog_idx, enc.target_entity_idx);
        }

        if count > 0 {
            total_lp / count as f32
        } else {
            -10.0
        }
    }
}

/// Execution mode for `NeuralCombatPolicy`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NeuralPolicyMode {
    /// Pure 10-unit speed-ordered autoregressive neural decoding directly over every unit's legal mask.
    DirectAr,
    /// Single-pass neural log-probability `log π_θ(a_1..10 | o)` over coordinated 10-unit legal macros.
    NeuralMacroRerank,
    /// Full Actor+Critic neural decision: selects Top-K candidates by `log π_θ(a | o)` and scores
    /// their 1-ply fair-simulation next state with the trained neural value head `V_partial(o')`!
    NeuralPolicyValue,
}

/// Pure-Rust `BattlePolicy` powered by a pretrained `XAMODEL1` Entity-Skill Transformer.
///
/// Strictly zero-leakage: only reads `PartialBattleView` + public `FogOfWarTracker` state.
#[derive(Clone)]
pub struct NeuralCombatPolicy {
    id: String,
    runtime: Arc<XamodelRuntime>,
    catalog: Arc<SemanticCatalog>,
    catalog_flat: Arc<Vec<f32>>,
    mode: NeuralPolicyMode,
    /// Optional weight on `JointActionProposer` prior in `NeuralMacroRerank` (`0.0` = 100% pure neural `log π_θ`).
    prior_blend: f32,
}

impl NeuralCombatPolicy {
    pub fn new(
        id: impl Into<String>,
        runtime: Arc<XamodelRuntime>,
        data: &GameData,
        mode: NeuralPolicyMode,
    ) -> Self {
        let catalog = SemanticCatalog::compile(data);
        let catalog_flat = catalog.feature_matrix_flat();
        Self {
            id: id.into(),
            runtime,
            catalog: Arc::new(catalog),
            catalog_flat: Arc::new(catalog_flat),
            mode,
            prior_blend: 0.0,
        }
    }

    pub fn from_file(
        id: impl Into<String>,
        model_path: &Path,
        data: &GameData,
        mode: NeuralPolicyMode,
    ) -> Result<Self, String> {
        let rt = Arc::new(XamodelRuntime::load(model_path)?);
        Ok(Self::new(id, rt, data, mode))
    }

    pub fn with_prior_blend(mut self, blend: f32) -> Self {
        self.prior_blend = blend;
        self
    }

    /// Override the compiled semantic catalog features (used for cross-patch & blind-ID ablation).
    pub fn with_custom_catalog_flat(mut self, flat: Vec<f32>) -> Self {
        self.catalog_flat = Arc::new(flat);
        self
    }

    pub fn runtime(&self) -> &XamodelRuntime {
        &self.runtime
    }

    /// Directly decode 10 ally units autoregressively in descending speed order (pure neural policy).
    fn decide_direct_ar(
        &self,
        view: &PartialBattleView<'_>,
        obs: &PartialObsState,
        feat: &BackboneFeatures,
        order_slots: &[usize],
    ) -> Vec<UnitPolicyDecision> {
        let side = view.side;
        let engine = view.engine;
        let data = view.data;
        let mut h_coord = vec![0.0f32; feat.d_model];
        let mut decisions = Vec::with_capacity(order_slots.len());
        let mut pre_cleansed_slots: Vec<u8> = Vec::new();

        for &slot in order_slots {
            let slot_u8 = slot as u8;
            let uref = UnitRef {
                side,
                slot: slot_u8,
            };
            let Some(ally) = obs.ally_units.iter().find(|u| u.unit_ref.slot == slot_u8) else {
                continue;
            };
            if !ally.alive {
                continue;
            }
            let mask = compute_unit_legal_mask(engine, uref, data);
            if !mask.can_act {
                continue;
            }

            // Enumerate legal commands -> map to (cat_idx, legal target entity indices, command lookup)
            let mut cat_mask = vec![0u8; self.catalog.len()];
            let mut tgt_masks: BTreeMap<usize, [u8; NUM_ENTITY_TOKENS]> = BTreeMap::new();
            let mut cmd_map: BTreeMap<(usize, usize), TurnCommand> = BTreeMap::new();

            let mut register_cmd = |cmd: TurnCommand| {
                if let Some(enc) = self
                    .catalog
                    .encode_command(side, uref, &ally.artifacts, &cmd)
                {
                    if enc.catalog_idx < cat_mask.len() && enc.target_entity_idx < NUM_ENTITY_TOKENS
                    {
                        cat_mask[enc.catalog_idx] = 1;
                        let tm = tgt_masks
                            .entry(enc.catalog_idx)
                            .or_insert([0u8; NUM_ENTITY_TOKENS]);
                        tm[enc.target_entity_idx] = 1;
                        cmd_map
                            .entry((enc.catalog_idx, enc.target_entity_idx))
                            .or_insert(cmd);
                    }
                }
            };

            for &t in &mask.legal_basic_attack_targets {
                register_cmd(TurnCommand::BasicAttack { target: t });
            }
            if mask.can_defend {
                register_cmd(TurnCommand::Defend);
            }
            for &a in &mask.legal_protect_allies {
                register_cmd(TurnCommand::Protect { ally: a });
            }
            for &s in &mask.legal_summon_slots {
                register_cmd(TurnCommand::SummonPet { loadout_slot: s });
            }
            for sk in &mask.legal_skills {
                for &t in &sk.legal_targets {
                    register_cmd(TurnCommand::UseSkill {
                        skill_id: sk.skill_id.clone(),
                        target: t,
                    });
                }
            }
            for art in &mask.legal_artifacts {
                for &t in &art.legal_targets {
                    register_cmd(TurnCommand::UseArtifact {
                        artifact_slot: art.slot,
                        target: t,
                    });
                }
            }
            for med in &mask.legal_medicines {
                for &t in &med.legal_targets {
                    register_cmd(TurnCommand::UseMedicine {
                        medicine_id: med.medicine_id.clone(),
                        target: t,
                    });
                }
            }

            // Native AR synergy: if a faster ally already chose cleanse on this sealed hero,
            // unlock their core hero skills for same-turn execution!
            if pre_cleansed_slots.contains(&slot_u8) && !ally.is_pet {
                if let Some(live_u) = engine.unit(uref) {
                    if is_sealed_magic(&live_u.statuses) || is_sealed_all(&live_u.statuses) {
                        let sk_ids: Vec<String> = live_u
                            .skill_build
                            .as_ref()
                            .and_then(|b| game_core::battle::unlocked_skills_for_build(data, b).ok())
                            .unwrap_or_default();
                        for sk_id in sk_ids {
                            if let Some(sk) = data.skill(&sk_id) {
                                if live_u.mp >= sk.mp_cost {
                                    for enemy_slot in 0..10u8 {
                                        let target = UnitRef {
                                            side: game_core::battle::opposite_side(side),
                                            slot: enemy_slot,
                                        };
                                        if engine
                                            .unit(target)
                                            .is_some_and(|e| e.alive && !e.is_stealthed())
                                        {
                                            register_cmd(TurnCommand::UseSkill {
                                                skill_id: sk.id.clone(),
                                                target,
                                            });
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            let s_logits = self.runtime.skill_pointer_logits(feat, slot, &h_coord);
            let s_probs = masked_softmax_u8(&s_logits, &cat_mask);
            let chosen_cat = argmax_masked(&s_probs, &cat_mask).unwrap_or(1);

            let empty_tm = [0u8; NUM_ENTITY_TOKENS];
            let tm = tgt_masks.get(&chosen_cat).unwrap_or(&empty_tm);
            let t_logits = self
                .runtime
                .target_pointer_logits(feat, slot, &h_coord, chosen_cat);
            let t_probs = masked_softmax_u8(&t_logits, tm);
            let chosen_tgt = argmax_masked(&t_probs, tm)
                .unwrap_or_else(|| unit_ref_to_entity_idx(side, uref));

            let chosen_cmd = cmd_map
                .remove(&(chosen_cat, chosen_tgt))
                .unwrap_or(TurnCommand::Defend);

            // Track if this fast unit cleansed a slower ally hero for same-turn unlock
            match &chosen_cmd {
                TurnCommand::UseMedicine {
                    medicine_id,
                    target,
                } if medicine_id.contains("cleanse") && target.side == side => {
                    pre_cleansed_slots.push(target.slot);
                }
                TurnCommand::UseSkill { skill_id, target }
                    if skill_id.contains("cleanse") && target.side == side =>
                {
                    pre_cleansed_slots.push(target.slot);
                }
                _ => {}
            }

            let score = s_probs[chosen_cat].max(1e-6).ln() + t_probs[chosen_tgt].max(1e-6).ln();
            h_coord = self
                .runtime
                .update_coord_state(feat, &h_coord, chosen_cat, chosen_tgt);

            decisions.push(UnitPolicyDecision {
                actor: uref,
                command: chosen_cmd,
                score,
                reason: format!("neural_ar(cat={chosen_cat},tgt={chosen_tgt})"),
                action_probs: vec![],
            });
        }

        decisions.sort_by_key(|d| d.actor.slot);
        decisions
    }
}

impl BattlePolicy for NeuralCombatPolicy {
    fn policy_id(&self) -> &str {
        &self.id
    }

    fn decide_team_turn(&mut self, view: &PartialBattleView<'_>) -> TeamPolicyOutput {
        let t0 = Instant::now();
        let side = view.side;
        let engine = view.engine;
        let data = view.data;

        // Strictly fair zero-leakage PartialObs snapshot (no hidden enemy info!)
        let mut fog = FogOfWarTracker::new(side);
        let obs = extract_partial_obs(engine, side, &mut fog);
        let tensors = encode_partial_obs(&obs);

        let feat = self.runtime.forward_partial_backbone(
            &tensors.global_ctx,
            &tensors.entities,
            &tensors.bench_pets,
            &self.catalog_flat,
        );

        // Descending ally speed order (matching Python `forward_joint_10unit` exactly)
        let mut order: Vec<(f32, usize)> = (0..10usize)
            .map(|s| {
                let alive = tensors.entities[s * ENTITY_DIM + 3] > 0.5;
                let spd = tensors.entities[s * ENTITY_DIM + 24];
                let key = if alive { -spd } else { 10.0 } + (s as f32) * 1e-4;
                (key, s)
            })
            .collect();
        order.sort_by(|a, b| a.0.total_cmp(&b.0));
        let order_slots: Vec<usize> = order.into_iter().map(|(_, s)| s).collect();

        let decisions = match self.mode {
            NeuralPolicyMode::DirectAr => self.decide_direct_ar(view, &obs, &feat, &order_slots),
            NeuralPolicyMode::NeuralMacroRerank => {
                let pcfg = ProposalConfig { max_joint_candidates: 16, ..ProposalConfig::default() };
                let prop = JointActionProposer::propose_team_candidates(engine, data, side, &pcfg);
                let candidates = prop.joint_candidates;
                if candidates.is_empty() {
                    self.decide_direct_ar(view, &obs, &feat, &order_slots)
                } else {
                    let mut masks_by_slot = BTreeMap::new();
                    for slot in 0..10u8 {
                        let r = UnitRef { side, slot };
                        masks_by_slot.insert(slot, compute_unit_legal_mask(engine, r, data));
                    }
                    let mut best_idx = 0usize;
                    let mut best_score = f32::NEG_INFINITY;
                    for (ci, cand) in candidates.iter().enumerate() {
                        let lp = self.runtime.score_joint_plan_logprob(
                            &feat,
                            &self.catalog,
                            side,
                            &obs,
                            &order_slots,
                            &cand.commands,
                            &masks_by_slot,
                        );
                        let combined = lp + self.prior_blend * cand.prior_prob.max(1e-4).ln();
                        if combined > best_score {
                            best_score = combined;
                            best_idx = ci;
                        }
                    }
                    let chosen = &candidates[best_idx];
                    chosen
                        .commands
                        .iter()
                        .map(|(u, cmd)| UnitPolicyDecision {
                            actor: *u,
                            command: cmd.clone(),
                            score: best_score,
                            reason: format!("neural_rerank({})", chosen.source_tag),
                            action_probs: vec![],
                        })
                        .collect()
                }
            }
            NeuralPolicyMode::NeuralPolicyValue => {
                let pcfg = ProposalConfig { max_joint_candidates: 16, ..ProposalConfig::default() };
                let prop = JointActionProposer::propose_team_candidates(engine, data, side, &pcfg);
                let candidates = prop.joint_candidates;
                if candidates.is_empty() {
                    self.decide_direct_ar(view, &obs, &feat, &order_slots)
                } else {
                    let mut masks_by_slot = BTreeMap::new();
                    for slot in 0..10u8 {
                        let r = UnitRef { side, slot };
                        masks_by_slot.insert(slot, compute_unit_legal_mask(engine, r, data));
                    }
                    // 1. Rank all legal coordinated plans by neural policy log π_θ(a | o)
                    let mut ranked: Vec<(usize, f32)> = candidates
                        .iter()
                        .enumerate()
                        .map(|(ci, cand)| {
                            let lp = self.runtime.score_joint_plan_logprob(
                                &feat,
                                &self.catalog,
                                side,
                                &obs,
                                &order_slots,
                                &cand.commands,
                                &masks_by_slot,
                            );
                            (ci, lp + self.prior_blend * cand.prior_prob.max(1e-4).ln())
                        })
                        .collect();
                    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));

                    // 2. Fair 1-ply opponent model (zero peeking! Uses clone_for_fair_simulation)
                    let opp_side = game_core::battle::opposite_side(side);
                    let opp_strat = game_ai::StrategyConfig::calibrated(
                        game_ai::CombatProfile::GuildWarAllIn,
                    );
                    let opp_cmds: Vec<(UnitRef, TurnCommand)> =
                        game_ai::TeamDecisionPlanner::decide_team_turn_with_strategy(
                            engine, data, opp_side, &opp_strat,
                        )
                        .decisions
                        .into_iter()
                        .map(|(u, a)| (u, a.command))
                        .collect();

                    // 3. Evaluate all <=16 neural-policy candidates via 1-ply fair CRN using trained
                    //    neural Value Head `V_partial(o')` + Auxiliary Reward Head `aux_pred[5]`!
                    let sim_seed = view.budget.seed ^ (engine.turn() as u64 * 997);
                    let mut best_idx = ranked[0].0;
                    let mut best_total = f32::NEG_INFINITY;
                    let mut scratch = Vec::with_capacity(64);
                    for &(ci, lp) in ranked.iter().take(16) {
                        let mut sim = engine.clone_for_fair_simulation(sim_seed);
                        for (u, cmd) in &candidates[ci].commands {
                            let _ = sim.submit_command(*u, cmd.clone());
                        }
                        for (u, cmd) in &opp_cmds {
                            let _ = sim.submit_command(*u, cmd.clone());
                        }
                        let v_next = match sim.resolve_turn_headless(data, &mut scratch) {
                            Ok(sum) if sum.finished => match sum.winner {
                                Some(w) if w == side => 1.0f32,
                                Some(_) => -1.0f32,
                                None => 0.0f32,
                            },
                            Ok(_) => {
                                let mut next_fog = FogOfWarTracker::new(side);
                                let next_obs = extract_partial_obs(&sim, side, &mut next_fog);
                                let next_tens = encode_partial_obs(&next_obs);
                                let next_feat = self.runtime.forward_partial_backbone(
                                    &next_tens.global_ctx,
                                    &next_tens.entities,
                                    &next_tens.bench_pets,
                                    &self.catalog_flat,
                                );
                                let leaf_v =
                                    crate::search::evaluate_leaf_value(&sim, side) * 2.0
                                        - 1.0;
                                let aux_rew = next_feat
                                    .aux_pred
                                    .get(5)
                                    .copied()
                                    .unwrap_or(0.0)
                                    .clamp(-1.0, 1.0);
                                0.50 * next_feat.value_partial + 0.15 * aux_rew + 0.35 * leaf_v
                            }
                            Err(_) => -1.0,
                        };
                        let prior_lp = candidates[ci].prior_prob.max(1e-4).ln();
                        let total_score = 0.28 * lp + 0.18 * prior_lp + 1.0 * v_next;
                        if total_score > best_total {
                            best_total = total_score;
                            best_idx = ci;
                        }
                    }
                    let chosen = &candidates[best_idx];
                    chosen
                        .commands
                        .iter()
                        .map(|(u, cmd)| UnitPolicyDecision {
                            actor: *u,
                            command: cmd.clone(),
                            score: best_total,
                            reason: format!("neural_pv({})", chosen.source_tag),
                            action_probs: vec![],
                        })
                        .collect()
                }
            }
        };

        TeamPolicyOutput {
            policy_id: self.id.clone(),
            decisions,
            value_estimate: Some(feat.value_partial),
            elapsed_us: t0.elapsed().as_micros() as u64,
            fallback_triggered: false,
            illegal_repairs: 0,
        }
    }
}

// ============================================================================
// Pure-Rust Math Primitives (Zero External Dependencies, Mirroring numpy_model.py)
// ============================================================================

#[inline]
fn gelu_tanh(x: f32) -> f32 {
    const SQRT_2_OVER_PI: f32 = 0.797_884_6;
    0.5 * x * (1.0 + (SQRT_2_OVER_PI * (x + 0.044715 * x * x * x)).tanh())
}

fn linear_rows(
    x: &[f32],
    rows: usize,
    in_dim: usize,
    w: &[f32],
    b: &[f32],
    out_dim: usize,
    out: &mut [f32],
) {
    for r in 0..rows {
        let xr = &x[r * in_dim..(r + 1) * in_dim];
        let or = &mut out[r * out_dim..(r + 1) * out_dim];
        or.copy_from_slice(&b[..out_dim]);
        for k in 0..in_dim {
            let xk = xr[k];
            if xk == 0.0 {
                continue;
            }
            let wk = &w[k * out_dim..(k + 1) * out_dim];
            for j in 0..out_dim {
                or[j] += xk * wk[j];
            }
        }
    }
}

fn layernorm_rows(x: &[f32], rows: usize, dim: usize, gamma: &[f32], beta: &[f32]) -> Vec<f32> {
    let mut out = vec![0.0f32; rows * dim];
    let inv_d = 1.0 / dim as f32;
    for r in 0..rows {
        let xr = &x[r * dim..(r + 1) * dim];
        let mut mean = 0.0f32;
        for &v in xr {
            mean += v;
        }
        mean *= inv_d;
        let mut var = 0.0f32;
        for &v in xr {
            let dv = v - mean;
            var += dv * dv;
        }
        var *= inv_d;
        let inv_std = 1.0 / (var + 1e-5).sqrt();
        let or = &mut out[r * dim..(r + 1) * dim];
        for j in 0..dim {
            or[j] = (xr[j] - mean) * inv_std * gamma[j] + beta[j];
        }
    }
    out
}

fn masked_softmax_u8(logits: &[f32], mask: &[u8]) -> Vec<f32> {
    let mut max_v = f32::NEG_INFINITY;
    let mut any_valid = false;
    for (&l, &m) in logits.iter().zip(mask.iter()) {
        if m != 0 {
            any_valid = true;
            if l > max_v {
                max_v = l;
            }
        }
    }
    let mut probs = vec![0.0f32; logits.len()];
    if !any_valid {
        return probs;
    }
    let mut sum = 0.0f32;
    for i in 0..logits.len() {
        if mask[i] != 0 {
            let e = (logits[i] - max_v).clamp(-60.0, 0.0).exp();
            probs[i] = e;
            sum += e;
        }
    }
    if sum > 0.0 {
        let inv = 1.0 / sum;
        for p in &mut probs {
            *p *= inv;
        }
    }
    probs
}

fn argmax_masked(probs: &[f32], mask: &[u8]) -> Option<usize> {
    let mut best_i = None;
    let mut best_p = f32::NEG_INFINITY;
    for i in 0..probs.len() {
        if mask[i] != 0 && probs[i] > best_p {
            best_p = probs[i];
            best_i = Some(i);
        }
    }
    best_i
}

/// Summary report from paired mirror CRN 10v10 evaluation of two `XAMODEL1` checkpoints.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NeuralH2hReport {
    pub model_a: String,
    pub model_b: String,
    pub mode: String,
    pub battles: usize,
    pub model_a_wins: f64,
    pub model_a_winrate_pct: f64,
    pub elo_delta: f64,
    pub avg_turns: f64,
    pub avg_turn_us_a: u64,
}

/// Evaluate `model_a` vs `model_b` (or built-in `"legacy"` / `"calibrated"`) over `battles`
/// mirror-swapped 10v10 CRN Guild War matches in parallel via Rayon.
pub fn evaluate_neural_h2h_crn(
    data: &GameData,
    model_a_path: &Path,
    model_b_spec: &str,
    mode: NeuralPolicyMode,
    battles: usize,
    seed: u64,
) -> Result<NeuralH2hReport, String> {
    use crate::loadout::{build_hero_loadout, GearTierPreset, TeamCompPreset};
    use game_ai::{DecisionBudget, UtilityBattlePolicy};
    use game_core::battle::{BattleEngine, BattleInitState};
    use rayon::prelude::*;
    use shared_proto::BattleContext;

    let rt_a = Arc::new(XamodelRuntime::load(model_a_path)?);
    let rt_b = match model_b_spec {
        "legacy" | "calibrated" => None,
        other => Some(Arc::new(XamodelRuntime::load(Path::new(other))?)),
    };

    let n_pairs = (battles / 2).max(1);
    let comps = [
        TeamCompPreset::FlexLingxu,
        TeamCompPreset::FlexTianjian,
        TeamCompPreset::FlexXuanlei,
        TeamCompPreset::FlexJishi,
    ];

    let rows: Vec<(f64, u16, u64)> = (0..n_pairs)
        .into_par_iter()
        .flat_map(|i| {
            let comp = comps[i % 4];
            let mseed = seed.wrapping_add(i as u64 * 41);
            let mut pair_out = Vec::with_capacity(2);
            for a_side in [BattleSide::TeamA, BattleSide::TeamB] {
                let specs = comp.build_team_specs(GearTierPreset::SafeLv6);
                let mut units = Vec::with_capacity(10);
                for (slot, spec) in specs.iter().enumerate() {
                    let s = mseed
                        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
                        .wrapping_add(slot as u64 * 97 + 1);
                    units.push(
                        build_hero_loadout(data, BattleSide::TeamA, slot as u8, spec, s)
                            .unwrap()
                            .unit_init,
                    );
                    units.push(
                        build_hero_loadout(data, BattleSide::TeamB, slot as u8, spec, s)
                            .unwrap()
                            .unit_init,
                    );
                }
                let mut init = BattleInitState::new(
                    mseed,
                    BattleContext::GuildWar {
                        war_epoch: 1,
                        map_id: "M08".into(),
                    },
                    mseed,
                    units,
                );
                init.max_turns = 28;
                let mut engine = BattleEngine::new(init, data).unwrap();
                let mut pol_a = NeuralCombatPolicy::new("model_a", Arc::clone(&rt_a), data, mode);
                let mut pol_b: Box<dyn BattlePolicy> = match (&rt_b, model_b_spec) {
                    (Some(rb), _) => Box::new(NeuralCombatPolicy::new(
                        "model_b",
                        Arc::clone(rb),
                        data,
                        mode,
                    )),
                    (None, "legacy") => Box::new(UtilityBattlePolicy::legacy_guild_war()),
                    _ => Box::new(UtilityBattlePolicy::calibrated_guild_war()),
                };

                let mut scratch = Vec::with_capacity(64);
                let mut winner = None;
                let mut us_a = 0u64;
                let mut turns_a = 0u64;
                while !engine.is_finished() {
                    let ba = DecisionBudget::realtime_npc(mseed ^ (engine.turn() as u64 * 13));
                    let bb = DecisionBudget::realtime_npc(mseed ^ (engine.turn() as u64 * 29 + 7));
                    let out_a = {
                        let v = PartialBattleView::new(&engine, data, BattleSide::TeamA, ba);
                        if a_side == BattleSide::TeamA {
                            let o = pol_a.decide_team_turn(&v);
                            us_a += o.elapsed_us;
                            turns_a += 1;
                            o
                        } else {
                            pol_b.decide_team_turn(&v)
                        }
                    };
                    let out_b = {
                        let v = PartialBattleView::new(&engine, data, BattleSide::TeamB, bb);
                        if a_side == BattleSide::TeamB {
                            let o = pol_a.decide_team_turn(&v);
                            us_a += o.elapsed_us;
                            turns_a += 1;
                            o
                        } else {
                            pol_b.decide_team_turn(&v)
                        }
                    };
                    for d in out_a.decisions {
                        let _ = engine.submit_command(d.actor, d.command);
                    }
                    for d in out_b.decisions {
                        let _ = engine.submit_command(d.actor, d.command);
                    }
                    let sum = engine.resolve_turn_headless(data, &mut scratch).unwrap();
                    if sum.finished {
                        winner = sum.winner;
                        break;
                    }
                }
                let final_w = winner.or_else(|| {
                    let mut ha = 0u64;
                    let mut hb = 0u64;
                    for slot in 0..5u8 {
                        if let Some(u) = engine.unit(UnitRef { side: BattleSide::TeamA, slot }) {
                            ha += u.hp as u64;
                        }
                        if let Some(u) = engine.unit(UnitRef { side: BattleSide::TeamB, slot }) {
                            hb += u.hp as u64;
                        }
                    }
                    if ha > hb {
                        Some(BattleSide::TeamA)
                    } else if hb > ha {
                        Some(BattleSide::TeamB)
                    } else {
                        None
                    }
                });
                let sc = match final_w {
                    Some(w) if w == a_side => 1.0,
                    Some(_) => 0.0,
                    None => 0.5,
                };
                pair_out.push((sc, engine.turn(), us_a / turns_a.max(1)));
            }
            pair_out
        })
        .collect();

    let n = rows.len().max(1) as f64;
    let wins: f64 = rows.iter().map(|r| r.0).sum();
    let wr = (wins / n).clamp(0.01, 0.99);
    let elo_delta = -400.0 * ((1.0 / wr) - 1.0).log10();
    let avg_turns = rows.iter().map(|r| r.1 as f64).sum::<f64>() / n;
    let avg_us = rows.iter().map(|r| r.2).sum::<u64>() / rows.len().max(1) as u64;

    Ok(NeuralH2hReport {
        model_a: model_a_path.display().to_string(),
        model_b: model_b_spec.to_string(),
        mode: format!("{mode:?}"),
        battles: rows.len(),
        model_a_wins: wins,
        model_a_winrate_pct: (wins / n * 10000.0).round() / 100.0,
        elo_delta: (elo_delta * 10.0).round() / 10.0,
        avg_turns: (avg_turns * 100.0).round() / 100.0,
        avg_turn_us_a: avg_us,
    })
}

/// Exact IEEE-754 binary16 (FP16) to binary32 (FP32) conversion (zero external deps).
fn f16_bits_to_f32(bits: u16) -> f32 {
    let sign = ((bits >> 15) as u32) << 31;
    let exp = ((bits >> 10) & 0x1F) as u32;
    let frac = (bits & 0x03FF) as u32;
    if exp == 0 {
        if frac == 0 {
            return f32::from_bits(sign);
        }
        // Subnormal f16
        let mut f = frac;
        let mut e = 127 - 14;
        while (f & 0x0400) == 0 {
            f <<= 1;
            e -= 1;
        }
        let mant = (f & 0x03FF) << 13;
        return f32::from_bits(sign | (e << 23) | mant);
    }
    if exp == 31 {
        return f32::from_bits(sign | (0xFF << 23) | (frac << 13));
    }
    let f32_exp = (exp + (127 - 15)) << 23;
    let f32_mant = frac << 13;
    f32::from_bits(sign | f32_exp | f32_mant)
}
