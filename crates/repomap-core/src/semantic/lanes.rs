//! Runtime ISA selection. Preserve the scalar addition order in every lane.
use super::{Column, LANES};

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn avx2(query: &[f32], columns: &[Column]) -> [f32; LANES] {
    use std::arch::x86_64::*;
    let mut a = _mm256_setzero_ps();
    let mut b = a;
    for (&q, c) in query.iter().zip(columns) {
        // SAFETY: a column is exactly 16 bytes. Neither load needs alignment.
        let v = unsafe { _mm_loadu_si128(c.as_ptr().cast()) };
        let x = _mm256_set1_ps(q);
        let lo = _mm256_cvtepi32_ps(_mm256_cvtepi8_epi32(v));
        let hi = _mm256_cvtepi32_ps(_mm256_cvtepi8_epi32(_mm_srli_si128::<8>(v)));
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
#[inline]
pub(super) fn dot_tile(query: &[f32], columns: &[Column]) -> [f32; LANES] {
    #[cfg(target_arch = "x86_64")]
    if std::is_x86_feature_detected!("avx2") {
        // SAFETY: runtime check above, column lengths are fixed.
        return unsafe { avx2(query, columns) };
    }
    super::portable(query, columns)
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
            assert_eq!(dot_tile(&q, &columns).map(f32::to_bits), super::super::portable(&q, &columns).map(f32::to_bits));
        }
    }
}
