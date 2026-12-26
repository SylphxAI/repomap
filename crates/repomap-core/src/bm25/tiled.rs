//! L1-resident tiled chunk BM25 scoring with early cutoff pruning for dense
//! multi-term queries (up to 32 matched lists), plus shared file-level scoring.

#![forbid(unsafe_code)]

use super::*;
use crate::fast_hash::fast_map_with_capacity;

const TILE: usize = 1024;

impl Bm25 {
    pub(super) fn rank_tiled<'a>(
        &self,
        lists: &[WeightedList<'a, '_>],
        n_terms: usize,
        limit: usize,
        file_limit: usize,
        k1_file: f32,
        filter: impl Fn(&ChunkRef) -> bool,
    ) -> Winners<'a> {
        let n = self.chunks.len() as f32;
        let k1_p1 = K1 + 1.0;
        let k1_b0 = K1 * (1.0 - B);
        let k1_b_avg = K1 * B / self.avg_len;
        let mut cursors: Vec<(&[[u32; 2]], f32, u32)> = lists
            .iter()
            .enumerate()
            .map(|(i, &(_, w, list))| {
                let df = list.len() as f32;
                let idf = ((n - df + 0.5) / (df + 0.5) + 1.0).ln();
                (list, w * idf, 1u32 << i)
            })
            .collect();
        let mut buf = [(0f32, 0u32); TILE];
        let mut touched = [0u64; TILE / 64];
        let mut scores = Vec::new();
        let mut cutoff = None;
        let n_terms_f = n_terms.max(1) as f32;
        for start in (0..self.chunks.len()).step_by(TILE) {
            let end = start + TILE;
            for (postings, factor, bit) in &mut cursors {
                while let Some((&[cid, tf], rest)) = postings.split_first() {
                    if cid as usize >= end {
                        break;
                    }
                    *postings = rest;
                    let c = &self.chunks[cid as usize];
                    if !filter(c) {
                        continue;
                    }
                    let i = cid as usize - start;
                    touched[i / 64] |= 1 << (i % 64);
                    let tff = tf as f32;
                    let row = &mut buf[i];
                    row.0 += *factor * (tff * k1_p1 / (tff + k1_b0 + k1_b_avg * c.len as f32));
                    row.1 |= *bit;
                }
            }
            for (word, bits) in touched.iter_mut().enumerate() {
                while *bits != 0 {
                    let i = word * 64 + bits.trailing_zeros() as usize;
                    *bits &= *bits - 1;
                    let (val, m) = std::mem::take(&mut buf[i]);
                    let coverage = m.count_ones() as f32 / n_terms_f;
                    let score = Score { chunk: (start + i) as u32, value: val * (0.5 + coverage), matches: m };
                    if cutoff.as_ref().is_none_or(|c| by_score(&score, c).is_lt()) {
                        scores.push(score);
                    }
                }
            }
            if scores.len() > limit * 4 + TILE {
                top(&mut scores, limit, by_score);
                cutoff = scores.last().copied();
            }
        }
        let mut files = Vec::new();
        if file_limit > 0 {
            let nf = self.files_with_chunks as f32;
            let kf_p1 = k1_file + 1.0;
            let kf_b0 = k1_file * (1.0 - B);
            let kf_b_avg = k1_file * B / self.avg_file_len;
            let upper = lists.iter().map(|(_, _, v)| v.len()).sum::<usize>();
            let mut file_slots = if upper > self.file_len.len() / 8 { vec![0u32; self.file_len.len()] } else { Vec::new() };
            let mut sparse_files =
                if file_slots.is_empty() { fast_map_with_capacity(upper.min(self.file_len.len())) } else { Default::default() };
            let mut per_file: Vec<(u32, u32)> = Vec::new();
            for &(_, w, list) in lists {
                per_file.clear();
                for &[cid, tf] in list {
                    let c = &self.chunks[cid as usize];
                    if !filter(c) {
                        continue;
                    }
                    match per_file.last_mut() {
                        Some(l) if l.0 == c.file => l.1 += tf,
                        _ => per_file.push((c.file, tf)),
                    }
                }
                let dff = per_file.len() as f32;
                let idf_f = ((nf - dff + 0.5) / (dff + 0.5) + 1.0).ln();
                let factor_f = w * idf_f;
                for &(f, tf) in &per_file {
                    let tff = tf as f32;
                    let len = self.file_len.get(f as usize).copied().unwrap_or(0) as f32;
                    let value = factor_f * (tff * kf_p1 / (tff + kf_b0 + kf_b_avg * len));
                    if let Some(slot) = file_slots.get_mut(f as usize) {
                        if *slot == 0 {
                            files.push((f, 0.0));
                            *slot = files.len() as u32;
                        }
                        files[*slot as usize - 1].1 += value;
                    } else {
                        *sparse_files.entry(f).or_insert(0.0) += value;
                    }
                }
            }
            files.extend(sparse_files);
        }
        winners(scores, files, lists, limit, file_limit)
    }
}
