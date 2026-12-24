//! Re-rank a report shortlist using independent title and body BM25,
//! named definitions and incoming dependencies from leading files.
//! The coefficients approximate a regularized listwise fit on the 300
//! development reports. No repository identity or path literals enter it.
//! Keep short discovery queries, identifiers and filters on their native ranking.
use super::*;
use crate::qterms::QueryTerms;
pub(super) fn lexical(index: &Index, q: &str) -> HashMap<u32, f32> {
    let mut tokens = tokenize(q);
    tokens.sort_unstable();
    tokens.dedup();
    let terms: Vec<_> = tokens.into_iter().map(|w| (w, 1.0)).collect();
    let (_, hits) = index.bm25.search_terms(&terms, 0, 200, 1.2, |_| true);
    let best = hits.first().map_or(1., |h| h.1.max(0.001));
    hits.into_iter().map(|(id, s)| (id, s / best)).collect()
}
pub(super) fn rerank(index: &Index, q: &str, qt: &QueryTerms, rows: &mut [(u32, Cand, f32)]) {
    if rows.len() < 2 {
        return;
    }
    let (head, body) = rayon::join(|| lexical(index, &qt.head), || lexical(index, q));

    let title = query_words(&qt.head);
    let ids: HashSet<_> = qt
        .idents
        .iter()
        .map(String::as_str)
        .chain(
            q.match_indices('(')
                .filter_map(|(p, _)| q[..p].rsplit(|c: char| !c.is_alphanumeric() && c != '_').next())
                .filter(|s| s.len() >= 3),
        )
        .collect();
    let key: HashSet<_> = qt.head.split(|c: char| !c.is_alphanumeric() && c != '_').filter(|s| s.len() >= 3).collect();

    let mut seeds = Vec::new();
    for &(file, _, _) in rows.iter() {
        if !seeds.contains(&file) {
            seeds.push(file);
        }
        if seeds.len() == 8 {
            break;
        }
    }
    let mut counts = HashMap::<u32, (u32, f32)>::new();
    // Sum fractional votes in a deterministic order even for overloaded names.
    let mut names: Vec<_> = key.union(&ids).copied().collect();
    names.sort_unstable();
    for name in names {
        if let Some(found) = index.named(name) {
            let weight = if ids.contains(name) { 1. / found.len().max(1) as f32 } else { 0. };
            let title_hit = u32::from(key.contains(name));
            for &id in found.iter() {
                let v = counts.entry(index.symbols[id as usize].file).or_default();
                v.0 += title_hit;
                v.1 += weight;
            }
        }
    }
    let mut levels = HashMap::new();
    let mut peak = f32::NEG_INFINITY;
    for (file, c, score) in rows.iter().take(100) {
        if levels.contains_key(file) {
            continue;
        }
        let n = *file as usize;
        let f = &index.files[n];
        let mut incoming = 0;
        for &edge in &index.file_in[n] {
            if seeds.contains(&index.file_edges[edge as usize].from) {
                incoming += 1
            }
        }
        let path = if title.is_empty() { 0. } else { path_match(&f.path, &title) };
        let (named, specific) = counts.get(file).copied().unwrap_or_default();
        let rank = levels.len() + 1;
        let prior = score.max(0.001);
        let value = 0.89 * prior.ln() + 1.72 * head.get(file).copied().unwrap_or(0.) + 0.32 * body.get(file).copied().unwrap_or(0.)
            - 0.08 * (f.lines as f32).ln_1p()
            + 0.16 * ((f.sym_end - f.sym_start) as f32).ln_1p()
            - 0.18 * (1000. * index.file_rank[n]).ln_1p()
            + 0.18 * (index.file_out[n].len() as f32).ln_1p()
            + 0.30 * (named as f32).ln_1p()
            + 0.27 * specific.ln_1p()
            + 0.64 * path
            + 0.45 * (incoming as f32).ln_1p()
            + 0.35 * f32::from(f.lang.is_some())
            + 0.10 * (c.matched.len() as f32).ln_1p()
            - 0.51 * (rank as f32).ln()
            + if rank == 1 { 0.13 } else { 0. };
        levels.insert(*file, (value, prior));
        peak = peak.max(value);
    }
    let high = rows[0].2;
    let n = 100.min(rows.len());
    for (file, _, score) in &mut rows[..n] {
        let (value, prior) = levels[file];
        *score = high * ((value - peak) * 0.5).exp() * (*score / prior);
    }
    rows[..n].sort_by(|a, b| b.2.total_cmp(&a.2));
    neighborhood::refine(index, q, &qt.head, &title, &mut rows[..n]);
    let tail = rows[n - 1].2;
    for (_, _, score) in &mut rows[n..] {
        *score = score.min(tail);
    }
}
