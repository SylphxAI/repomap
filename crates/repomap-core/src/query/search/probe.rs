// Development data capture only. Exports aggregate features, never source.
use super::*;
use crate::qterms::QueryTerms;
fn lexical(index: &Index, q: &str) -> HashMap<u32, f32> {
    let mut tokens = tokenize(q);
    tokens.sort_unstable();
    tokens.dedup();
    let terms: Vec<_> = tokens.into_iter().map(|w| (w, 1.0)).collect();
    let (_, hits) = index.bm25.search_terms(&terms, 0, 200, 1.2, |_| true);
    let best = hits.first().map_or(1., |h| h.1.max(0.001));
    hits.into_iter().map(|(id, s)| (id, s / best)).collect()
}
pub(super) fn measure(index: &Index, q: &str, qt: &QueryTerms, hits: &mut [SearchHit]) {
    let head = lexical(index, &qt.head);
    let body = lexical(index, q);
    let code = lexical(index, &qt.code);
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
    let files: Vec<_> = hits.iter().map(|h| index.path_ix[&h.file]).collect();
    let mut initial = Vec::new();
    for &file in &files {
        if !initial.contains(&file) && initial.len() < 8 {
            initial.push(file);
        }
    }
    for (pos, (h, &file)) in hits.iter_mut().zip(files.iter()).enumerate() {
        let f = &index.files[file as usize];
        let n = file as usize;
        let mut mentions = 0;
        let mut title_count = 0;
        let mut specificity = 0.;
        for id in index.file_symbols(file) {
            let s = &index.symbols[id].name;
            if ids.contains(s.as_str()) {
                mentions += 1;
                specificity += 1.0 / index.named(s).map_or(1, |x| x.len().max(1)) as f32;
            }
            if key.contains(s.as_str()) {
                title_count += 1;
            }
        }
        let mut fan = vec![0; 4];
        for &edge in index.file_out[n].iter().chain(index.file_in[n].iter()) {
            let e = &index.file_edges[edge as usize];
            let other = if e.to == file { e.from } else { e.to };
            if let Some(k) = initial.iter().position(|&i| i == other) {
                fan[usize::from(e.to == file)] += 1;
                fan[2] += e.calls as usize;
                if k < 2 {
                    fan[3] += 1
                }
            }
        }
        let path = if title.is_empty() { 0. } else { path_match(&f.path, &title) };
        let features = vec![
            h.score,
            head.get(&file).copied().unwrap_or(0.),
            body.get(&file).copied().unwrap_or(0.),
            code.get(&file).copied().unwrap_or(0.),
            f.lines as f32,
            (f.sym_end - f.sym_start) as f32,
            index.file_rank[n],
            index.file_in[n].len() as f32,
            index.file_out[n].len() as f32,
            mentions as f32,
            title_count as f32,
            specificity,
            path,
            fan[0] as f32,
            fan[1] as f32,
            fan[2] as f32,
            fan[3] as f32,
            f.lang.is_some() as u8 as f32,
            h.matched.len() as f32,
        ];
        h.matched = vec![format!("{features:?}")];
        if pos >= 12 {
            continue;
        }
        let Some(id) = h.id else { continue };
        let s = &index.symbols[id as usize];
        if s.end <= s.start || s.end - s.start > 3000 {
            continue;
        }
        let Ok(src) = index.verified_source(file) else { continue };
        let Some(text) = src.get(s.bytes.clone()) else { continue };
        let mut rows = Vec::new();
        let mut seen = HashSet::new();
        let mut freq = HashMap::new();
        for line in text.lines() {
            for w in query_words(line) {
                *freq.entry(w).or_insert(0usize) += 1;
            }
        }
        for (i, line) in text.lines().enumerate() {
            let t = line.trim();
            if t.is_empty() || t.starts_with('#') || t.starts_with("//") {
                continue;
            }
            let words = query_words(t);
            let mut total = 0;
            let mut distinctive = 0;
            let mut codewords = 0;
            for w in &words {
                if title.contains(w) {
                    total += w.len().min(16);
                    if freq[w] <= 2 {
                        distinctive += w.len().min(16);
                    }
                }
            }
            for name in t.split(|c: char| !c.is_alphanumeric() && c != '_') {
                if ids.contains(name) {
                    codewords += name.len().min(16);
                }
            }
            if total + codewords == 0 || !seen.insert(t) {
                continue;
            }
            let copy = usize::from(t.len() > 8 && q.contains(t));
            let branch = usize::from(["if ", "elif ", "else", "for ", "return ", "raise ", "while "].iter().any(|p| t.starts_with(p)));
            rows.push([
                i + s.start as usize,
                total,
                distinctive,
                codewords,
                copy,
                branch,
                usize::from(i == 0),
                usize::from(s.kind.is_container()),
            ]);
        }
        rows.sort_by_key(|r| std::cmp::Reverse(r[1] * 2 + r[2] + r[3] + 50 * r[4]));
        rows.truncate(6);
        h.matched.push(format!("{rows:?}"));
    }
}
