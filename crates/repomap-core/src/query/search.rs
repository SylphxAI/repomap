use super::*;
mod symbols;

#[derive(Debug, Serialize)]
pub struct SearchHit {
    pub file: String,
    pub start: u32,
    pub end: u32,
    pub symbol: Option<SymRef>,
    pub score: f32,
    pub snippet: Vec<(u32, String)>,
    pub matched: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct SearchResult {
    pub deferred_files: usize,
    pub deferred_dirs: Vec<String>,
    pub query: String,
    pub hits: Vec<SearchHit>,
}

pub struct SearchOptions {
    pub limit: usize,
    pub path: Option<String>,
    pub kind: Option<String>,
    pub snippet_lines: usize,
    pub include_tests: bool,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self { limit: 10, path: None, kind: None, snippet_lines: 4, include_tests: true }
    }
}

impl Index {
    pub fn search(&self, query: &str, opts: &SearchOptions) -> SearchResult {
        let path_ok = |file: u32| -> bool {
            let f = &self.files[file as usize];
            if !opts.include_tests && f.is_test {
                return false;
            }
            match &opts.path {
                Some(p) => f.path.starts_with(p.trim_start_matches("./")) || f.path.contains(p.as_str()),
                None => true,
            }
        };
        let kind_ok = |sym: Option<u32>| -> bool {
            match (&opts.kind, sym) {
                (None, _) => true,
                (Some(k), Some(s)) => self.symbols[s as usize].kind.as_str() == k,
                (Some(_), None) => false,
            }
        };

        let t = *crate::tune::get();
        let q = query.trim();
        let ql = q.to_ascii_lowercase();
        let qtoks: Vec<String> = tokenize(q);
        let single_word = !q.contains(char::is_whitespace);
        let symbolish = looks_like_symbol(q);
        // Identifiers, paths and the title of a long question or report.
        let qt = if symbolish { crate::qterms::QueryTerms::default() } else { crate::qterms::analyze(q) };

        // Lexical BM25 over chunks and, from the same postings, over whole
        // files. Terms that come from identifiers in the text weigh more.
        let id_toks: HashSet<String> = qt.idents.iter().flat_map(|i| tokenize(i)).collect();
        let mut uniq: Vec<String> = qtoks.clone();
        uniq.sort();
        uniq.dedup();
        let terms: Vec<(String, f32)> = uniq.into_iter().map(|w| if id_toks.contains(&w) { (w, t.wt) } else { (w, 1.0) }).collect();
        let terms = self.bm25.cap_terms(terms, t.qcap);
        let file_limit = if t.wf > 0.0 && !symbolish { 100 } else { 0 };
        let (bm, fbm) = self.bm25.search_terms(&terms, t.cand, file_limit, t.k1f, |c| path_ok(c.file) && kind_ok(c.symbol));

        // Symbol-name matches.
        let mut sym_scores: Vec<(u32, f32)> = Vec::new();
        let dotted = ql.contains('.');
        let overlap = (qtoks.len() > 1).then(|| symbols::Overlap::new(&qtoks));
        if !ql.is_empty() {
            for (i, s) in self.symbols.iter().enumerate() {
                let nl = self.names_lower[i].as_str();
                let score = if nl == ql || (dotted && symbols::qualified(s.owner.as_deref(), nl, &ql)) {
                    3.0
                } else if single_word && nl.starts_with(&ql) && ql.len() >= 3 {
                    2.0
                } else if single_word && ql.len() >= 4 && nl.contains(&ql) {
                    1.5
                } else {
                    overlap.as_ref().map_or(0.0, |terms| terms.score(&s.name, nl))
                };
                if score > 0.0 && path_ok(s.file) && kind_ok(Some(i as u32)) {
                    sym_scores.push((i as u32, score + self.sym_rank[i] * 0.5));
                }
            }
        }
        sym_scores.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap().then(a.0.cmp(&b.0)));
        sym_scores.truncate(60);

        // Symbols named exactly by an identifier in the text; a name shared by
        // many symbols says little and is skipped.
        let mut id_syms: Vec<(u32, f32)> = Vec::new();
        if t.wi > 0.0 && !qt.idents.is_empty() {
            // Count across the whole index before applying filters. Retain
            // only enough indices to detect names above the frequency cap.
            let mut wanted: HashMap<String, Vec<u32>> = qt.idents.iter().map(|i| (i.to_ascii_lowercase(), Vec::new())).collect();
            for (i, nl) in self.names_lower.iter().enumerate() {
                if let Some(ids) = wanted.get_mut(nl.as_str()) {
                    if ids.len() <= t.symcap {
                        ids.push(i as u32);
                    }
                }
            }
            for ids in wanted.values().filter(|ids| ids.len() <= t.symcap) {
                for &id in ids {
                    let i = id as usize;
                    if path_ok(self.symbols[i].file) && kind_ok(Some(id)) {
                        id_syms.push((id, 1.0 / ids.len() as f32 + self.sym_rank[i] * 0.5));
                    }
                }
            }
            id_syms.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
            id_syms.truncate(t.cand);
        }

