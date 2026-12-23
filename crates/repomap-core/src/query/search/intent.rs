//! Secondary evidence for short, imperative change requests. Only rescore
//! existing candidates. No new source reads or extra retrieval pass.
use super::{query_words, tokenize, Cand, Index};
use crate::index::{FileEntry, Role};
use crate::qterms::{path_mention, QueryTerms};
use std::collections::HashMap;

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
    )
}

fn request(query: &str) -> Option<&str> {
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
    if !(action(&tag) || verb.ends_with(':') && matches!(tag.as_str(), "feat" | "perf")) {
        return None;
    }
    (body.split_whitespace().count() >= 2).then_some(body)
}

fn scope(query: &str) -> Option<&str> {
    let tag = query.split_whitespace().next()?;
    let (_, suffix) = tag.trim_end_matches([':', '!']).split_once('(')?;
    let component = suffix.strip_suffix(')')?;
    (tag.ends_with(':') && component.len() > 1).then_some(component)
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
        let mut multiplier = match role {
            Role::Doc => {
                if self.docs {
                    2.0
                } else {
                    0.45
                }
            }
            Role::Test | Role::Bench => {
                if self.tests {
                    2.0
                } else {
                    0.5
                }
            }
            Role::Example => {
                if self.samples {
                    2.0
                } else {
                    0.5
                }
            }
            Role::Core => 1.0,
        };
        if role == Role::Core {
            multiplier *= match extension {
                "md" | "mdx" | "rst" | "adoc" | "txt" if !self.docs => 0.4,
                "html" | "css" | "scss" if !self.templates => 0.6,
                "json" | "yaml" | "yml" | "toml" | "ini" if !self.config => 0.6,
                _ => 1.0,
            };
        }
        if !self.generated
            && (segments().any(|s| matches!(s, "vendor" | "third_party" | "generated" | "dist"))
                || name.contains(".generated.")
                || name.contains(".min.")
                || name.contains(".g."))
        {
            multiplier *= 0.3;
        }
        // Restore the ordinary path score for explicitly requested compatibility code.
        if segments().any(|s| matches!(s, "legacy" | "compat" | "_compat") && exact(s.trim_start_matches('_'))) {
            multiplier /= 0.3;
        }
        multiplier
    }

    fn stem_score(&self, stem: &str) -> f32 {
        let tokens = tokenize(stem);
        let matched = |word: &str| tokens.iter().any(|token| same_word(token, word));
        let hits = self.words.iter().filter(|w| matched(w)).count();
        if hits == 0 {
            return 0.0;
        }
        let leading = self.words.first().is_some_and(|w| matched(w));
        let whole = tokens.first().is_some_and(|first| self.words.iter().any(|w| same_word(first.trim_matches('_'), w)));
        let specific = tokens.len().saturating_sub(hits) <= 1;
        let mut gain = if leading { 0.16 } else { 0.0 };
        if whole {
            gain += 0.18;
        } else if hits >= 2 && specific {
            gain += 0.21;
        }
        gain
    }
}

fn same_word(a: &str, b: &str) -> bool {
    let singular = |word: &str| word.len() > 3 && word.ends_with('s') && !word.ends_with("ss");
    a == b || (singular(a) && a.strip_suffix('s') == Some(b)) || (singular(b) && b.strip_suffix('s') == Some(a))
}

#[derive(Default)]
struct Evidence {
    best: f32,
    prior: f32,
    local: f32,
    declarations: f32,
    links: f32,
}

fn evidence(focus: &Focus, file: &FileEntry, terms: &QueryTerms, component: Option<&str>) -> Evidence {
    let path = file.path.to_ascii_lowercase();
    let mentioned = !terms.paths.is_empty() && path_mention(&path, &terms.paths) > 0.0;
    let prior = if mentioned { 1.0 } else { focus.prior(file.role, &path) };
    let name = file.path.rsplit('/').next().unwrap_or(&file.path);
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
    let scoped = component.is_some_and(|key| key.eq_ignore_ascii_case(stem) || path.split('/').any(|part| part.eq_ignore_ascii_case(key)));
    let local = if mentioned {
        0.35
    } else if prior >= 1.0 {
        focus.stem_score(stem) + if scoped { 0.30 } else { 0.0 }
    } else {
        0.0
    };
    Evidence { prior, local, ..Evidence::default() }
}

// Single-hop evidence from a frozen set of leaders. Incoming and outgoing
// edges to the same neighbor count once. Bound traversal at large fan-outs.
fn linked(index: &Index, seed: u32, weight: f32, files: &mut HashMap<u32, Evidence>) {
    let mut votes = HashMap::<u32, f32>::new();
    for group in [&index.file_out[seed as usize], &index.file_in[seed as usize]] {
        if group.len() > 256 {
            continue;
        }
        let discount = (1.0 + group.len() as f32 / 24.0).sqrt().recip();
        for &id in group {
            let edge = &index.file_edges[id as usize];
            let target = if edge.from == seed { edge.to } else { edge.from };
            if target == seed || !files.contains_key(&target) {
                continue;
            }
            let strength = match (edge.calls, edge.imports) {
                (1.., 1..) => 1.0,
                (0, 1..) => 0.70,
                (2.., _) => 0.65,
                _ => 0.35,
            };
            let value = votes.entry(target).or_default();
            *value = value.max(strength * discount);
        }
    }
    for (target, vote) in votes {
        if let Some(entry) = files.get_mut(&target) {
            entry.links += vote * weight;
        }
    }
}

