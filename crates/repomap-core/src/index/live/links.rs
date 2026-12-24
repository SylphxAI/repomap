//! File-local deltas and their inverted index. Resolve on read: adding a second
//! definition can invalidate thousands of edges without editing any caller.
use crate::graph::parent_dir;
use crate::lang::Lang;
use crate::parse::{FileFacts, Kind};
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub(super) struct Edge {
    pub file: u32,
    pub incoming: bool,
    pub kind: &'static str,
    pub line: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Space {
    Contract,
    Cgo,
    Call,
    Method,
}

impl Space {
    fn kind(self) -> &'static str {
        match self {
            Self::Contract => "contract",
            Self::Cgo => "cgo",
            Self::Call | Self::Method => "call",
        }
    }
}

struct Site {
    end: u32,
    line: u32, // zero for a definition; uses have one-based lines
    space: Space,
}

// One allocation for all exact keys, not a String per call. Retain at most
// one definition and one use (earliest site) of each key per file.
pub(super) struct Links {
    keys: Box<str>,
    sites: Box<[Site]>,
}

fn family(lang: Lang) -> &'static str {
    match lang {
        Lang::Tsx | Lang::TypeScript => Lang::JavaScript.name(),
        _ => lang.name(),
    }
}

fn external_c_function(src: &str) -> bool {
    // Only the declarator of a parsed C function definition. A static local
    // in the body, or an identifier such as static_count, isn't file linkage.
    src.split_once('{').is_some_and(|(header, _)| !header.split(|c: char| !c.is_alphanumeric() && c != '_').any(|word| word == "static"))
}

impl Links {
    pub(super) fn extract(path: &str, src: &str, facts: &FileFacts) -> Self {
        let mut rows = Vec::new();
        for c in &facts.contracts {
            rows.push((Space::Contract, "", c.key.as_str(), if c.defines { 0 } else { c.line }));
        }
        if let Some(lang) = facts.lang {
            let scope = family(lang);
            // In these grammars the same member flag also covers qualified
            // free functions (e.g. crate::module::run). Require uniqueness
            // across methods and free functions rather than guessing which.
            let scoped = matches!(lang, Lang::Rust | Lang::Cpp);
            let dir = parent_dir(path);
            for sym in &facts.symbols {
                if !sym.kind.is_callable() && !matches!(sym.kind, Kind::Class | Kind::Struct) {
                    continue;
                }
                // A nested local function isn't a target in another file.
                if sym.parent.is_some_and(|p| facts.symbols[p as usize].kind.is_callable()) {
                    continue;
                }
                if lang == Lang::C && sym.kind == Kind::Function {
                    if !src.get(sym.bytes.clone()).is_some_and(external_c_function) {
                        continue;
                    }
                    if path.ends_with(".c") {
                        rows.push((Space::Cgo, dir, sym.name.as_str(), 0));
                    }
                }
                let space = if sym.kind == Kind::Method && !scoped { Space::Method } else { Space::Call };
                rows.push((space, scope, sym.name.as_str(), 0));
            }
            let mut hints = facts.bindings.iter().peekable();
            for (i, call) in facts.calls.iter().enumerate() {
                let hint = hints.next_if(|b| b.call as usize == i);
                if call.heritage || hint.is_some_and(|b| b.import.is_none()) {
                    continue;
                }
                let name = hint.and_then(|b| b.rename.as_deref()).unwrap_or(&call.name);
                let qual = call.qual.as_deref();
                // Both the selector and its lexical import must say C. The
                // binding distinguishes C.foo from x.C.foo and shadowed C.
                if lang == Lang::Go {
                    let selector = call.member && qual == Some("C");
                    let imported = hint.and_then(|b| b.import).is_some_and(|slot| facts.imports[slot as usize] == "C");
                    if selector && imported {
                        rows.push((Space::Cgo, dir, name, call.line));
                    }
                    if selector || imported {
                        continue;
                    }
                }
                // Imported module members are free functions; arbitrary object
                // receivers must not resolve to same-named free functions.
                let space = if call.member && hint.is_none() {
                    if matches!(qual, Some("this" | "self" | "Self" | "cls")) {
                        continue;
                    }
                    if scoped {
                        Space::Call
                    } else {
                        Space::Method
                    }
                } else {
                    Space::Call
                };
                rows.push((space, scope, name, call.line));
            }
        }
        rows.sort_unstable();
        rows.dedup_by(|a, b| a.0 == b.0 && a.1 == b.1 && a.2 == b.2 && (a.3 == 0) == (b.3 == 0));
        let mut keys = String::new();
        let mut sites = Vec::with_capacity(rows.len());
        for (space, scope, name, line) in rows {
            // Namespaces never collide, even for identical spellings. Scopes
            // are language names or directory paths and cannot contain NUL.
            keys.push(space as u8 as char);
            keys.push_str(scope);
            keys.push('\0');
            keys.push_str(name);
            sites.push(Site { end: keys.len() as u32, line, space });
        }
        Self { keys: keys.into_boxed_str(), sites: sites.into_boxed_slice() }
    }

