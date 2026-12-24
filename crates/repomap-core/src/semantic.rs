//! Semantic search: one embedding per chunk from a small static code model
//! (potion-code-16M-v2, through `mcp_kit::embed`). The model is used when it is
//! installed and `REPOMAP_EMBED` is not `0`; otherwise search is keyword-only.

use mcp_kit::embed::{self, Spec, Vec8};
use rayon::prelude::*;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

pub const SPEC: Spec = embed::POTION_CODE_16M;

/// Embeddings are on unless `REPOMAP_EMBED=0` (or `false`, `off`).
pub fn enabled() -> bool {
    !matches!(std::env::var("REPOMAP_EMBED").as_deref(), Ok("0") | Ok("false") | Ok("off"))
}

/// Open a bounded reader for live file and query embeddings. Reuse the
/// handle across files; dropping it releases the vocabulary and row cache.
/// Never downloads weights or initializes the full model.
pub fn compact() -> Option<Compact> {
    if !enabled() {
        return None;
    }
    let dir = embed::models_dir().join(SPEC.id);
    if !embed::installed_at(&dir) {
        return None;
    }
    Compact::open(&dir)
}

/// The model, loaded once per process, when it is enabled and installed. While
/// it is missing, this checks again at most once a second, so a server picks
/// it up once a background download finishes.
pub fn model() -> Option<&'static Model> {
    static MODEL: OnceLock<Option<Model>> = OnceLock::new();
    static LOADING: Mutex<()> = Mutex::new(());
    static NEXT_CHECK: AtomicU64 = AtomicU64::new(0);
    if let Some(m) = MODEL.get() {
        return m.as_ref();
    }
    if !enabled() {
        return None;
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    if now < NEXT_CHECK.load(Ordering::Relaxed) {
        return None;
    }
    let _guard = LOADING.lock().unwrap();
    if let Some(m) = MODEL.get() {
        return m.as_ref();
    }
    if !embed::installed(&SPEC) {
        NEXT_CHECK.store(now + 1000, Ordering::Relaxed);
        return None;
    }
    let loaded = match Model::load() {
        Ok(m) => Some(m),
        Err(e) => {
            eprintln!("repomap: cannot load the embedding model ({e:#}); search is keyword-only.");
            None
        }
    };
    MODEL.get_or_init(|| loaded).as_ref()
}

/// The id stored with cached facts, so a cache built without the model (or
/// with another one) is rebuilt.
pub fn model_id() -> &'static str {
    if model().is_some() {
        SPEC.id
    } else {
        ""
    }
}

/// Download the model if it is missing (once, with a message on stderr).
/// Returns false when search stays keyword-only.
pub fn ensure() -> bool {
    if !enabled() {
        return false;
    }
    match embed::ensure(&SPEC, "repomap", "Set REPOMAP_EMBED=0 to stay keyword-only.") {
        Ok(()) => true,
        Err(e) => {
            eprintln!("repomap: embedding model unavailable ({e:#}); search is keyword-only.");
            false
        }
    }
}

/// What a chunk means, for the embedding: its file path, then its code.
pub fn chunk_text(path: &str, body: &str) -> String {
    let mut s = String::with_capacity(path.len() + 1 + body.len().min(4096));
    s.push_str(path);
    s.push('\n');
    s.push_str(body);
    s
}

// Score independent rows in parallel lanes. This keeps the addition order
// *within* each row identical to embed::cosine_q (including rounding).
mod coarse;
const LANES: usize = u16::BITS as usize;
type Column = [i8; LANES];

mod lanes;
use lanes::dot_tile;
fn portable(query: &[f32], columns: &[Column]) -> [f32; LANES] {
    let mut dots = [0.0; LANES];
    // Expose two independent column loads per iteration so ARM64 can
    // vectorize across rows without reassociating either addition.
    let (pairs, tail) = query.as_chunks::<2>();
    let (groups, last) = columns.as_chunks::<2>();
    for (xs, cs) in pairs.iter().zip(groups) {
        for (i, dot) in dots.iter_mut().enumerate() {
            *dot += xs[0] * cs[0][i] as f32;
            *dot += xs[1] * cs[1][i] as f32;
        }
    }
    for (&x, column) in tail.iter().zip(last) {
        for (dot, &value) in dots.iter_mut().zip(column) {
            *dot += x * value as f32;
        }
    }
    dots
}

/// Chunk embeddings, parallel to `Bm25::chunks`. In memory each tile has
/// `dims` columns of int8 values from 16 successive rows. On disk the facts
/// still use the original row format. A zero scale means a missing embedding.
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Dense {
    pub dims: usize,
    #[serde(skip)]
    q: Vec<Column>,
    #[serde(skip)]
    mapped: Option<(std::sync::Arc<memmap2::Mmap>, std::ops::Range<usize>)>,
    s: Vec<f32>,
    present: usize,
    codes: Vec<[u64; 4]>,
}

impl Dense {
    pub fn new(dims: usize) -> Dense {
        Dense::with_capacity(dims, 0)
    }