        // Reciprocal-rank fusion keyed by (file, start line). Identifier-like
        // queries lean on the lexical lists, sentences on the embedding.
        let k = t.k;
        let (w_lex, w_dense) = if symbolish { (1.0, 0.5) } else { (1.0, t.wd) };
        type Fused = (f32, u32, Option<u32>, Vec<String>);
        let mut fused: HashMap<(u32, u32), Fused> = HashMap::new();
        for (rank, h) in bm.iter().enumerate() {
            let c = &self.bm25.chunks[h.chunk as usize];
            let e = fused.entry((c.file, c.start)).or_insert((0.0, c.end, c.symbol, Vec::new()));
            e.0 += w_lex / (k + rank as f32);
            e.3 = h.matched.clone();
        }
        for (rank, (s, score)) in sym_scores.iter().enumerate() {
            let sym = &self.symbols[*s as usize];
            let weight = if *score >= 3.0 { 2.0 } else { 1.0 };
            let e = fused.entry((sym.file, sym.start)).or_insert((0.0, sym.end, Some(*s), Vec::new()));
            e.0 += w_lex * weight / (k + rank as f32);
            if e.2.is_none() {
                e.2 = Some(*s);
            }
        }
        for (rank, (s, _)) in id_syms.iter().enumerate() {
            let sym = &self.symbols[*s as usize];
            let e = fused.entry((sym.file, sym.start)).or_insert((0.0, sym.end, Some(*s), Vec::new()));
            e.0 += t.wi / (k + rank as f32);
            if e.2.is_none() {
                e.2 = Some(*s);
            }
        }
        // Semantic: chunks whose embedding is closest to the query's, to its title's, and to its code.
        if let Some(m) = crate::semantic::model().filter(|_| !self.dense.is_empty()) {
            let mut lists: Vec<(&str, f32)> = vec![(q, w_dense)];
            if !symbolish && t.wh > 0.0 && !qt.head.is_empty() && qt.head != q {
                lists.push((qt.head.as_str(), t.wh));
            }
            if !symbolish && t.wc > 0.0 && !qt.code.is_empty() {
                lists.push((qt.code.as_str(), t.wc));
            }
            for (text, w) in lists {
                let Some(qv) = m.embed(text) else { continue };
                let hits = self.dense.search(&qv, t.cand, |c| {
                    let c = &self.bm25.chunks[c as usize];
                    path_ok(c.file) && kind_ok(c.symbol)
                });
                for (rank, (cid, _)) in hits.iter().enumerate() {
                    let c = &self.bm25.chunks[*cid as usize];
                    let e = fused.entry((c.file, c.start)).or_insert((0.0, c.end, c.symbol, Vec::new()));
                    e.0 += w / (k + rank as f32);
                }
            }
        }

