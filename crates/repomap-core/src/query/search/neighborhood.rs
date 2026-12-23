//! Rank distinct files in the report shortlist conditional on the leading
//! paths. Votes are directional, and only the first hit for each file votes.
//! Coefficients are rounded from a regularized listwise fit on development
//! data. No path literals, language identifiers or repository IDs enter it.
use super::*;

struct Path<'a> {
    full: &'a str,
    parent: Option<&'a str>,
    leaf: &'a str,
    stem: &'a str,
    lang: Option<crate::lang::Lang>,
}
impl<'a> Path<'a> {
    fn new(f: &'a crate::index::FileEntry) -> Self {
        let full = f.path.as_str();
        let (parent, leaf) = full.rsplit_once('/').map_or((None, full), |(d, p)| (Some(d), p));
        Self { full, parent, leaf, stem: leaf.split('.').next().unwrap_or(leaf), lang: f.lang }
    }

    fn proximity(&self, seeds: &[(u32, Self)], file: u32) -> f32 {
        let mut value = 0.;
        for (rank, (other, p)) in seeds.iter().enumerate() {
            if *other == file {
                continue;
            }
            let shared = self.full.split('/').zip(p.full.split('/')).take_while(|(a, b)| a == b).count();
            value += (0.209 * f32::from(p.parent == self.parent) - 0.227 * f32::from(p.stem == self.stem)
                + 0.128 * shared as f32
                + 0.219 * f32::from(p.lang == self.lang))
                / (rank + 1) as f32;
        }
        value
    }
}

#[derive(Default)]
struct Direction {
    mass: f32,
    count: u32,
}
impl Direction {
    fn add(&mut self, rank: usize) {
        self.mass += 1. / (1 + rank) as f32;
        self.count += 1;
    }
}
#[derive(Default)]
struct Relations {
    from: Direction,
    to: Direction,
}
impl Relations {
    fn score(&self) -> f32 {
        0.034 * self.from.mass.ln_1p() + 0.181 * (self.from.count as f32).ln_1p()
            - 0.246 * self.to.mass.ln_1p()
            - 0.077 * (self.to.count as f32).ln_1p()
    }
}

pub(super) fn refine(index: &Index, q: &str, head: &str, title: &[String], rows: &mut [(u32, Cand, f32)]) {
    if rows.len() < 2 {
        return;
    }
    let mut seeds = Vec::new();
    let mut values = HashMap::new();
    let mut links = HashMap::<u32, Relations>::new();
    for &(id, _, _) in rows.iter() {
        if seeds.iter().any(|(n, _)| *n == id) {
            continue;
        }
        let n = id as usize;
        for &edge in index.file_in[n].iter().chain(&index.file_out[n]).take(1024) {
            let e = &index.file_edges[edge as usize];
            if e.from == id {
                links.entry(e.to).or_default().from.add(seeds.len())
            } else {
                links.entry(e.from).or_default().to.add(seeds.len())
            }
        }
        seeds.push((id, Path::new(&index.files[n])));
        if seeds.len() == 12 {
            break;
        }
    }
    let sep = |c: char| !c.is_alphanumeric() && c != '_';
    let words: HashSet<_> = q.split(sep).filter(|s| s.len() >= 3).collect();
    let keys: HashSet<_> = head.split(sep).filter(|s| s.len() >= 3).collect();
    let mut peak = f32::NEG_INFINITY;
    for &(id, ref cand, prior) in rows.iter() {
        if values.contains_key(&id) {
            continue;
        }
        let n = id as usize;
        let f = &index.files[n];
        let path = Path::new(f);
        let matches = tokenize(path.stem).iter().filter(|w| title.contains(w)).count();
        let overlap = if title.is_empty() { 0. } else { path_match(&f.path, title) };
        let rank = values.len() + 1;
        let value = 0.997 * prior.max(0.00001).ln() - 0.587 * (rank as f32).ln()
            + 0.274 * f32::from(rank == 1)
            + 0.027 * ((f.lines as f32).ln_1p() + ((f.sym_end - f.sym_start) as f32).ln_1p())
            - 0.083 * (index.file_in[n].len() as f32).ln_1p()
            + 0.064 * (index.file_out[n].len() as f32).ln_1p()
            - 0.062 * (1000. * index.file_rank[n]).ln_1p()
            + 0.088 * f32::from(f.lang.is_some())
            - 0.603 * f32::from(f.is_test)
            + 0.200 * path_penalty(f)
            + 0.346 * f32::from(words.contains(path.stem))
            + 0.269 * f32::from(keys.contains(path.stem))
            + 0.145 * matches as f32
            + 0.208 * overlap
            - 0.056 * (path.stem.len() as f32).ln_1p()
            + 0.196 * f32::from(q.contains(path.full))
            + 0.299 * f32::from(q.contains(path.leaf))
            + path.proximity(&seeds, id)
            + links.get(&id).map_or(0., Relations::score)
            + 0.049 * (cand.matched.len() as f32).ln_1p();
        peak = peak.max(value);
        values.insert(id, (value, prior.max(f32::MIN_POSITIVE)));
    }
    let high = rows[0].2;
    for (id, _, score) in rows.iter_mut() {
        let (value, prior) = values[id];
        *score = high * ((value - peak) * 0.5).exp() * (*score / prior);
    }
    rows.sort_by(|a, b| b.2.total_cmp(&a.2));
}

