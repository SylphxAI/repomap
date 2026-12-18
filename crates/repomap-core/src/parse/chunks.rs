use super::*;
pub(super) fn build_chunks(path: &str, src: &str, line_starts: &[usize], symbols: &[SymbolFact]) -> Vec<Chunk> {
    let lines = line_starts.len() as u32;
    let mut out: Vec<(u32, u32, Option<u32>)> = Vec::new();
    let mut covered = vec![false; lines as usize + 2];

    // Top-down: a definition that fits becomes one chunk; a large one yields a
    // header chunk and lets its children chunk themselves.
    let mut children: Vec<Vec<u32>> = vec![Vec::new(); symbols.len()];
    let mut roots = Vec::new();
    for (i, s) in symbols.iter().enumerate() {
        match s.parent {
            Some(p) => children[p as usize].push(i as u32),
            None => roots.push(i as u32),
        }
    }
    let mut work = roots;
    while let Some(i) = work.pop() {
        let s = &symbols[i as usize];
        let span = s.end.saturating_sub(s.start) + 1;
        if span <= MAX_CHUNK_LINES || children[i as usize].is_empty() {
            let end = s.end.min(s.start + MAX_CHUNK_LINES * 2);
            out.push((s.start, end, Some(i)));
            for l in s.start..=end {
                covered[l as usize] = true;
            }
        } else {
            let first_child = children[i as usize].iter().map(|c| symbols[*c as usize].start).min().unwrap_or(s.end);
            let header_end = (first_child.saturating_sub(1)).max(s.start).min(s.start + 40);
            out.push((s.start, header_end, Some(i)));
            for l in s.start..=header_end {
                covered[l as usize] = true;
            }
            work.extend(children[i as usize].iter().copied());
        }
    }

    // Uncovered regions become fixed windows.
    let mut l = 1;
    while l <= lines {
        if covered[l as usize] {
            l += 1;
            continue;
        }
        let start = l;
        let mut end = l;
        while end < lines && !covered[end as usize + 1] && end - start + 1 < WINDOW {
            end += 1;
        }
        out.push((start, end, None));
        l = end + 1;
    }

    let path_terms = crate::tokenize::path_terms(path);
    let model = crate::semantic::model();
    let mut chunks = Vec::with_capacity(out.len());
    for (start, end, sym) in out {
        let a = line_starts[(start - 1) as usize];
        let b = if (end as usize) < line_starts.len() { line_starts[end as usize] } else { src.len() };
        let body = &src[a..b];
        if body.trim().is_empty() {
            continue;
        }
        let name = sym.map(|i| symbols[i as usize].name.as_str());
        let (terms, len) = chunk_terms(body, name, &path_terms);
        if terms.is_empty() {
            continue;
        }
        let mut joined = String::with_capacity(terms.iter().map(|(t, _)| t.len() + 1).sum());
        let mut tfs = Vec::with_capacity(terms.len());
        for (t, f) in terms {
            if !joined.is_empty() {
                joined.push(' ');
            }
            joined.push_str(&t);
            tfs.push(f);
        }
        let vec = model.and_then(|m| m.embed8(&crate::semantic::chunk_text(path, body)));
        chunks.push(Chunk { start, end, symbol: sym, terms: joined, tfs, len, vec });
    }
    chunks.sort_by_key(|c| c.start);
    chunks
}
