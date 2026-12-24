//! Research-only observation point before the final two ranking stages. No
//! label input, hit mutation or effect on the ordering of the search results.
use super::*;
use crate::qterms::QueryTerms;
use std::cell::{Cell, RefCell};

// Separate from capture: arm selection in the isolated validation executable.
thread_local!(pub static ARM: Cell<u8> = const { Cell::new(0) });

#[derive(Default)]
pub(super) struct Ballot {
    pub scores: HashMap<u32, f32>,
    seen: HashSet<u32>,
}
impl Ballot {
    pub fn reset(&mut self) {
        self.seen.clear();
    }
    pub fn add(&mut self, file: u32, weight: f32, k: f32) {
        if self.seen.insert(file) {
            *self.scores.entry(file).or_default() += weight / (k + (self.seen.len() - 1) as f32);
        }
    }
}

type Signals = HashMap<u32, Vec<f32>>;
thread_local!(static LAST: RefCell<Signals> = RefCell::default());
pub fn take() -> Signals {
    LAST.take()
}

const K: usize = 6;
fn put(rows: &mut HashMap<u32, [f32; 4 * K]>, col: usize, list: impl Iterator<Item = (u32, f32)>) {
    let mut peak = 0.;
    for (i, (file, score)) in list.enumerate() {
        if i == 0 {
            peak = score.max(1e-6);
        }
        let item = &mut rows.entry(file).or_default()[4 * col..];
        if item[0] == 0. {
            item[0] = 1. / (1. + i as f32);
            item[1] = score / peak;
            item[2] = score;
        }
        item[3] += 1.;
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn capture(
    index: &Index,
    q: &str,
    qt: &QueryTerms,
    ranked: &[(u32, Cand, f32)],
    bm: &[crate::bm25::RankedHit],
    fbm: &[(u32, f32)],
    syms: &[(u32, f32)],
    ids: &[(u32, f32)],
    dense: &[(Vec<(u32, f32)>, f32)],
) {
    let mut streams = HashMap::new();
    let file = |id: u32| index.bm25.chunks[id as usize].file;
    put(&mut streams, 0, bm.iter().map(|h| (file(h.chunk), h.score)));
    put(&mut streams, 1, fbm.iter().copied());
    for (i, names) in [syms, ids].into_iter().enumerate() {
        put(&mut streams, i + 2, names.iter().map(|&(s, v)| (index.symbols[s as usize].file, v)));
    }
    for (i, (hits, _)) in dense.iter().take(2).enumerate() {
        put(&mut streams, i + 4, hits.iter().map(|&(s, v)| (file(s), v)));
    }
    let title = query_words(&qt.head);
    let head = reports::lexical(index, &qt.head);
    let body = reports::lexical(index, q);
    let mut leaders = Vec::new();
    let mut out = Signals::new();
    let mut chunks: HashMap<u32, (f32, usize, HashSet<&String>)> = HashMap::new();
    for &(file, c, s) in ranked.iter().take(100) {
        let entry = chunks.entry(file).or_default();
        entry.0 += s;
        entry.1 += 1;
        entry.2.extend(c.matched.iter().copied());
        if leaders.len() < 8 && !leaders.contains(&file) {
            leaders.push(file);
        }
    }
    let mut votes: HashMap<u32, [f32; 4]> = HashMap::new();
    for (i, &seed) in leaders.iter().enumerate() {
        for (j, edges) in [&index.file_in[seed as usize], &index.file_out[seed as usize]].into_iter().enumerate() {
            for &id in edges.iter().take(512) {
                let e = &index.file_edges[id as usize];
                let other = if seed == e.to { e.from } else { e.to };
                if other == seed {
                    continue;
                }
                let v = votes.entry(other).or_default();
                v[j] += 1.;
                v[j + 2] += (e.weight() as f32).ln_1p() / (i + 1) as f32;
            }
        }
    }
    for &(file, c, score) in ranked.iter().take(100) {
        if out.contains_key(&file) {
            continue;
        }
        let i = file as usize;
        let f = &index.files[i];
        let mut x = streams.remove(&file).unwrap_or_default().to_vec();
        x.extend(votes.remove(&file).unwrap_or_default());
        let peak = ranked[0].2.max(1e-8);
        let (mass, n, tokens) = &chunks[&file];
        let dir = crate::graph::parent_dir(&f.path);
        let mut close = 0.;
        let mut community = 0.;
        for (j, &leader) in leaders.iter().enumerate() {
            if leader == file {
                continue;
            }
            let l = leader as usize;
            let w = 1. / (1. + j as f32);
            if dir == crate::graph::parent_dir(&index.files[l].path) {
                close += w;
            }
            if index.community[l] == index.community[i] {
                community += w;
            }
        }
        let path = if title.is_empty() { 0. } else { path_match(&f.path, &title) };
        x.extend([
            score / peak,
            score,
            c.score,
            1. / (1. + out.len() as f32),
            mass / peak,
            *n as f32,
            tokens.len() as f32,
            c.matched.len() as f32,
            head.get(&file).copied().unwrap_or_default(),
            body.get(&file).copied().unwrap_or_default(),
            path,
            close,
            community,
            index.file_in[i].len() as f32,
            index.file_out[i].len() as f32,
            index.file_rank[i] * index.files.len() as f32,
            f.lines as f32,
            (f.sym_end - f.sym_start) as f32,
            f.path.matches('/').count() as f32,
            f32::from(f.lang.is_some()),
            f32::from(f.is_test),
            f32::from(f.role == crate::index::Role::Core),
            q.len() as f32,
            title.len() as f32,
            qt.idents.len() as f32,
        ]);
        out.insert(file, x);
    }
    LAST.set(out);
}
