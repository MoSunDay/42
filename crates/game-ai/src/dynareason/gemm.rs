//! Cache-blocked, L1-pinned `sgemm_nt` with runtime-dispatched AVX2+FMA 12-accumulator
//! microkernel on `x86_64` and a portable auto-vectorizable safe fallback for all other targets.

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
unsafe fn sgemm_nt_avx2_fma(
    a: &[f32],
    w: &[f32],
    bias: Option<&[f32]>,
    m: usize,
    k: usize,
    n: usize,
    out: &mut [f32],
) {
    use std::arch::x86_64::*;

    #[inline(always)]
    unsafe fn hsum256(v: __m256) -> f32 {
        let hi = _mm256_extractf128_ps(v, 1);
        let lo = _mm256_castps256_ps128(v);
        let s4 = _mm_add_ps(lo, hi);
        let sh = _mm_movehl_ps(s4, s4);
        let s2 = _mm_add_ps(s4, sh);
        let s1 = _mm_add_ss(s2, _mm_shuffle_ps(s2, s2, 1));
        _mm_cvtss_f32(s1)
    }

    let (m3, n4, k8) = ((m / 3) * 3, (n / 4) * 4, (k / 8) * 8);
    let (ap, wp, op) = (a.as_ptr(), w.as_ptr(), out.as_mut_ptr());

    for j in (0..n4).step_by(4) {
        let (w0p, w1p, w2p, w3p) = (
            wp.add(j * k),
            wp.add((j + 1) * k),
            wp.add((j + 2) * k),
            wp.add((j + 3) * k),
        );
        let (b0, b1, b2, b3) = match bias {
            Some(b) => (b[j], b[j + 1], b[j + 2], b[j + 3]),
            None => (0.0, 0.0, 0.0, 0.0),
        };
        for i in (0..m3).step_by(3) {
            let (a0p, a1p, a2p) = (ap.add(i * k), ap.add((i + 1) * k), ap.add((i + 2) * k));
            let (mut c00, mut c01, mut c02, mut c03) = (
                _mm256_setzero_ps(),
                _mm256_setzero_ps(),
                _mm256_setzero_ps(),
                _mm256_setzero_ps(),
            );
            let (mut c10, mut c11, mut c12, mut c13) = (
                _mm256_setzero_ps(),
                _mm256_setzero_ps(),
                _mm256_setzero_ps(),
                _mm256_setzero_ps(),
            );
            let (mut c20, mut c21, mut c22, mut c23) = (
                _mm256_setzero_ps(),
                _mm256_setzero_ps(),
                _mm256_setzero_ps(),
                _mm256_setzero_ps(),
            );
            let mut t = 0;
            while t < k8 {
                let va0 = _mm256_loadu_ps(a0p.add(t));
                let va1 = _mm256_loadu_ps(a1p.add(t));
                let va2 = _mm256_loadu_ps(a2p.add(t));
                let vw0 = _mm256_loadu_ps(w0p.add(t));
                c00 = _mm256_fmadd_ps(va0, vw0, c00);
                c10 = _mm256_fmadd_ps(va1, vw0, c10);
                c20 = _mm256_fmadd_ps(va2, vw0, c20);
                let vw1 = _mm256_loadu_ps(w1p.add(t));
                c01 = _mm256_fmadd_ps(va0, vw1, c01);
                c11 = _mm256_fmadd_ps(va1, vw1, c11);
                c21 = _mm256_fmadd_ps(va2, vw1, c21);
                let vw2 = _mm256_loadu_ps(w2p.add(t));
                c02 = _mm256_fmadd_ps(va0, vw2, c02);
                c12 = _mm256_fmadd_ps(va1, vw2, c12);
                c22 = _mm256_fmadd_ps(va2, vw2, c22);
                let vw3 = _mm256_loadu_ps(w3p.add(t));
                c03 = _mm256_fmadd_ps(va0, vw3, c03);
                c13 = _mm256_fmadd_ps(va1, vw3, c13);
                c23 = _mm256_fmadd_ps(va2, vw3, c23);
                t += 8;
            }
            let (mut s00, mut s01, mut s02, mut s03) = (
                hsum256(c00) + b0,
                hsum256(c01) + b1,
                hsum256(c02) + b2,
                hsum256(c03) + b3,
            );
            let (mut s10, mut s11, mut s12, mut s13) = (
                hsum256(c10) + b0,
                hsum256(c11) + b1,
                hsum256(c12) + b2,
                hsum256(c13) + b3,
            );
            let (mut s20, mut s21, mut s22, mut s23) = (
                hsum256(c20) + b0,
                hsum256(c21) + b1,
                hsum256(c22) + b2,
                hsum256(c23) + b3,
            );
            for r in k8..k {
                let (va0, va1, va2) = (*a0p.add(r), *a1p.add(r), *a2p.add(r));
                let (vw0, vw1, vw2, vw3) = (*w0p.add(r), *w1p.add(r), *w2p.add(r), *w3p.add(r));
                s00 = va0.mul_add(vw0, s00);
                s01 = va0.mul_add(vw1, s01);
                s02 = va0.mul_add(vw2, s02);
                s03 = va0.mul_add(vw3, s03);
                s10 = va1.mul_add(vw0, s10);
                s11 = va1.mul_add(vw1, s11);
                s12 = va1.mul_add(vw2, s12);
                s13 = va1.mul_add(vw3, s13);
                s20 = va2.mul_add(vw0, s20);
                s21 = va2.mul_add(vw1, s21);
                s22 = va2.mul_add(vw2, s22);
                s23 = va2.mul_add(vw3, s23);
            }
            let (o0, o1, o2) = (
                op.add(i * n + j),
                op.add((i + 1) * n + j),
                op.add((i + 2) * n + j),
            );
            *o0 = s00; *o0.add(1) = s01; *o0.add(2) = s02; *o0.add(3) = s03;
            *o1 = s10; *o1.add(1) = s11; *o1.add(2) = s12; *o1.add(3) = s13;
            *o2 = s20; *o2.add(1) = s21; *o2.add(2) = s22; *o2.add(3) = s23;
        }
        for i in m3..m {
            let aip = ap.add(i * k);
            let (mut c0, mut c1, mut c2, mut c3) = (
                _mm256_setzero_ps(),
                _mm256_setzero_ps(),
                _mm256_setzero_ps(),
                _mm256_setzero_ps(),
            );
            let mut t = 0;
            while t < k8 {
                let va = _mm256_loadu_ps(aip.add(t));
                c0 = _mm256_fmadd_ps(va, _mm256_loadu_ps(w0p.add(t)), c0);
                c1 = _mm256_fmadd_ps(va, _mm256_loadu_ps(w1p.add(t)), c1);
                c2 = _mm256_fmadd_ps(va, _mm256_loadu_ps(w2p.add(t)), c2);
                c3 = _mm256_fmadd_ps(va, _mm256_loadu_ps(w3p.add(t)), c3);
                t += 8;
            }
            let (mut s0, mut s1, mut s2, mut s3) = (
                hsum256(c0) + b0,
                hsum256(c1) + b1,
                hsum256(c2) + b2,
                hsum256(c3) + b3,
            );
            for r in k8..k {
                let va = *aip.add(r);
                s0 = va.mul_add(*w0p.add(r), s0);
                s1 = va.mul_add(*w1p.add(r), s1);
                s2 = va.mul_add(*w2p.add(r), s2);
                s3 = va.mul_add(*w3p.add(r), s3);
            }
            let oi = op.add(i * n + j);
            *oi = s0; *oi.add(1) = s1; *oi.add(2) = s2; *oi.add(3) = s3;
        }
    }
    for j in n4..n {
        let wjp = wp.add(j * k);
        let bj = bias.map_or(0.0, |b| b[j]);
        for i in 0..m {
            let aip = ap.add(i * k);
            let mut c = _mm256_setzero_ps();
            let mut t = 0;
            while t < k8 {
                c = _mm256_fmadd_ps(_mm256_loadu_ps(aip.add(t)), _mm256_loadu_ps(wjp.add(t)), c);
                t += 8;
            }
            let mut s = hsum256(c) + bj;
            for r in k8..k {
                s = (*aip.add(r)).mul_add(*wjp.add(r), s);
            }
            *op.add(i * n + j) = s;
        }
    }
}