    pub fn with_capacity(dims: usize, rows: usize) -> Dense {
        Dense {
            dims,
            mapped: None,
            q: Vec::with_capacity(rows.div_ceil(LANES) * dims),
            s: Vec::with_capacity(rows),
            present: 0,
            codes: coarse::allocate(rows, dims),
        }
    }

    fn columns(&self) -> &[Column] {
        match &self.mapped {
            Some((map, span)) => bytemuck::cast_slice(&map[span.clone()]),
            None => &self.q,
        }
    }
    pub(crate) fn raw(&self) -> &[u8] {
        bytemuck::cast_slice(self.columns())
    }
    pub(crate) fn mount(&mut self, map: std::sync::Arc<memmap2::Mmap>, span: std::ops::Range<usize>) -> anyhow::Result<()> {
        anyhow::ensure!(span.len() == self.s.len().div_ceil(LANES) * self.dims * LANES, "invalid vector section");
        self.mapped = Some((map, span));
        Ok(())
    }
    pub fn push(&mut self, v: Option<&Vec8>) {
        if self.mapped.is_some() {
            self.q = self.columns().to_vec();
            self.mapped = None;
        }
        coarse::push(&mut self.codes, v);
        let lane = self.s.len() % LANES;
        let start = self.s.len() / LANES * self.dims;
        if lane == 0 {
            self.q.resize(start + self.dims, [0; LANES]);
        }
        if let Some(v) = v.filter(|v| v.q.len() == self.dims) {
            for (column, &value) in self.q[start..].iter_mut().zip(&v.q) {
                column[lane] = value;
            }
            self.present += usize::from(v.s != 0.0);
            self.s.push(v.s);
        } else {
            self.s.push(0.0);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.dims == 0 || self.present == 0
    }

    /// The `limit` chunks most similar to the unit vector `query` among those
    /// `keep` accepts, best first.
    pub fn search(&self, query: &[f32], limit: usize, keep: impl Fn(u32) -> bool + Sync) -> Vec<(u32, f32)> {
        self.search_with_parallelism(query, limit, self.s.len() > 20_000 && rayon::current_num_threads() > 1, false, keep)
    }

    /// The hybrid query planner decides whether there are idle workers.
    /// Both paths visit rows in the same order before selecting the cutoff.
    pub(crate) fn search_with_parallelism(
        &self,
        query: &[f32],
        limit: usize,
        parallel: bool,
        unfiltered: bool,
        keep: impl Fn(u32) -> bool + Sync,
    ) -> Vec<(u32, f32)> {
        if query.len() != self.dims || self.dims == 0 || limit == 0 {
            return Vec::new();
        }
        if unfiltered {
            if let Some(rows) = self.shortlist(query, limit, parallel) {
                return rows;
            }
        }
        let columns = self.columns();
        let score = |tile: usize| {
            let first = tile * LANES;
            let scales = &self.s[first..self.s.len().min(first + LANES)];
            let mut mask = 0u16;
            for (lane, &scale) in scales.iter().enumerate() {
                if scale != 0.0 && keep((first + lane) as u32) {
                    mask |= 1 << lane;
                }
            }
            // Path and kind filters can exclude entire tiles. Leave those
            // columns untouched, including the last tile's unused lanes.
            let dots = if mask == 0 { [0.0; LANES] } else { dot_tile(query, &columns[tile * self.dims..(tile + 1) * self.dims]) };
            // Visit accepted rows in chunk order. The score-only partition
            // below can depend on input order when scores tie at the cutoff.
            std::iter::from_fn(move || {
                if mask == 0 {
                    return None;
                }
                let lane = mask.trailing_zeros() as usize;
                mask &= mask - 1;
                Some(((first + lane) as u32, dots[lane] * scales[lane]))
            })
        };
        let tiles = 0..self.s.len().div_ceil(LANES);
        // Fixed-size blocks let Rayon write directly to the final buffer.
        // For sparse or filtered queries keep the compact, mask-based path.
        let mut scored: Vec<(u32, f32)> =
            if unfiltered && self.s.len() <= u32::MAX as usize && self.present >= self.s.len() - self.s.len() / LANES {
                let complete = self.present == self.s.len();
                let block = |tile: usize| {
                    let first = tile * LANES;
                    let scales = &self.s[first..self.s.len().min(first + LANES)];
                    let dots = dot_tile(query, &columns[tile * self.dims..(tile + 1) * self.dims]);
                    // A complete tile needs neither sentinel initialization nor a missing-scale check per row.
                    if complete && scales.len() == LANES {
                        return std::array::from_fn(|lane| ((first + lane) as u32, dots[lane] * scales[lane]));
                    }
                    let mut rows = [(u32::MAX, 0.0); LANES];
                    for (lane, &scale) in scales.iter().enumerate() {
                        if scale != 0.0 {
                            rows[lane] = ((first + lane) as u32, dots[lane] * scale);
                        }
                    }
                    rows
                };
                let blocks: Vec<_> =
                    if parallel { tiles.into_par_iter().with_min_len(64).map(block).collect() } else { tiles.map(block).collect() };
                let mut rows = blocks.into_flattened();
                rows.truncate(self.s.len());
                if self.present < self.s.len() {
                    rows.retain(|pair| pair.0 != u32::MAX);
                }
                rows
            } else if parallel {
                tiles.into_par_iter().with_min_len(64).flat_map_iter(score).collect()
            } else {
                // A query without filters usually scores every row. Reserve once
                // after seeing a full tile while keeping sparse filters cheap.
                let mut scores = Vec::new();
                for tile in tiles {
                    scores.extend(score(tile));
                    if tile == 0 && scores.len() == LANES {
                        scores.reserve_exact(self.s.len() - LANES);
                    }
                }
                scores
            };
        let limit = limit.min(scored.len());
        if limit == 0 {
            return Vec::new();
        }
        scored.select_nth_unstable_by(limit - 1, |a, b| b.1.total_cmp(&a.1));
        scored.truncate(limit);
        // Multiple query embeddings can coexist until fusion. Return only
        // their winners instead of retaining full scan buffers for each.
        if scored.capacity() / 4 > limit {
            scored.shrink_to_fit();
        }
        // Unique row IDs break every tie, so an in-place sort is sufficient.
        scored.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        scored
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dense_search_ranks_by_cosine_and_skips_missing() {
        let mut d = Dense::new(2);
        d.push(Some(&embed::quantize(&[1.0, 0.0])));
        d.push(None);
        d.push(Some(&embed::quantize(&[0.6, 0.8])));
        d.push(Some(&embed::quantize(&[0.0, 1.0])));
        let hits = d.search(&[0.0, 1.0], 2, |_| true);
        assert_eq!(hits.iter().map(|h| h.0).collect::<Vec<_>>(), vec![3, 2]);
        assert!((hits[0].1 - 1.0).abs() < 0.02);
        // Filtered chunks and chunks without an embedding never come back.
        let hits = d.search(&[0.0, 1.0], 10, |c| c != 3);
        assert_eq!(hits.iter().map(|h| h.0).collect::<Vec<_>>(), vec![2, 0]);
        assert!(Dense::new(2).is_empty() && !d.is_empty());
    }

    #[test]
    fn unfiltered_blocks_match_masked_order_with_ties_holes_and_padding() {
        for rows in [1, 16, 37, 20_017] {
            for missing in [0, 7, 503] {
                let mut d = Dense::with_capacity(17, rows);
                let query: Vec<_> = (0..17).map(|j| (j as f32 - 7.1) / 8.7).collect();
                for i in 0..rows {
                    let row = Vec8 { q: (0..17).map(|k| ((i % 31) * 17 + k * 41) as i8).collect(), s: 0.001 };
                    d.push((missing == 0 || i % missing != 3).then_some(&row));
                }
                let bits = |(id, score): (u32, f32)| (id, score.to_bits());
                for limit in [1, 150, rows + 1] {
                    let expected = d.search_with_parallelism(&query, limit, false, false, |_| true);
                    for parallel in [false, true] {
                        let got = d.search_with_parallelism(&query, limit, parallel, true, |_| true);
                        assert!(got.into_iter().map(bits).eq(expected.iter().copied().map(bits)));
                    }
                }
            }
        }
    }

    // Compare against the previous row-major kernel, including its exact
    // partition at tied scores. Multiplication by the scale is the last step.
    #[test]
    fn tiled_scores_match_scalar_bits_and_cutoff() {
        for (rows, dims) in [(1, 1), (16, 10), (35, 256), (20_017, 17)] {
            let mut d = Dense::with_capacity(dims, rows);
            let query: Vec<_> = (0..dims).map(|j| (j as f32 - 7.1) / (j + 1) as f32).collect();
            let mut expected = Vec::new();
            let keep = |id: u32| id % 59 > 17 || id < 3;
            for i in 0..rows {
                let row = Vec8 { q: (0..dims).map(|j| (i % 31 * 17 + j * 41) as i8).collect(), s: if i % 7 == 4 { 0.0 } else { 0.0031 } };
                match i % 47 {
                    6 => d.push(None),
                    9 => d.push(Some(&Vec8::default())),
                    _ => {
                        d.push(Some(&row));
                        if row.s != 0.0 && keep(i as u32) {
                            expected.push((i as u32, embed::cosine(&query, &row)));
                        }
                    }
                }
            }
            for bound in [0, 1, 11, 200, rows + 1] {
                let mut reference = expected.clone();
                let k = bound.min(reference.len());
                if k > 0 {
                    reference.select_nth_unstable_by(k - 1, |a, b| b.1.total_cmp(&a.1));
                }
                reference.truncate(k);
                reference.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
                let bits = |(id, score): (u32, f32)| (id, score.to_bits());
                for parallel in [false, true] {
                    let hits = d.search_with_parallelism(&query, bound, parallel, false, keep);
                    assert!(
                        hits.into_iter().map(bits).eq(reference.iter().copied().map(bits)),
                        "rows={rows}, limit={bound}, parallel={parallel}"
                    );
                }
            }
            assert!(d.search(&query, 10, |_| false).is_empty());
            assert!(d.search(&[], 10, |_| true).is_empty());
        }
    }
}

mod reader;
pub use reader::{Compact, Model};
