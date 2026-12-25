//! If each nonempty file owns exactly one chunk, file and chunk BM25
//! share postings and document frequencies, for an unfiltered query.
//! Score both in cache-sized tiles without two corpus-sized slot maps.
use super::*;
const TILE: usize = 1024;
#[derive(Default, Copy, Clone)]
struct Pair {
    chunk: f32,
    file: f32,
    matches: u32,
}
struct Term<'a> {
    postings: &'a [[u32; 2]],
    factor: f32,
    mask: u32,
}

impl Bm25 {
    pub(crate) fn unfiltered<'a>(&self, terms: &'a [(String, f32)], limit: usize, file_limit: usize, k1_file: f32) -> Winners<'a> {
        // Each positive-length file has at least one chunk. Equality
        // proves one-to-one ownership, with no zero-length extras.
        if self.chunks.len() >= 65536
            && self.files_with_chunks as usize == self.chunks.len()
            && self.avg_len == self.avg_file_len
            && (1..=4096).contains(&limit)
            && file_limit <= 4096
            && terms.len() <= 32
        {
            let lists: Vec<_> = terms.iter().filter_map(|(t, w)| self.list(t).map(|l| (t, *w, l))).collect();
            if lists.iter().map(|(_, _, list)| list.len()).sum::<usize>() > self.chunks.len() / 8 {
                return self.aligned(&lists, terms.len(), limit, file_limit, k1_file);
            }
        }
        self.rank_terms(terms, limit, file_limit, k1_file, |_| true)
    }

    fn aligned<'a>(&self, lists: &[WeightedList<'a, '_>], n_terms: usize, limit: usize, file_limit: usize, k1_file: f32) -> Winners<'a> {
        let k1_p1 = K1 + 1.0;
        let k1_b0 = K1 * (1.0 - B);
        let k1_b_avg = K1 * B / self.avg_len;
        let kf_p1 = k1_file + 1.0;
        let kf_b0 = k1_file * (1.0 - B);
        let kf_b_avg = k1_file * B / self.avg_len;
        let mut terms: Vec<_> = lists
            .iter()
            .enumerate()
            .map(|(i, &(_, weight, postings))| {
                let df = postings.len() as f32;
                let idf = ((self.chunks.len() as f32 - df + 0.5) / (df + 0.5) + 1.0).ln();
                Term { postings, factor: weight * idf, mask: 1 << i }
            })
            .collect();
        // The last winner of a sorted prefix can only improve as later
        // tiles arrive. Use its full tie-break key to reject losers without
        // buffering or partitioning them. Never use a partial term score.
        let mut score_cutoff = None;
        let mut file_cutoff = None;
        let mut scores = Vec::new();
        let mut files = Vec::new();
        let mut buf = [Pair::default(); TILE];
        let mut touched = [0u64; TILE / 64];
        for start in (0..self.chunks.len()).step_by(TILE) {
            let end = start + TILE;
            for term in &mut terms {
                while let Some((&[cid, freq], rest)) = term.postings.split_first() {
                    if cid as usize >= end {
                        break;
                    }
                    term.postings = rest;
                    let c = &self.chunks[cid as usize];
                    let i = cid as usize - start;
                    touched[i / 64] |= 1 << (i % 64);
                    let tf = freq as f32;
                    let len = c.len as f32;
                    let row = &mut buf[i];
                    row.chunk += term.factor * (tf * k1_p1 / (tf + k1_b0 + k1_b_avg * len));
                    if file_limit != 0 {
                        row.file += term.factor * (tf * kf_p1 / (tf + kf_b0 + kf_b_avg * len));
                    }
                    row.matches |= term.mask;
                }
            }
            for (word, bits) in touched.iter_mut().enumerate() {
                while *bits != 0 {
                    let i = word * 64 + bits.trailing_zeros() as usize;
                    *bits &= *bits - 1;
                    let pair = std::mem::take(&mut buf[i]);
                    let coverage = pair.matches.count_ones() as f32 / n_terms as f32;
                    let score = Score { chunk: (start + i) as u32, value: pair.chunk * (0.5 + coverage), matches: pair.matches };
                    if score_cutoff.as_ref().is_none_or(|c| by_score(&score, c).is_lt()) {
                        scores.push(score);
                    }
                    if file_limit != 0 {
                        let file = (self.chunks[start + i].file, pair.file);
                        if file_cutoff.as_ref().is_none_or(|c| by_file(&file, c).is_lt()) {
                            files.push(file);
                        }
                    }
                }
            }
            if scores.len() > limit * 4 + TILE {
                top(&mut scores, limit, by_score);
                score_cutoff = scores.last().copied();
            }
            if files.len() > file_limit * 4 + TILE {
                top(&mut files, file_limit, by_file);
                file_cutoff = files.last().copied();
            }
        }
        winners(scores, files, lists, limit, file_limit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tiled_scores_equal_general_scores_bit_for_bit() {
        let mut bm = Bm25::default();
        for i in 0..5003u32 {
            let len = i % 181 + 3;
            bm.chunks.push(ChunkRef { file: i * 2, start: 1, end: 4, symbol: None, len });
            bm.file_len.extend([len, 0]);
            for (word, step) in [("red", 2), ("blue", 5), ("tags", 3)] {
                if i % step == 0 {
                    bm.postings.entry(word.into()).or_default().push([i, i % 3 + 1]);
                }
            }
        }
        bm.files_with_chunks = bm.chunks.len() as u32;
        bm.avg_len = bm.file_len.iter().sum::<u32>() as f32 / bm.files_with_chunks as f32;
        bm.avg_file_len = bm.avg_len;
        for n in [1, 2, 3, 32] {
            let terms: Vec<_> = (0..n).map(|i| (["red", "tags", "blue", "missing"][i % 4].to_string(), 1. + i as f32 * 0.25)).collect();
            let lists: Vec<_> = terms.iter().filter_map(|(t, w)| bm.list(t).map(|l| (t, *w, l))).collect();
            for file_limit in [0, 5, 100] {
                let (truth, files) = bm.search_terms(&terms, 100, file_limit, 1.5, |_| true);
                let (got, actual) = bm.aligned(&lists, n, 100, file_limit, 1.5).into_owned();
                let unpack = |v: Vec<Hit>| v.into_iter().map(|x| (x.chunk, x.score.to_bits(), x.matched)).collect::<Vec<_>>();
                assert_eq!(unpack(truth), unpack(got));
                assert_eq!(files, actual);
            }
        }
    }
}