    fn iter(&self) -> impl Iterator<Item = (&str, &Site)> {
        let mut start = 0;
        self.sites.iter().map(move |site| {
            let key = &self.keys[start..site.end as usize];
            start = site.end as usize;
            (key, site)
        })
    }
}

#[derive(Clone, Copy)]
struct Posting {
    file: u32,
    line: u32,
}

impl Posting {
    // Definitions before uses, then stable file order in both runs. Two
    // postings suffice to establish or reject unique file ownership.
    fn order(&self) -> (bool, u32) {
        (self.line != 0, self.file)
    }
}

#[derive(Default)]
pub(super) struct Graph {
    index: HashMap<Box<str>, Vec<Posting>>,
}

impl Graph {
    pub(super) fn insert(&mut self, id: u32, links: &Links) {
        for (key, site) in links.iter() {
            let posting = Posting { file: id, line: site.line };
            if let Some(row) = self.index.get_mut(key) {
                match row.binary_search_by_key(&posting.order(), Posting::order) {
                    Ok(i) => row[i] = posting,
                    Err(i) => row.insert(i, posting),
                }
            } else {
                self.index.insert(key.into(), vec![posting]);
            }
        }
    }

    pub(super) fn remove(&mut self, id: u32, links: &Links) {
        for (key, site) in links.iter() {
            let Some(row) = self.index.get_mut(key) else { continue };
            if let Ok(i) = row.binary_search_by_key(&(site.line != 0, id), Posting::order) {
                row.remove(i);
                if row.is_empty() {
                    self.index.remove(key);
                }
            }
        }
    }

