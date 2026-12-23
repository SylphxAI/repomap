//! Additional inspection sites for changes. Keep the complete definition in
//! the result and use the original digest-checked declaration for writes.
use super::*;

struct Site {
    rank: usize,
    start: u32,
    end: u32,
    score: usize,
}

fn score(line: &str, words: &[String]) -> usize {
    let low = line.to_ascii_lowercase();
    words.iter().filter(|w| low.contains(w.as_str())).map(|w| w.len().min(16)).sum()
}

pub(super) fn expand(index: &Index, q: &str, hits: &mut Vec<SearchHit>, limit: usize, files: &mut sites::Sources) {
    if limit < 3 || hits.is_empty() {
        return;
    }
    let words = query_words(q);
    let terms: HashSet<_> = q.split(|c: char| !c.is_alphanumeric() && c != '_').filter(|s| s.len() >= 3).collect();
    let mut candidates = Vec::new();
    for (rank, h) in hits.iter().take(7).enumerate() {
        let Some(id) = h.id else { continue };
        let sym = &index.symbols[id as usize];
        if sym.end <= sym.start {
            continue;
        }
        let f = &index.files[sym.file as usize];
        let Some(src) = files.entry(sym.file).or_insert_with(|| index.verified_source(sym.file).ok()) else { continue };
        let Some(body) = src.get(sym.bytes.clone()) else { continue };
        let mut best = None;
        let mut high = 0;
        for (i, line) in body.lines().take(2000).enumerate() {
            let start = sym.start + i as u32;
            let (end, bonus) = if i == 0 && line.contains(&sym.name) {
                (start, if terms.contains(sym.name.as_str()) { 12 } else { 2 })
            } else if let Some((end, part)) = f.sites.span(start) {
                (end, usize::from(part))
            } else {
                continue;
            };
            if end > sym.end || (h.start, h.end) == (start, end) {
                continue;
            }
            let s = score(line, &words);
            if s == 0 && bonus < 12 && !(i == 0 && std::env::var("REPOMAP_TUNE").as_deref() == Ok("lines=8")) {
                continue;
            }
            let strength = s + bonus;
            if strength > high {
                high = strength;
                best = Some(Site { rank, start, end, score: strength * 16 / (rank + 3) });
            }
        }
        if let Some(s) = best {
            candidates.push(s);
        }
    }
    candidates.sort_by_key(|s| std::cmp::Reverse(s.score));
    let mut seen = HashSet::new();
    let mut extra = Vec::new();
    for s in candidates {
        let h = &hits[s.rank];
        if !seen.insert((&h.file, s.start, s.end)) || hits.iter().any(|v| v.file == h.file && v.start == s.start && v.end == s.end) {
            continue;
        }
        let site = SearchHit {
            id: h.id,
            scip: None,
            file: h.file.clone(),
            start: s.start,
            end: s.end,
            symbol: h.symbol.clone(),
            score: h.score,
            snippet: vec![],
            matched: h.matched.clone(),
        };
        extra.push((s.rank, site));
        if extra.len() == (limit / 3).min(if std::env::var("REPOMAP_TUNE").as_deref() == Ok("lines=9") { 1 } else { 3 }) {
            break;
        }
    }
    for (inserted, (rank, mut h)) in extra.into_iter().enumerate() {
        let slot = (rank + 1).max(3).saturating_add(2 * inserted).min(hits.len());
        if slot >= limit {
            continue;
        }
        h.score = hits[slot - 1].score;
        hits.insert(slot, h);
    }
    hits.truncate(limit);
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn change_query_keeps_guards_and_their_owners() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("payload.py");
        let src = "def accept_message(message):\n    if message.invalid_payload:\n        return False\n    return True\n";
        std::fs::write(&p, src).unwrap();
        let i = Index::build(tmp.path(), &crate::BuildOptions { use_cache: false, ..Default::default() }).unwrap();
        let q = "Reject invalid_payload in message dispatch";
        let sites = |q| {
            i.search(q, &SearchOptions::default())
                .hits
                .into_iter()
                .filter_map(|h| h.symbol.map(|s| (h.start, h.end, s.line, s.end)))
                .collect::<Vec<_>>()
        };
        assert!(sites(q).contains(&(2, 2, 1, 4)));
        assert!(!sites("accept_message").contains(&(2, 2, 1, 4)));
        std::fs::write(p, src.replace("invalid_payload", "blocked")).unwrap();
        assert!(!sites(q).contains(&(2, 2, 1, 4)));
    }
}