        // Group chunks by file, best first.
        struct Cand {
            start: u32,
            end: u32,
            sym: Option<u32>,
            score: f32,
            matched: Vec<String>,
        }
        let max = fused.values().map(|m| m.0).fold(0f32, f32::max);
        let mut by_file: HashMap<u32, Vec<Cand>> = HashMap::new();
        for ((file, start), (score, end, sym, matched)) in fused {
            by_file.entry(file).or_default().push(Cand { start, end, sym, score, matched });
        }
        // Files the text names by path or module, and the best files by whole-file BM25, join
        // even when none of their chunks made a list.
        let mut mention: HashMap<u32, f32> = HashMap::new();
        if t.mw > 0.0 && !qt.paths.is_empty() {
            for (i, f) in self.files.iter().enumerate() {
                if !path_ok(i as u32) {
                    continue;
                }
                let m = crate::qterms::path_mention(&f.path, &qt.paths);
                if m > 0.0 {
                    mention.insert(i as u32, m);
                }
            }
        }
        let file_bm: HashMap<u32, usize> = fbm.iter().enumerate().map(|(r, (f, _))| (*f, r)).collect();
        let joining: Vec<u32> = mention.keys().copied().chain(fbm.iter().take(30).map(|(f, _)| *f)).collect();
        for f in joining {
            if by_file.contains_key(&f) {
                continue;
            }
            let best = self.bm25.chunks_of(f).iter().filter(|c| kind_ok(c.symbol)).max_by_key(|c| c.len);
            if let Some(c) = best {
                by_file.entry(f).or_default().push(Cand { start: c.start, end: c.end, sym: c.symbol, score: 0.0, matched: Vec::new() });
            }
        }
        let words: Vec<String> = query_words(q);
        let file_sum: HashMap<u32, f32> = by_file.iter().map(|(f, v)| (*f, v.iter().map(|c| c.score).sum())).collect();
        let max_file = file_sum.values().fold(0f32, |a, b| a.max(*b)).max(1e-9);
        let mut ranked: Vec<(u32, Cand, f32)> = Vec::new();
        for (file, mut cs) in by_file {
            cs.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.start.cmp(&b.start)));
            let f = &self.files[file as usize];
            let s0 = cs[0].score;
            let mut fs = if t.agg > 0.5 {
                // The best chunk plus a decayed sum of the others.
                let rest: f32 = cs.iter().skip(1).take(8).enumerate().map(|(i, c)| c.score * 0.5f32.powi(i as i32 + 1)).sum();
                s0 + t.lam * rest
            } else {
                s0 + max * 0.2 * file_sum[&file] / max_file
            };
            // A file whose name or folder says what the query asks for
            // ("session handling" -> sessions.py) gets lifted.
            if !words.is_empty() && !symbolish {
                fs += max * t.pw * path_match(&f.path, &words);
            }
            if let Some(m) = mention.get(&file) {
                fs += max * t.mw * m;
            }
            if let Some(r) = file_bm.get(&file) {
                fs += t.wf / (k + *r as f32);
            }
            fs *= path_penalty(f);
            fs *= 1.0 + 0.15 * self.file_rank[file as usize];
            // Spread results over files: each further chunk of a file counts less.
            for (i, c) in cs.into_iter().take(6).enumerate() {
                let share = if i == 0 || s0 <= 0.0 { 1.0 } else { c.score / s0 };
                ranked.push((file, c, fs * share * t.dec.powi(i as i32)));
            }
        }
        ranked.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap().then(a.0.cmp(&b.0)).then(a.1.start.cmp(&b.1.start)));
        ranked.truncate(opts.limit);
        let merged: Vec<((u32, u32), Fused)> =
            ranked.into_iter().map(|(file, c, score)| ((file, c.start), (score, c.end, c.sym, c.matched))).collect();

        let qset: HashSet<String> = qtoks.iter().cloned().collect();
        let hits = merged
            .into_iter()
            .map(|((file, start), (score, end, sym, matched))| {
                let snippet = self.snippet(file, start, end, &qset, opts.snippet_lines);
                SearchHit {
                    file: self.files[file as usize].path.clone(),
                    start,
                    end,
                    symbol: sym.map(|s| self.sym_ref(s)),
                    score: (score * 1000.0).round() / 1000.0,
                    snippet,
                    matched,
                }
            })
            .collect();
        SearchResult { query: query.to_string(), hits, deferred_files: self.deferred_files(), deferred_dirs: self.deferred_dirs() }
    }

    /// The first line plus the lines that best match the query terms.
    fn snippet(&self, file: u32, start: u32, end: u32, terms: &HashSet<String>, n: usize) -> Vec<(u32, String)> {
        if n == 0 {
            return Vec::new();
        }
        let Some(body) = self.read_lines(file, start, end) else { return Vec::new() };
        let lines: Vec<&str> = body.lines().collect();
        let first = lines.iter().position(|l| !l.trim().is_empty()).unwrap_or(0);
        let mut scored: Vec<(usize, usize)> = lines
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != first)
            .map(|(i, l)| (i, tokenize(l).iter().filter(|t| terms.contains(*t)).count()))
            .filter(|(_, s)| *s > 0)
            .collect();
        scored.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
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
}

impl SearchResult {
    pub fn text(&self) -> String {
        let mut o = String::new();
        if self.hits.is_empty() {
            let _ = writeln!(o, "No matches for `{}`.", self.query);
            o.push_str(&deferred_tail(self.deferred_files, &self.deferred_dirs));
            return o;
        }
        let _ = writeln!(o, "# Search: {}", self.query);
        for (i, h) in self.hits.iter().enumerate() {
            let label = match &h.symbol {
                Some(s) => format!("{} {}", s.kind, s.name),
                None => String::from("(text)"),
            };
            let _ = writeln!(o, "{}. {}:{}-{}  {}", i + 1, h.file, h.start, h.end, label);
            let mut last = 0;
            for (line, text) in &h.snippet {
                if last != 0 && *line > last + 1 {
                    let _ = writeln!(o, "      ...");
                }
                let _ = writeln!(o, "  {line:>5}| {text}");
                last = *line;
            }
        }
        o.push_str(&deferred_tail(self.deferred_files, &self.deferred_dirs));
        o
    }
}

