//! Dual-artifact loader (`core.safetensors` + `DRDKW001` `.dkw` / `DRDKWP01` `.dkwp`)
//! matching `nvllm-dynareason` byte-for-byte with strict integrity & compatibility interception.

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use crate::dynareason::codec::{
    CoreManifest, DkwHeader, DkwpHeader, ModelCfg, SafeTensorsView, ARCH_VERSION,
    DKWP_FORMAT_VERSION, DKWP_MAGIC, DKW_FORMAT_VERSION, DKW_MAGIC, SYM_DIM,
};
use crate::dynareason::hash::sha256_hex;

#[derive(Debug, Clone)]
pub struct DenseParam {
    pub shape: Vec<usize>,
    pub data: Vec<f32>,
}

/// Verified immutable frozen Tier-0 core weights (`optimizer_steps == 0`), shared via `Arc`.
pub struct LoadedCoreParams {
    pub manifest: CoreManifest,
    pub params: HashMap<String, DenseParam>,
}

impl LoadedCoreParams {
    #[inline]
    pub fn get(&self, name: &str) -> Result<&DenseParam, String> {
        self.params
            .get(name)
            .ok_or_else(|| format!("missing core parameter '{name}'"))
    }

    #[inline]
    pub fn cfg(&self) -> &ModelCfg {
        &self.manifest.cfg
    }
}

/// Load and strictly verify a frozen `core.safetensors` package (`FP32` / `FP16` / `INT8-PerChannel`).
pub fn load_and_verify_core(
    core_dir: &Path,
    expected_core_sha256: Option<&str>,
) -> Result<Arc<LoadedCoreParams>, String> {
    let mf_path = core_dir.join("core_manifest.json");
    let mf_raw = fs::read_to_string(&mf_path)
        .map_err(|e| format!("read {}: {e}", mf_path.display()))?;
    let manifest: CoreManifest = serde_json::from_str(&mf_raw)
        .map_err(|e| format!("parse {}: {e}", mf_path.display()))?;
    if manifest.arch_version != ARCH_VERSION {
        return Err(format!(
            "core arch_version mismatch: got {}, expected {ARCH_VERSION}",
            manifest.arch_version
        ));
    }
    if let Some(exp) = expected_core_sha256 {
        if manifest.core_sha256 != exp {
            return Err(format!(
                "core_sha256 mismatch: expected {exp}, got {}",
                manifest.core_sha256
            ));
        }
    }

    let st_path = core_dir.join(&manifest.artifact_file);
    let raw_bytes = fs::read(&st_path)
        .map_err(|e| format!("read {}: {e}", st_path.display()))?;
    let actual_sha = sha256_hex(&raw_bytes);
    if actual_sha != manifest.artifact_sha256 {
        return Err(format!(
            "corrupted core.safetensors: artifact_sha256 mismatch ({actual_sha} != {})",
            manifest.artifact_sha256
        ));
    }

    let st = SafeTensorsView::parse(&raw_bytes)?;
    let mut params = HashMap::with_capacity(manifest.tensors.len() + 2);
    for (name, meta) in &manifest.tensors {
        let (shape, data) = match meta.scheme.as_str() {
            "fp32" | "fp16" => st.decode_f32(name)?,
            "int8_per_channel" => st.decode_int8_per_channel(name)?,
            other => return Err(format!("unsupported tensor scheme '{other}' for '{name}'")),
        };
        if shape != meta.shape {
            return Err(format!(
                "shape mismatch for '{name}': safetensors {shape:?} != manifest {:?}",
                meta.shape
            ));
        }
        params.insert(name.clone(), DenseParam { shape, data });
    }

    // Pre-slice hd.cref.w1 = [W_cs | W_ev | W_dmax | W_dmean] for exact 2x faster factored GEMM!
    if let Some(w1) = params.get("hd.cref.w1") {
        let dp = manifest.cfg.d_ptr;
        if w1.shape == [dp, 4 * dp] {
            let mut ev_w = Vec::with_capacity(dp * dp);
            let mut cs_sum_w = Vec::with_capacity(dp * dp);
            let mut dmax_w = Vec::with_capacity(dp * dp);
            let mut dmean_w = Vec::with_capacity(dp * dp);
            for r in 0..dp {
                let row = &w1.data[r * 4 * dp..(r + 1) * 4 * dp];
                let (w_cs, w_ev, w_dm, w_dn) = (
                    &row[0..dp],
                    &row[dp..2 * dp],
                    &row[2 * dp..3 * dp],
                    &row[3 * dp..4 * dp],
                );
                ev_w.extend_from_slice(w_ev);
                dmax_w.extend_from_slice(w_dm);
                dmean_w.extend_from_slice(w_dn);
                for c in 0..dp {
                    cs_sum_w.push(w_cs[c] + w_dm[c] + w_dn[c]);
                }
            }
            for (k, data) in [
                ("hd.cref.w1_ev", ev_w),
                ("hd.cref.w1_cs_sum", cs_sum_w),
                ("hd.cref.w1_dmax", dmax_w),
                ("hd.cref.w1_dmean", dmean_w),
            ] {
                params.insert(k.to_string(), DenseParam { shape: vec![dp, dp], data });
            }
        }
    }

    Ok(Arc::new(LoadedCoreParams { manifest, params }))
}

