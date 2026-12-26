//! BM25 over code chunks (the Locus engine, now AST-chunked).

use crate::fast_hash::fast_map_with_capacity;
use crate::index::FileEntry;
use crate::parse::FileFacts;
use crate::tokenize::tokenize;
use std::collections::HashMap;
mod aligned;
mod packed;
mod symbols;
mod tiled;
type WeightedList<'a, 'b> = (&'a String, f32, &'b [[u32; 2]]);

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ChunkRef {
    pub file: u32,
    pub start: u32,
    pub end: u32,
    /// Global symbol index when the chunk is a definition.
    pub symbol: Option<u32>,
    pub len: u32,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Bm25 {
    pub chunks: Vec<ChunkRef>,
    #[serde(skip)]
    postings: HashMap<String, Vec<[u32; 2]>>,
    #[serde(skip)]
    mapped: Option<packed::Packed>,
    avg_len: f32,
    /// Per file: the range of `chunks` it owns and its total length.
    file_span: Vec<(u32, u32)>,
    file_len: Vec<u32>,
    avg_file_len: f32,
    files_with_chunks: u32,
    #[serde(with = "symbols::cache")]
    symbol_postings: std::sync::OnceLock<symbols::Postings>,
    #[serde(with = "symbols::cache")]
    name_trigrams: std::sync::OnceLock<Box<[u64]>>,
}

pub struct Hit {
    pub chunk: u32,
    pub score: f32,
    pub matched: Vec<String>,
}

// Search fuses hundreds of lexical hits, but usually returns only a handful.
// Store all matching word references in one query-local buffer, so rerankers
// can borrow slices without allocating or cloning strings for discarded hits.
pub(crate) struct Winners<'a> {
    pub hits: Vec<RankedHit>,
    pub files: Vec<(u32, f32)>,
    pub words: Vec<&'a String>,
}

pub(crate) struct RankedHit {
    pub chunk: u32,
    pub score: f32,
    pub matched: std::ops::Range<usize>,
}

impl Winners<'_> {
    fn into_owned(self) -> (Vec<Hit>, Vec<(u32, f32)>) {
        let hits = self
            .hits
            .into_iter()
            .map(|h| Hit { chunk: h.chunk, score: h.score, matched: self.words[h.matched].iter().copied().cloned().collect() })
            .collect();
        (hits, self.files)
    }
}

const K1: f32 = 1.2;
const B: f32 = 0.75;

// For common terms, an integer slot per chunk is cheaper than hashing every
// posting. Keep rare queries proportional to the number of postings instead.
#[derive(Default, Clone, Copy)]
struct Score {
    chunk: u32,
    value: f32,
    matches: u32,
}

fn top<T>(rows: &mut Vec<T>, k: usize, by: impl Fn(&T, &T) -> std::cmp::Ordering) {
    if k == 0 {
        rows.clear();
        return;
    }
    if k < rows.len() {
        rows.select_nth_unstable_by(k, &by);
        rows.truncate(k);
    }
    rows.sort_unstable_by(by);
}

