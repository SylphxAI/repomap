//! Linking: import resolution, call resolution, file graph, PageRank and
//! Louvain communities.

mod communities;
mod resolver;
pub use communities::*;

use crate::index::{Community, EdgeKind, FileEdge, Index, SymEdge};
use crate::lang::Lang;
use crate::parse::FileFacts;
use std::collections::{HashMap, HashSet};

pub fn link(index: &mut Index, facts: &[&FileFacts]) {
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
    let mut imports: Vec<Vec<u32>> = vec![Vec::new(); n];
    for (i, f) in facts.iter().enumerate() {
        let Some(lang) = index.files[i].lang else { continue };
        let mut set: Vec<u32> = Vec::new();
        for spec in &f.imports {
            for t in resolver.resolve(i as u32, lang, spec) {
                if t != i as u32 && !set.contains(&t) {
                    set.push(t);
                }
            }
        }
        imports[i] = set;
    }

    lap("imports");
    // 2. Calls -> symbol edges.
    let mut sym_edges: Vec<SymEdge> = Vec::new();
    let mut file_calls: HashMap<(u32, u32), u32> = HashMap::new();
    for (i, f) in facts.iter().enumerate() {
        if f.calls.is_empty() {
            continue;
        }
        let entry = &index.files[i];
        let base = entry.sym_start;
        let imported: HashSet<u32> = imports[i].iter().copied().collect();
        let dir = parent_dir(&entry.path);
        let same_package = matches!(
            entry.lang,
            Some(Lang::Go) | Some(Lang::Java) | Some(Lang::CSharp) | Some(Lang::Rust) | Some(Lang::Kotlin) | Some(Lang::Swift)
        );
        let mut seen: HashSet<(Option<u32>, u32)> = HashSet::new();
        for c in &f.calls {
            let Some(cands) = index.by_name.get(&c.name) else { continue };
            if cands.len() > 400 {
                continue;
            }
            let caller = c.from.map(|s| s + base);
            let ok = |s: &u32| {
                let sym = &index.symbols[*s as usize];
                if Some(*s) == caller {
                    return false;
                }
                if c.heritage {
                    sym.kind.is_container()
                } else {
                    sym.kind.is_callable() || matches!(sym.kind, crate::parse::Kind::Class | crate::parse::Kind::Struct)
                }
            };
            let cands: Vec<u32> = cands.iter().copied().filter(ok).collect();
            if cands.is_empty() {
                continue;
            }
            let chosen = choose_target(index, i as u32, caller, c, cands, &imported, dir, same_package);
            for to in chosen.into_iter().take(3) {
                let to_file = index.symbols[to as usize].file;
                if to_file != i as u32 {
                    *file_calls.entry((i as u32, to_file)).or_insert(0) += 1;
                }
                if let Some(from) = caller {
                    if seen.insert((Some(from), to)) {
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
    }

    lap("calls");
    // 3. Aggregate file edges.
    let mut agg: HashMap<(u32, u32), FileEdge> = HashMap::new();
    for (i, list) in imports.iter().enumerate() {
        for &t in list {
            agg.entry((i as u32, t)).or_insert(FileEdge { from: i as u32, to: t, imports: 0, calls: 0 }).imports += 1;
        }
    }
    for ((a, b), cnt) in file_calls {
        agg.entry((a, b)).or_insert(FileEdge { from: a, to: b, imports: 0, calls: 0 }).calls += cnt;
    }
    let mut file_edges: Vec<FileEdge> = agg.into_values().collect();
    file_edges.sort_by_key(|e| (e.from, e.to));

    let ns = index.symbols.len();
    let mut sym_out = vec![Vec::new(); ns];
    let mut sym_in = vec![Vec::new(); ns];
    for (k, e) in sym_edges.iter().enumerate() {
        sym_out[e.from as usize].push(k as u32);
        sym_in[e.to as usize].push(k as u32);
    }
    let mut file_out = vec![Vec::new(); n];
    let mut file_in = vec![Vec::new(); n];
    for (k, e) in file_edges.iter().enumerate() {
        file_out[e.from as usize].push(k as u32);
        file_in[e.to as usize].push(k as u32);
    }

    lap("aggregate");
    let file_rank = pagerank(n, &file_edges);
    let mut sym_rank = vec![0f32; ns];
    for e in &sym_edges {
        let from_file = index.symbols[e.from as usize].file;
        let to_file = index.symbols[e.to as usize].file;
        let w = if from_file == to_file { 0.2 } else { 1.0 };
        sym_rank[e.to as usize] += w * (file_rank[from_file as usize] + 1.0 / n.max(1) as f32);
    }
    for s in 0..ns {
        sym_rank[s] += file_rank[index.symbols[s].file as usize] * 0.05;
    }

    index.sym_edges = sym_edges;
    index.sym_out = sym_out;
    index.sym_in = sym_in;
    index.file_edges = file_edges;
    index.file_out = file_out;
    index.file_in = file_in;
    index.file_rank = file_rank;
    index.sym_rank = sym_rank;
    lap("rank");
    let (community, communities) = communities::communities(index);
    lap("communities");
    index.community = community;
    index.communities = communities;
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

// allow-reason: private call-resolution helper; every argument is a distinct input of the choice.
#[allow(clippy::too_many_arguments)]
fn choose_target(
    index: &Index,
    file: u32,
    caller: Option<u32>,
    c: &crate::parse::CallFact,
    cands: Vec<u32>,
    imported: &HashSet<u32>,
    dir: &str,
    same_package: bool,
) -> Vec<u32> {
    let sym = |s: &u32| &index.symbols[*s as usize];
    let local: Vec<u32> = cands.iter().copied().filter(|s| sym(s).file == file).collect();
    if c.member {
        let qual = c.qual.as_deref().unwrap_or("");
        if matches!(qual, "this" | "self" | "Self" | "cls" | "super" | "me") {
            let owner = caller.and_then(|s| index.symbols[s as usize].owner.clone());
            let owned: Vec<u32> = local.iter().copied().filter(|s| sym(s).owner == owner).collect();
            return if owned.is_empty() { local } else { owned };
        }
        if !qual.is_empty() {
            let by_owner: Vec<u32> = cands.iter().copied().filter(|s| sym(s).owner.as_deref() == Some(qual)).collect();
            if !by_owner.is_empty() {
                let near: Vec<u32> = by_owner.iter().copied().filter(|s| sym(s).file == file || imported.contains(&sym(s).file)).collect();
                return if near.is_empty() { by_owner } else { near };
            }
        }
        if !local.is_empty() {
            return local;
        }
        let via_import: Vec<u32> = cands.iter().copied().filter(|s| imported.contains(&sym(s).file)).collect();
        if !via_import.is_empty() && via_import.len() <= 3 {
            return via_import;
        }
        if cands.len() == 1 && c.name.len() >= 4 && !GENERIC_METHODS.contains(&c.name.as_str()) {
            return cands;
        }
        return Vec::new();
    }
    if !local.is_empty() {
        return local;
    }
    let via_import: Vec<u32> = cands.iter().copied().filter(|s| imported.contains(&sym(s).file)).collect();
    if !via_import.is_empty() {
        return via_import;
    }
    if cands.len() == 1 {
        return cands;
    }
    let same_dir: Vec<u32> = cands.iter().copied().filter(|s| parent_dir(&index.files[sym(s).file as usize].path) == dir).collect();
    if same_dir.len() == 1 || (same_package && !same_dir.is_empty() && same_dir.len() <= 3) {
        same_dir
    } else {
        Vec::new()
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

fn strip_ext(path: &str) -> &str {
    let name_start = path.rfind('/').map_or(0, |i| i + 1);
    match path[name_start..].find('.') {
        Some(i) => &path[..name_start + i],
        None => path,
    }
}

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
    for _ in 0..40 {
        let mut next = vec![0f32; n];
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
    rank.iter().map(|r| r / max).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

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
