//! Linking: import resolution, call resolution, file graph, PageRank and
//! Louvain communities.

mod aliases;
mod bindings;
mod communities;
pub(crate) mod delta;
mod resolver;
pub use communities::*;

use crate::index::{Community, EdgeKind, FileEdge, Index, SymEdge};
use crate::lang::Lang;
use crate::parse::FileFacts;
use std::collections::{HashMap, HashSet};

pub fn link(index: &mut Index, facts: &[&FileFacts]) {
    link_rows(index, facts, None);
}
fn link_rows(index: &mut Index, facts: &[&FileFacts], reuse: Option<delta::Reuse<'_>>) {
    index.stats.relinked_graph_rows = facts.len() - index.stats.reused_graph_rows;
    index.forwards = facts.iter().map(|f| delta::forwarding(f)).collect();
    let trace = std::env::var_os("REPOMAP_TRACE").is_some();
    let t = std::time::Instant::now();
    let lap = |what: &str| {
        if trace {
            eprintln!("[repomap] {what}: {} ms", t.elapsed().as_millis());
        }
    };
    let resolver = resolver::Resolver::new(index);
    lap("resolver");
    let n = index.files.len();

    // 1. Imports -> file edges.
    let lexical = bindings::enabled();
    let mut imports = Vec::with_capacity(n);
    for (i, f) in facts.iter().enumerate() {
        if reuse.as_ref().is_some_and(|d| d.clean[i]) && f.reexports.is_empty() {
            imports.push(bindings::Imports::default());
        } else {
            imports.push(bindings::Imports::resolve(&resolver, i as u32, f, lexical));
        }
    }
    drop(resolver);

    lap("imports");
    // Keep the established name-based centrality and communities independent
    // of lexical filtering. A shadowed callback is evidence against a CALLS
    // edge, but changes to that scope must not reorder unrelated search hits.
    let (broad, files) = edges(index, facts, &imports, None, reuse.as_ref());
    set_file_edges(index, files);
    lap("calls");
    let ns = index.symbols.len();
    if let Some(d) = reuse.as_ref().filter(|d| d.same_topology(&broad, &index.file_edges)) {
        d.restore_ranking(index);
    } else {
        let file_rank = pagerank(n, &index.file_edges);
        let mut sym_rank = vec![0f32; ns];
        for e in &broad {
            let from_file = index.symbols[e.from as usize].file;
            let to_file = index.symbols[e.to as usize].file;
            let w = if from_file == to_file { 0.2 } else { 1.0 };
            sym_rank[e.to as usize] += w * (file_rank[from_file as usize] + 1.0 / n.max(1) as f32);
        }
        for s in 0..ns {
            sym_rank[s] += file_rank[index.symbols[s].file as usize] * 0.05;
        }

        index.file_rank = file_rank;
        index.sym_rank = sym_rank;
        lap("rank");
        (index.community, index.communities) = communities::communities(index);
    }
    lap("communities");

    // Expose only the refined edges to graph consumers. Reuse unaffected
    // source rows verbatim. Retain the initial edges to detect rank changes.
    let sym_edges = if lexical && facts.iter().any(|f| bindings::refines(index, f)) {
        let (symbols, files) = edges(index, facts, &imports, Some((&broad, &index.file_edges)), reuse.as_ref());
        let coarse = std::mem::take(&mut index.file_edges);
        index.broad = Some((broad, coarse));
        set_file_edges(index, files);
        symbols
    } else {
        broad
    };
    index.sym_out = vec![Vec::new(); ns];
    index.sym_in = vec![Vec::new(); ns];
    for (k, e) in sym_edges.iter().enumerate() {
        index.sym_out[e.from as usize].push(k as u32);
        index.sym_in[e.to as usize].push(k as u32);
    }
    index.sym_edges = sym_edges;
    lap("bindings");
}