impl Bm25 {
    pub fn build<'a>(files: impl Iterator<Item = (u32, &'a FileEntry, &'a FileFacts)>) -> Bm25 {
        let mut chunks = Vec::new();
        let mut postings: HashMap<String, Vec<[u32; 2]>> = HashMap::new();
        let mut total: u64 = 0;
        let mut file_span: Vec<(u32, u32)> = Vec::new();
        let mut file_len: Vec<u32> = Vec::new();
        for (fi, entry, facts) in files {
            if file_span.len() <= fi as usize {
                file_span.resize(fi as usize + 1, (0, 0));
                file_len.resize(fi as usize + 1, 0);
            }
            file_span[fi as usize] = (chunks.len() as u32, chunks.len() as u32 + facts.chunks.len() as u32);
            for c in &facts.chunks {
                file_len[fi as usize] += c.len;
                let id = chunks.len() as u32;
                chunks.push(ChunkRef { file: fi, start: c.start, end: c.end, symbol: c.symbol.map(|s| s + entry.sym_start), len: c.len });
                total += c.len as u64;
                for (t, f) in c.terms.split(' ').zip(c.tfs.iter()) {
                    match postings.get_mut(t) {
                        Some(v) => v.push([id, u32::from(*f)]),
                        None => {
                            postings.insert(t.to_string(), vec![[id, u32::from(*f)]]);
                        }
                    }
                }
            }
        }
        let avg_len = if chunks.is_empty() { 1.0 } else { total as f32 / chunks.len() as f32 };
        let files_with_chunks = file_len.iter().filter(|l| **l > 0).count() as u32;
        let avg_file_len =
            if files_with_chunks == 0 { 1.0 } else { file_len.iter().map(|l| *l as u64).sum::<u64>() as f32 / files_with_chunks as f32 };
        Bm25 {
            chunks,
            postings,
            mapped: None,
            avg_len,
            file_span,
            file_len,
            avg_file_len,
            files_with_chunks,
            symbol_postings: Default::default(),
            name_trigrams: Default::default(),
        }
    }

    /// The chunks of one file.
    pub fn chunks_of(&self, file: u32) -> &[ChunkRef] {
        match self.file_span.get(file as usize) {
            Some(&(a, b)) => &self.chunks[a as usize..b as usize],
            None => &[],
        }
    }

    /// Keep the `cap` terms that weigh most (weight times idf).
    pub fn cap_terms(&self, mut terms: Vec<(String, f32)>, cap: usize) -> Vec<(String, f32)> {
        // Ubiquitous tokens carry practically no discriminating evidence.
        if self.chunks.len() >= 100_000 && terms.iter().any(|(t, _)| self.list(t).is_some_and(|l| l.len() < self.chunks.len() / 2)) {
            terms.retain(|(t, _)| self.list(t).is_none_or(|l| l.len() < self.chunks.len() - self.chunks.len() / 100));
        }
        if cap == 0 || terms.len() <= cap {
            return terms;
        }
        let n = self.chunks.len() as f32;
        let weight = |t: &(String, f32)| -> f32 {
            let df = self.list(&t.0).map_or(0.0, |l| l.len() as f32);
            if df == 0.0 {
                0.0
            } else {
                t.1 * ((n - df + 0.5) / (df + 0.5) + 1.0).ln()
            }
        };
        // Computing IDF entails a hash lookup and a logarithm. Decorate once
        // per term, preserving input order for equal keys (including misses).
        let mut weighted: Vec<_> = terms.drain(..).map(|t| (weight(&t), t)).collect();
        weighted.sort_by(|(wa, a), (wb, b)| wb.total_cmp(wa).then_with(|| a.0.cmp(&b.0)));
        terms.extend(weighted.into_iter().take(cap).map(|(_, t)| t));
        terms
    }

    /// Files that contain `term` (lowercased token) anywhere in a chunk.
    pub fn files_with(&self, term: &str) -> std::collections::HashSet<u32> {
        self.list(term).map(|v| v.iter().map(|[c, _]| self.chunks[*c as usize].file).collect()).unwrap_or_default()
    }

    pub fn terms(&self) -> usize {
        self.mapped.as_ref().map_or(self.postings.len(), |m| m.count())
    }

    pub fn search(&self, query: &str, limit: usize, filter: impl Fn(&ChunkRef) -> bool) -> Vec<Hit> {
        let mut qterms = tokenize(query);
        qterms.sort();
        qterms.dedup();
        let terms: Vec<(String, f32)> = qterms.into_iter().map(|t| (t, 1.0)).collect();
        self.search_terms(&terms, limit, 0, 1.2, filter).0
    }

    /// Chunks and, from the same postings, whole files (their chunks' term
    /// counts summed) for weighted query terms. `file_limit` 0 skips the files.
    pub fn search_terms(
        &self,
        terms: &[(String, f32)],
        limit: usize,
        file_limit: usize,
        k1_file: f32,
        filter: impl Fn(&ChunkRef) -> bool,
    ) -> (Vec<Hit>, Vec<(u32, f32)>) {
        self.rank_terms(terms, limit, file_limit, k1_file, filter).into_owned()
    }

    pub(crate) fn rank_terms<'a>(
        &self,
        terms: &'a [(String, f32)],
        limit: usize,
        file_limit: usize,
        k1_file: f32,
        filter: impl Fn(&ChunkRef) -> bool,
    ) -> Winners<'a> {
        let n = self.chunks.len() as f32;
        let nf = self.files_with_chunks as f32;
        let lists: Vec<_> = terms.iter().filter_map(|(t, w)| self.list(t).map(|list| (t, *w, list))).collect();
        let upper = lists.iter().map(|(_, _, v)| v.len()).sum::<usize>();
        // Each term occurs once per chunk. For common query lengths, the
        // existing count field can instead remember exactly which posting
        // lists matched. Duplicate query terms retain their individual bits.
        let mask = lists.len() <= u32::BITS as usize;
        let single = lists.len() == 1;
        if limit > 0 && !single && mask && limit <= 4096 && upper > self.chunks.len() / 8 {
            return self.rank_tiled(&lists, terms.len(), limit, file_limit, k1_file, filter);
        }
        let k1_p1 = K1 + 1.0;
        let k1_b0 = K1 * (1.0 - B);
        let k1_b_avg = K1 * B / self.avg_len;
        let kf_p1 = k1_file + 1.0;
        let kf_b0 = k1_file * (1.0 - B);
        let kf_b_avg = k1_file * B / self.avg_file_len;
        let mut scores: Vec<Score> = Vec::with_capacity(if single { upper } else { upper.min(limit).min(4096) });
        let use_dense = limit > 0 && !single && upper > self.chunks.len() / 8;
        let mut dense = if use_dense { vec![0u32; self.chunks.len()] } else { Vec::new() };
        let mut sparse = if !use_dense && limit > 0 && !single { fast_map_with_capacity(upper) } else { Default::default() };
        let mut per_file: Vec<(u32, u32)> = Vec::new();
        let mut files: Vec<(u32, f32)> = Vec::new();
        let use_fdense = file_limit > 0 && upper > self.file_len.len() / 8;
        let mut file_slots = if use_fdense { vec![0u32; self.file_len.len()] } else { Vec::new() };
        let mut sparse_files =
            if !use_fdense && file_limit > 0 { fast_map_with_capacity(upper.min(self.file_len.len())) } else { Default::default() };
        for (position, &(_, w, list)) in lists.iter().enumerate() {
            let increment = if mask { 1u32 << position } else { 1 };
            let df = list.len() as f32;
            let idf = ((n - df + 0.5) / (df + 0.5) + 1.0).ln();
            let factor = w * idf;
            per_file.clear();
            for &[cid, tf] in list {
                let c = &self.chunks[cid as usize];
                if !filter(c) {
                    continue;
                }
                if limit > 0 {
                    let tff = tf as f32;
                    let value = factor * (tff * k1_p1 / (tff + k1_b0 + k1_b_avg * c.len as f32));
                    if single {
                        scores.push(Score { chunk: cid, value, matches: 1 });
                    } else {
                        // One-based slots let zero-filled pages stay untouched
                        // until we actually encounter a matching chunk.
                        let slot = if dense.is_empty() { sparse.entry(cid).or_insert(0) } else { &mut dense[cid as usize] };
                        if *slot == 0 {
                            scores.push(Score { chunk: cid, ..Default::default() });
                            *slot = scores.len() as u32;
                        }
                        let e = &mut scores[*slot as usize - 1];
                        e.value += value;
                        e.matches = if mask { e.matches | increment } else { e.matches + 1 };
                    }
                }
                if file_limit > 0 {
                    // Chunks of a file are consecutive in a posting list.
                    match per_file.last_mut() {
                        Some(l) if l.0 == c.file => l.1 += tf,
                        _ => per_file.push((c.file, tf)),
                    }
                }
            }
            if file_limit > 0 {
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
        }
        for s in &mut scores {
            let count = if mask { s.matches.count_ones() } else { s.matches };
            let coverage = count as f32 / terms.len().max(1) as f32;
            s.value *= 0.5 + coverage;
        }
        files.extend(sparse_files);
        winners(scores, files, &lists, limit, file_limit)
    }
}

