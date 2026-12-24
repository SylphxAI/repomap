use super::*;

/// Reuse verified source, or read each remaining result file once and
/// restore hits in rank order by writing through the original positions.
pub(super) fn fill(index: &Index, hits: &mut [SearchHit], terms: &HashSet<String>, n: usize, files: &sites::Sources) {
    let scorer = Scorer::new(terms);
    // Reserve one extra byte so unchanged files fit together with the EOF
    // probe. Stale sizes can never truncate output, even mid-codepoint.
    let hint = hits.iter().filter_map(|h| index.path_ix.get(&h.file)).map(|&id| index.files[id as usize].bytes).max().unwrap_or(0);
    let mut buf = vec![0; hint.min(64 * 1024) as usize + 1];
    let mut order: Vec<_> = hits.iter_mut().collect();
    order.sort_unstable_by(|a, b| a.file.cmp(&b.file));
    for group in order.chunk_by_mut(|a, b| a.file == b.file) {
        let file = &group[0].file;
        let skip = group.iter().map(|h| h.start.saturating_sub(1)).min().unwrap();
        let end = group.iter().map(|h| h.end).max().unwrap();
        let cached = (!files.is_empty()).then(|| index.path_ix.get(file).and_then(|id| files.get(id))).flatten();
        let src = if let Some(src) = cached {
            src.as_str()
        } else {
            let Ok(file) = std::fs::File::open(index.root.join(file)) else { continue };
            let Ok(src) = source(file, &mut buf) else { continue };
            src
        };
        // Only materialize the span containing the hits, even near EOF.
        let lines: Vec<_> = src.lines().take(end as usize).skip(skip as usize).collect();
        for h in group {
            let from = (h.start.saturating_sub(1) - skip) as usize;
            let to = lines.len().min(h.end.saturating_sub(skip) as usize);
            if from >= to {
                continue;
            }
            // Match read_lines(...).lines() when the selected range ends
            // with an empty line. Preserve a bare CR in the last source line.
            let body = &lines[from..to];
            let body = body.strip_suffix(&[""]).unwrap_or(body);
            h.snippet = snippet(body, h.start, &scorer, n);
        }
    }
}

