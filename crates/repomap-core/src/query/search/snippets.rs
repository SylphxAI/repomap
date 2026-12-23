use super::*;

/// Read each result file once. Keep only one file's lines at a time, and
/// restore hits in rank order by writing through the original positions.
pub(super) fn fill(index: &Index, hits: &mut [SearchHit], terms: &HashSet<String>, n: usize) {
    let mut order: Vec<_> = hits.iter_mut().collect();
    order.sort_unstable_by(|a, b| a.file.cmp(&b.file));
    for group in order.chunk_by_mut(|a, b| a.file == b.file) {
        let file = &group[0].file;
        let end = group.iter().map(|h| h.end).max().unwrap();
        let Ok(src) = std::fs::read_to_string(index.root.join(file)) else { continue };
        let lines: Vec<_> = src.lines().take(end as usize).collect();
        for h in group {
            let from = h.start.saturating_sub(1) as usize;
            let to = lines.len().min(h.end as usize);
            if from >= to {
                continue;
            }
            // Match read_lines(...).lines() when the selected range ends
            // with an empty line. Preserve a bare CR in the last source line.
            let body = &lines[from..to];
            let body = body.strip_suffix(&[""]).unwrap_or(body);
            h.snippet = snippet(body, h.start, terms, n);
        }
    }
}

/// The first line plus the lines that best match the query terms.
fn snippet(lines: &[&str], start: u32, terms: &HashSet<String>, n: usize) -> Vec<(u32, String)> {
    let first = lines.iter().position(|l| !l.trim().is_empty()).unwrap_or(0);
    let mut scored: Vec<(usize, usize)> = lines
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != first)
        .map(|(i, l)| (i, tokenize(l).iter().filter(|t| terms.contains(*t)).count()))
        .filter(|(_, s)| *s > 0)
        .collect();
    top(&mut scored, n.saturating_sub(1), |a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut pick: Vec<usize> = vec![first];
    pick.extend(scored.iter().take(n.saturating_sub(1)).map(|(i, _)| *i));
    if pick.len() < n {
        for (i, line) in lines.iter().enumerate().skip(first + 1) {
            if pick.len() >= n {
                break;
            }
            if !pick.contains(&i) && !line.trim().is_empty() {
                pick.push(i);
            }
        }
    }
    pick.sort();
    pick.dedup();
    pick.into_iter().filter(|i| *i < lines.len()).map(|i| (start + i as u32, truncate(lines[i].trim_end(), 160))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BuildOptions;

    fn region(file: &str, start: u32, end: u32) -> SearchHit {
        SearchHit { file: file.to_owned(), start, end, symbol: None, score: 0., snippet: vec![], matched: vec![] }
    }

    #[test]
    fn batched_reads_match_individual_windows_in_rank_order() {
        let root = tempfile::tempdir().unwrap();
        let body = "\r\nreader\r\n  value\r\nread read\r\nread\r\n\r\nend\r\n";
        std::fs::write(root.path().join("alpha.ts"), body).unwrap();
        std::fs::write(root.path().join("beta.ts"), "const x = 1;\n// read\n").unwrap();
        let index = Index::build(root.path(), &BuildOptions { use_cache: false, ..Default::default() }).unwrap();
        let terms = HashSet::from(["read".to_string()]);
        for n in [1, 2, 4, 10] {
            let mut hits = vec![
                region("beta.ts", 1, 2),
                region("alpha.ts", 4, 6),
                region("beta.ts", 2, 8),
                region("alpha.ts", 1, 7),
                region("alpha.ts", 6, 6),
                region("alpha.ts", 10, 12),
            ];
            let expected: Vec<_> = hits
                .iter()
                .map(|h| {
                    let body = index.read_lines(index.path_ix[&h.file], h.start, h.end).unwrap();
                    snippet(&body.lines().collect::<Vec<_>>(), h.start, &terms, n)
                })
                .collect();
            fill(&index, &mut hits, &terms, n);
            assert_eq!(hits.iter().map(|h| &h.snippet).collect::<Vec<_>>(), expected.iter().collect::<Vec<_>>());
        }
    }

    #[test]
    fn partial_ranking_matches_full_sort_across_ties() {
        let input: Vec<_> = (0..301).rev().map(|i| (i % 7, i)).collect();
        let mut expected = input.clone();
        expected.sort();
        for n in [0, 1, 6, 9, 10, 60, 200, 301, 302] {
            let mut actual = input.clone();
            top(&mut actual, n, Ord::cmp);
            assert_eq!(actual, expected[..n.min(expected.len())]);
        }
    }
}
