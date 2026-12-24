use super::*;
mod callers;
mod exact;
mod first;
mod focus;
mod groups;
mod intent;
mod issues;
mod lines;
mod neighborhood;
mod parallel;
mod reports;
pub mod signals;
mod sites;
mod snippets;
mod symbols;

#[derive(Debug, Serialize)]
pub struct SearchHit {
    #[serde(skip)]
    pub(crate) id: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scip: Option<crate::scip::References>,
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

/// All ranking comparators include an id or location tie-breaker. Partition
/// before sorting so a hot term doesn't force an entire list sort.
fn top<T>(rows: &mut Vec<T>, n: usize, cmp: impl Fn(&T, &T) -> std::cmp::Ordering) {
    if n == 0 {
        rows.clear();
        return;
    }
    if rows.len() > n {
        rows.select_nth_unstable_by(n, &cmp);
        rows.truncate(n);
    }
    rows.sort_unstable_by(cmp);
}

#[derive(Clone, Copy)]
struct Cand<'a> {
    start: u32,
    end: u32,
    sym: Option<u32>,
    score: f32,
    matched: &'a [&'a String],
}

fn exact_symbols_enabled() -> bool {
    !matches!(std::env::var("REPOMAP_EXACT_SYMBOLS").as_deref(), Ok("0" | "off" | "false"))
}

impl Index {
    pub fn search(&self, query: &str, opts: &SearchOptions) -> SearchResult {
        self.search_with_intent(query, opts, exact_symbols_enabled())
    }

