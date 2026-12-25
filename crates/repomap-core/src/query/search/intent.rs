//! Secondary evidence for short, imperative change requests. Only rescore
//! existing candidates. No new source reads or extra retrieval pass.
use super::{query_words, tokenize, Cand, Index};
use crate::index::Role;
use crate::qterms::{path_mention, QueryTerms};

fn action(verb: &str) -> bool {
    matches!(
        verb,
        "add"
            | "allow"
            | "avoid"
            | "change"
            | "correct"
            | "deprecate"
            | "disable"
            | "disallow"
            | "drop"
            | "enable"
            | "ensure"
            | "escape"
            | "extend"
            | "fix"
            | "handle"
            | "honor"
            | "ignore"
            | "implement"
            | "improve"
            | "include"
            | "introduce"
            | "keep"
            | "make"
            | "migrate"
            | "move"
            | "optimize"
            | "prevent"
            | "provide"
            | "reduce"
            | "refactor"
            | "reject"
            | "remove"
            | "rename"
            | "replace"
            | "report"
            | "restore"
            | "return"
            | "revert"
            | "show"
            | "skip"
            | "stop"
            | "support"
            | "treat"
            | "update"
            | "use"
            | "warn"
            | "expose"
            | "clean"
            | "bump"
            | "delete"
            | "extract"
            | "split"
            | "simplify"
            | "validate"
            | "deduplicate"
            | "preserve"
            | "enforce"
            | "upgrade"
            | "hide"
            | "prefer"
            | "respect"
            | "rewrite"
            | "define"
            | "restrict"
            | "detect"
            | "convert"
    )
}

pub(super) fn request(query: &str) -> Option<&str> {
    if query.len() > 128 || query.contains(['?', '\r', '\n']) {
        return None;
    }
    let query = query.trim();
    let (mut verb, mut body) = query.split_once(char::is_whitespace)?;
    if verb.eq_ignore_ascii_case("please") {
        (verb, body) = body.trim_start().split_once(char::is_whitespace)?;
    }
    if verb.contains('(') && !verb.ends_with(':') {
        return None;
    }
    let tag = verb.trim_end_matches([':', '!']).split('(').next()?.to_ascii_lowercase();
    if !action(&tag) && verb.ends_with(':') {
        if matches!(tag.as_str(), "feat" | "perf" | "chore" | "build" | "style" | "ci" | "docs" | "test") {
            return (!body.is_empty()).then_some(query);
        }
        if body.split_whitespace().next().is_some_and(|v| action(&v.to_ascii_lowercase())) {
            return Some(query);
        }
    }
    if !action(&tag) {
        return None;
    }
    // Coordinated terms such as "read and write locks" often describe
    // an API. With no direct object following the initial verb, keep the
    // ordinary description ranking instead of assuming an edit request.
    let mut words = body.split_whitespace();
    let first = words.next()?;
    if ["and", "or", "vs", "vs.", "versus"].iter().any(|w| first.eq_ignore_ascii_case(w)) {
        return None;
    }
    words.next().map(|_| body)
}

struct Focus {
    words: Vec<String>,
    docs: bool,
    tests: bool,
    samples: bool,
    generated: bool,
    templates: bool,
    config: bool,
}

impl Focus {
    fn new(body: &str) -> Option<Self> {
        let words = query_words(body);
        if words.is_empty() {
            return None;
        }
        let has = |keys: &[&str]| words.iter().any(|word| keys.contains(&word.as_str()));
        Some(Self {
            docs: has(&["doc", "docs", "documentation", "readme", "guide", "changelog", "markdown", "tutorial"]),
            tests: has(&["test", "tests", "testing", "spec", "specs", "fixture", "fixtures", "benchmark", "benchmarks"]),
            samples: has(&["demo", "example", "examples", "sample", "samples"]),
            generated: has(&["generated", "generator", "codegen", "vendored", "vendor", "bundle", "minified", "bindings"]),
            templates: has(&["template", "templates", "css", "style", "styles", "javascript", "html", "markup", "layout", "view"]),
            config: has(&["config", "configuration", "settings", "packaging", "install", "build", "dependencies", "version"]),
            words,
        })
    }

    fn prior(&self, role: Role, path: &str) -> f32 {
        let segments = || path.split('/');
        let exact = |name: &str| self.words.iter().any(|w| w == name);
        let extension = path.rsplit_once('.').map(|(_, s)| s).unwrap_or("");
        let name = path.rsplit('/').next().unwrap_or(path);
        let (role, requested) = match role {
            Role::Doc => (1, self.docs),
            Role::Test | Role::Bench => (2, self.tests),
            Role::Example => (2, self.samples),
            Role::Core => (0, false),
        };
        let (extension, explicit) = match extension {
            "md" | "mdx" | "rst" | "adoc" | "txt" => (1, self.docs),
            "html" | "css" | "scss" => (2, self.templates),
            "json" | "yaml" | "yml" | "toml" | "ini" => (2, self.config),
            _ => (0, false),
        };
        let prior = crate::kernels::request_prior(role, requested as u64, extension, explicit as u64);
        let generated = segments().any(|s| matches!(s, "vendor" | "third_party" | "generated" | "dist"))
            || name.contains(".generated.")
            || name.contains(".min.")
            || name.contains(".g.");
        let restore = segments().any(|s| matches!(s, "legacy" | "compat" | "_compat") && exact(s.trim_start_matches('_')));
        f32::from_bits(crate::kernels::request_adjust(prior, generated as u64, self.generated as u64, restore as u64) as u32)
    }