/// Parsed dynamic knowledge weights (`kb_vN.dkw`), immutable once built for lock-free RCU sharing.
pub struct KbWeights {
    pub header: DkwHeader,
    pub card_id_to_idx: HashMap<String, usize>,
    pub num_cards: usize,
    pub num_facts: usize,
    pub d_model: usize,
    pub card_emb: Vec<f32>,     // [C, d_model]
    pub kb_facts: Vec<f32>,     // [R, 54]
    pub kb_mask: Vec<bool>,     // [R]
    pub active_facts: Vec<usize>,
    pub raw_card_sym: Vec<f32>, // [C, 24]
    pub raw_card_tag: Vec<f32>, // [C, 24]
    pub raw_card_num: Vec<f32>, // [C, 19]
    pub glob_base: [f32; 14],
    pub glob_sym: [f32; SYM_DIM],
    pub rollback_parent: Option<Arc<KbWeights>>,
}

impl KbWeights {
    #[inline]
    pub fn scale_f32(&self, key: &str, default: f32) -> f32 {
        self.header
            .scales
            .get(key)
            .and_then(|v| v.as_f64())
            .map(|v| v as f32)
            .unwrap_or(default)
    }

    pub fn is_support_class(&self, cls: &str) -> bool {
        self.header
            .scales
            .get("support_classes")
            .and_then(|v| v.as_array())
            .is_some_and(|arr| arr.iter().any(|x| x.as_str().is_some_and(|s| s.eq_ignore_ascii_case(cls))))
    }

    pub fn lookup_card_idx(&self, card_id: &str) -> usize {
        if let Some(&idx) = self.card_id_to_idx.get(card_id) {
            return idx;
        }
        if let Some(&idx) = self.card_id_to_idx.get("core:basic_attack") {
            return idx;
        }
        0
    }
}

fn unpack_frame<'a>(raw: &'a [u8], expected_magic: &[u8; 8]) -> Result<(&'a [u8], &'a [u8]), String> {
    if raw.len() < 12 {
        return Err("truncated DKW/DKWP binary (< 12 bytes)".into());
    }
    if &raw[0..8] != expected_magic {
        return Err(format!("invalid magic {:?}, expected {:?}", &raw[0..8], expected_magic));
    }
    let hdr_len = u32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]) as usize;
    if 12 + hdr_len > raw.len() {
        return Err(format!("truncated header: declared {hdr_len} bytes, total {}", raw.len()));
    }
    Ok((&raw[12..12 + hdr_len], &raw[12 + hdr_len..]))
}