fn set_file_edges(index: &mut Index, file_edges: Vec<FileEdge>) {
    let n = index.files.len();
    index.file_out.resize_with(n, Vec::new);
    index.file_in.resize_with(n, Vec::new);
    for row in index.file_out.iter_mut().chain(&mut index.file_in) {
        row.clear();
    }
    for (k, e) in file_edges.iter().enumerate() {
        index.file_out[e.from as usize].push(k as u32);
        index.file_in[e.to as usize].push(k as u32);
    }
    index.file_edges = file_edges;
}

fn edges(
    index: &Index,
    facts: &[&FileFacts],
    imports: &[bindings::Imports],
    mut prior: Option<(&[SymEdge], &[FileEdge])>,
    reuse: Option<&delta::Reuse<'_>>,
) -> (Vec<SymEdge>, Vec<FileEdge>) {
    let n = index.files.len();
    // 2. Resolve calls and aggregate one row of file edges at a time. File ids
    // are dense, so a reusable row replaces two graph-wide hash tables. Only
    // the touched destinations are sorted and reset for each source.
    let mut sym_edges = Vec::with_capacity(prior.map_or(0, |p| p.0.len()));
    let mut file_edges = Vec::with_capacity(prior.map_or(0, |p| p.1.len()));
    let mut imported = vec![false; n];
    let mut calls = vec![0u32; n];
    let mut seen = HashSet::new();
    let mut cands = Vec::new();
    let mut targets = Vec::new();
    for (i, (f, sources)) in facts.iter().zip(imports).enumerate() {
        if let Some((syms, files)) = &mut prior {
            let ns = syms.partition_point(|e| index.symbols[e.from as usize].file as usize <= i);
            let nf = files.partition_point(|e| e.from as usize <= i);
            let (src_syms, rest) = syms.split_at(ns);
            *syms = rest;
            let (src_files, rest) = files.split_at(nf);
            *files = rest;
            if !bindings::refines(index, f) {
                sym_edges.extend_from_slice(src_syms);
                file_edges.extend_from_slice(src_files);
                continue;
            }
        }
        if let Some(old) = reuse.filter(|d| d.clean[i]) {
            old.copy_row(i, prior.is_some(), &mut sym_edges, &mut file_edges);
            continue;
        }
        let entry = &index.files[i];
        let base = entry.sym_start;
        targets.extend(sources.files.iter().copied().filter(|&to| !std::mem::replace(&mut imported[to as usize], true)));
        let dir = parent_dir(&entry.path);
        let same_package = matches!(
            entry.lang,
            Some(Lang::Go) | Some(Lang::Java) | Some(Lang::CSharp) | Some(Lang::Rust) | Some(Lang::Kotlin) | Some(Lang::Swift)
        );
        seen.clear();
        let mut hints = f.bindings.iter().peekable();
        for (id, c) in f.calls.iter().enumerate() {
            let hint = if prior.is_some() { hints.next_if(|hint| hint.call as usize == id) } else { None };
            let (name, bound) = match hint {
                Some(binding) => {
                    let Some(slot) = binding.import else { continue };
                    let files = sources.files_for(slot);
                    // A Python from-import may name a class with methods.
                    // Only prefer a submodule when it exists in the index.
                    if binding.submodule && c.member && files.is_empty() {
                        (c.name.as_str(), None)
                    } else {
                        let (name, files) = bindings::resolve_reexport(facts, imports, files, binding.rename.as_deref().unwrap_or(&c.name));
                        (name, Some(files))
                    }
                }
                None => (c.name.as_str(), None),
            };
            let Some(ids) = index.by_name.get(name) else { continue };
            if ids.len() > 400 && bound.is_none() {
                continue;
            }
            let caller = c.from.map(|s| s + base);
            let ok = |s: &u32| {
                let sym = &index.symbols[*s as usize];
                if bound.is_some_and(|files| sym.parent.is_some() || sym.owner.is_some() || files.binary_search(&sym.file).is_err()) {
                    return false;
                }
                if Some(*s) == caller {
                    return false;
                }
                if c.heritage {
                    sym.kind.is_container()
                } else {
                    sym.kind.is_callable() || matches!(sym.kind, crate::parse::Kind::Class | crate::parse::Kind::Struct)
                }
            };
            cands.clear();
            cands.extend(ids.iter().copied().filter(ok));
            if cands.is_empty() {
                continue;
            }
            if let Some(ty) = c.receiver_type.as_deref().filter(|_| prior.is_some() && bound.is_none()) {
                prefer(&mut cands, |s| {
                    let symbol = &index.symbols[*s as usize];
                    let target = symbol.file as usize;
                    let visible = target == i || imported[target] || (same_package && parent_dir(&index.files[target].path) == dir);
                    visible && index.files[target].lang == entry.lang && symbol.owner.as_deref() == Some(ty)
                });
            }
            // A fixed argument count can distinguish overloads. If a
            // definition has defaults, splats or unknown form, retain it.
            if let Some(n) = c.arity.filter(|_| prior.is_some() && cands.len() > 1) {
                let arity = |s: &u32| index.symbols[*s as usize].arity;
                if cands.iter().any(|s| arity(s) == Some(n)) {
                    cands.retain(|s| arity(s).is_none_or(|v| v == n));
                }
            }
            if bound.is_none() {
                choose_target(index, i as u32, caller, c, &mut cands, &imported, dir, same_package);
            }
            for &to in cands.iter().take(3) {
                let to_file = index.symbols[to as usize].file as usize;
                if to_file != i {
                    if calls[to_file] == 0 && !imported[to_file] {
                        targets.push(to_file as u32);
                    }
                    calls[to_file] += 1;
                }
                if let Some(from) = caller {
                    if seen.insert((from, to)) {
                        sym_edges.push(SymEdge {
                            from,
                            to,
                            kind: if c.heritage { EdgeKind::Extends } else { EdgeKind::Calls },
                            line: c.line,
                        });
                    }
                }
            }
        }
        targets.sort_unstable();
        file_edges.extend(targets.drain(..).map(|to| FileEdge {
            from: i as u32,
            to,
            imports: u32::from(std::mem::take(&mut imported[to as usize])),
            calls: std::mem::take(&mut calls[to as usize]),
        }));
    }
    (sym_edges, file_edges)
}