/// On terse change requests, the leading paths identify likely modules.
/// Preserve the first five paths and every within-file ordering. Only
/// promote the first occurrence, so no secondary can overtake its owner.
pub(super) fn siblings(index: &Index, rows: &mut [(u32, Cand, f32)]) {
    let parent = |id: u32| index.files[id as usize].path.rsplit_once('/').map(|v| v.0);
    let mut seen = HashSet::new();
    let mut seeds = Vec::new();
    let mut order = Vec::new();
    for (pos, (id, _, score)) in rows.iter().enumerate() {
        let first = seen.insert(*id);
        let rank = seen.len();
        if rank > 30 {
            break;
        }
        if rank <= 5 {
            if first && rank <= 3 {
                seeds.push(parent(*id));
            }
            continue;
        }
        let key = if first {
            let dir = parent(*id);
            let votes: f32 = seeds.iter().enumerate().filter(|(_, s)| **s == dir).map(|(i, _)| 1. / (1 + i) as f32).sum();
            rank as f32 * (-0.5 * votes).exp()
        } else {
            rank as f32
        };
        order.push((pos, key, *score));
    }
    if order.len() < 2 {
        return;
    }
    let offset = order[0].0;
    let window = &mut rows[offset..offset + order.len()];
    let scores: Vec<_> = order.iter().map(|r| r.2).collect();
    for (row, (_, key, _)) in window.iter_mut().zip(order) {
        row.2 = key;
    }
    window.sort_by(|a, b| a.2.total_cmp(&b.2));
    for (row, score) in window.iter_mut().zip(scores) {
        row.2 = score;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserve_leaders_and_promote_siblings_without_reordering_their_spans() {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("mod")).unwrap();
        // Root-level seeds also vote for root-level siblings. Give the
        // control a separate directory so only the helper has support.
        std::fs::create_dir(root.path().join("other")).unwrap();
        let paths = ["mod/core.py", "b.py", "c.py", "d.py", "e.py", "other/f.py", "mod/helper.py"];
        for path in paths {
            std::fs::write(root.path().join(path), "def task(): pass").unwrap();
        }
        let index = Index::build(root.path(), &crate::BuildOptions { use_cache: false, ..Default::default() }).unwrap();
        let mut rows: Vec<_> = paths
            .iter()
            .chain([&paths[6]])
            .enumerate()
            .map(|(i, p)| {
                let score = 1. / (i + 1) as f32;
                (index.path_ix[*p], Cand { start: i as u32, end: i as u32, sym: None, score, matched: vec![] }, score)
            })
            .collect();
        siblings(&index, &mut rows);
        assert_eq!(rows.iter().map(|r| r.1.start).collect::<Vec<_>>(), [0, 1, 2, 3, 4, 6, 5, 7]);
        assert!(rows.windows(2).all(|w| w[0].2 >= w[1].2));
    }

    #[test]
    fn only_distinct_files_vote_and_relative_span_scores_survive() {
        let root = tempfile::tempdir().unwrap();
        for path in ["a.py", "b.py", "c.py"] {
            std::fs::write(root.path().join(path), "def task():\n    pass\n").unwrap();
        }
        let index = Index::build(root.path(), &crate::BuildOptions { use_cache: false, ..Default::default() }).unwrap();
        let row = |path: &str, start, score| (index.path_ix[path], Cand { start, end: start, sym: None, score, matched: vec![] }, score);
        let mut single = [row("a.py", 1, 3.), row("b.py", 1, 2.), row("c.py", 1, 1.)];
        let mut multi = [row("a.py", 1, 3.), row("a.py", 2, 2.4), row("b.py", 1, 2.), row("c.py", 1, 1.)];
        for rows in [&mut single[..], &mut multi[..]] {
            refine(&index, "Fix tasks in b.py", "Fix tasks", &query_words("Fix tasks"), rows);
            assert!(rows.windows(2).all(|w| w[0].2 >= w[1].2));
        }
        for (id, _, score) in single {
            let other = multi.iter().find(|(i, c, _)| *i == id && c.start == 1).unwrap().2;
            assert_eq!(score, other);
        }
        let scores: Vec<_> = multi.iter().filter(|r| r.0 == index.path_ix["a.py"]).map(|r| r.2).collect();
        assert!((scores[1] / scores[0] - 0.8).abs() < 1e-6);
    }
}