pub(super) fn rerank(index: &Index, query: &str, terms: &QueryTerms, ranked: &mut [(u32, Cand, f32)], profile: u8) {
    if ranked.len() < 2 || !(1..=3).contains(&profile) {
        return;
    }
    let Some(body) = request(query) else { return };
    let Some(focus) = Focus::new(body) else { return };
    let component = scope(query);
    let best = ranked.iter().map(|row| row.2).fold(0.0, f32::max);
    if !best.is_finite() || best <= 0.0 {
        return;
    }

    let mut files = HashMap::<u32, Evidence>::new();
    for &(file, ref chunk, score) in ranked.iter() {
        if score < 0.08 * best {
            continue;
        }
        let entry = files.entry(file).or_insert_with(|| evidence(&focus, &index.files[file as usize], terms, component));
        entry.best = entry.best.max(score);
        if let Some(id) = chunk.sym {
            let symbol = &index.symbols[id as usize];
            if terms.idents.contains(&symbol.name) {
                let bonus: f32 = if symbol.kind.is_callable() { 0.25 } else { 0.10 };
                entry.declarations = entry.declarations.max(bonus);
            }
        }
    }
    // Profile 1 uses only requested paths and declarations. Profile 2 adds
    // links to likely implementations. Profile 3 leans more heavily on the
    // dependency graph, even for lower-ranked supporting files.
    let graph = match profile {
        2 => 0.25,
        3 => 0.65,
        _ => 0.0,
    };
    if graph > 0.0 {
        let mut seeds: Vec<_> = files
            .iter()
            .filter(|(_, e)| e.prior >= 1.0 && e.best >= 0.25 * best)
            .map(|(&id, e)| (id, e.best * (1.0 + e.local + e.declarations)))
            .collect();
        super::top(&mut seeds, 5, |a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        for (rank, &(seed, score)) in seeds.iter().enumerate() {
            let weight = (score / best).min(1.0) / (1.0 + 0.40 * rank as f32);
            linked(index, seed, weight, &mut files);
        }
    }
    for (file, _, score) in ranked {
        if let Some(item) = files.get(file) {
            let support = if item.prior >= 1.0 { graph * item.links.min(1.5) } else { 0.0 };
            *score *= item.prior * (1.0 + item.local + item.declarations + support);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_single_line_change_requests() {
        assert_eq!(scope("fix(ui)!: format table columns"), Some("ui"));
        assert_eq!(scope("fix log() in event callbacks"), None);
        for q in ["fix stale toolbar state", "Please add retry delays", "feat(net)!: retry dropped connections", "perf: reduce file reads"]
        {
            assert!(request(q).is_some(), "{q}");
        }
        for q in
            ["fix()", "support", "how can I add retry delays", "fix retries?", "fix class\ntrace", "use(x) in class", &"fix".repeat(45)]
        {
            assert!(request(q).is_none(), "{q}");
        }
    }

    #[test]
    fn requests_for_docs_or_tests_disable_the_corresponding_penalty() {
        let change = Focus::new("stale cache entries").unwrap();
        assert!(change.prior(Role::Doc, "guide.md") < 1.0);
        assert!(change.prior(Role::Test, "tests/check.ts") < 1.0);
        assert!(change.prior(Role::Core, "generated/routes.rs") < 1.0);
        assert!(change.stem_score("CacheEntries") > change.stem_score("cacheless"));
        let docs = Focus::new("documentation for unit tests").unwrap();
        assert!(docs.prior(Role::Doc, "guide.md") >= 1.0);
        assert!(docs.prior(Role::Test, "tests/check.ts") >= 1.0);
        assert!(docs.prior(Role::Core, "generated/routes.rs") < 1.0);
        let legacy = Focus::new("support for legacy timers").unwrap();
        assert!(legacy.prior(Role::Core, "legacy/timer.rs") > 1.0);
        assert_eq!(change.prior(Role::Core, "legacy/timer.rs"), 1.0);
    }

    #[test]
    fn graph_profiles_reweight_connected_files_independently_of_input_order() {
        let dir = tempfile::tempdir().unwrap();
        for (name, content) in [
            ("entry.py", "from service import process\ndef run():\n    return process()\n"),
            ("service.py", "def process():\n    return 1\n"),
            ("unrelated.py", "def other():\n    return 2\n"),
        ] {
            std::fs::write(dir.path().join(name), content).unwrap();
        }
        let index = Index::build(dir.path(), &crate::BuildOptions { use_cache: false, ..Default::default() }).unwrap();
        let query = "fix unexpected output";
        let terms = crate::qterms::analyze(query);
        let measure = |profile: u8, reverse: bool| {
            let row = |file: &str, score| {
                let c = Cand { start: 1, end: 1, sym: None, score, matched: Vec::new() };
                (index.path_ix[file], c, score)
            };
            let mut rows = [row("entry.py", 1.0), row("service.py", 0.8), row("unrelated.py", 0.8)];
            if reverse {
                rows.reverse();
            }
            rerank(&index, query, &terms, &mut rows, profile);
            if reverse {
                rows.reverse();
            }
            rows.map(|r| r.2)
        };
        let base = measure(0, false);
        assert_eq!(base, measure(1, false));
        let linked = measure(2, false);
        assert_eq!(linked, measure(2, true));
        assert!(linked[1] > base[1] && linked[2] == base[2]);
        assert!(measure(3, false)[1] > linked[1]);
    }
}
