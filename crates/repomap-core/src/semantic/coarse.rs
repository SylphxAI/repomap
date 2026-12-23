//! Large dense matrices use a binary candidate pass followed by the same
//! full-precision cosine scorer. The shortlist is approximate, never used
//! for filtered searches, and the output always contains exact dot products.
use super::*;
const MIN_ROWS: usize = 196608;
const BITS: usize = 256;
type Code = [u64; BITS / 64];

fn code<T: Copy + PartialOrd + Default>(v: &[T]) -> Code {
    let mut c = [0; 4];
    for (word, part) in c.iter_mut().zip(v.as_chunks::<64>().0) {
        for (i, x) in part.iter().enumerate() {
            *word |= u64::from(*x > T::default()) << i;
        }
    }
    c
}
pub(super) fn push(codes: &mut Vec<Code>, v: Option<&Vec8>) {
    if codes.capacity() != 0 {
        codes.push(v.map(|v| code(&v.q)).unwrap_or_default());
    }
}
pub(super) fn allocate(rows: usize, dims: usize) -> Vec<Code> {
    if rows >= MIN_ROWS && dims == BITS {
        Vec::with_capacity(rows)
    } else {
        Vec::new()
    }
}
impl Dense {
    pub(super) fn shortlist(&self, query: &[f32], limit: usize, parallel: bool) -> Option<Vec<(u32, f32)>> {
        if self.codes.len() != self.s.len()
            || self.codes.len() < MIN_ROWS
            || self.dims != BITS
            || self.present != self.s.len()
            || limit > 1024
        {
            return None;
        }
        let q = code(query);
        let distance = |x: &Code| {
            ((x[0] ^ q[0]).count_ones() + (x[1] ^ q[1]).count_ones() + (x[2] ^ q[2]).count_ones() + (x[3] ^ q[3]).count_ones()) as u16
        };
        let distances: Vec<_> = if parallel {
            self.codes.par_iter().with_min_len(8192).map(distance).collect()
        } else {
            self.codes.iter().map(distance).collect()
        };
        let k = limit.saturating_mul(16).max(2048);
        let mut histogram = [0usize; BITS + 1];
        for &d in &distances {
            histogram[d as usize] += 1;
        }
        let mut remaining = k;
        let mut cutoff = 0;
        for (d, n) in histogram.into_iter().enumerate() {
            if n >= remaining {
                cutoff = d as u16;
                break;
            }
            remaining -= n;
        }
        // Score each selected tile only once. Adjacent candidates are common
        // for repeated definitions and colocated implementation fragments.
        let mut groups = Vec::with_capacity(k);
        for (tile, ds) in distances.chunks(LANES).enumerate() {
            let mut mask = 0u16;
            for (i, &d) in ds.iter().enumerate() {
                if d < cutoff || (d == cutoff && remaining > 0) {
                    if d == cutoff {
                        remaining -= 1
                    }
                    mask |= 1 << i;
                }
            }
            if mask != 0 {
                groups.push((tile, mask));
            }
        }
        let cols = self.columns();
        let score = |&(tile, mut mask): &(usize, u16)| {
            let dots = dot_tile(query, &cols[tile * BITS..(tile + 1) * BITS]);
            std::iter::from_fn(move || {
                if mask == 0 {
                    return None;
                }
                let i = mask.trailing_zeros() as usize;
                mask &= mask - 1;
                let row = tile * LANES + i;
                Some((row as u32, dots[i] * self.s[row]))
            })
        };
        let mut rows: Vec<_> = if parallel {
            groups.par_iter().with_min_len(64).flat_map_iter(score).collect()
        } else {
            groups.iter().flat_map(score).collect()
        };
        let cmp = |a: &(u32, f32), b: &(u32, f32)| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0));
        rows.select_nth_unstable_by(limit, &cmp);
        rows.truncate(limit);
        rows.sort_unstable_by(cmp);
        Some(rows)
    }
}