/// Method names too generic to resolve by global uniqueness alone.
const GENERIC_METHODS: &[&str] = &[
    "get", "set", "has", "add", "delete", "remove", "push", "pop", "map", "filter", "reduce", "find", "some", "every", "join", "split",
    "slice", "concat", "includes", "keys", "values", "entries", "then", "catch", "on", "off", "emit", "send", "write", "read", "close",
    "open", "start", "stop", "run", "call", "apply", "bind", "update", "clear", "next", "len", "iter", "unwrap", "expect", "clone", "into",
    "from", "new", "default", "append", "extend", "insert", "items", "format", "log", "error", "warn", "info", "debug", "init", "create",
    "load", "save", "parse", "render", "handle", "process", "execute", "build", "equals", "size", "length", "contains", "copy", "reset",
    "flush", "wait", "lock", "use", "each", "list", "sort", "test", "exec", "query", "fetch", "post", "put", "patch", "match", "replace",
    "trim", "lower", "upper",
];

/// Keep the preferred subset in the caller's scratch buffer when nonempty.
/// Stable order matters because only the first three matches become edges.
fn prefer(cands: &mut Vec<u32>, matches: impl Fn(&u32) -> bool) -> bool {
    if !cands.iter().any(&matches) {
        return false;
    }
    cands.retain(matches);
    true
}

