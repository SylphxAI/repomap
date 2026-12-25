//! Linking: import resolution, call resolution, file graph, PageRank and
//! Louvain communities.

#![forbid(unsafe_code)]

use crate::kernels;

mod aliases;
mod bindings;
mod communities;
pub(crate) mod delta;
mod edit;
pub use edit::{GraphEditor, GraphView};
pub mod go_tests;
mod interfaces;
pub mod oracle;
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
    let (broad, files) = edges(index, facts, &imports, 0..n, Pass::Broad, reuse.as_ref());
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
            let w = f32::from_bits(kernels::symbol_weight(from_file.into(), to_file.into()) as u32);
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
        let (symbols, files) = edges(index, facts, &imports, 0..n, Pass::Refine(&broad, &index.file_edges), reuse.as_ref());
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

enum Pass<'a> {
    Broad,
    Refine(&'a [SymEdge], &'a [FileEdge]),
}
fn edges(
    index: &Index,
    facts: &[&FileFacts],
    imports: &[bindings::Imports],
    rows: std::ops::Range<usize>,
    pass: Pass<'_>,
    reuse: Option<&delta::Reuse<'_>>,
) -> (Vec<SymEdge>, Vec<FileEdge>) {
    let n = index.files.len();
    let refinement = match pass {
        Pass::Broad => None,
        _ => Some(interfaces::Interfaces::new(index, facts)),
    };
    let mut prior = match pass {
        Pass::Refine(s, f) => Some((s, f)),
        _ => None,
    };
    let mut sym_edges = Vec::with_capacity(prior.map_or(0, |p| p.0.len()));
    let mut file_edges = Vec::with_capacity(prior.map_or(0, |p| p.1.len()));
    let mut imported = vec![false; n];
    let mut calls = vec![0u32; n];
    let mut scratch = CallScratch::default();
    let mut targets = Vec::new();
    for i in rows {
        let f = facts[i];
        let sources = &imports[i];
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
        targets.extend(sources.files.iter().copied().filter(|&to| !std::mem::replace(&mut imported[to as usize], true)));
        scratch.link(
            index,
            i,
            f,
            sources,
            refinement.as_ref(),
            |j| Some((facts[j].lang, facts[j].reexports.as_slice(), &imports[j])),
            |j| imported[j],
            |to_file| {
                if calls[to_file] == 0 && !imported[to_file] {
                    targets.push(to_file as u32);
                }
                calls[to_file] += 1;
            },
            &mut sym_edges,
        );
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

#[derive(Default)]
struct CallScratch {
    seen: HashSet<(u32, u32)>,
    cands: Vec<u32>,
}

impl CallScratch {
    // allow-reason: Static dispatch keeps dense array lookups in the full linker and lets
    // a held editor resolve just one row without repository-sized scratch.
    #[allow(clippy::too_many_arguments)]
    fn link<'a>(
        &mut self,
        index: &Index,
        i: usize,
        f: &'a FileFacts,
        sources: &'a bindings::Imports,
        refinement: Option<&interfaces::Interfaces<'_>>,
        lookup: impl Fn(usize) -> Option<(Option<Lang>, &'a [crate::parse::ExportFact], &'a bindings::Imports)>,
        imported: impl Fn(usize) -> bool,
        mut record: impl FnMut(usize),
        sym_edges: &mut Vec<SymEdge>,
    ) {
        let Self { seen, cands } = self;
        let entry = &index.files[i];
        let base = entry.sym_start;
        let dir = parent_dir(&entry.path);
        let same_package = matches!(
            entry.lang,
            Some(Lang::Go) | Some(Lang::Java) | Some(Lang::CSharp) | Some(Lang::Rust) | Some(Lang::Kotlin) | Some(Lang::Swift)
        );
        seen.clear();
        let mut hints = f.bindings.iter().peekable();
        for (id, c) in f.calls.iter().enumerate() {
            let hint = if refinement.is_some() { hints.next_if(|hint| hint.call as usize == id) } else { None };
            let (name, bound) = match hint {
                Some(binding) => {
                    let Some(slot) = binding.import else { continue };
                    let files = sources.files_for(slot);
                    // A Python from-import may name a class with methods.
                    // Only prefer a submodule when it exists in the index.
                    if binding.submodule && c.member && files.is_empty() {
                        (c.name.as_str(), None)
                    } else {
                        let (name, files) = bindings::resolve_reexport(&lookup, files, binding.rename.as_deref().unwrap_or(&c.name));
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
                let visible =
                    bound.is_none_or(|files| sym.parent.is_none() && sym.owner.is_none() && files.binary_search(&sym.file).is_ok());
                kernels::call_target(
                    (Some(*s) == caller).into(),
                    visible.into(),
                    c.heritage.into(),
                    sym.kind.is_container().into(),
                    sym.kind.is_callable().into(),
                    matches!(sym.kind, crate::parse::Kind::Class | crate::parse::Kind::Struct).into(),
                ) == 1
            };
            cands.clear();
            cands.extend(ids.iter().copied().filter(ok));
            if cands.is_empty() {
                continue;
            }
            if let Some(methods) = refinement {
                methods.refine(index, i, c, bound.is_none(), cands, &imported);
            }
            if bound.is_none() {
                choose_target(index, i as u32, caller, c, cands, &imported, dir, same_package);
            }
            for &to in cands.iter().take(3) {
                let to_file = index.symbols[to as usize].file as usize;
                if to_file != i {
                    record(to_file);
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
    }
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
    imported: impl Fn(usize) -> bool,
    dir: &str,
    same_package: bool,
) {
    let (mode, owner) = match (c.member, c.qual.as_deref().unwrap_or("")) {
        (false, _) => (0, None),
        (true, "") => (1, None),
        (true, "this" | "self" | "Self" | "cls" | "super" | "me") => (3, caller.and_then(|s| index.symbols[s as usize].owner.as_deref())),
        (true, qual) => (2, Some(qual)),
    };
    // Stable in-place argmax: a better tier supersedes the entire prefix.
    let count = cands.len();
    let (mut best, mut kept) = (0, 0);
    for i in 0..count {
        let id = cands[i];
        let sym = &index.symbols[id as usize];
        let source = sym.file as usize;
        let nearby = !c.member && count > 1 && parent_dir(&index.files[source].path) == dir;
        let tier = kernels::target_tier(
            mode,
            (sym.owner.as_deref() == owner).into(),
            (sym.file == file).into(),
            imported(source).into(),
            nearby.into(),
            count as u64,
        );
        if tier > best {
            best = tier;
            kept = 0;
        }
        if tier == best {
            cands[kept] = id;
            kept += 1;
        }
    }
    // Only the unbound member tier needs the generic-name lookup.
    let generic = best == 2 && GENERIC_METHODS.contains(&c.name.as_str());
    let accept = kernels::accept_targets(best, kept as u64, mode, same_package.into(), c.name.len() as u64, generic.into());
    cands.truncate(if accept == 1 { kept } else { 0 });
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

// Multiply by 0.85f32 (14260634 / 2^24), rounding the 48-bit product
// once to nearest, ties to even. Rank mass has a positive teleport floor.
// Keep IEEE propagation for exceptional public inputs (e.g. zero-weight edges).
fn damp(rank: f32) -> f32 {
    let bits = u64::from(rank.to_bits());
    if !(0x01000000..0x7f800000).contains(&bits) {
        return 0.85 * rank;
    }
    f32::from_bits(kernels::damp_bits(bits, kernels::damp_product(bits)) as u32)
}

/// Compute file centrality with weighted PageRank. Each dependency receives a
/// share of its caller's rank proportional to the edge weight. Files without
/// outgoing edges redistribute their weight uniformly, as does teleportation.
pub fn pagerank(n: usize, edges: &[FileEdge]) -> Vec<f32> {
    if n == 0 {
        return Vec::new();
    }
    let mut damped = vec![0f32; n];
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
            } else {
                damped[i] = damp(rank[i]);
            }
        }
        for e in edges {
            let f = e.from as usize;
            next[e.to as usize] += damped[f] * e.weight() / out_w[f];
        }
        let base = (1.0 - 0.85f32) / n as f32 + damp(dangling) / n as f32;
        let mut delta = 0f32;
        for i in 0..n {
            let v = next[i] + base;
            delta += (v - rank[i]).abs();
            rank[i] = v;
        }
        if kernels::converged(delta.to_bits().into()) == 1 {
            break;
        }
    }
    // Normalise so the top file is 1.0.
    // Unsigned order agrees with nonnegative IEEE order. Like f32::max,
    // ignore NaNs produced by zero-weight edges.
    let max =
        rank.iter().copied().filter(|x| !x.is_nan()).map(|v| u64::from(v.to_bits())).fold(1e-12f32.to_bits().into(), kernels::max_rank);
    for r in &mut rank {
        *r /= f32::from_bits(max as u32);
    }
    rank
}

#[cfg(test)]
mod tests;

/// Test bridge keeping the resolver private in normal builds.
#[cfg(feature = "lean-oracle")]
#[doc(hidden)]
pub fn resolve_relative_js(index: &Index, spec: &str) -> Vec<u32> {
    resolver::Resolver::new(index).resolve(0, Lang::TypeScript, spec)
}
