//! Rebind changed declarations and potential callers. An added overload
//! can affect calls with no current edge, so include unbound names too.
use super::*;
pub(super) struct Reuse<'a> {
    pub(super) clean: Vec<bool>,
    old: &'a Index,
    // Only allocated when a declaration insertion or removal shifts global ids.
    renumber: Option<Vec<u32>>,
}

impl Reuse<'_> {
    pub(super) fn copy_row(&self, i: usize, refined: bool, syms: &mut Vec<SymEdge>, files: &mut Vec<FileEdge>) {
        let (se, fe) = if let Some((a, b)) = self.old.broad.as_ref().filter(|_| !refined) {
            (a, b)
        } else {
            (&self.old.sym_edges, &self.old.file_edges)
        };
        let file = &self.old.files[i];
        let start = se.partition_point(|e| e.from < file.sym_start);
        let row = se[start..].iter().take_while(|e| e.from < file.sym_end);
        if let Some(ids) = &self.renumber {
            syms.extend(row.map(|e| SymEdge { from: ids[e.from as usize], to: ids[e.to as usize], ..*e }));
        } else {
            syms.extend(row.cloned());
        }
        let start = fe.partition_point(|e| e.from < i as u32);
        files.extend(fe[start..].iter().take_while(|e| e.from == i as u32).cloned());
    }
}

pub(crate) fn forwarding(f: &FileFacts) -> Option<[u8; 32]> {
    if f.reexports.is_empty() && f.go.is_none() {
        return None;
    }
    use sha2::{Digest, Sha256};
    let bytes = postcard::to_stdvec(&(&f.imports, &f.reexports, &f.go)).expect("forwarding data");
    Some(Sha256::digest(&bytes).into())
}

pub(crate) fn refresh(index: &mut Index, facts: &[&FileFacts], old: &Index) -> bool {
    if index.files.len() != old.files.len() || std::env::var_os("REPOMAP_BINDINGS").is_some() || old.forwards.len() != facts.len() {
        return false;
    }
    let mut clean = Vec::with_capacity(facts.len());
    let mut affected = HashSet::new();
    let mut modules = Vec::new();
    let mut methods = HashSet::new();
    let mut shifted = false;
    for (i, (file, prev)) in index.files.iter().zip(&old.files).enumerate() {
        match kernels::file_delta(
            (file.path == prev.path).into(),
            (file.lang == prev.lang).into(),
            (file.digest == prev.digest).into(),
            file.lang.is_none().into(),
        ) {
            1 => {
                clean.push(true);
                continue;
            }
            2 => clean.push(false),
            // File moves and manifest changes can alter imports globally.
            _ => return false,
        }
        if old.forwards[i] != forwarding(facts[i]) {
            if file.lang == Some(Lang::Go) {
                // Structural conformance can change when another method is
                // added to a type. Invalidate even users without imports.
                methods.insert(parent_dir(&file.path));
            } else {
                modules.push(i);
            }
        }
        let new = index.file_symbols(i as u32);
        let prior = old.file_symbols(i as u32);
        if new.len() != prior.len() {
            shifted = true;
            affected.extend(new.map(|id| index.symbols[id].name.as_str()));
            affected.extend(prior.map(|id| old.symbols[id].name.as_str()));
            continue;
        }
        for (id, before) in new.zip(prior) {
            let a = &index.symbols[id];
            let b = &old.symbols[before];
            let parent = |s: &crate::index::Symbol, base| s.parent.map(|p| p - base);
            if kernels::dirty_declaration(
                (a.name != b.name).into(),
                (a.owner != b.owner).into(),
                (parent(a, file.sym_start) != parent(b, prev.sym_start)).into(),
                (a.kind != b.kind).into(),
                (a.arity != b.arity).into(),
            ) == 1
            {
                affected.extend([a.name.as_str(), b.name.as_str()]);
            }
        }
    }
    if !methods.is_empty() {
        for (i, f) in index.files.iter().enumerate() {
            if f.lang == Some(Lang::Go) && methods.contains(parent_dir(&f.path)) {
                clean[i] = false;
            }
        }
    }
    invalidate_names(facts, affected, &mut clean);
    invalidate_imports(old, modules, &mut clean);
    // Every declaration in a resized file and every possible caller of those
    // declarations is dirty. No copied endpoint can land in that file.
    let renumber = shifted.then(|| {
        let mut ids = vec![u32::MAX; old.symbols.len()];
        for (i, prev) in old.files.iter().enumerate() {
            let next = &index.files[i];
            if prev.sym_end - prev.sym_start == next.sym_end - next.sym_start {
                for (src, dst) in (prev.sym_start..prev.sym_end).zip(next.sym_start..next.sym_end) {
                    ids[src as usize] = dst;
                }
            }
        }
        ids
    });
    if let Some(ids) = &renumber {
        let mut mark = |edge: &SymEdge| {
            if ids[edge.to as usize] == u32::MAX {
                clean[old.symbols[edge.from as usize].file as usize] = false;
            }
        };
        old.sym_edges.iter().for_each(&mut mark);
        if let Some((edges, _)) = &old.broad {
            edges.iter().for_each(mark);
        }
    }
    let count = clean.iter().filter(|&&c| c).count();
    if count == 0 {
        return false;
    }
    index.stats.reused_graph_rows = count;
    link_rows(index, facts, Some(Reuse { clean, old, renumber }));
    true
}

