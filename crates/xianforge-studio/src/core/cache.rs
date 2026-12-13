//! Pure Rust Zero-Dependency SHA-256 Content Hasher & Incremental Build Cache (`dist/.build_cache.json`).

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use super::data::{parse_json, Value};

pub const ENGINE_CACHE_VERSION: &str = "xianforge-rust-2.1";

/// Pure Rust FIPS 180-4 SHA-256 implementation (zero external crates).
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];

    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];

    let bit_len = (data.len() as u64) * 8;
    let mut padded = Vec::with_capacity((data.len() + 9).div_ceil(64) * 64);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 64];
    for chunk in padded.as_chunks::<64>().0 {
        for i in 0..16 {
            w[i] = u32::from_be_bytes([chunk[i * 4], chunk[i * 4 + 1], chunk[i * 4 + 2], chunk[i * 4 + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = String::with_capacity(64);
    for word in h {
        out.push_str(&format!("{word:08x}"));
    }
    out
}

pub fn sha256_file(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    Ok(sha256_hex(&bytes))
}

#[derive(Debug, Clone)]
pub struct CacheEntry {
    pub hash: String,
    pub built_unix: u64,
    pub total_frames: usize,
    pub triangles: usize,
    pub vertices: usize,
    pub files: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct BuildCache {
    pub entries: BTreeMap<String, CacheEntry>,
}

impl BuildCache {
    pub fn load(dist_dir: &Path) -> Self {
        let p = dist_dir.join(".build_cache.json");
        let Ok(txt) = fs::read_to_string(&p) else { return Self::default(); };
        let Ok(val) = parse_json(&txt) else { return Self::default(); };
        if val.get_str("engine_version", "") != ENGINE_CACHE_VERSION {
            return Self::default();
        }
        let mut entries = BTreeMap::new();
        if let Some(map) = val.get("entries").and_then(|v| v.as_map()) {
            for (k, ev) in map {
                let hash = ev.get_str("hash", "");
                if hash.is_empty() {
                    continue;
                }
                entries.insert(
                    k.clone(),
                    CacheEntry {
                        hash,
                        built_unix: ev.get_i64("built_unix", 0).max(0) as u64,
                        total_frames: ev.get_i64("total_frames", 0).max(0) as usize,
                        triangles: ev.get_i64("triangles", 0).max(0) as usize,
                        vertices: ev.get_i64("vertices", 0).max(0) as usize,
                        files: ev.get_string_list("files").unwrap_or_default(),
                    },
                );
            }
        }
        Self { entries }
    }

    pub fn save(&self, dist_dir: &Path) -> Result<(), String> {
        fs::create_dir_all(dist_dir).map_err(|e| e.to_string())?;
        let mut em = Value::empty_map();
        for (k, e) in &self.entries {
            let mut v = Value::empty_map();
            v.insert("hash", Value::Str(e.hash.clone()));
            v.insert("built_unix", Value::Int(e.built_unix as i64));
            v.insert("total_frames", Value::Int(e.total_frames as i64));
            v.insert("triangles", Value::Int(e.triangles as i64));
            v.insert("vertices", Value::Int(e.vertices as i64));
            v.insert("files", Value::Seq(e.files.iter().map(|s| Value::Str(s.clone())).collect()));
            em.insert(k.clone(), v);
        }
        let mut root = Value::empty_map();
        root.insert("engine_version", Value::Str(ENGINE_CACHE_VERSION.into()));
        root.insert("entries", em);
        fs::write(dist_dir.join(".build_cache.json"), root.to_json_pretty() + "\n")
            .map_err(|e| e.to_string())
    }

    /// Check if `asset_id` has an exact hash match AND all required built files exist on disk.
    pub fn is_valid_hit(&self, asset_id: &str, hash: &str, dist_dir: &Path) -> bool {
        let Some(entry) = self.entries.get(asset_id) else {
            return false;
        };
        if entry.hash != hash {
            return false;
        }
        let dir = dist_dir.join(asset_id);
        if !dir.join("atlas.json").is_file() || !dir.join("preview.png").is_file() {
            return false;
        }
        for fname in &entry.files {
            if !dir.join(fname).is_file() {
                return false;
            }
        }
        true
    }

    pub fn record(
        &mut self,
        asset_id: &str,
        hash: String,
        total_frames: usize,
        triangles: usize,
        vertices: usize,
        files: Vec<String>,
    ) {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        self.entries.insert(
            asset_id.to_string(),
            CacheEntry {
                hash,
                built_unix: now,
                total_frames,
                triangles,
                vertices,
                files,
            },
        );
    }
}

/// Deterministically hash the resolved blueprint (including inherited `extends` & dye) + build options.
pub fn compute_blueprint_build_hash(
    resolved_bp: &Value,
    frame_size: Option<u32>,
    directions: Option<usize>,
    animations: Option<&[String]>,
    ssaa: Option<u32>,
    export_3d: bool,
) -> String {
    let mut payload = String::new();
    payload.push_str(ENGINE_CACHE_VERSION);
    payload.push('|');
    payload.push_str(&resolved_bp.to_json_compact());
    payload.push('|');
    payload.push_str(&format!("{frame_size:?}|{directions:?}|{animations:?}|{ssaa:?}|{export_3d}"));
    sha256_hex(payload.as_bytes())
}