// allow-reason: private call-resolution helper; every argument is a distinct input of the choice.
#[allow(clippy::too_many_arguments)]
fn choose_target(
    index: &Index,
    file: u32,
    caller: Option<u32>,
    c: &crate::parse::CallFact,
    cands: &mut Vec<u32>,
    imported: &[bool],
    dir: &str,
    same_package: bool,
) {
    let sym = |s: &u32| &index.symbols[*s as usize];
    let local = |s: &u32| sym(s).file == file;
    let via_import = |s: &u32| imported[sym(s).file as usize];
    if c.member {
        let qual = c.qual.as_deref().unwrap_or("");
        if matches!(qual, "this" | "self" | "Self" | "cls" | "super" | "me") {
            let owner = caller.and_then(|s| index.symbols[s as usize].owner.as_deref());
            cands.retain(local);
            prefer(cands, |s| sym(s).owner.as_deref() == owner);
            return;
        }
        if !qual.is_empty() && prefer(cands, |s| sym(s).owner.as_deref() == Some(qual)) {
            prefer(cands, |s| local(s) || via_import(s));
            return;
        }
    }
    if prefer(cands, local) {
        return;
    }
    if prefer(cands, via_import) {
        if c.member && cands.len() > 3 {
            cands.clear();
        }
        return;
    }
    if c.member {
        if cands.len() != 1 || c.name.len() < 4 || GENERIC_METHODS.contains(&c.name.as_str()) {
            cands.clear();
        }
    } else if cands.len() > 1 {
        cands.retain(|s| parent_dir(&index.files[sym(s).file as usize].path) == dir);
        let limit = if same_package { 3 } else { 1 };
        if cands.len() > limit {
            cands.clear();
        }
    }
}

pub fn parent_dir(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(d, _)| d)
}

fn normalize(path: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            s => out.push(s),
        }
    }
    out.join("/")
}

fn join(dir: &str, rel: &str) -> String {
    if dir.is_empty() {
        normalize(rel)
    } else {
        normalize(&format!("{dir}/{rel}"))
    }
}

mod stem;
use stem::strip_ext;

fn common_prefix(a: &str, b: &str) -> usize {
    a.split('/').zip(b.split('/')).take_while(|(x, y)| x == y).count()
}

fn pick_closest(index: &Index, from: u32, cands: &[u32]) -> Option<u32> {
    let p = &index.files[from as usize].path;
    cands.iter().copied().max_by_key(|c| common_prefix(p, &index.files[*c as usize].path))
}

