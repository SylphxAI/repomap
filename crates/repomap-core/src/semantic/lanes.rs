//! Runtime ISA selection. Preserve the scalar addition order in every lane.
use super::{Column, LANES};

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn avx2(query: &[f32], columns: &[Column]) -> [f32; LANES] {
    use std::arch::x86_64::*;
    let mut a = _mm256_setzero_ps();
    let mut b = a;
    for (&q, c) in query.iter().zip(columns) {
        // SAFETY: each load covers one half of this 16-byte column.
        let (l, h) = unsafe { (_mm_loadu_si64(c.as_ptr().cast()), _mm_loadu_si64(c.as_ptr().add(8).cast())) };
        let x = _mm256_set1_ps(q);
        let lo = _mm256_cvtepi32_ps(_mm256_cvtepi8_epi32(l));
        let hi = _mm256_cvtepi32_ps(_mm256_cvtepi8_epi32(h));
        a = _mm256_add_ps(a, _mm256_mul_ps(lo, x));
        b = _mm256_add_ps(b, _mm256_mul_ps(hi, x));
    }
    let mut out = [0.0; LANES];
    // SAFETY: the two stores cover the two disjoint halves of 16 f32s.
    unsafe {
        _mm256_storeu_ps(out.as_mut_ptr(), a);
        _mm256_storeu_ps(out.as_mut_ptr().add(8), b);
    }
    out
}
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f")]
unsafe fn avx512(query: &[f32], columns: &[Column]) -> [f32; LANES] {
    use std::arch::x86_64::*;
    let mut acc = _mm512_setzero_ps();
    for (&q, column) in query.iter().zip(columns) {
        // SAFETY: each Column holds exactly 16 bytes, no alignment required.
        let v = unsafe { _mm_loadu_si128(column.as_ptr().cast()) };
        let x = _mm512_cvtepi32_ps(_mm512_cvtepi8_epi32(v));
        acc = _mm512_add_ps(acc, _mm512_mul_ps(x, _mm512_set1_ps(q)));
    }
    let mut out = [0.; LANES];
    // SAFETY: the store fills the entire 16-element output.
    unsafe { _mm512_storeu_ps(out.as_mut_ptr(), acc) };
    out
}
#[inline]
pub(super) fn dot_tile(query: &[f32], columns: &[Column]) -> [f32; LANES] {
    #[cfg(target_arch = "x86_64")]
    if std::is_x86_feature_detected!("avx512f") {
        // SAFETY: detected above.
        return unsafe { avx512(query, columns) };
    }
    #[cfg(target_arch = "x86_64")]
    if std::is_x86_feature_detected!("avx2") {
        // SAFETY: runtime check above, column lengths are fixed.
        return unsafe { avx2(query, columns) };
    }
    super::portable(query, columns)
}

// Two independent dependency chains reuse query broadcasts. Reducing
// across dimensions instead would round differently near tied cutoffs.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f")]
unsafe fn pair512(query: &[f32], left: &[Column], right: &[Column]) -> [[f32; LANES]; 2] {
    use std::arch::x86_64::*;
    let mut a = _mm512_setzero_ps();
    let mut b = a;
    for ((&q, l), r) in query.iter().zip(left).zip(right) {
        let x = _mm512_set1_ps(q);
        // SAFETY: both columns contain exactly 16 signed bytes.
        let (lo, hi) = unsafe { (_mm_loadu_si128(l.as_ptr().cast()), _mm_loadu_si128(r.as_ptr().cast())) };
        a = _mm512_add_ps(a, _mm512_mul_ps(_mm512_cvtepi32_ps(_mm512_cvtepi8_epi32(lo)), x));
        b = _mm512_add_ps(b, _mm512_mul_ps(_mm512_cvtepi32_ps(_mm512_cvtepi8_epi32(hi)), x));
    }
    let mut out = [[0.; LANES]; 2];
    // SAFETY: each output contains 16 floats.
    unsafe {
        _mm512_storeu_ps(out[0].as_mut_ptr(), a);
        _mm512_storeu_ps(out[1].as_mut_ptr(), b);
    }
    out
}

#[inline]
pub(super) fn dot_pair(query: &[f32], left: &[Column], right: &[Column]) -> [[f32; LANES]; 2] {
    debug_assert_eq!(query.len(), left.len());
    debug_assert_eq!(query.len(), right.len());
    #[cfg(target_arch = "x86_64")]
    if std::is_x86_feature_detected!("avx512f") {
        // SAFETY: runtime check above.
        return unsafe { pair512(query, left, right) };
    }
    [dot_tile(query, left), dot_tile(query, right)]
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "popcnt")]
unsafe fn popcnt(rows: &[[u64; 4]], q: [u64; 4], out: &mut [u16]) {
    portable_distance(rows, q, out)
}

#[inline(always)]
fn portable_distance(rows: &[[u64; 4]], q: [u64; 4], out: &mut [u16]) {
    for (x, d) in rows.iter().zip(out) {
        *d = ((x[0] ^ q[0]).count_ones() + (x[1] ^ q[1]).count_ones() + (x[2] ^ q[2]).count_ones() + (x[3] ^ q[3]).count_ones()) as u16;
    }
}

pub(super) fn distance(rows: &[[u64; 4]], q: [u64; 4], out: &mut [u16]) {
    #[cfg(target_arch = "x86_64")]
    if std::is_x86_feature_detected!("popcnt") {
        // SAFETY: runtime check above.
        return unsafe { popcnt(rows, q, out) };
    }
    portable_distance(rows, q, out);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dispatched_kernels_are_bitwise_equal() {
        let rows: Vec<_> = (0..1027).map(|n: u64| [n, n.wrapping_mul(19874521), n.rotate_right(7), !n]).collect();
        let mut a = vec![0; rows.len()];
        let mut b = a.clone();
        distance(&rows, rows[23], &mut a);
        portable_distance(&rows, rows[23], &mut b);
        assert_eq!(a, b);
        for dims in [1, 15, 17, 255, 256, 311] {
            let columns: Vec<Column> = (0..dims).map(|i| std::array::from_fn(|j| (i * 33 + j * 79) as i8)).collect();
            let q: Vec<_> = (0..dims).map(|i| (i as f32 - 32.04) / 29.7).collect();
            #[cfg(target_arch = "x86_64")]
            if std::is_x86_feature_detected!("avx2") {
                // SAFETY: check the fallback even on AVX-512 hosts.
                let exact = unsafe { avx2(&q, &columns) };
                assert_eq!(exact.map(f32::to_bits), super::super::portable(&q, &columns).map(f32::to_bits));
            }
            let reversed = columns.iter().copied().rev().collect::<Vec<_>>();
            let pair = dot_pair(&q, &columns, &reversed);
            for (row, input) in pair.iter().zip([&columns, &reversed]) {
                assert_eq!(row.map(f32::to_bits), super::super::portable(&q, input).map(f32::to_bits));
            }
            assert_eq!(dot_tile(&q, &columns).map(f32::to_bits), super::super::portable(&q, &columns).map(f32::to_bits));
        }
    }
}