    fn stem_score(&self, stem: &str) -> f32 {
        let tokens = tokenize(stem);
        let matched = |word: &str| tokens.iter().any(|token| same_word(token, word));
        let hits = self.words.iter().filter(|w| matched(w)).count();
        let leading = self.words.first().is_some_and(|w| matched(w));
        let whole = tokens.first().is_some_and(|first| self.words.iter().any(|w| same_word(first.trim_matches('_'), w)));
        f32::from_bits(crate::kernels::request_stem(hits as u64, tokens.len() as u64, leading as u64, whole as u64) as u32)
    }
}

fn same_word(a: &str, b: &str) -> bool {
    let singular = |word: &str| word.len() > 3 && word.ends_with('s') && !word.ends_with("ss");
    a == b || (singular(a) && a.strip_suffix('s') == Some(b)) || (singular(b) && b.strip_suffix('s') == Some(a))
}

/// Grouped candidates let us compute each path prior once, without a
/// scratch index. The first chunk keeps its original within-file weight.
pub(super) fn rerank(index: &Index, query: &str, terms: &QueryTerms, ranked: &mut [(u32, Cand, f32)]) {
    if ranked.len() < 2 {
        return;
    }
    let Some(body) = request(query) else { return };
    let Some(focus) = Focus::new(body) else { return };
    // Input is grouped by file. Every group contributes its highest
    // score once. Freezing through the fifth distinct file also freezes
    // at least five raw hits, even if many belong to the same file.
    let mut leaders = [0.0_f32; 5];
    for group in ranked.chunk_by(|a, b| a.0 == b.0) {
        let mut peak = group.iter().map(|row| row.2).fold(0.0, f32::max);
        if peak <= leaders[4] {
            continue;
        }
        for leader in &mut leaders {
            if peak > *leader {
                std::mem::swap(&mut peak, leader);
            }
        }
    }
    let best = leaders[0];
    let floor = leaders[4];
    if !best.is_finite() || floor <= 0.0 {
        return;
    }
    let cutoff = 0.12 * best;
    for run in ranked.chunk_by_mut(|a, b| a.0 == b.0) {
        let (file, first, peak) = &run[0];
        let (raw, peak) = (first.score, *peak);
        // Retain the established ordering for weak candidates.
        if run.iter().all(|row| row.2 >= floor) {
            continue;
        }
        let competitive = run.iter().filter(|r| r.2 >= cutoff);
        let multiplier = if competitive.clone().next().is_some() {
            let f = &index.files[*file as usize];
            let path = f.path.to_ascii_lowercase();
            let mentioned = !terms.paths.is_empty() && path_mention(&path, &terms.paths) > 0.0;
            let prior = if mentioned { 1.0 } else { focus.prior(f.role, &path) };
            let name = f.path.rsplit('/').next().unwrap_or(&f.path);
            let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
            let local = if mentioned {
                0.35
            } else if prior >= 1.0 {
                focus.stem_score(stem)
            } else {
                0.0
            };
            let declared = competitive
                .filter_map(|(_, c, _)| c.sym)
                .map(|id| &index.symbols[id as usize])
                .filter(|s| terms.idents.contains(&s.name))
                .map(|s| if s.kind.is_callable() { 0.25 } else { 0.1 })
                .fold(0.0, f32::max);
            prior * (1.0 + local + declared)
        } else {
            1.0
        };
        for (i, (_, cand, value)) in run.iter_mut().enumerate() {
            // Preserve every original top tie, including its span. The
            // existing path and line tie-breakers then pick the same leader.
            if *value >= floor {
                continue;
            }
            if i > 0 && peak > 0. && raw > 0. {
                let share = (cand.score / raw).clamp(0., 1.);
                *value = value.max(peak * share * 0.75_f32.powi(i as i32));
            }
            *value = (*value * multiplier).min(floor.next_down());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_single_line_change_requests() {
        for q in ["fix stale toolbar state", "Please add retry delays", "feat(net)!: retry dropped connections", "perf: reduce file reads"]
        {
            assert!(request(q).is_some(), "{q}");
        }
        for q in [
            "remove and insert operations",
            "add vs. replace semantics",
            "use OR expressions",
            "fix()",
            "support",
            "how can I add retry delays",
            "fix retries?",
            "fix class\ntrace",
            "use(x) in class",
            &"fix".repeat(45),
        ] {
            assert!(request(q).is_none(), "{q}");
        }
    }

    #[test]
    fn request_priors_compose_with_rounded_adjustments() {
        for flags in 0..64 {
            let words = ["documentation", "tests", "examples", "generated", "templates", "settings"];
            let mut body = vec!["widget", "legacy"];
            for (i, word) in words.into_iter().enumerate() {
                if flags & (1 << i) != 0 {
                    body.push(word);
                }
            }
            let focus = Focus::new(&body.join(" ")).unwrap();
            let requested = |mask, yes, no| if flags & mask == 0 { no } else { yes };
            for (role, ext, base) in [
                (Role::Doc, "txt", requested(1, 2.0, 0.45)),
                (Role::Test, "css", requested(2, 2.0, 0.5)),
                (Role::Bench, "md", requested(2, 2.0, 0.5)),
                (Role::Example, "ini", requested(4, 2.0, 0.5)),
                (Role::Core, "md", requested(1, 1.0, 0.4)),
                (Role::Core, "css", requested(16, 1.0, 0.6)),
                (Role::Core, "toml", requested(32, 1.0, 0.6)),
                (Role::Core, "rs", 1.0_f32),
            ] {
                for dir in ["src", "vendor", "legacy", "legacy/vendor", "compat/vendor"] {
                    let path = format!("{dir}/widget.{ext}");
                    let mut expected = base;
                    if dir.ends_with("vendor") && flags & 8 == 0 {
                        expected *= 0.3;
                    }
                    if dir.starts_with("legacy") {
                        expected /= 0.3;
                    }
                    assert_eq!(focus.prior(role, &path).to_bits(), expected.to_bits(), "{path} {role:?} {flags}");
                }
            }
        }
    }

    #[test]
    fn stem_gain_matches_saturating_specificity() {
        for hits in [0, 1, 2, 3, 4, u64::MAX - 1, u64::MAX] {
            for tokens in [0, 1, 2, 3, 4, 5, 6, u64::MAX - 1, u64::MAX] {
                for flags in 0..4 {
                    let leading = flags & 1;
                    let whole = flags >> 1;
                    let mut gain = 0.0_f32;
                    if hits != 0 {
                        if leading != 0 {
                            gain += 0.16;
                        }
                        if whole != 0 {
                            gain += 0.18;
                        } else if hits >= 2 && tokens.saturating_sub(hits) <= 1 {
                            gain += 0.21;
                        }
                    }
                    assert_eq!(crate::kernels::request_stem(hits, tokens, leading, whole), u64::from(gain.to_bits()));
                }
            }
        }
        let focus = Focus::new("stale cache entries").unwrap();
        assert!(focus.stem_score("CacheEntries") > focus.stem_score("cacheless"));
    }

    #[test]
    fn change_requests_preserve_both_leading_lists_and_ties() {
        let dir = tempfile::tempdir().unwrap();
        let paths = ["a.py", "b.py", "c.py", "d.py", "e.py", "f.py", "widget.py", "g.py"];
        for name in paths {
            std::fs::write(dir.path().join(name), "def example(): pass\n").unwrap();
        }
        let index = Index::build(dir.path(), &crate::BuildOptions { use_cache: false, ..Default::default() }).unwrap();
        let row = |i: usize, start, score| (index.path_ix[paths[i]], Cand { start, end: start, sym: None, score, matched: &[] }, score);
        let q = "fix widget rendering";
        let mut rows = [
            row(6, 1, 0.49),
            row(6, 7, 0.3),
            row(1, 1, 0.7),
            row(2, 1, 0.9),
            row(3, 1, 0.5),
            row(4, 1, 0.5),
            row(5, 1, 0.6),
            row(0, 1, 1.0),
            row(0, 2, 0.95),
        ];
        rows[1].2 = 0.12;
        let original: Vec<_> = rows.iter().map(|r| (r.0, r.1.start, r.2)).collect();
        rerank(&index, q, &crate::qterms::analyze(q), &mut rows);
        for i in 2..rows.len() {
            assert_eq!(original[i], (rows[i].0, rows[i].1.start, rows[i].2));
        }
        assert!(rows[0].2 > 0.49 && rows[0].2 < 0.5);
        assert!(rows[1].2 > 0.12 && rows[1].2 < rows[0].2);
        assert_eq!((rows[1].1.start, rows[1].1.end), (7, 7));
    }

    #[test]
    fn fewer_than_five_files_stay_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("widget.py"), "def example(): pass\n").unwrap();
        let index = Index::build(dir.path(), &crate::BuildOptions { use_cache: false, ..Default::default() }).unwrap();
        let row = |start, score| (index.path_ix["widget.py"], Cand { start, end: start, sym: None, score, matched: &[] }, score);
        let q = "fix widget rendering";
        let mut rows = [row(1, 0.95), row(2, 0.1)];
        rerank(&index, q, &crate::qterms::analyze(q), &mut rows);
        assert_eq!((rows[0].2, rows[1].2), (0.95, 0.1));
    }
}
