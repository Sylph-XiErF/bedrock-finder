//! AVX2 feasibility check for `pos_seed` (Mth.getSeed).
//!
//! Scalar version:
//!   l = (x*3129871) ^ (z*116129781) ^ y      // 64-bit, x*mul is int-overflow then sign-extend
//!   l = l*l*42317861 + l*11
//!   return l >> 16                            // arithmetic shift
//!
//! The only hard part on AVX2 is the 64x64 -> 64 multiply: there is no
//! single instruction for it, so it is assembled from three `mul_epu32`
//! (32x32 -> 64) plus shifts.
//!
//! Run: cargo run --release --bin avx2_bench

use std::time::Instant;

#[inline(always)]
fn pos_seed_scalar(x: i32, y: i32, z: i32) -> i64 {
    let xm = (x.wrapping_mul(3129871)) as i64;
    let zm = (z as i64).wrapping_mul(116129781);
    let mut l = xm ^ zm ^ (y as i64);
    l = l.wrapping_mul(l).wrapping_mul(42317861).wrapping_add(l.wrapping_mul(11));
    l >> 16
}

#[cfg(target_arch = "x86_64")]
mod v4 {
    use core::arch::x86_64::*;

    /// 64x64 -> low 64 multiply, lane-wise on 4 x u64.
    #[inline(always)]
    unsafe fn mul64(a: __m256i, b: __m256i) -> __m256i {
        // split into 32-bit halves
        let a_hi = _mm256_srli_epi64(a, 32);
        let b_hi = _mm256_srli_epi64(b, 32);
        // low32(a) * low32(b)
        let ll = _mm256_mul_epu32(a, b);
        // high32(a) * low32(b)  and  low32(a) * high32(b)
        let hl = _mm256_mul_epu32(a_hi, b);
        let lh = _mm256_mul_epu32(a, b_hi);
        // cross terms only matter in the upper 32 bits
        let cross = _mm256_slli_epi64(_mm256_add_epi64(hl, lh), 32);
        _mm256_add_epi64(ll, cross)
    }

    #[target_feature(enable = "avx2")]
    pub unsafe fn pos_seed4(xs: [i32; 4], y: i32, zs: [i32; 4]) -> [i64; 4] {
        // x*3129871 with int overflow, then sign-extend to 64-bit
        let xs_v = _mm_loadu_si128(xs.as_ptr() as *const __m128i);
        let xm32 = _mm_mullo_epi32(xs_v, _mm_set1_epi32(3129871));
        // widen 4 x i32 -> 4 x i64 with sign extension
        let xm = _mm256_cvtepi32_epi64(xm32);

        let zs_v = _mm_loadu_si128(zs.as_ptr() as *const __m128i);
        let zm = _mm256_mul_epi32(
            _mm256_cvtepi32_epi64(zs_v),
            _mm256_set1_epi64x(116129781),
        );

        let yv = _mm256_set1_epi64x(y as i64);
        let mut l = _mm256_xor_si256(_mm256_xor_si256(xm, zm), yv);

        // l = l*l*42317861 + l*11
        let ll = mul64(l, l);
        let ll_w = mul64(ll, _mm256_set1_epi64x(42317861));
        let l11 = mul64(l, _mm256_set1_epi64x(11));
        l = _mm256_add_epi64(ll_w, l11);

        // arithmetic shift right by 16
        l = _mm256_srai_epi64(l, 16);

        let mut out = [0i64; 4];
        _mm256_storeu_si256(out.as_mut_ptr() as *mut __m256i, l);
        out
    }
}

fn main() {
    println!("=== correctness ===");
    let xs: [i32; 4] = [0, -16, 507, 523456];
    let zs: [i32; 4] = [0, 31, -55078, -12345];
    let y = -60;

    #[cfg(target_arch = "x86_64")]
    let simd = unsafe { v4::pos_seed4(xs, y, zs) };
    let mut ok = true;
    for i in 0..4 {
        let s = pos_seed_scalar(xs[i], y, zs[i]);
        #[cfg(target_arch = "x86_64")]
        {
            let m = simd[i];
            let flag = if s == m { "OK " } else { "BAD" };
            if s != m {
                ok = false;
            }
            println!("  {flag} ({}, {}, {}) scalar={s} avx2={m}", xs[i], y, zs[i]);
        }
    }
    println!("  => {}", if ok { "all match" } else { "MISMATCH" });

    println!("\n=== throughput ===");
    const N: usize = 20_000_000;
    let mut base = [0i32; 4];
    for i in 0..4 {
        base[i] = (i as i32) * 7 - 11;
    }

    // scalar: 4 independent calls per iteration (same work as one SIMD iteration)
    let t0 = Instant::now();
    let mut acc_s: i64 = 0;
    for i in 0..N {
        let x = base[0] + i as i32;
        let z = base[1] - i as i32;
        acc_s ^= pos_seed_scalar(x, y, z);
        acc_s ^= pos_seed_scalar(x + 1, y, z);
        acc_s ^= pos_seed_scalar(x, y, z + 1);
        acc_s ^= pos_seed_scalar(x + 1, y, z + 1);
    }
    let ds = t0.elapsed();

    #[cfg(target_arch = "x86_64")]
    let t1 = Instant::now();
    #[cfg(target_arch = "x86_64")]
    let mut acc_v: i64 = 0;
    #[cfg(target_arch = "x86_64")]
    for i in 0..N {
        let x = base[0] + i as i32;
        let z = base[1] - i as i32;
        let r = unsafe { v4::pos_seed4([x, x + 1, x, x + 1], y, [z, z, z + 1, z + 1]) };
        acc_v ^= r[0] ^ r[1] ^ r[2] ^ r[3];
    }
    #[cfg(target_arch = "x86_64")]
    let dv = t1.elapsed();

    println!("  scalar  4x {N}: {:?}  ({:.1} M/s)", ds, N as f64 / ds.as_secs_f64() / 1e6);
    #[cfg(target_arch = "x86_64")]
    println!("  avx2    4x {N}: {:?}  ({:.1} M/s)", dv, N as f64 / dv.as_secs_f64() / 1e6);
    #[cfg(target_arch = "x86_64")]
    println!("  speedup: {:.2}x", ds.as_secs_f64() / dv.as_secs_f64());
    #[cfg(target_arch = "x86_64")]
    println!("  (checksums {} / {} — ignore, just prevents elision)", acc_s, acc_v);
}