// Follow aliases backwards, including multiple forwarding hops and cycles.
// A name-only overapproximation is safe even for an ambiguous wildcard path.
fn invalidate_names<'a>(facts: &[&'a FileFacts], mut names: HashSet<&'a str>, clean: &mut [bool]) {
    if names.is_empty() {
        return;
    }
    let mut aliases: HashMap<&str, Vec<&str>> = HashMap::new();
    for f in facts {
        for item in &f.reexports {
            if let Some(source) = item.original.as_deref() {
                aliases.entry(source).or_default().push(&item.name);
            }
        }
    }
    let mut pending: Vec<_> = names.iter().copied().collect();
    while let Some(name) = pending.pop() {
        for &alias in aliases.get(name).into_iter().flatten() {
            if names.insert(alias) {
                pending.push(alias);
            }
        }
    }
    for (keep, f) in clean.iter_mut().zip(facts) {
        *keep = *keep
            && !f.calls.iter().any(|c| names.contains(c.name.as_str()))
            && !f.bindings.iter().any(|b| b.rename.as_deref().is_some_and(|s| names.contains(s)));
    }
}

// If a module changes its forwarding rules, the old callers must be
// reconsidered even when no declaration changed. Import edges are recorded
// independently of successful symbol resolution.
fn invalidate_imports(old: &Index, mut pending: Vec<usize>, clean: &mut [bool]) {
    if pending.is_empty() {
        return;
    }
    let mut visited = vec![false; clean.len()];
    while let Some(module) = pending.pop() {
        if std::mem::replace(&mut visited[module], true) {
            continue;
        }
        for &id in &old.file_in[module] {
            let edge = &old.file_edges[id as usize];
            let source = edge.from as usize;
            match kernels::import_delta(edge.imports.into(), old.forwards[source].is_some().into()) {
                0 => continue,
                2 => pending.push(source),
                _ => {}
            }
            clean[source] = false;
        }
    }
}

