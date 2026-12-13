//! Pure-Rust zero-external-dep binary codecs & metadata schemas matching `nvllm-dynareason`:
//! - IEEE-754 FP16 -> FP32 decoder
//! - Zero-dep SafeTensors binary reader (`F32`, `F16`, `I8`, `I32`, `U8`/`BOOL`)
//! - Dual-artifact metadata schemas (`CoreManifest`, `DkwHeader`, `DkwpHeader`, `ModelCfg`)

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

pub const ARCH_VERSION: &str = "dynareason-v2-metarl-small-v1";
pub const DKW_FORMAT_VERSION: &str = "dkw-v1";
pub const DKWP_FORMAT_VERSION: &str = "dkwp-v1";
pub const DKW_MAGIC: &[u8; 8] = b"DRDKW001";
pub const DKWP_MAGIC: &[u8; 8] = b"DRDKWP01";
pub const SYM_DIM: usize = 24;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct EncCfg {
    pub d_model: usize,
    #[serde(default = "def_num_freqs")]
    pub num_freqs: usize,
    #[serde(default)]
    pub entity_num_fields: usize,
    #[serde(default)]
    pub card_num_fields: usize,
    #[serde(default)]
    pub global_num_fields: usize,
}

fn def_num_freqs() -> usize {
    5
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct BackboneCfg {
    pub d_model: usize,
    pub n_heads: usize,
    pub d_ff: usize,
    pub n_unique_layers: usize,
    pub n_slots: usize,
    pub max_steps: usize,
    #[serde(default = "def_min_steps")]
    pub min_steps: usize,
    #[serde(default = "def_halt")]
    pub halt_threshold: f32,
    pub fw_heads: usize,
    pub fw_dk: usize,
    pub fw_dv: usize,
}

fn def_min_steps() -> usize {
    2
}
fn def_halt() -> f32 {
    0.9
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ModelCfg {
    pub d_model: usize,
    pub d_ptr: usize,
    pub lora_rank: usize,
    pub op_rank: usize,
    pub enc: EncCfg,
    pub bb: BackboneCfg,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct TensorMeta {
    pub scheme: String,
    pub shape: Vec<usize>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct CoreManifest {
    pub arch_version: String,
    pub quant_mode: String,
    pub core_sha256: String,
    pub artifact_file: String,
    pub artifact_sha256: String,
    pub cfg: ModelCfg,
    pub tensors: HashMap<String, TensorMeta>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct DkwHeader {
    pub format_version: String,
    pub kind: String,
    pub arch_version: String,
    pub kb_version: String,
    pub kb_sha256: String,
    pub compatible_core_sha256: String,
    pub active_records: usize,
    pub num_cards: usize,
    pub payload_sha256: String,
    pub payload_bytes: usize,
    pub card_ids: Vec<String>,
    pub scales: serde_json::Value,
    #[serde(default)]
    pub rel_tags: Vec<String>,
    #[serde(default)]
    pub pet_skill_tags: HashMap<String, Vec<String>>,
    #[serde(default)]
    pub patch_history: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct DkwpHeader {
    pub format_version: String,
    pub kind: String,
    pub arch_version: String,
    pub patch_id: String,
    pub base_kb_version: String,
    pub target_kb_version: String,
    pub base_kb_sha256: String,
    pub target_kb_sha256: String,
    pub compatible_core_sha256: String,
    pub payload_sha256: String,
    pub payload_bytes: usize,
    #[serde(default)]
    pub touched_card_indices: Vec<usize>,
    #[serde(default)]
    pub appended_card_ids: Vec<String>,
    #[serde(default)]
    pub rules_changed: bool,
    #[serde(default)]
    pub glob_changed: bool,
    #[serde(default)]
    pub hyperlora_changed: bool,
    pub scales: Option<serde_json::Value>,
    pub active_records: usize,
}

/// Bit-exact IEEE-754 half-precision (`f16` LE bits) to `f32` conversion.
#[inline]
pub fn f16_bits_to_f32(bits: u16) -> f32 {
    let sign = ((bits >> 15) as u32) << 31;
    let exp = ((bits >> 10) & 0x1f) as u32;
    let mant = (bits & 0x03ff) as u32;
    let out_bits = if exp == 0 {
        if mant == 0 {
            sign
        } else {
            let mut m = mant;
            let mut e = 127 - 14;
            while (m & 0x0400) == 0 {
                m <<= 1;
                e -= 1;
            }
            sign | (e << 23) | ((m & 0x03ff) << 13)
        }
    } else if exp == 31 {
        sign | (0xff << 23) | (mant << 13)
    } else {
        sign | ((exp + 127 - 15) << 23) | (mant << 13)
    };
    f32::from_bits(out_bits)
}

#[derive(Debug, Clone, Deserialize)]
struct StEntry {
    dtype: String,
    shape: Vec<usize>,
    data_offsets: [usize; 2],
}

/// Zero-dep SafeTensors binary archive reader supporting F32, F16, I8, I32, and U8/BOOL tensors.
pub struct SafeTensorsView<'a> {
    data: &'a [u8],
    entries: HashMap<String, StEntry>,
}

impl<'a> SafeTensorsView<'a> {
    pub fn parse(raw: &'a [u8]) -> Result<Self, String> {
        if raw.len() < 8 {
            return Err("safetensors buffer too short (< 8 bytes)".into());
        }
        let hdr_len = u64::from_le_bytes(raw[0..8].try_into().unwrap()) as usize;
        if 8 + hdr_len > raw.len() {
            return Err(format!("safetensors header_len {hdr_len} exceeds buffer {}", raw.len()));
        }
        let hdr_map: HashMap<String, serde_json::Value> =
            serde_json::from_slice(&raw[8..8 + hdr_len])
                .map_err(|e| format!("parse safetensors header JSON: {e}"))?;
        let mut entries = HashMap::with_capacity(hdr_map.len());
        for (k, v) in hdr_map {
            if k == "__metadata__" {
                continue;
            }
            let entry: StEntry = serde_json::from_value(v)
                .map_err(|e| format!("parse safetensors entry '{k}': {e}"))?;
            entries.insert(k, entry);
        }
        Ok(Self { data: &raw[8 + hdr_len..], entries })
    }

    pub fn contains(&self, name: &str) -> bool {
        self.entries.contains_key(name)
    }

    pub fn tensor_bytes(&self, name: &str) -> Result<(&str, &[usize], &'a [u8]), String> {
        let e = self.entries.get(name).ok_or_else(|| format!("missing tensor '{name}'"))?;
        let [s, end] = e.data_offsets;
        if end > self.data.len() || s > end {
            return Err(format!("tensor '{name}' offsets [{s}, {end}] out of range {}", self.data.len()));
        }
        Ok((&e.dtype, &e.shape, &self.data[s..end]))
    }

    pub fn decode_f32(&self, name: &str) -> Result<(Vec<usize>, Vec<f32>), String> {
        let (dtype, shape, bytes) = self.tensor_bytes(name)?;
        let vals = match dtype {
            "F32" => bytes.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect(),
            "F16" => bytes.chunks_exact(2).map(|c| f16_bits_to_f32(u16::from_le_bytes(c.try_into().unwrap()))).collect(),
            other => return Err(format!("unsupported float dtype '{other}' for '{name}'")),
        };
        Ok((shape.to_vec(), vals))
    }

    pub fn decode_u8(&self, name: &str) -> Result<(Vec<usize>, Vec<u8>), String> {
        let (dtype, shape, bytes) = self.tensor_bytes(name)?;
        if dtype != "U8" && dtype != "BOOL" {
            return Err(format!("expected U8/BOOL for '{name}', got {dtype}"));
        }
        Ok((shape.to_vec(), bytes.to_vec()))
    }

    pub fn decode_i32(&self, name: &str) -> Result<(Vec<usize>, Vec<i32>), String> {
        let (dtype, shape, bytes) = self.tensor_bytes(name)?;
        if dtype != "I32" {
            return Err(format!("expected I32 for '{name}', got {dtype}"));
        }
        let vals = bytes.chunks_exact(4).map(|c| i32::from_le_bytes(c.try_into().unwrap())).collect();
        Ok((shape.to_vec(), vals))
    }

    pub fn decode_int8_per_channel(&self, name: &str) -> Result<(Vec<usize>, Vec<f32>), String> {
        let (q_dt, q_sh, q_bytes) = self.tensor_bytes(&format!("{name}.qweight"))?;
        if q_dt != "I8" {
            return Err(format!("expected I8 for '{name}.qweight', got {q_dt}"));
        }
        let (_, sc_vals) = self.decode_f32(&format!("{name}.scale"))?;
        let n_ch = sc_vals.len().max(1);
        let row_len = q_bytes.len() / n_ch;
        let mut out = Vec::with_capacity(q_bytes.len());
        for (ch, &sc) in sc_vals.iter().enumerate() {
            let base = ch * row_len;
            for &b in &q_bytes[base..base + row_len] {
                out.push((b as i8 as f32) * sc);
            }
        }
        Ok((q_sh.to_vec(), out))
    }
}