    pub(super) fn neighbors(&self, id: u32, links: &Links) -> Vec<Edge> {
        // Bound both the number of lookups on a generated file and the
        // evidence read from high-fan-in targets. Never scan other files.
        const MAX_KEYS: usize = 4096;
        const MAX_SITES: usize = 1024;
        let mut edges = Vec::new();
        for (key, site) in links.iter().take(MAX_KEYS) {
            if edges.len() == MAX_SITES {
                break;
            }
            let Some((owner, users)) = self.index.get(key).and_then(|row| row.split_first()) else { continue };
            if owner.line != 0 || users.first().is_some_and(|p| p.line == 0) {
                continue;
            }
            let kind = site.space.kind();
            if site.line != 0 {
                if owner.file != id {
                    edges.push(Edge { file: owner.file, incoming: false, kind, line: site.line });
                }
            } else if owner.file == id {
                for user in users.iter().take(MAX_SITES - edges.len()) {
                    if user.file != id {
                        edges.push(Edge { file: user.file, incoming: true, kind, line: user.line });
                    }
                }
            }
        }
        edges.sort_unstable_by_key(|e| (e.file, e.incoming, e.kind, e.line));
        edges.dedup_by_key(|e| (e.file, e.incoming, e.kind));
        edges
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn links(path: &str, src: &str) -> Links {
        Links::extract(path, src, &crate::parse::extract(path, Lang::from_path(path), src))
    }

    fn only(edges: Vec<Edge>, expected: (u32, bool, &str, u32)) {
        assert_eq!(edges.len(), 1, "{edges:?}");
        let e = &edges[0];
        assert_eq!((e.file, e.incoming, e.kind, e.line), expected);
    }

    #[test]
    fn edits_change_ownership_in_both_directions_without_relinking() {
        let mut g = Graph::default();
        let caller = links("main.tsx", "import { save as persist } from './db';\npersist();\npersist();");
        let db = links("db.js", "export function save() { save(); }");
        let other = links("other.ts", "export function save() {}");
        let changed = links("main.tsx", "function run(save: () => void) { save(); }");
        g.insert(8, &caller);
        g.insert(3, &db);
        only(g.neighbors(8, &caller), (3, false, "call", 2));
        only(g.neighbors(3, &db), (8, true, "call", 2));
        g.insert(0, &other);
        assert!(g.neighbors(8, &caller).is_empty());
        assert!(g.neighbors(3, &db).is_empty());
        assert!(g.neighbors(0, &other).is_empty());
        g.remove(0, &other);
        only(g.neighbors(3, &db), (8, true, "call", 2));
        g.remove(8, &caller);
        g.insert(8, &changed);
        assert!(g.neighbors(3, &db).is_empty());
        assert!(g.neighbors(8, &changed).is_empty());
        g.remove(8, &changed);
        g.remove(3, &db);
        assert!(g.index.is_empty());
    }

    #[test]
    fn no_cross_family_name_joins_or_textual_calls() {
        let mut g = Graph::default();
        let defs = links("a.py", "class Base: pass\ndef charge(): pass\n");
        let caller = links("b.py", "class Next(Base): pass\n# charge()\ns = 'charge()'\nobj.charge()\n");
        g.insert(1, &defs);
        g.insert(2, &caller);
        g.insert(3, &links("c.js", "charge();"));
        assert!(g.neighbors(1, &defs).is_empty());
        g.insert(4, &links("d.js", "function charge() {}"));
        g.insert(5, &links("e.py", "charge()\n"));
        only(g.neighbors(1, &defs), (5, true, "call", 1));
    }

    #[test]
    fn scoped_calls_share_a_file_edge_and_fan_in_is_bounded() {
        let mut g = Graph::default();
        let defs = links("ops.rs", "pub fn open() {} pub fn close() {}");
        let calls = links("lib.rs", "fn run() {\n ops::open();\n ops::close();\n}");
        g.insert(0, &defs);
        g.insert(1, &calls);
        only(g.neighbors(1, &calls), (0, false, "call", 2));
        only(g.neighbors(0, &defs), (1, true, "call", 2));
        for id in 2..=1100 {
            g.insert(id, &calls);
        }
        assert_eq!(g.neighbors(0, &defs).len(), 1024);
        g.remove(1, &calls);
        assert_eq!(g.neighbors(0, &defs)[0].file, 2);
    }

    #[test]
    fn cgo_requires_exact_binding_and_unique_external_function_in_package() {
        let mut g = Graph::default();
        let native = links("p/a.c", "int ping(void) { static int n; return ++n; }\nstatic void hidden(void) {}\n");
        let go = links("p/main.go", "package p\n// int ping(void);\nimport \"C\"\nfunc call() { C.ping() }\n");
        g.insert(1, &native);
        g.insert(2, &go);
        g.insert(3, &links("q/a.c", "int ping(void) { return 1; }\n"));
        g.insert(4, &links("p/extra.go", "package p\nfunc ping() {}\n"));
        g.insert(5, &links("p/b.c", "static int ping(void) { return 0; }\n"));
        for (i, body) in [
            "func run() { C.ping() }",
            "import C \"example.org/pkg\"\nfunc run() { C.ping() }",
            "import \"C\"\nfunc run(C T) { C.ping() }",
            "import \"C\"\nfunc run() { x.C.ping(); C.hidden() }",
        ]
        .iter()
        .enumerate()
        {
            g.insert(10 + i as u32, &links("p/bad.go", &format!("package p\n{body}\n")));
        }
        only(g.neighbors(1, &native), (2, true, "cgo", 4));
        only(g.neighbors(2, &go), (1, false, "cgo", 4));
        g.insert(6, &links("p/dup.c", "int ping(void) { return 2; }\n"));
        assert!(g.neighbors(2, &go).is_empty());
        assert!(g.neighbors(1, &native).is_empty());
    }

    #[test]
    fn contracts_are_exact_non_call_evidence_including_files_without_grammar() {
        let mut g = Graph::default();
        let client = links("client.py", "requests.get(route)\nrequests.post('/items')\nrequests.get('/items')\n");
        let route = links("server.ts", "app.get('/items', handler);");
        let schema = links("schema.sql", "CREATE TABLE items (id INT);\n");
        g.insert(1, &client);
        g.insert(2, &route);
        g.insert(3, &schema);
        g.insert(4, &links("store.rs", "fn find() {\n query(\"SELECT id FROM items\");\n}"));
        only(g.neighbors(1, &client), (2, false, "contract", 3));
        only(g.neighbors(2, &route), (1, true, "contract", 3));
        only(g.neighbors(3, &schema), (4, true, "contract", 2));
        g.insert(5, &links("duplicate.js", "router.get('/items', handler);"));
        assert!(g.neighbors(1, &client).is_empty());
        assert!(g.neighbors(2, &route).is_empty());
    }
}