/// Cache-blocked, L1-pinned `j`-outer GEMM: `out[m, n] = a[m, k] @ w[n, k]^T + bias[n]`.
pub fn sgemm_nt(
    a: &[f32],
    w: &[f32],
    bias: Option<&[f32]>,
    m: usize,
    k: usize,
    n: usize,
    out: &mut [f32],
) {
    assert_eq!(a.len(), m * k);
    assert_eq!(w.len(), n * k);
    assert_eq!(out.len(), m * n);
    if let Some(b) = bias {
        assert!(b.len() >= n);
    }

    #[cfg(target_arch = "x86_64")]
    {
        if std::arch::is_x86_feature_detected!("avx2") && std::arch::is_x86_feature_detected!("fma")
        {
            // SAFETY: CPU AVX2+FMA verified at runtime; all slice bounds asserted above.
            unsafe {
                sgemm_nt_avx2_fma(a, w, bias, m, k, n, out);
            }
            return;
        }
    }

    let k4 = (k / 4) * 4;
    for j in 0..n {
        let wj = &w[j * k..(j + 1) * k];
        let bj = bias.map_or(0.0, |b| b[j]);
        for i in 0..m {
            let ai = &a[i * k..(i + 1) * k];
            let (mut s0, mut s1, mut s2, mut s3) = (bj, 0.0f32, 0.0f32, 0.0f32);
            let mut t = 0;
            while t < k4 {
                s0 += ai[t] * wj[t];
                s1 += ai[t + 1] * wj[t + 1];
                s2 += ai[t + 2] * wj[t + 2];
                s3 += ai[t + 3] * wj[t + 3];
                t += 4;
            }
            let mut s = (s0 + s1) + (s2 + s3);
            for r in k4..k {
                s += ai[r] * wj[r];
            }
            out[i * n + j] = s;
        }
    }
}