/// Reuse the query's largest input buffer. Only its filled prefix is used.
/// Always read to EOF and validate the entire file, including bytes after the
/// requested range, so short reads and edits cannot expose stale snippets.
fn source(mut file: std::fs::File, buf: &mut Vec<u8>) -> std::io::Result<&str> {
    use std::io::{ErrorKind, Read};
    let mut used = 0;
    while used < buf.len() {
        match file.read(&mut buf[used..]) {
            Ok(0) => break,
            Ok(n) => used += n,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    if used == buf.len() {
        used += file.read_to_end(buf)?;
    }
    std::str::from_utf8(&buf[..used]).map_err(|e| std::io::Error::new(ErrorKind::InvalidData, e))
}

/// Score the tokens emitted by mcp_kit::search::tokenize without allocating
/// an owned string for every token on every candidate line.
struct Scorer<'a> {
    terms: &'a HashSet<String>,
    // Compact filters may have collisions. The full token lookup resolves them.
    // Bit i indicates a term of length i+1 with this first-byte bucket.
    lengths: [u64; 64],
    // Low five bits make ASCII case variants share a bucket.
    pairs: [u32; 32],
}

impl<'a> Scorer<'a> {
    fn new(terms: &'a HashSet<String>) -> Self {
        let mut pairs = [0u32; 32];
        let mut lengths = [0u64; 64];
        for term in terms {
            if (2..=64).contains(&term.len()) && term.is_ascii() {
                pairs[(term.as_bytes()[0] & 31) as usize] |= 1 << (term.as_bytes()[1] & 31);
                lengths[(term.as_bytes()[0] & 63) as usize] |= 1 << (term.len() - 1);
            }
        }
        Self { terms, lengths, pairs }
    }

    fn hit(&self, word: &[u8]) -> usize {
        if word.len() < 2 || self.lengths[(word[0].to_ascii_lowercase() & 63) as usize] & (1 << (word.len() - 1)) == 0 {
            return 0;
        }
        let mut lower = [0u8; 64];
        let key = &mut lower[..word.len()];
        key.copy_from_slice(word);
        key.make_ascii_lowercase();
        usize::from(self.terms.contains(std::str::from_utf8(key).expect("ASCII identifier")))
    }

    fn ident(&self, word: &[u8]) -> usize {
        if !(2..=64).contains(&word.len()) {
            return 0;
        }
        let whole = self.hit(word);
        let mut parts = 0;
        let mut matches = 0;
        for piece in word.split(|&b| b == b'_').filter(|p| !p.is_empty()) {
            let mut start = 0;
            for i in 1..piece.len() {
                let (p, c) = (piece[i - 1], piece[i]);
                let digit_change = p.is_ascii_digit() != c.is_ascii_digit();
                let camel = c.is_ascii_uppercase()
                    && (p.is_ascii_lowercase() || (p.is_ascii_uppercase() && piece.get(i + 1).is_some_and(u8::is_ascii_lowercase)));
                if digit_change || camel {
                    if !piece[start].is_ascii_digit() {
                        matches += self.hit(&piece[start..i]);
                    }
                    parts += 1;
                    start = i;
                }
            }
            if piece.len() == word.len() && start == 0 {
                return whole;
            }
            if !piece[start].is_ascii_digit() {
                matches += self.hit(&piece[start..]);
            }
            parts += 1;
        }
        // A lone piece surrounded by underscores contributes only the whole
        // identifier. Single letters and digits still count towards "multi".
        whole + if parts > 1 { matches } else { 0 }
    }

    fn score(&self, line: &str) -> usize {
        // Every byte of a non-ASCII character is a delimiter, just as
        // tokenize treats the entire character as a delimiter.
        // For short queries most lines contain no possible token prefix.
        // Long queries saturate the filter, so skip the extra scan.
        if self.terms.len() <= 8 && !line.as_bytes().windows(2).any(|pair| self.pairs[(pair[0] & 31) as usize] & (1 << (pair[1] & 31)) != 0)
        {
            return 0;
        }
        line.as_bytes().split(|&b| b != b'_' && !b.is_ascii_alphanumeric()).map(|word| self.ident(word)).sum()
    }
}

/// The first line plus the lines that best match the query terms.
fn snippet(lines: &[&str], start: u32, scorer: &Scorer<'_>, n: usize) -> Vec<(u32, String)> {
    if lines.is_empty() {
        return Vec::new();
    }
    let first = lines.iter().position(|l| !l.trim().is_empty()).unwrap_or(0);
    if n <= 1 {
        return vec![(start + first as u32, truncate(lines[first].trim_end(), 160))];
    }
    if lines.len() - first <= n || scorer.terms.is_empty() {
        return lines
            .iter()
            .enumerate()
            .skip(first)
            .filter(|(i, l)| *i == first || !l.trim().is_empty())
            .take(n)
            .map(|(i, l)| (start + i as u32, truncate(l.trim_end(), 160)))
            .collect();
    }
    if n <= 8 {
        // Keep the best n-1 nonempty lines in a small stack buffer.
        // Equal scores retain source order. Zeroes fill unused slots.
        let mut best = [(0usize, 0usize); 7];
        let mut len = 0;
        for (i, line) in lines.iter().enumerate().skip(first + 1) {
            let score = scorer.score(line);
            if len == n - 1 && score <= best[len - 1].1 {
                continue;
            }
            if score == 0 && line.trim().is_empty() {
                continue;
            }
            len = (len + 1).min(n - 1);
            let mut j = len - 1;
            while j > 0 && score > best[j - 1].1 {
                best[j] = best[j - 1];
                j -= 1;
            }
            best[j] = (i, score);
        }
        best[..len].sort_unstable();
        let mut selected = Vec::with_capacity(len + 1);
        selected.push((start + first as u32, truncate(lines[first].trim_end(), 160)));
        selected.extend(best[..len].iter().map(|&(i, _)| (start + i as u32, truncate(lines[i].trim_end(), 160))));
        return selected;
    }
    let mut scored: Vec<(usize, usize)> =
        lines.iter().enumerate().skip(first + 1).map(|(i, l)| (i, scorer.score(l))).filter(|(_, s)| *s > 0).collect();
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
        SearchHit { id: None, scip: None, file: file.to_owned(), start, end, symbol: None, score: 0., snippet: vec![], matched: vec![] }
    }

    fn reference(lines: &[&str], start: u32, terms: &HashSet<String>, n: usize) -> Vec<(u32, String)> {
        let first = lines.iter().position(|s| !s.trim().is_empty()).unwrap_or(0);
        let mut scored: Vec<_> = lines
            .iter()
            .enumerate()
            .filter(|(i, l)| *i == first || !l.trim().is_empty())
            .map(|(i, l)| {
                let count = if i == first { usize::MAX } else { tokenize(l).iter().filter(|s| terms.contains(*s)).count() };
                (i, count)
            })
            .collect();
        scored.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        scored.truncate(n.max(1));
        scored.sort_unstable();
        scored.into_iter().map(|(i, _)| (start + i as u32, truncate(lines[i].trim_end(), 160))).collect()
    }

    #[test]
    fn byte_scoring_agrees_with_tokenizer() {
        let edge = "a".repeat(64);
        let long = "Read".repeat(17);
        let lines = [
            "__ ___ _9 12 xx a_aa 11_aa _aa_ _aa__ aa12bb22 a_b",
            "decodeHTTPResponseCode HTTP2Parser HTTP2XXYz URL_ID FooBar99 aBCD ParserHTTP",
            "readRead_READ ReadRead readRead_1_read __read READ_ read_read Read12Read",
            "讀取read値ﬁle_💡readFile 值_HTTPRead 𐐄HTTP中文HTTP1Read __HTTP__ read\r\n",
            "0HTTP_X2_file_camelCase7fooBar AXYZb99 AAAaBB BCa BC_01",
            &edge,
            &long,
        ];
        let tokens: Vec<_> = lines.iter().flat_map(|line| tokenize(line)).collect();
        for terms in std::iter::once(tokens.iter().cloned().collect()).chain(tokens.iter().map(|s| HashSet::from([s.clone()]))) {
            let scorer = Scorer::new(&terms);
            for line in lines {
                let expected = tokenize(line).iter().filter(|t| terms.contains(*t)).count();
                assert_eq!(scorer.score(line), expected, "{line:?} {terms:?}");
            }
        }
    }

    #[test]
    fn selection_matches_full_tokenization_and_stable_sort() {
        let long = "讀Read ".repeat(120);
        let body = ["", "  ", "讀", "readHTTPFile", "_read", "", "readRead", &long, " foo_bar ", "read_2_read", "\t", ""];
        for terms in [HashSet::new(), tokenize("read File").into_iter().collect(), tokenize("foo bar HTTP").into_iter().collect()] {
            let scorer = Scorer::new(&terms);
            for i in 0..=body.len() {
                for j in i..=body.len() {
                    for n in [0, 1, 2, 4, 8, 20] {
                        let lines = &body[i..j];
                        assert_eq!(snippet(lines, 43, &scorer, n), reference(lines, 43, &terms, n));
                    }
                }
            }
        }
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
                    reference(&body.lines().collect::<Vec<_>>(), h.start, &terms, n)
                })
                .collect();
            fill(&index, &mut hits, &terms, n, &HashMap::new());
            assert_eq!(hits.iter().map(|h| &h.snippet).collect::<Vec<_>>(), expected.iter().collect::<Vec<_>>());
        }
    }

    #[test]
    fn full_file_read_handles_growth_truncation_and_invalid_suffixes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("edited.rs");
        let mut buf = vec![0u8; 3];
        for text in ["a読取", "a", "", "still\nvalid", "😀"] {
            std::fs::write(&path, text).unwrap();
            assert_eq!(source(std::fs::File::open(&path).unwrap(), &mut buf).unwrap(), text);
        }
        std::fs::write(&path, b"read\n\xff").unwrap();
        assert_eq!(source(std::fs::File::open(&path).unwrap(), &mut buf).unwrap_err().kind(), std::io::ErrorKind::InvalidData);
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