    fn search_with_intent(&self, query: &str, opts: &SearchOptions, exact_symbols: bool) -> SearchResult {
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

        let q = query.trim();
        let model = crate::semantic::model().filter(|_| !self.dense.is_empty());
        let parallel = parallel::Request::enter(model.is_some() && self.bm25.chunks.len() > 20_000);
        let profile = crate::tune::for_query(q, model.is_some(), self.bm25.chunks.len());
        let t = profile.weights;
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
        let unfiltered = opts.include_tests && opts.kind.is_none() && opts.path.is_none();
        let lexical = || {
            if unfiltered {
                self.bm25.unfiltered(&terms, t.cand, file_limit, t.k1f)
            } else {
                self.bm25.rank_terms(&terms, t.cand, file_limit, t.k1f, |c| path_ok(c.file) && kind_ok(c.symbol))
            }
        };
        let (w_lex, w_dense) = if symbolish { (1.0, 0.5) } else { (1.0, t.wd) };
        let semantic = || {
            let mut out = Vec::new();
            // Semantic: chunks whose embedding is closest to the query's, to its title's, and to its code.
            if let Some(m) = model {
                let mut lists: Vec<(&str, f32)> = vec![(q, w_dense)];
                if !symbolish && t.wh > 0.0 && !qt.head.is_empty() && qt.head != q {
                    lists.push((qt.head.as_str(), t.wh));
                }
                if !symbolish && t.wc > 0.0 && !qt.code.is_empty() {
                    lists.push((qt.code.as_str(), t.wc));
                }
                for (text, w) in lists {
                    let Some(qv) = m.embed(text) else { continue };
                    let hits = self.dense.search_with_parallelism(&qv, t.cand, parallel.enabled(), unfiltered, |c| {
                        let c = &self.bm25.chunks[c as usize];
                        path_ok(c.file) && kind_ok(c.symbol)
                    });
                    out.push((hits, w));
                }
            }
            out
        };
        let names = || {
            // Symbol-name matches.
            let mut sym_scores: Vec<(u32, f32)> = Vec::new();
            let dotted = ql.contains('.');
            let overlap = (qtoks.len() > 1).then(|| symbols::Overlap::new(&qtoks));
            if !ql.is_empty() {
                let score_symbol = |i: usize, hits: u32| {
                    if hits > 0 && unfiltered {
                        sym_scores.push((i as u32, hits as f32 / qtoks.len() as f32 + self.sym_rank[i] * 0.5));
                        return;
                    }
                    let s = &self.symbols[i];
                    let lower;
                    let nl = if self.symbols.mapped() {
                        lower = s.name.to_ascii_lowercase();
                        &*lower
                    } else {
                        self.names_lower[i].as_str()
                    };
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
                };
                // Only a single word can match a name by arbitrary prefix
                // or substring. Prose always needs two hits or exact equality.
                if !single_word && self.symbols.len() >= 4096 {
                    self.bm25.visit_prose(self, &qtoks, score_symbol);
                } else if single_word && !dotted && ql.len() >= 3 && self.symbols.len() >= 4096 {
                    self.bm25.word_symbols(self, &ql, &qtoks, score_symbol);
                } else {
                    let mut score_symbol = score_symbol;
                    (0..self.symbols.len()).for_each(|i| score_symbol(i, 0));
                }
            }
            top(&mut sym_scores, 60, |a, b| b.1.partial_cmp(&a.1).unwrap().then(a.0.cmp(&b.0)));

            // Symbols named exactly by an identifier in the text; a name shared by
            // many symbols says little and is skipped.
            let mut id_syms: Vec<(u32, f32)> = Vec::new();
            if t.wi > 0.0 && !qt.idents.is_empty() {
                // Count across the whole index before applying filters. Retain
                // only enough indices to detect names above the frequency cap.
                let mut wanted: HashMap<String, Vec<u32>> = qt.idents.iter().map(|i| (i.to_ascii_lowercase(), Vec::new())).collect();
                self.bm25.collect_identifiers(self, &mut wanted, t.symcap);
                for ids in wanted.values().filter(|ids| ids.len() <= t.symcap) {
                    for &id in ids {
                        let i = id as usize;
                        if path_ok(self.symbols[i].file) && kind_ok(Some(id)) {
                            id_syms.push((id, 1.0 / ids.len() as f32 + self.sym_rank[i] * 0.5));
                        }
                    }
                }
                top(&mut id_syms, t.cand, |a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
            }

            (sym_scores, id_syms)
        };
        // Keep the three independent scans in the same bounded pool. Score
        // locally when competing requests already supply parallelism.
        let (lexical, dense, (sym_scores, id_syms)) = if parallel.enabled() && self.symbols.len() >= 4096 {
            let ((bm, names), dense) = rayon::join(|| rayon::join(lexical, names), semantic);
            (bm, dense, names)
        } else if parallel.enabled() {
            let (bm, dense) = rayon::join(lexical, semantic);
            (bm, dense, names())
        } else {
            (lexical(), semantic(), names())
        };

        // Reciprocal-rank fusion keyed by (file, start line). Identifier-like
        // queries lean on the lexical lists, sentences on the embedding.
        let k = t.k;
        let crate::bm25::Winners { hits: bm, files: fbm, words: matched_words } = lexical;
        type Fused<'a> = (f32, u32, Option<u32>, &'a [&'a String]);
        let count = bm.len() + sym_scores.len() + id_syms.len() + dense.iter().map(|(rows, _)| rows.len()).sum::<usize>();
        let mut fused: HashMap<(u32, u32), Fused> = HashMap::with_capacity(count);
        let arm = if symbolish { 0 } else { signals::ARM.get() };
        let mut ballot = signals::Ballot::default();
        let heading = arm & 1 != 0 && !qt.head.is_empty() && qt.head != q && (q.len() > 128 || q.contains(['\r', '\n']));
        let title = if heading {
            let mut words = tokenize(&qt.head);
            words.sort();
            words.dedup();
            self.bm25.cap_terms(words.into_iter().map(|w| (w, 1.)).collect(), t.qcap)
        } else {
            Vec::new()
        };
        let title_hits = heading.then(|| {
            self.bm25.rank_terms(&title, t.cand, 0, t.k1f, |c| path_ok(c.file) && kind_ok(c.symbol))
        });
        if let Some(hits) = &title_hits {
            for (rank, h) in hits.hits.iter().enumerate() {
                let c = &self.bm25.chunks[h.chunk as usize];
                let e = fused.entry((c.file, c.start)).or_insert((0.0, c.end, c.symbol, &hits.words[h.matched.clone()]));
                e.0 += w_lex / (k + rank as f32);
                ballot.add(c.file, w_lex, k);
            }
        }
        ballot.reset();
        for (rank, h) in bm.iter().enumerate() {
            let c = &self.bm25.chunks[h.chunk as usize];
            let e = fused.entry((c.file, c.start)).or_insert((0.0, c.end, c.symbol, &[]));
            e.0 += w_lex / (k + rank as f32);
            ballot.add(c.file, w_lex, k);
            e.3 = &matched_words[h.matched.clone()];
        }
        ballot.reset();
        for (rank, (s, score)) in sym_scores.iter().enumerate() {
            let sym = &self.symbols[*s as usize];
            let weight = if *score >= 3.0 { 2.0 } else { 1.0 };
            let e = fused.entry((sym.file, sym.start)).or_insert((0.0, sym.end, Some(*s), &[]));
            e.0 += w_lex * weight / (k + rank as f32);
            ballot.add(sym.file, w_lex * weight, k);
            if e.2.is_none() {
                e.2 = Some(*s);
            }
        }
        ballot.reset();
        for (rank, (s, _)) in id_syms.iter().enumerate() {
            let sym = &self.symbols[*s as usize];
            let e = fused.entry((sym.file, sym.start)).or_insert((0.0, sym.end, Some(*s), &[]));
            e.0 += t.wi / (k + rank as f32);
            ballot.add(sym.file, t.wi, k);
            if e.2.is_none() {
                e.2 = Some(*s);
            }
        }
        // Preserve accumulation order, even when the independent lists were scored concurrently.
        for (hits, w) in &dense {
            ballot.reset();
            for (rank, (cid, _)) in hits.iter().enumerate() {
                let c = &self.bm25.chunks[*cid as usize];
                let e = fused.entry((c.file, c.start)).or_insert((0.0, c.end, c.symbol, &[]));
                e.0 += *w / (k + rank as f32);
                ballot.add(c.file, *w, k);
            }
        }

        // Group chunks by file, best first.
        let max = fused.values().map(|m| m.0).fold(0f32, f32::max);
        let mut by_file = groups::Groups::new(fused.len(), self.files.len());
        for ((file, start), (score, end, sym, matched)) in fused {
            by_file.push(file, Cand { start, end, sym, score, matched });
        }
        // Files the text names by path or module, and the best files by whole-file BM25, join
        // even when none of their chunks made a list.
        let mut mention: HashMap<u32, f32> = HashMap::new();
        if t.mw > 0.0 && !qt.paths.is_empty() {
            let mentions = crate::qterms::Mentions::new(&qt.paths);
            for (i, f) in self.files.iter().enumerate() {
                if !path_ok(i as u32) {
                    continue;
                }
                let m = mentions.score(&f.path);
                if m > 0.0 {
                    mention.insert(i as u32, m);
                }
            }
        }
        let file_bm: HashMap<u32, usize> = fbm.iter().enumerate().map(|(r, (f, _))| (*f, r)).collect();
        for f in mention.keys().copied().chain(fbm.iter().take(30).map(|(f, _)| *f)) {
            if by_file.contains(f) {
                continue;
            }
            let best = self.bm25.chunks_of(f).iter().filter(|c| kind_ok(c.symbol)).max_by_key(|c| c.len);
            if let Some(c) = best {
                by_file.push(f, Cand { start: c.start, end: c.end, sym: c.symbol, score: 0.0, matched: &[] });
            }
        }
        let words = words_from_tokens(&qtoks);
        let path_words = (!symbolish && !words.is_empty()).then(|| PathWords::new(&words));
        // In short descriptions, reward a top chunk covering more of the
        // distinct query terms. Keep the adjustment bounded to 4% and
        // leave identifiers and multi-line report scoring alone.
        let coverage =
            if !single_word && !q.contains(['\r', '\n']) && (2..=16).contains(&terms.len()) { 0.04 / terms.len() as f32 } else { 0.0 };
        let file_sum = if t.agg > 0.5 { HashMap::new() } else { by_file.sums() };
        let max_file = file_sum.values().fold(0f32, |a, b| a.max(*b)).max(1e-9);
        let mut ranked: Vec<(u32, Cand, f32)> = Vec::with_capacity(count + 30);
        by_file.visit(|file, cs| {
            // Only the first nine can contribute to a file score.
            top(cs, 9, |a, b| b.score.total_cmp(&a.score).then(a.start.cmp(&b.start)));
            let f = &self.files[file as usize];
            let s0 = cs[0].score;
            let mut fs = if t.agg > 0.5 {
                // The best chunk plus a decayed sum of the others.
                let rest: f32 = cs.iter().skip(1).take(8).enumerate().map(|(i, c)| c.score * 0.5f32.powi(i as i32 + 1)).sum();
                s0 + t.lam * rest
            } else {
                s0 + max * 0.2 * file_sum[&file] / max_file
            };
            if arm & 2 != 0 {
                if let Some(score) = ballot.scores.get(&file) {
                    fs = 0.5 * (fs + score);
                }
            }
            // A file whose name or folder says what the query asks for
            // ("session handling" -> sessions.py) gets lifted.
            if let Some(matcher) = &path_words {
                fs += max * t.pw * matcher.score(&f.path);
            }
            if let Some(m) = mention.get(&file) {
                fs += max * t.mw * m;
            }
            if let Some(r) = file_bm.get(&file) {
                fs += t.wf / (k + *r as f32);
            }
            fs *= path_penalty(f);
            fs *= 1.0 + coverage * cs[0].matched.len() as f32;
            fs *= 1.0 + 0.15 * self.file_rank[file as usize];
            // Spread results over files: each further chunk of a file counts less.
            for (i, c) in cs.iter().copied().take(6).enumerate() {
                let share = if i == 0 || s0 <= 0.0 { 1.0 } else { c.score / s0 };
                ranked.push((file, c, fs * if profile.flatten && share > 0.0 { share.sqrt() } else { share } * t.dec.powi(i as i32)));
            }
        });
        if model.is_some() && !symbolish {
            first::rerank(self, q, &words, &mut ranked, |c| c.sym);
        }
        if profile.intent > 0 {
            intent::rerank(self, q, &qt, &mut ranked);
        }
        lines::rerank(self, q, &qt, &mut ranked, profile.lines);
        // A method inside a small class can share its chunk, or even its
        // first line, with the class. Preserve the requested symbol's identity.
        if exact_symbols {
            if let Some(id) = exact::definition(self, q, |i, s| path_ok(s.file) && kind_ok(Some(i))) {
                let s = &self.symbols[id as usize];
                let mut matched: &[&String] = &[];
                let best = ranked.iter().map(|r| r.2).fold(0.0, f32::max);
                if let Some(i) = ranked.iter().position(|(f, c, _)| *f == s.file && c.start == s.start) {
                    matched = ranked.swap_remove(i).1.matched;
                }
                let c = Cand { start: s.start, end: s.end, sym: Some(id), score: best, matched };
                ranked.push((s.file, c, best + k.recip()));
            }
        }
        issues::rerank(self, q, &qt, &mut ranked);
        let report = !symbolish && (q.len() > 128 || q.contains(['\r', '\n'])) && opts.limit > 0 && opts.kind.is_none();
        if report {
            let wider = SearchOptions { limit: opts.limit.max(100), path: opts.path.clone(), kind: None, ..*opts };
            joint::select(self, &mut ranked, &wider, q);


        } else {
            joint::select(self, &mut ranked, opts, q);
        }
        signals::capture(self, q, &qt, &ranked, &bm, &fbm, &sym_scores, &id_syms, &dense);
        if report {
            reports::rerank(self, q, &qt, &mut ranked);
            ranked.truncate(opts.limit);
        }
        let mut hits: Vec<SearchHit> = ranked
            .into_iter()
            .map(|(file, c, score)| {
                let id = c.sym;
                let unit = id.map(|i| &self.symbols[i as usize]);
                SearchHit {
                    id,
                    scip: id.and_then(|s| crate::scip::references(self, s, 4)),
                    file: self.files[file as usize].path.clone(),
                    start: unit.map_or(c.start, |s| s.start),
                    end: unit.map_or(c.end, |s| s.end),
                    symbol: id.map(|s| self.sym_ref(s)),
                    score: (score * 1000.0).round() / 1000.0,
                    snippet: Vec::new(),
                    matched: c.matched.iter().copied().cloned().collect(),
                }
            })
            .collect();
        sites::refine(self, q, &qt, &mut hits, report, opts.limit);
        if opts.snippet_lines > 0 {
            snippets::fill(self, &mut hits, &qtoks.into_iter().collect(), opts.snippet_lines);
        }
        SearchResult { query: query.to_string(), hits, deferred_files: self.deferred_files(), deferred_dirs: self.deferred_dirs() }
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
            if let Some(refs) = &h.scip {
                o.push_str(&refs.render());
            }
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
    words_from_tokens(&tokenize(q))
}

fn words_from_tokens(tokens: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    tokens.iter().filter(|w| w.len() >= 3 && !STOPWORDS.contains(&w.as_str()) && seen.insert(w.as_str())).cloned().collect()
}

mod paths;
use paths::{path_match, path_penalty, PathWords};

mod joint;
#[cfg(test)]
mod ranking_tests;