pub fn load_and_verify_dkw_bytes(
    raw: &[u8],
    expected_core_sha256: Option<&str>,
) -> Result<Arc<KbWeights>, String> {
    let (hdr_bytes, payload) = unpack_frame(raw, DKW_MAGIC)?;
    let header: DkwHeader = serde_json::from_slice(hdr_bytes)
        .map_err(|e| format!("parse DKW header JSON: {e}"))?;
    if header.format_version != DKW_FORMAT_VERSION {
        return Err(format!("unsupported DKW format_version: {}", header.format_version));
    }
    if header.arch_version != ARCH_VERSION {
        return Err(format!("DKW arch_version {} != {ARCH_VERSION}", header.arch_version));
    }
    if let Some(exp) = expected_core_sha256 {
        if header.compatible_core_sha256 != exp {
            return Err(format!(
                "DKW compatible_core_sha256 mismatch: expected {exp}, got {}",
                header.compatible_core_sha256
            ));
        }
    }
    if payload.len() != header.payload_bytes || sha256_hex(payload) != header.payload_sha256 {
        return Err("corrupted DKW payload: length or SHA-256 mismatch".into());
    }

    let st = SafeTensorsView::parse(payload)?;
    let (ce_sh, card_emb) = st.decode_f32("dyn.card_emb")?;
    let (kf_sh, kb_facts) = st.decode_f32("dyn.kb_facts")?;
    let (_, km_u8) = st.decode_u8("dyn.kb_mask")?;
    let (_, raw_card_sym) = st.decode_f32("dyn.card_sym")?;
    let (_, raw_card_tag) = st.decode_f32("dyn.card_tag")?;
    let (_, raw_card_num) = st.decode_f32("dyn.card_num")?;
    let (_, gb_v) = st.decode_f32("dyn.glob_base")?;
    let (_, gs_v) = st.decode_f32("dyn.glob_sym")?;
    if gb_v.len() != 14 || gs_v.len() != SYM_DIM {
        return Err(format!("invalid glob dims: base={}, sym={}", gb_v.len(), gs_v.len()));
    }
    let mut glob_base = [0.0f32; 14];
    glob_base.copy_from_slice(&gb_v);
    let mut glob_sym = [0.0f32; SYM_DIM];
    glob_sym.copy_from_slice(&gs_v);

    let kb_mask: Vec<bool> = km_u8.iter().map(|&b| b != 0).collect();
    let active_facts: Vec<usize> = kb_mask.iter().enumerate().filter_map(|(i, &m)| m.then_some(i)).collect();
    let card_id_to_idx: HashMap<String, usize> =
        header.card_ids.iter().enumerate().map(|(i, id)| (id.clone(), i)).collect();

    Ok(Arc::new(KbWeights {
        num_cards: ce_sh[0],
        d_model: ce_sh[1],
        num_facts: kf_sh[0],
        header,
        card_id_to_idx,
        card_emb,
        kb_facts,
        kb_mask,
        active_facts,
        raw_card_sym,
        raw_card_tag,
        raw_card_num,
        glob_base,
        glob_sym,
        rollback_parent: None,
    }))
}

pub fn load_and_verify_dkw_file(
    path: &Path,
    expected_core_sha256: Option<&str>,
) -> Result<Arc<KbWeights>, String> {
    let raw = fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    load_and_verify_dkw_bytes(&raw, expected_core_sha256)
}

fn scatter_rows(base: &[f32], new_rows: usize, cols: usize, indices: &[usize], slices: &[f32]) -> Vec<f32> {
    let mut out = vec![0.0f32; new_rows * cols];
    let copy_len = base.len().min(out.len());
    out[..copy_len].copy_from_slice(&base[..copy_len]);
    for (k, &row_idx) in indices.iter().enumerate() {
        let dst = row_idx * cols;
        let src = k * cols;
        out[dst..dst + cols].copy_from_slice(&slices[src..src + cols]);
    }
    out
}