/// A bare identifier (`parseConfig`, `Sinatra::Base`, `_private`) rather than words.
fn looks_like_symbol(q: &str) -> bool {
    if q.is_empty() || q.contains(char::is_whitespace) {
        return false;
    }
    let ident = |p: &str| !p.is_empty() && p.chars().all(|c| c.is_alphanumeric() || c == '_');
    let parts: Vec<&str> = q.split(['.', ':', '\\']).filter(|p| !p.is_empty()).collect();
    if parts.is_empty() || !parts.iter().all(|p| ident(p)) {
        return false;
    }
    parts.len() > 1 || q.starts_with('_') || q.chars().any(|c| c.is_uppercase() || c == '_' || c.is_ascii_digit())
}

const STOPWORDS: &[&str] = &[
    "a", "an", "and", "are", "as", "at", "be", "by", "do", "does", "for", "from", "has", "have", "how", "if", "in", "is", "it", "not",
    "of", "on", "or", "the", "to", "was", "what", "when", "where", "which", "who", "why", "with", "into", "its", "this", "that",
];

/// Lowercased query words of 3+ letters that are not stopwords.
fn query_words(q: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for w in tokenize(q) {
        if w.len() >= 3 && !STOPWORDS.contains(&w.as_str()) && !out.contains(&w) {
            out.push(w);
        }
    }
    out
}

/// Share of query words found in a file's name or parent folder; a word and a
/// name part match when one starts with the other and the shorter has 3+
/// letters ("route" ~ "routing", "dependency" ~ "dependencies").
fn path_match(path: &str, words: &[String]) -> f32 {
    let mut segs = path.rsplit('/');
    let name = segs.next().unwrap_or(path);
    let stem = name.split('.').next().unwrap_or(name);
    let mut parts = tokenize(stem);
    if let Some(dir) = segs.next() {
        parts.extend(tokenize(dir));
    }
    let hit = words
        .iter()
        .filter(|w| {
            parts.iter().any(|p| {
                let (short, long) = if w.len() <= p.len() { (w.as_str(), p.as_str()) } else { (p.as_str(), w.as_str()) };
                // Tokenizer output is ASCII, so trimming the last two letters
                // is a slice, not an allocation for every path-word pair.
                short.len() >= 3 && (long.starts_with(short) || short.len() > 5 && long.starts_with(&short[..short.len() - 2]))
            })
        })
        .count();
    let r = hit as f32 / words.len() as f32;
    if r >= 0.1 {
        r
    } else {
        0.0
    }
}

/// Tests, examples, docs, compatibility shims and re-export files rank lower.
fn path_penalty(f: &crate::index::FileEntry) -> f32 {
    use crate::index::Role;
    let p = f.path.to_ascii_lowercase();
    let name = p.rsplit('/').next().unwrap_or(&p);
    let mut w = match f.role {
        Role::Core => 1.0,
        Role::Test => 0.3,
        Role::Example | Role::Doc | Role::Bench => 0.3,
    };
    if p.split('/').any(|s| matches!(s, "compat" | "_compat" | "legacy")) {
        w *= 0.3;
    }
    if matches!(name, "__init__.py" | "package-info.java") {
        w *= 0.5;
    }
    if name.ends_with(".d.ts") {
        w *= 0.7;
    }
    if f.lang.is_none() {
        w *= 0.85;
    }
    w
}

#[cfg(test)]
mod ranking_tests {
    use super::*;

    #[test]
    fn symbol_queries() {
        for q in ["parseConfig", "Sinatra::Base", "_private", "user_id", "Router", "a.b.c"] {
            assert!(looks_like_symbol(q), "{q}");
        }
        for q in ["session", "session handling", "how are routes registered", "", "a+b"] {
            assert!(!looks_like_symbol(q), "{q}");
        }
    }

    #[test]
    fn file_names_that_answer_the_query() {
        let w = query_words("how are routes registered in the router");
        assert_eq!(w, vec!["routes", "registered", "router"]);
        // "session management" -> sessions.py (plural), and the folder counts.
        assert_eq!(path_match("src/flask/sessions.py", &query_words("session management")), 0.5);
        assert_eq!(path_match("pkg/router/table.go", &query_words("route table")), 1.0);
        assert_eq!(path_match("src/app.py", &query_words("session management")), 0.0);
    }
}
