use super::*;
use crate::qterms::QueryTerms;

pub(super) fn measure(index: &Index, q: &str, qt: &QueryTerms, hits: &mut [SearchHit]) {
    let mut pool = Vec::new();
    for h in hits.iter() {
        let f = index.path_ix[&h.file];
        if !pool.contains(&f) {
            pool.push(f)
        }
    }
    let title = query_words(&qt.head);
    let words = query_words(q);
    let split = |c: char| !c.is_alphanumeric() && c != '_';
    let ids: HashSet<_> = q.split(split).filter(|s| s.len() >= 3).collect();
    let head: HashSet<_> = qt.head.split(split).filter(|s| s.len() >= 3).collect();
    let explicit = lines::locations(q);
    let mut links = HashMap::new();
    for (rank, &other) in pool.iter().take(12).enumerate() {
        for &e in index.file_in[other as usize].iter().chain(&index.file_out[other as usize]) {
            let edge = &index.file_edges[e as usize];
            let out = other == edge.from;
            let f = if out { edge.to } else { edge.from };
            let entry = links.entry(f).or_insert([0f32; 8]);
            let d = 1. / (rank + 1) as f32;
            let offset = if out { 0 } else { 4 };
            entry[offset] += d;
            entry[offset + 1] += d * (edge.calls as f32).ln_1p();
            entry[offset + 2] += d * (edge.imports as f32).ln_1p();
            entry[offset + 3] += 1.;
        }
    }
    let mut named = HashMap::new();
    for name in &ids {
        if let Some(found) = index.named(name) {
            if found.len() > 1000 {
                continue;
            }
            let weight = 1. / (found.len() as f32).sqrt();
            let count = q.matches(name).take(10).count() as f32;
            let mut seen = HashSet::new();
            for &id in found.iter() {
                let sym = &index.symbols[id as usize];
                let file = sym.file;
                if !seen.insert(file) {
                    continue;
                }
                let ent = named.entry(file).or_insert([0f32; 7]);
                ent[0] += weight;
                ent[1] += weight * count;
                ent[2] += 1.;
                ent[3] += weight * f32::from(head.contains(name));
                ent[4] += weight * f32::from(sym.kind.is_container());
                ent[5] += weight * f32::from(name.contains('_') || name.chars().any(|c| c.is_uppercase()));
                ent[6] += weight * f32::from(name.len() >= 6);
            }
        }
    }
    let mut scores = HashMap::new();
    for &file in &pool {
        let f = &index.files[file as usize];
        let path = &f.path;
        let n = file as usize;
        let stem = path.rsplit('/').next().unwrap_or(path).split('.').next().unwrap_or("");
        let pieces = tokenize(stem);
        let mut directory = 0.;
        let mut stem_score = 0.;
        let mut common = 0.;
        let mut ext = 0.;
        for (rank, &other) in pool.iter().take(12).enumerate() {
            if file == other {
                continue;
            }
            let other = &index.files[other as usize];
            let d = 1. / (rank + 1) as f32;
            if path.rsplit_once('/').map(|p| p.0) == other.path.rsplit_once('/').map(|p| p.0) {
                directory += d
            }
            if other.lang == f.lang {
                ext += d
            }
            if other.path.rsplit('/').next().unwrap().split('.').next() == Some(stem) {
                stem_score += d
            }
            common += path.split('/').zip(other.path.split('/')).take_while(|(a, b)| a == b).count() as f32 * d;
        }
        let mut features = vec![
            (f.lines as f32).ln_1p(),
            ((f.sym_end - f.sym_start) as f32).ln_1p(),
            (index.file_in[n].len() as f32).ln_1p(),
            (index.file_out[n].len() as f32).ln_1p(),
            (1000. * index.file_rank[n]).ln_1p(),
            f32::from(f.lang.is_some()),
            f32::from(f.is_test),
            path_penalty(f),
            f32::from(ids.contains(stem)),
            f32::from(head.contains(stem)),
            pieces.iter().filter(|s| title.contains(s)).count() as f32,
            pieces.iter().filter(|s| words.contains(s)).count() as f32,
            if !title.is_empty() { path_match(path, &title) } else { 0. },
            if !words.is_empty() { path_match(path, &words) } else { 0. },
            (path.matches('/').count() as f32),
            (stem.len() as f32).ln_1p(),
            f32::from(explicit.iter().any(|p| p.matches(path))),
            f32::from(q.contains(path)),
            f32::from(q.contains(path.rsplit('/').next().unwrap())),
            directory,
            stem_score,
            common,
            ext,
        ];
        features.extend(links.get(&file).copied().unwrap_or_default().map(f32::ln_1p));
        features.extend(named.get(&file).copied().unwrap_or_default().map(f32::ln_1p));
        scores.insert(file, features);
    }
    for h in hits {
        let mut features = scores[&index.path_ix[&h.file]].clone();
        features.push(h.score);
        features.push((h.matched.len() as f32).ln_1p());
        features.push((h.end.saturating_sub(h.start) as f32).ln_1p());
        h.matched = vec![format!("{features:?}")];
    }
}