fn by_score(a: &Score, b: &Score) -> std::cmp::Ordering {
    b.value.partial_cmp(&a.value).unwrap_or(std::cmp::Ordering::Equal).then(a.chunk.cmp(&b.chunk))
}
fn by_file(a: &(u32, f32), b: &(u32, f32)) -> std::cmp::Ordering {
    b.1.total_cmp(&a.1).then(a.0.cmp(&b.0))
}

fn winners<'a>(
    mut scores: Vec<Score>,
    mut files: Vec<(u32, f32)>,
    lists: &[WeightedList<'a, '_>],
    limit: usize,
    file_limit: usize,
) -> Winners<'a> {
    let mask = lists.len() <= u32::BITS as usize;
    top(&mut scores, limit, by_score);
    top(&mut files, file_limit, by_file);
    let mut words = Vec::with_capacity(scores.len());
    let hits = scores
        .into_iter()
        .map(|s| {
            let start = words.len();
            if mask {
                let mut bits = s.matches;
                while bits != 0 {
                    words.push(lists[bits.trailing_zeros() as usize].0);
                    bits &= bits - 1;
                }
            } else {
                // Posting lists are ordered by chunk. Preserve query term order.
                words.extend(lists.iter().filter(|(_, _, list)| list.binary_search_by_key(&s.chunk, |p| p[0]).is_ok()).map(|(t, _, _)| *t));
            }
            RankedHit { chunk: s.chunk, score: s.value, matched: start..words.len() }
        })
        .collect();
    Winners { hits, files, words }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_and_long_queries_keep_coverage_match_order_and_filters() {
        let mut bm = Bm25 { avg_len: 10., avg_file_len: 20., files_with_chunks: 100, file_len: vec![20; 100], ..Default::default() };
        for file in 0..100 {
            for start in [1, 5] {
                bm.chunks.push(ChunkRef { file, start, end: start + 3, symbol: None, len: 10 });
            }
        }
        // One chunk matches both terms, a second contributes to the same
        // file, and the third is excluded by the filter.
        bm.postings.insert("red".into(), vec![[0, 1], [1, 2], [8, 1]]);
        bm.postings.insert("blue".into(), vec![[0, 1], [8, 2]]);
        for n in [1, 2, 31, 32, 33, 48, 65] {
            let mut terms = vec![("absent".to_string(), 1.)];
            let labels: Vec<_> = (0..n).map(|i| if i % 2 == 0 { "red" } else { "blue" }).collect();
            terms.extend(labels.iter().map(|s| (s.to_string(), 1.0)));
            let (hits, files) = bm.search_terms(&terms, 10, 3, 1.2, |c| c.file == 0);
            assert_eq!(files.len(), 1);
            assert_eq!(files[0].0, 0);
            assert_eq!(hits.len(), 2);
            let red = hits.iter().find(|h| h.chunk == 1).unwrap();
            assert_eq!(red.matched, vec!["red"; (n as usize).div_ceil(2)]);
            let both = hits.iter().find(|h| h.chunk == 0).unwrap();
            assert_eq!(both.matched, labels);
            let mut score = 0.0;
            for label in &labels {
                let df = if *label == "red" { 3.0f32 } else { 2.0f32 };
                score += ((200.0 - df + 0.5) / (df + 0.5) + 1.0).ln();
            }
            score *= 0.5 + n as f32 / terms.len() as f32;
            assert_eq!(both.score.to_bits(), score.to_bits());
        }
    }

    #[test]
    fn borrowed_matches_agree_with_eager_posting_lookup() {
        let mut bm = Bm25 { avg_len: 10., avg_file_len: 10., files_with_chunks: 96, file_len: vec![10; 96], ..Default::default() };
        for file in 0..96 {
            bm.chunks.push(ChunkRef { file, start: 1, end: 2, symbol: None, len: 10 });
        }
        for i in 0..40 {
            bm.postings.insert(format!("word{i}"), (0..96).filter(|c| (c + i) % 5 <= i % 4).map(|c| [c, 1]).collect());
        }
        for n in [0, 1, 2, 32, 33, 40, 76] {
            let mut terms = vec![("missing".to_owned(), 1.)];
            terms.extend((0..n).rev().map(|i| (format!("word{}", i % 40), 1.)));
            for limit in [0, 17, 100] {
                let hits = bm.rank_terms(&terms, limit, 10, 1.2, |c| c.file % 3 != 0);
                let matching = (0..96)
                    .filter(|c| {
                        c % 3 != 0 && terms.iter().any(|(word, _)| bm.list(word).is_some_and(|list| list.iter().any(|p| p[0] == *c)))
                    })
                    .count();
                assert_eq!(hits.hits.len(), limit.min(matching));
                for h in hits.hits {
                    let eager: Vec<_> = terms
                        .iter()
                        .filter_map(|(word, _)| bm.list(word)?.iter().any(|p| p[0] == h.chunk).then_some(word.clone()))
                        .collect();
                    assert!(!eager.is_empty());
                    assert!(hits.words[h.matched].iter().copied().eq(eager.iter()));
                }
            }
        }
    }

    #[test]
    fn cached_idf_matches_full_stable_term_order() {
        let mut bm = Bm25::default();
        bm.chunks.push(ChunkRef { file: 0, start: 1, end: 4, symbol: None, len: 1 });
        for word in ["beta", "alpha"] {
            bm.postings.insert(word.into(), vec![[0, 1]]);
        }
        let input = vec![("beta".into(), 1.), ("z".into(), 3.), ("alpha".into(), 1.), ("x".into(), 2.), ("x".into(), 1.)];
        assert_eq!(bm.cap_terms(input.clone(), 0), input);
        assert_eq!(bm.cap_terms(input, 4), [("alpha".into(), 1.), ("beta".into(), 1.), ("x".into(), 2.), ("x".into(), 1.)]);
    }

    #[test]
    fn partial_selection_preserves_cutoff_ties_and_match_order() {
        let mut bm = Bm25 { avg_len: 10., avg_file_len: 10., files_with_chunks: 100, file_len: vec![10; 100], ..Default::default() };
        for file in 0..100 {
            bm.chunks.push(ChunkRef { file, start: 1, end: 2, symbol: None, len: 10 });
        }
        for (word, n) in [("rare", 3), ("common", 100)] {
            bm.postings.insert(word.to_string(), (0..n).map(|i| [i, 1]).collect());
            let terms = vec![(word.to_string(), 1.0), ("absent".into(), 1.0), (word.to_string(), 2.0)];
            let run = |k| bm.search_terms(&terms, k, 1, 1.2, |c| c.file != 0);
            let (full, _) = run(100);
            let (hits, files) = run(1);
            assert_eq!(hits.len(), 1);
            assert_eq!(hits[0].chunk, 1);
            assert_eq!(hits[0].matched, [word, word]);
            assert_eq!(hits[0].score, full[0].score);
            assert_eq!(files[0].0, 1);
            assert_eq!(run(0).1, files);
            assert!(run(0).0.is_empty());
        }
        let (hits, files) = bm.search_terms(&[("common".into(), 1.), ("rare".into(), 1.)], 2, 0, 1.2, |_| true);
        assert!(files.is_empty());
        assert_eq!(hits[1].matched, ["common", "rare"]);
    }
}
