//! Pure-Rust zero-dependency deterministic cryptographic hashes & symbol projection:
//! - FIPS 180-4 SHA-256 (artifact integrity & core_sha256 pinning)
//! - RFC 7693 BLAKE2b-512 + Box-Muller `sym_vec` / `pool_sym_vec` (bit-exact to Python)

use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

use crate::dynareason::codec::SYM_DIM;

/// Pure-Rust FIPS 180-4 SHA-256 returning lowercase 64-char hex digest.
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
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 64];
    for chunk in padded.chunks_exact(64) {
        for i in 0..16 {
            w[i] = u32::from_be_bytes([chunk[4 * i], chunk[4 * i + 1], chunk[4 * i + 2], chunk[4 * i + 3]]);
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
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g; g = f; f = e; e = d.wrapping_add(t1);
            d = c; c = b; b = a; a = t1.wrapping_add(t2);
        }
        for (dst, add) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *dst = dst.wrapping_add(add);
        }
    }
    let mut out = String::with_capacity(64);
    for word in h {
        use std::fmt::Write;
        let _ = write!(&mut out, "{word:08x}");
    }
    out
}

/// Pure-Rust RFC 7693 BLAKE2b-512 (64-byte digest), bit-exact to Python `hashlib.blake2b`.
pub fn blake2b_512(input: &[u8]) -> [u8; 64] {
    const IV: [u64; 8] = [
        0x6a09e667f3bcc908, 0xbb67ae8584caa73b, 0x3c6ef372fe94f82b, 0xa54ff53a5f1d36f1,
        0x510e527fade682d1, 0x9b05688c2b3e6c1f, 0x1f83d9abfb41bd6b, 0x5be0cd19137e2179,
    ];
    const SIGMA: [[usize; 16]; 12] = [
        [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
        [14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3],
        [11, 8, 12, 0, 5, 2, 15, 13, 10, 14, 3, 6, 7, 1, 9, 4],
        [7, 9, 3, 1, 13, 12, 11, 14, 2, 6, 5, 10, 4, 0, 15, 8],
        [9, 0, 5, 7, 2, 4, 10, 15, 14, 1, 11, 12, 6, 8, 3, 13],
        [2, 12, 6, 10, 0, 11, 8, 3, 4, 13, 7, 5, 15, 14, 1, 9],
        [12, 5, 1, 15, 14, 13, 4, 10, 0, 7, 6, 3, 9, 2, 8, 11],
        [13, 11, 7, 14, 12, 1, 3, 9, 5, 0, 15, 4, 8, 6, 2, 10],
        [6, 15, 14, 9, 11, 3, 0, 8, 12, 2, 13, 7, 1, 4, 10, 5],
        [10, 2, 8, 4, 7, 6, 1, 5, 15, 11, 9, 14, 3, 12, 13, 0],
        [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
        [14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3],
    ];
    let mut h = IV;
    h[0] ^= 0x01010040; // digest_len = 64, fanout = 1, depth = 1

    let compress = |h: &mut [u64; 8], block: &[u8; 128], t: u128, last: bool| {
        let mut m = [0u64; 16];
        for i in 0..16 {
            m[i] = u64::from_le_bytes(block[8 * i..8 * i + 8].try_into().unwrap());
        }
        let mut v = [0u64; 16];
        v[0..8].copy_from_slice(h);
        v[8..16].copy_from_slice(&IV);
        v[12] ^= t as u64;
        v[13] ^= (t >> 64) as u64;
        if last {
            v[14] = !v[14];
        }
        let g = |v: &mut [u64; 16], a: usize, b: usize, c: usize, d: usize, x: u64, y: u64| {
            v[a] = v[a].wrapping_add(v[b]).wrapping_add(x);
            v[d] = (v[d] ^ v[a]).rotate_right(32);
            v[c] = v[c].wrapping_add(v[d]);
            v[b] = (v[b] ^ v[c]).rotate_right(24);
            v[a] = v[a].wrapping_add(v[b]).wrapping_add(y);
            v[d] = (v[d] ^ v[a]).rotate_right(16);
            v[c] = v[c].wrapping_add(v[d]);
            v[b] = (v[b] ^ v[c]).rotate_right(63);
        };
        for s in &SIGMA {
            g(&mut v, 0, 4, 8, 12, m[s[0]], m[s[1]]);
            g(&mut v, 1, 5, 9, 13, m[s[2]], m[s[3]]);
            g(&mut v, 2, 6, 10, 14, m[s[4]], m[s[5]]);
            g(&mut v, 3, 7, 11, 15, m[s[6]], m[s[7]]);
            g(&mut v, 0, 5, 10, 15, m[s[8]], m[s[9]]);
            g(&mut v, 1, 6, 11, 12, m[s[10]], m[s[11]]);
            g(&mut v, 2, 7, 8, 13, m[s[12]], m[s[13]]);
            g(&mut v, 3, 4, 9, 14, m[s[14]], m[s[15]]);
        }
        for i in 0..8 {
            h[i] ^= v[i] ^ v[i + 8];
        }
    };

    let n_blocks = input.len().div_ceil(128).max(1);
    for b_idx in 0..n_blocks {
        let start = b_idx * 128;
        let end = (start + 128).min(input.len());
        let mut block = [0u8; 128];
        block[..(end - start)].copy_from_slice(&input[start..end]);
        compress(&mut h, &block, end as u128, b_idx + 1 == n_blocks);
    }
    let mut out = [0u8; 64];
    for i in 0..8 {
        out[8 * i..8 * i + 8].copy_from_slice(&h[i].to_le_bytes());
    }
    out
}

/// Deterministic 24-dim unit-sphere symbol vector matching Python `kb_compiler.py::sym_np`
/// (memoized globally so 1,000+ concurrent agents perform zero redundant BLAKE2b chains).
pub fn sym_vec(ns: &str, name: &str) -> [f32; SYM_DIM] {
    static CACHE: OnceLock<RwLock<HashMap<(String, String), [f32; SYM_DIM]>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| RwLock::new(HashMap::with_capacity(256)));
    if let Ok(guard) = cache.read() {
        if let Some(&v) = guard.get(&(ns.to_string(), name.to_string())) {
            return v;
        }
    }
    let mut cur = format!("{ns}::{name}").into_bytes();
    let mut raw = Vec::with_capacity(8 * SYM_DIM + 64);
    while raw.len() < 8 * SYM_DIM {
        let d = blake2b_512(&cur);
        raw.extend_from_slice(&d);
        cur = d.to_vec();
    }
    let mut z = [0.0f32; SYM_DIM];
    let mut norm_sq = 0.0f64;
    for i in 0..SYM_DIM {
        let o1 = 8 * i;
        let o2 = o1 + 4;
        let u1 = (u32::from_le_bytes(raw[o1..o1 + 4].try_into().unwrap()) as f64 + 1.0) / 4294967297.0;
        let u2 = (u32::from_le_bytes(raw[o2..o2 + 4].try_into().unwrap()) as f64 + 1.0) / 4294967297.0;
        let val = ((-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos()) as f32;
        z[i] = val;
        norm_sq += (val as f64) * (val as f64);
    }
    let nrm = norm_sq.sqrt();
    if nrm > 1e-12 {
        let inv = (1.0 / nrm) as f32;
        for v in &mut z {
            *v *= inv;
        }
    }
    if let Ok(mut guard) = cache.write() {
        guard.insert((ns.to_string(), name.to_string()), z);
    }
    z
}

/// Pooled normalized tag vector matching Python `kb_compiler.py::pool_np`.
pub fn pool_sym_vec(ns: &str, names: &[String]) -> [f32; SYM_DIM] {
    if names.is_empty() {
        return [0.0f32; SYM_DIM];
    }
    let mut acc = [0.0f32; SYM_DIM];
    for nm in names {
        let v = sym_vec(ns, nm);
        for i in 0..SYM_DIM {
            acc[i] += v[i];
        }
    }
    let nrm: f32 = acc.iter().map(|x| x * x).sum::<f32>().sqrt();
    if nrm > 1e-12 {
        let inv = 1.0 / nrm;
        for v in &mut acc {
            *v *= inv;
        }
    }
    acc
}