/// Apply sparse `.dkwp` delta patch onto `base`, returning a new `Arc<KbWeights>` with O(1) rollback pointer.
pub fn apply_dkwp_patch_bytes(
    base: &Arc<KbWeights>,
    raw: &[u8],
    expected_core_sha256: Option<&str>,
) -> Result<Arc<KbWeights>, String> {
    let (hdr_bytes, payload) = unpack_frame(raw, DKWP_MAGIC)?;
    let ph: DkwpHeader = serde_json::from_slice(hdr_bytes)
        .map_err(|e| format!("parse DKWP header JSON: {e}"))?;
    if ph.format_version != DKWP_FORMAT_VERSION {
        return Err(format!("unsupported DKWP format_version: {}", ph.format_version));
    }
    if ph.arch_version != base.header.arch_version {
        return Err(format!("DKWP arch_version {} != {}", ph.arch_version, base.header.arch_version));
    }
    let core_ref = expected_core_sha256.unwrap_or(&base.header.compatible_core_sha256);
    if ph.compatible_core_sha256 != core_ref {
        return Err(format!(
            "DKWP compatible_core_sha256 mismatch: expected {core_ref}, got {}",
            ph.compatible_core_sha256
        ));
    }
    if ph.base_kb_sha256 != base.header.kb_sha256 {
        return Err(format!(
            "DKWP base_kb_sha256 mismatch: expected {}, active KB is {}",
            ph.base_kb_sha256, base.header.kb_sha256
        ));
    }
    if payload.len() != ph.payload_bytes || sha256_hex(payload) != ph.payload_sha256 {
        return Err("corrupted DKWP payload: length or SHA-256 mismatch".into());
    }

    let st = SafeTensorsView::parse(payload)?;
    let mut new_cids = base.header.card_ids.clone();
    new_cids.extend(ph.appended_card_ids.iter().cloned());
    let new_c = new_cids.len();
    let d_m = base.d_model;

    let (mut card_emb, mut raw_card_sym, mut raw_card_tag, mut raw_card_num) = (
        base.card_emb.clone(),
        base.raw_card_sym.clone(),
        base.raw_card_tag.clone(),
        base.raw_card_num.clone(),
    );
    if st.contains("delta.card_indices") {
        let idxs: Vec<usize> = st.decode_i32("delta.card_indices")?.1.into_iter().map(|x| x as usize).collect();
        if st.contains("delta.card_emb") {
            card_emb = scatter_rows(&card_emb, new_c, d_m, &idxs, &st.decode_f32("delta.card_emb")?.1);
        }
        if st.contains("delta.card_sym") {
            raw_card_sym = scatter_rows(&raw_card_sym, new_c, SYM_DIM, &idxs, &st.decode_f32("delta.card_sym")?.1);
        }
        if st.contains("delta.card_tag") {
            raw_card_tag = scatter_rows(&raw_card_tag, new_c, SYM_DIM, &idxs, &st.decode_f32("delta.card_tag")?.1);
        }
        if st.contains("delta.card_num") {
            raw_card_num = scatter_rows(&raw_card_num, new_c, 19, &idxs, &st.decode_f32("delta.card_num")?.1);
        }
    }

    let (kb_facts, kb_mask, num_facts) = if ph.rules_changed {
        let (f_sh, f_v) = st.decode_f32("delta.kb_facts")?;
        let (_, m_u8) = st.decode_u8("delta.kb_mask")?;
        (f_v, m_u8.into_iter().map(|b| b != 0).collect::<Vec<_>>(), f_sh[0])
    } else {
        (base.kb_facts.clone(), base.kb_mask.clone(), base.num_facts)
    };
    let (mut glob_base, mut glob_sym) = (base.glob_base, base.glob_sym);
    if ph.glob_changed {
        let (_, gb) = st.decode_f32("delta.glob_base")?;
        let (_, gs) = st.decode_f32("delta.glob_sym")?;
        glob_base.copy_from_slice(&gb);
        glob_sym.copy_from_slice(&gs);
    }

    let mut new_hdr = base.header.clone();
    new_hdr.kb_version = ph.target_kb_version;
    new_hdr.kb_sha256 = ph.target_kb_sha256;
    new_hdr.num_cards = new_c;
    new_hdr.active_records = ph.active_records;
    new_hdr.card_ids = new_cids;
    if let Some(sc) = ph.scales {
        new_hdr.scales = sc;
    }
    new_hdr.patch_history.push(ph.patch_id);
    let card_id_to_idx: HashMap<String, usize> =
        new_hdr.card_ids.iter().enumerate().map(|(i, id)| (id.clone(), i)).collect();
    let active_facts: Vec<usize> = kb_mask.iter().enumerate().filter_map(|(i, &m)| m.then_some(i)).collect();

    Ok(Arc::new(KbWeights {
        header: new_hdr,
        card_id_to_idx,
        num_cards: new_c,
        num_facts,
        d_model: d_m,
        card_emb,
        kb_facts,
        kb_mask,
        active_facts,
        raw_card_sym,
        raw_card_tag,
        raw_card_num,
        glob_base,
        glob_sym,
        rollback_parent: Some(Arc::clone(base)),
    }))
}
