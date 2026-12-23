//! BM25 over code chunks (the Locus engine, now AST-chunked).

use crate::index::FileEntry;
use crate::parse::FileFacts;
use crate::tokenize::tokenize;
use std::collections::HashMap;
mod symbols;

#[derive(Debug, Clone)]
pub struct ChunkRef {
    pub file: u32,
    pub start: u32,
    pub end: u32,
    /// Global symbol index when the chunk is a definition.
    pub symbol: Option<u32>,
    pub len: u32,
}

#[derive(Default)]
pub struct Bm25 {
    pub chunks: Vec<ChunkRef>,
    postings: HashMap<String, Vec<(u32, u16)>>,
    avg_len: f32,
    /// Per file: the range of `chunks` it owns and its total length.
    file_span: Vec<(u32, u32)>,
    file_len: Vec<u32>,
    avg_file_len: f32,
    files_with_chunks: u32,
    symbol_postings: std::sync::OnceLock<symbols::Postings>,
    name_trigrams: std::sync::OnceLock<Box<[u64]>>,
}

pub struct Hit {
    pub chunk: u32,
    pub score: f32,
    pub matched: Vec<String>,
}

const K1: f32 = 1.2;
const B: f32 = 0.75;

// For common terms, an integer slot per chunk is cheaper than hashing every
// posting. Keep rare queries proportional to the number of postings instead.
#[derive(Default)]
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
        let mut postings: HashMap<String, Vec<(u32, u16)>> = HashMap::new();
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
                        Some(v) => v.push((id, *f)),
                        None => {
                            postings.insert(t.to_string(), vec![(id, *f)]);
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
        if cap == 0 || terms.len() <= cap {
            return terms;
        }
        let n = self.chunks.len() as f32;
        let weight = |t: &(String, f32)| -> f32 {
            let df = self.postings.get(&t.0).map_or(0.0, |l| l.len() as f32);
            if df == 0.0 {
                0.0
            } else {
                t.1 * ((n - df + 0.5) / (df + 0.5) + 1.0).ln()
            }
        };
        terms.sort_by(|a, b| weight(b).total_cmp(&weight(a)).then(a.0.cmp(&b.0)));
        terms.truncate(cap);
        terms
    }

    /// Files that contain `term` (lowercased token) anywhere in a chunk.
    pub fn files_with(&self, term: &str) -> std::collections::HashSet<u32> {
        self.postings.get(term).map(|v| v.iter().map(|(c, _)| self.chunks[*c as usize].file).collect()).unwrap_or_default()
    }

    pub fn terms(&self) -> usize {
        self.postings.len()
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
        let n = self.chunks.len() as f32;
        let nf = self.files_with_chunks as f32;
        let lists: Vec<_> = terms.iter().filter_map(|(t, w)| self.postings.get(t).map(|list| (t, *w, list))).collect();
        let upper = lists.iter().map(|(_, _, v)| v.len()).sum::<usize>();
        let mut scores: Vec<Score> = Vec::new();
        let mut dense = if limit > 0 && upper > self.chunks.len() / 8 { vec![u32::MAX; self.chunks.len()] } else { Vec::new() };
        let mut sparse = HashMap::new();
        let mut per_file: Vec<(u32, u32)> = Vec::new();
        let mut fscores: HashMap<u32, f32> = HashMap::new();
        for &(_, w, list) in &lists {
            let df = list.len() as f32;
            let idf = ((n - df + 0.5) / (df + 0.5) + 1.0).ln();
            per_file.clear();
            for &(cid, tf) in list {
                let c = &self.chunks[cid as usize];
                if !filter(c) {
                    continue;
                }
                let tf = tf as f32;
                let norm = tf * (K1 + 1.0) / (tf + K1 * (1.0 - B + B * c.len as f32 / self.avg_len));
                if limit > 0 {
                    let slot = if dense.is_empty() { sparse.entry(cid).or_insert(u32::MAX) } else { &mut dense[cid as usize] };
                    if *slot == u32::MAX {
                        *slot = scores.len() as u32;
                        scores.push(Score { chunk: cid, ..Default::default() });
                    }
                    let e = &mut scores[*slot as usize];
                    e.value += w * idf * norm;
                    e.matches += 1;
                }
                if file_limit > 0 {
                    // Chunks of a file are consecutive in a posting list.
                    match per_file.last_mut() {
                        Some(l) if l.0 == c.file => l.1 += tf as u32,
                        _ => per_file.push((c.file, tf as u32)),
                    }
                }
            }
            if file_limit > 0 {
                let dff = per_file.len() as f32;
                let idf_f = ((nf - dff + 0.5) / (dff + 0.5) + 1.0).ln();
                for &(f, tf) in &per_file {
                    let tf = tf as f32;
                    let len = self.file_len.get(f as usize).copied().unwrap_or(0) as f32;
                    let norm = tf * (k1_file + 1.0) / (tf + k1_file * (1.0 - B + B * len / self.avg_file_len));
                    *fscores.entry(f).or_insert(0.0) += w * idf_f * norm;
                }
            }
        }
        for s in &mut scores {
            let coverage = s.matches as f32 / terms.len().max(1) as f32;
            s.value *= 0.5 + coverage;
        }
        top(&mut scores, limit, |a, b| b.value.partial_cmp(&a.value).unwrap_or(std::cmp::Ordering::Equal).then(a.chunk.cmp(&b.chunk)));
        // Only winners need owned strings. Posting lists are ordered by chunk
        // and contain one entry per term per chunk. Preserve query term order.
        let hits = scores
            .into_iter()
            .map(|s| {
                let matched = lists
                    .iter()
                    .filter(|(_, _, list)| list.binary_search_by_key(&s.chunk, |p| p.0).is_ok())
                    .map(|(t, _, _)| (*t).clone())
                    .collect();
                Hit { chunk: s.chunk, score: s.value, matched }
            })
            .collect();
        let mut files: Vec<(u32, f32)> = fscores.into_iter().collect();
        top(&mut files, file_limit, |a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        (hits, files)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_selection_preserves_cutoff_ties_and_match_order() {
        let mut bm = Bm25 { avg_len: 10., avg_file_len: 10., files_with_chunks: 100, file_len: vec![10; 100], ..Default::default() };
        for file in 0..100 {
            bm.chunks.push(ChunkRef { file, start: 1, end: 2, symbol: None, len: 10 });
        }
        for (word, n) in [("rare", 3), ("common", 100)] {
            bm.postings.insert(word.to_string(), (0..n).map(|i| (i, 1)).collect());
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
