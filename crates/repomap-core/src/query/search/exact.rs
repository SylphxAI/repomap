//! Optional definition intent. Only promote an unambiguous declaration. Preserve
//! ordinary hybrid results for prose, unresolved names and overloaded targets.
use super::*;
use crate::index::{Role, Symbol};

struct Intent<'q> {
    name: &'q str,
    scope: Vec<&'q str>,
    kind: Option<&'q str>,
    explicit: bool,
}

fn parse(q: &str) -> Option<Intent<'_>> {
    // Long reports should retain the full query scoring path.
    if q.is_empty() || q.len() > 256 {
        return None;
    }
    let mut text = q;
    let mut kind = None;
    if let Some(name) = q.strip_prefix("definition of ") {
        text = name;
    } else if let Some(name) = q.strip_prefix("where is ").or_else(|| q.strip_prefix("Where is ")) {
        text = name.trim_end_matches('?').strip_suffix(" defined")?;
    } else if let Some((prefix, rest)) = q.split_once(' ') {
        kind = Some(match prefix {
            "def" | "fn" | "func" | "function" => "function",
            "method" | "interface" | "class" | "enum" | "trait" | "struct" | "type" | "module" | "macro" => prefix,
            _ => return None,
        });
        text = rest;
    }
    text = text.strip_prefix('`').and_then(|s| s.strip_suffix('`')).unwrap_or(text);
    text = text.strip_suffix("()").unwrap_or(text);
    let mut scope: Vec<_> = text.split(['.', ':', '#', '\\']).filter(|s| !s.is_empty()).collect();
    if scope.iter().any(|part| {
        !part.starts_with(|c: char| c.is_alphabetic() || c == '_' || c == '$')
            || !part.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '$')
    }) {
        return None;
    }
    let name = scope.pop()?;
    let explicit = q != text || !scope.is_empty() || looks_like_symbol(name);
    if !explicit && (name.len() < 3 || STOPWORDS.contains(&name)) {
        return None;
    }
    Some(Intent { name, scope, kind, explicit })
}

impl Intent<'_> {
    fn matches(&self, sym: &Symbol, path: &str) -> bool {
        if self.kind.is_some_and(|k| k != sym.kind.as_str()) {
            return false;
        }
        if self.scope.is_empty() {
            return self.explicit || sym.owner.is_none();
        }
        // Owner strings and module paths are case-sensitive. A symbol named
        // like a file extension is insufficient evidence for a declaration.
        let mut scope = self.scope.as_slice();
        if let Some(owner) = &sym.owner {
            if scope.last().copied() != Some(owner.as_str()) {
                return false;
            }
            scope = &scope[..scope.len() - 1];
        }
        if scope.is_empty() {
            return true;
        }
        // Top-level items can be qualified by their module, e.g.
        // app.config.load or config::load. Handle package entry points.
        let stem = path.rsplit_once('.').map_or(path, |(s, _)| s);
        let path = match stem.rsplit_once('/') {
            Some((dir, "mod" | "__init__" | "index")) => dir,
            _ => stem,
        };
        let mut components = path.rsplit('/');
        scope.iter().rev().all(|&p| components.next() == Some(p))
    }
}

pub(super) fn definition(index: &Index, query: &str, eligible: impl Fn(u32, &Symbol) -> bool) -> Option<u32> {
    let intent = parse(query)?;
    let ids = index.named(intent.name)?;
    let mut best = None;
    let mut multiple = false;
    let mut core = false;
    for &id in ids.iter() {
        let sym = &index.symbols[id as usize];
        let file = &index.files[sym.file as usize];
        if !eligible(id, sym) || !intent.matches(sym, &file.path) {
            continue;
        }
        let primary = file.role == Role::Core;
        if !primary && (core || !intent.explicit) {
            continue;
        }
        if best.is_some() && core == primary {
            if primary {
                return None;
            }
            multiple = true;
        } else {
            best = Some(id);
            core = primary;
            multiple = false;
        }
    }
    best.filter(|_| !multiple)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BuildOptions;

    fn project() -> (tempfile::TempDir, Index) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.py"), "class Reader:\n    def load(self):\n        return 1\n\ndef set_mode(): pass\n").unwrap();
        std::fs::write(dir.path().join("b.py"), "class Writer:\n    def load(self):\n        return 2\n").unwrap();
        std::fs::write(dir.path().join("test_mode.py"), "def set_mode(): pass\n").unwrap();
        let index = Index::build(dir.path(), &BuildOptions { use_cache: false, ..Default::default() }).unwrap();
        (dir, index)
    }

    #[test]
    fn qualified_declarations_and_alias_spellings() {
        let (_dir, index) = project();
        let opts = SearchOptions::default();
        for q in ["Reader.load", "Reader::load()", "Reader#load", "method Reader.load", "a.Reader.load", "Where is `Reader.load` defined?"]
        {
            let out = index.search_with_intent(q, &opts, true);
            let hit = &out.hits[0];
            assert_eq!(hit.symbol.as_ref().unwrap().name, "Reader.load", "{q}");
            assert_eq!((hit.file.as_str(), hit.start, hit.end), ("a.py", 2, 3));
            assert_eq!(out.hits.iter().filter(|h| h.file == "a.py" && h.start == 2).count(), 1);
        }
        for q in ["a.set_mode", "set_mode", "definition of set_mode", "def set_mode"] {
            let out = index.search_with_intent(q, &opts, true);
            assert_eq!(out.hits[0].file, "a.py");
        }
    }

    #[test]
    fn uncertain_intents_leave_hybrid_results_unchanged() {
        let (_dir, index) = project();
        let opts = SearchOptions::default();
        for q in ["load()", "Unknown::load", "b.Reader.load", "class Reader.load", "why is Reader.load failing?", "set_mode and load", ""] {
            assert!(definition(&index, q, |_, _| true).is_none(), "{q}");
            let run = |enabled| serde_json::to_value(index.search_with_intent(q, &opts, enabled)).unwrap();
            assert_eq!(run(true), run(false), "{q}");
        }
    }

    #[test]
    fn intent_respects_filters_and_zero_limit() {
        let (_dir, index) = project();
        let query = "Writer::load";
        for opts in [
            SearchOptions { path: Some("a.py".to_string()), ..Default::default() },
            SearchOptions { kind: Some("class".to_string()), ..Default::default() },
            SearchOptions { limit: 0, ..Default::default() },
        ] {
            let run = |enabled| serde_json::to_value(index.search_with_intent(query, &opts, enabled)).unwrap();
            assert_eq!(run(true), run(false));
        }
        let opts = SearchOptions { include_tests: false, path: Some("test_mode".to_string()), ..Default::default() };
        assert!(index.search_with_intent("set_mode", &opts, true).hits.is_empty());
    }
}