impl Reuse<'_> {
    pub(super) fn same_topology(&self, syms: &[SymEdge], files: &[FileEdge]) -> bool {
        let (se, fe) = self.old.broad.as_ref().map(|(a, b)| (a, b)).unwrap_or((&self.old.sym_edges, &self.old.file_edges));
        kernels::reuse_rank(self.renumber.is_some().into(), files.len() as u64, fe.len() as u64, syms.len() as u64, se.len() as u64) == 1
            && fe.iter().zip(files).all(|(a, b)| (a.from, a.to, a.imports, a.calls) == (b.from, b.to, b.imports, b.calls))
            && se.iter().zip(syms).all(|(a, b)| (a.from, a.to, a.kind) == (b.from, b.to, b.kind))
    }
    pub(super) fn restore_ranking(&self, index: &mut Index) {
        index.stats.reused_ranking = true;
        index.file_rank.clone_from(&self.old.file_rank);
        index.sym_rank.clone_from(&self.old.sym_rank);
        index.community.clone_from(&self.old.community);
        index.communities.clone_from(&self.old.communities);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BuildOptions;
    use sha2::{Digest, Sha256};
    use std::fs;

    fn seeded() -> impl FnMut(u32) -> u32 {
        let mut x = 0x0146_941au32;
        move |n| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x % n
        }
    }

    // Both SHA-256s captured with the unmodified linker at 146941a. Postcard
    // preserves f32 bits; omit checkout paths, clocks, Git and unordered maps.
    fn graph(i: &Index) -> Vec<u8> {
        let paths = i.files.iter().map(|f| &f.path).collect::<Vec<_>>();
        let symbols = i.symbols.iter().collect::<Vec<_>>();
        let calls = (&i.broad, &i.sym_edges, &i.sym_in, &i.sym_out);
        let files = (&i.file_edges, &i.file_in, &i.file_out);
        postcard::to_stdvec(&(paths, symbols, calls, files, &i.file_rank, &i.sym_rank, &i.community, &i.communities)).unwrap()
    }

    fn called<'a>(index: &'a Index, caller: &str) -> Option<(&'a str, Option<usize>)> {
        let mut calls = index.sym_edges.iter().filter(|e| index.symbols[e.from as usize].name == caller);
        let target = &index.symbols[calls.next()?.to as usize];
        assert!(calls.next().is_none(), "{caller}");
        Some((&index.files[target.file as usize].path, target.arity))
    }

    #[test]
    fn seeded_edits_match_clean_link_and_restore_initial_graph() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let opts = BuildOptions { use_cache: false, ..Default::default() };
        let java =
            |args: &str| format!("class Example {{ void draw(int x){{}} void draw(int x,int y){{}} void invoke(){{draw({args});}} }}");
        let entry = |body: &str| format!("from helpers import left, right\ndef start():\n    {body}\n");
        let existing = "def existing(x): return x";
        let lib = "export function build(x:number){}";
        let bridge = "export { build as schedule } from './lib'";
        for (path, src) in [
            ("Example.java", java("1").as_str()),
            ("a.py", existing),
            ("b.py", "def waiting(): return fresh(1)"),
            ("c.py", "from a import existing as moved\ndef user(): return moved(1)"),
            ("helpers.py", "def left(): pass\ndef right(): pass\n"),
            ("entry.py", entry("left()").as_str()),
            ("run.py", "from entry import start\ndef run(): start()"),
            ("client.ts", "import { api as submit } from './public'; function main(){submit(42)}"),
            ("public.ts", "export { schedule as api } from './bridge'"),
            ("bridge.ts", bridge),
            ("lib.ts", lib),
            ("next.ts", lib),
        ] {
            fs::write(root.join(path), src).unwrap();
        }
        let mut live = Index::build(root, &opts).unwrap();
        let initial = graph(&live);
        let mut sha = Sha256::new();
        sha.update(&initial);
        let mut edit = |old: &mut Index, path: &str, src: &str, rows| {
            fs::write(root.join(path), src).unwrap();
            let next = Index::refresh(root, &opts, Some(old)).unwrap();
            let clean = graph(&Index::build(root, &opts).unwrap());
            assert!(graph(&next) == clean, "delta != clean: {path} {src}");
            assert_eq!(next.stats.relinked_graph_rows, rows, "{path} {src}");
            assert_eq!(next.stats.reused_graph_rows, old.files.len() - rows);
            sha.update(clean);
            *old = next;
        };
        assert_eq!(called(&live, "invoke"), Some(("Example.java", Some(1))));
        let ranks = live.sym_rank.clone();
        edit(&mut live, "Example.java", &java("1,2"), 1);
        assert_eq!(called(&live, "invoke"), Some(("Example.java", Some(2))));
        assert!(live.stats.reused_ranking);
        assert_eq!(live.sym_rank, ranks);
        for (body, reuse) in [("right()", false), ("# moved\n    right()", true), ("left(); right()", false), ("pass", false)] {
            edit(&mut live, "entry.py", &entry(body), 1);
            assert_eq!(live.stats.reused_ranking, reuse);
        }
        edit(&mut live, "entry.py", "def stop(): pass", 2);
        assert_eq!(called(&live, "run"), None);
        edit(&mut live, "entry.py", &entry("left()"), 2);
        for (source, rows, bound) in [
            ("def existing(x,y): return x+y", 2, false),
            ("def fresh(x): return x\ndef existing(x,y): return fresh(x)", 3, true),
            ("def fresh(x): return x", 3, true),
            (existing, 3, false),
        ] {
            edit(&mut live, "a.py", source, rows);
            assert_eq!(called(&live, "waiting").is_some(), bound);
        }
        for (path, src, rows, target) in [
            ("lib.ts", "export function rename(x:number){}", 4, None),
            ("lib.ts", lib, 4, Some("lib.ts")),
            ("bridge.ts", "export { build as schedule } from './next'", 3, Some("next.ts")),
            ("bridge.ts", "export { schedule } from './public'", 3, None),
            ("bridge.ts", bridge, 3, Some("lib.ts")),
        ] {
            edit(&mut live, path, src, rows);
            assert_eq!(called(&live, "main").map(|t| t.0), target);
        }
        let mut pick = seeded();
        for _ in 0..16 {
            let calls = (0..1 + pick(8)).map(|_| ["left()", "right()", "missing()"][pick(3) as usize]).collect::<Vec<_>>();
            edit(&mut live, "entry.py", &entry(&calls.join("; ")), 1);
        }
        edit(&mut live, "entry.py", &entry("left()"), 1);
        edit(&mut live, "Example.java", &java("1"), 1);
        assert!(graph(&live) == initial);
        assert_eq!(format!("{:x}", sha.finalize()), "4aa0e8a07662f9afba34156e513ace2349a1b462c4cb0d74d79eea36a47baed8");
    }

    #[test]
    fn weighted_pagerank_bits() {
        // Every possible significand, at both ends of the normal damping domain.
        if !cfg!(debug_assertions) {
            for exponent in [2, 254] {
                for fraction in 0..1 << 23 {
                    let x = f32::from_bits(exponent << 23 | fraction);
                    assert_eq!(damp(x).to_bits(), (0.85 * x).to_bits());
                }
            }
        }
        let mut pick = seeded();
        let mut sha = Sha256::new();
        for n in 0..=128 {
            // Vary density and skew; include dangling nodes, self-loops and repeated edges.
            let scale = 1 << pick(26);
            let edges = (0..n * pick(13))
                .map(|_| FileEdge { from: pick(n), to: pick(n), imports: pick(4), calls: 1 + pick(scale) })
                .collect::<Vec<_>>();
            sha.update(postcard::to_stdvec(&pagerank(n as usize, &edges)).unwrap());
        }
        assert_eq!(format!("{:x}", sha.finalize()), "25baa72a559ac08edbabe16c29f365deb8d36a6541e5bb739619fd917d2b4659");
    }

    #[test]
    #[cfg(not(debug_assertions))]
    fn live_incremental_p95() {
        use std::time::{Duration, Instant};
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        for n in 0..256 {
            fs::write(root.join(format!("unit{n:03}.py")), format!("def unit{n:03}(): return unit{:03}()", (n + 1) % 256)).unwrap();
        }
        let build = || Index::build(root, &BuildOptions { use_cache: false, ..Default::default() }).unwrap();
        let (mut prev, mut next) = (build(), build());
        assert_eq!(prev.files.len(), 256);
        let parse = |path: &str, src: &str| crate::parse::extract(path, Some(Lang::Python), src);
        let mut rows: Vec<_> = prev.files.iter().map(|f| parse(&f.path, &fs::read_to_string(root.join(&f.path)).unwrap())).collect();
        // Three equal-width edits rotate through two workspaces. Only the digest and
        // call change; declarations and symbol byte ranges are identical.
        let mut times = Vec::new();
        for i in 1..=200 {
            let target = ["unit001", "unit128", "unit255"][i % 3];
            let src = format!("def unit000(): return {target}()");
            let start = Instant::now();
            rows[0] = parse("unit000.py", &src);
            next.files[0].digest = rows[0].digest;
            next.stats = Default::default();
            assert!(refresh(&mut next, &rows.iter().collect::<Vec<_>>(), &prev));
            times.push(start.elapsed());
            assert_eq!(next.stats.reused_graph_rows, 255);
            assert!(!next.stats.reused_ranking);
            assert_eq!(called(&next, "unit000").unwrap().0, format!("{target}.py"));
            std::mem::swap(&mut prev, &mut next);
        }
        times.sort_unstable();
        eprintln!("256-file Python ring, 200 in-memory caller edits (parse + delta + rerank): p50 {:?}, p95 {:?}", times[99], times[189]);
        assert!(times[189] < Duration::from_millis(10));
    }
}