/// Compute file centrality with weighted PageRank. Each dependency receives a
/// share of its caller's rank proportional to the edge weight. Files without
/// outgoing edges redistribute their weight uniformly, as does teleportation.
pub fn pagerank(n: usize, edges: &[FileEdge]) -> Vec<f32> {
    if n == 0 {
        return Vec::new();
    }
    let d = 0.85f32;
    let mut out_w = vec![0f32; n];
    for e in edges {
        out_w[e.from as usize] += e.weight();
    }
    let mut rank = vec![1.0 / n as f32; n];
    let mut next = vec![0f32; n];
    for _ in 0..40 {
        next.fill(0.0);
        let mut dangling = 0f32;
        for i in 0..n {
            if out_w[i] == 0.0 {
                dangling += rank[i];
            }
        }
        for e in edges {
            let f = e.from as usize;
            next[e.to as usize] += d * rank[f] * e.weight() / out_w[f];
        }
        let base = (1.0 - d) / n as f32 + d * dangling / n as f32;
        let mut delta = 0f32;
        for i in 0..n {
            let v = next[i] + base;
            delta += (v - rank[i]).abs();
            rank[i] = v;
        }
        if delta < 1e-6 {
            break;
        }
    }
    // Normalise so the top file is 1.0.
    let max = rank.iter().cloned().fold(0f32, f32::max).max(1e-12);
    for r in &mut rank {
        *r /= max;
    }
    rank
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edge_rows_count_each_call_but_only_one_import_and_one_symbol_link() {
        let root = tempfile::tempdir().unwrap();
        for (name, text) in [
            ("a.ts", "import { task } from './z';\nimport './z.ts';\nfunction first() {\n task();\n task();\n other();\n}"),
            ("b.ts", "function second() { task(); }"),
            ("c.ts", "import './z';"),
            ("y.ts", "export function other() {}"),
            ("z.ts", "export function task() {}"),
        ] {
            std::fs::write(root.path().join(name), text).unwrap();
        }
        let idx = Index::build(root.path(), &crate::BuildOptions { use_cache: false, ..Default::default() }).unwrap();
        let rows: Vec<_> = idx.file_edges.iter().map(|e| (e.from, e.to, e.imports, e.calls)).collect();
        assert_eq!(rows, [(0, 3, 0, 1), (0, 4, 1, 2), (1, 4, 0, 1), (2, 4, 1, 0)]);
        let lines: Vec<_> = idx.sym_edges.iter().map(|e| e.line).collect();
        assert_eq!(lines, [4, 6, 1]);
    }

    #[test]
    fn suppressing_a_shadowed_call_preserves_centrality() {
        let root = tempfile::tempdir().unwrap();
        let build = |arg: &str| {
            std::fs::write(root.path().join("task.py"), "def submit(): pass\n").unwrap();
            let src = format!("from task import submit\ndef start({arg}):\n    submit()\n");
            std::fs::write(root.path().join("run.py"), src).unwrap();
            Index::build(root.path(), &crate::BuildOptions { use_cache: false, ..Default::default() }).unwrap()
        };
        let direct = build("option");
        let shadowed = build("submit");
        assert_eq!(direct.sym_edges.len(), 1);
        assert!(shadowed.sym_edges.is_empty());
        assert_eq!(direct.file_edges[0].calls, 1);
        assert_eq!(shadowed.file_edges[0].calls, 0);
        assert_eq!(direct.file_rank, shadowed.file_rank);
        assert_eq!(direct.sym_rank, shadowed.sym_rank);
        assert_eq!(direct.community, shadowed.community);
    }

    #[test]
    fn member_ambiguity_and_owner_preference_survive_buffer_reuse() {
        let root = tempfile::tempdir().unwrap();
        for name in ["A", "B", "C", "D"] {
            std::fs::write(root.path().join(format!("{name}.ts")), format!("export class {name} {{ action() {{}} }}")).unwrap();
        }
        let src = "import './A'; import './B'; import './C'; import './D';\nfunction run() { obj.action(); }\nfunction explicit() { D.action(); }";
        std::fs::write(root.path().join("start.ts"), src).unwrap();
        let idx = Index::build(root.path(), &crate::BuildOptions { use_cache: false, ..Default::default() }).unwrap();
        let edges: Vec<_> = idx.sym_edges.iter().map(|e| (e.line, idx.symbols[e.to as usize].qualified())).collect();
        assert_eq!(edges, [(3, "D.action".to_owned())]);
    }

    #[test]
    fn louvain_breaks_ties_by_id_and_resets_sparse_rows() {
        // The first node sees 3 before 1, with the same total weight.
        let edges = [(0, 3, 1.0), (0, 1, 0.5), (0, 1, 0.5), (1, 2, 1.0), (2, 3, 1.0), (4, 4, 0.0)];
        assert_eq!(louvain(5, &edges), [0, 0, 1, 1, 2]);
    }

    #[test]
    fn louvain_splits_two_cliques() {
        let mut e = Vec::new();
        for a in 0..4u32 {
            for b in (a + 1)..4 {
                e.push((a, b, 1.0));
                e.push((a + 4, b + 4, 1.0));
            }
        }
        e.push((0, 4, 0.1));
        let c = louvain(8, &e);
        assert_eq!(c[0], c[3]);
        assert_eq!(c[4], c[7]);
        assert_ne!(c[0], c[4]);
    }

    #[test]
    fn pretty_dirs() {
        assert_eq!(pretty_dir("tokio/src/runtime"), "tokio/runtime");
        assert_eq!(pretty_dir("src/flask"), "flask");
        assert_eq!(pretty_dir("src"), "");
    }

    #[test]
    fn normalizes_paths() {
        assert_eq!(join("src/a", "../b/c"), "src/b/c");
        assert_eq!(strip_ext("a/b.test.ts"), "a/b");
    }
}

/// Test bridge keeping the resolver private in normal builds.
#[cfg(feature = "lean-oracle")]
#[doc(hidden)]
pub fn resolve_relative_js(index: &Index, spec: &str) -> Vec<u32> {
    resolver::Resolver::new(index).resolve(0, Lang::TypeScript, spec)
}
