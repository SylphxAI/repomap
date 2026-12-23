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
        if file.path != prev.path || file.lang != prev.lang {
            return false;
        }
        let unchanged = file.digest == prev.digest;
        clean.push(unchanged);
        if unchanged {
            continue;
        }
        // Manifest and project changes can alter import resolution globally.
        if file.lang.is_none() {
            return false;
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
            if a.name != b.name
                || a.owner != b.owner
                || parent(a, file.sym_start) != parent(b, prev.sym_start)
                || a.kind != b.kind
                || a.arity != b.arity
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
            if edge.imports == 0 {
                continue;
            }
            let source = edge.from as usize;
            clean[source] = false;
            if old.forwards[source].is_some() {
                pending.push(source);
            }
        }
    }
}

impl Reuse<'_> {
    pub(super) fn same_topology(&self, syms: &[SymEdge], files: &[FileEdge]) -> bool {
        let (se, fe) = self.old.broad.as_ref().map(|(a, b)| (a, b)).unwrap_or((&self.old.sym_edges, &self.old.file_edges));
        self.renumber.is_none()
            && files.len() == fe.len()
            && syms.len() == se.len()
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
    use std::fs;
    #[test]
    fn overload_changes_reuse_broad_rank_and_rebind_only_the_caller() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let source = root.join("Example.java");
        let change = |args: &str| {
            fs::write(
                &source,
                format!("class Example {{ void draw(int x){{}} void draw(int x,int y){{}} void invoke(){{draw({args});}} }}"),
            )
            .unwrap();
        };
        fs::write(root.join("Unrelated.java"), "class Unrelated {}").unwrap();
        let opts = BuildOptions { use_cache: false, ..Default::default() };
        let targets = |index: &Index| {
            index
                .sym_edges
                .iter()
                .filter(|e| index.symbols[e.from as usize].name == "invoke")
                .map(|e| index.symbols[e.to as usize].arity)
                .collect::<Vec<_>>()
        };
        change("1");
        let first = Index::build(root, &opts).unwrap();
        assert_eq!(targets(&first), [Some(1)]);
        change("1, 2");
        let delta = Index::refresh(root, &opts, Some(&first)).unwrap();
        let clean = Index::build(root, &opts).unwrap();
        assert_eq!(targets(&delta), [Some(2)]);
        assert_eq!(targets(&delta), targets(&clean));
        assert_eq!(delta.stats.relinked_graph_rows, 1);
        assert!(delta.stats.reused_ranking);
        assert_eq!(first.sym_rank, clean.sym_rank);
        assert_eq!(delta.sym_rank, clean.sym_rank);
    }

    #[test]
    fn incremental_rows_equal_full_link_after_call_edits() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let src = root.join("entry.py");
        fs::write(root.join("helpers.py"), "def left(): pass\ndef right(): pass\n").unwrap();
        fs::write(root.join("client.py"), "from entry import start\ndef run(): start()\n").unwrap();
        let change = |body: &str| fs::write(&src, format!("from helpers import left, right\ndef start():\n    {body}\n")).unwrap();
        change("left()");
        let opts = BuildOptions { use_cache: false, ..Default::default() };
        let mut prior = Index::build(root, &opts).unwrap();
        for (body, reuse) in [("right()", false), ("# line moves\n    right()", true), ("left(); right()", false), ("pass", false)] {
            change(body);
            let delta = Index::refresh(root, &opts, Some(&prior)).unwrap();
            let full = Index::build(root, &opts).unwrap();
            assert_eq!(delta.stats.relinked_graph_rows, 1);
            assert_eq!(delta.stats.reused_graph_rows, 2);
            assert_eq!(delta.stats.reused_ranking, reuse);
            let bytes = |i: &Index| {
                postcard::to_stdvec(&(
                    &i.sym_edges,
                    &i.sym_in,
                    &i.sym_out,
                    &i.file_edges,
                    &i.file_rank,
                    &i.sym_rank,
                    &i.communities,
                    &i.file_in,
                    &i.file_out,
                ))
                .unwrap()
            };
            assert_eq!(bytes(&delta), bytes(&full));
            prior = delta;
        }
        fs::write(src, "def stop(): pass").unwrap();
        let invalid = Index::refresh(root, &opts, Some(&prior)).unwrap();
        assert_eq!(invalid.stats.relinked_graph_rows, 2);
        assert_eq!(invalid.stats.reused_graph_rows, 1);
    }

    fn serialized(i: &Index) -> Vec<u8> {
        postcard::to_stdvec(&(
            &i.broad,
            &i.sym_edges,
            &i.sym_in,
            &i.sym_out,
            &i.file_edges,
            &i.file_in,
            &i.file_out,
            &i.file_rank,
            &i.sym_rank,
            &i.community,
            &i.communities,
        ))
        .unwrap()
    }

    #[test]
    fn edits_rebind_missing_calls_and_remap_unrelated_edges() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let write = |name: &str, src: &str| fs::write(root.join(name), src).unwrap();
        write("a.py", "def existing(x): return x");
        write("b.py", "def waiting(): return fresh(1)");
        write("c.py", "from a import existing as invoke\ndef user(): return invoke(1)");
        write("d.py", "def stable(): return target()");
        write("e.py", "def target(): return 42");
        let opts = BuildOptions { use_cache: false, ..Default::default() };
        let mut old = Index::build(root, &opts).unwrap();
        for (source, count) in [
            ("def existing(x,y): return x+y", 2),
            ("def fresh(x): return x\ndef existing(x,y): return fresh(x)", 3),
            ("def fresh(x): return x", 3),
            ("def existing(x): return x", 3),
        ] {
            write("a.py", source);
            let live = Index::refresh(root, &opts, Some(&old)).unwrap();
            let reference = Index::build(root, &opts).unwrap();
            assert_eq!(serialized(&live), serialized(&reference), "{source}");
            assert_eq!(live.stats.relinked_graph_rows, count, "{source}");
            assert_eq!(live.stats.reused_graph_rows, 5 - count);
            old = live;
        }
    }

    #[test]
    fn transitive_aliases_and_barrel_retargets_match_full_link() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let write = |name: &str, src: &str| fs::write(root.join(name), src).unwrap();
        write("client.ts", "import { api as submit } from './public'; function main(){submit(42)}");
        write("public.ts", "export { schedule as api } from './bridge'");
        write("bridge.ts", "export { build as schedule } from './lib'");
        write("lib.ts", "export function build(x:number){}");
        write("next.ts", "export function build(x:number){}");
        write("island.ts", "export function idle(){}");
        let opts = BuildOptions { use_cache: false, ..Default::default() };
        let mut old = Index::build(root, &opts).unwrap();
        for (path, src, target) in [
            ("lib.ts", "export function rename(x:number){}", None),
            ("lib.ts", "export function build(x:number){}", Some("lib.ts")),
            ("bridge.ts", "export { build as schedule } from './next'", Some("next.ts")),
            ("bridge.ts", "export { schedule } from './public'", None),
            ("bridge.ts", "export { build as schedule } from './lib'", Some("lib.ts")),
        ] {
            write(path, src);
            let live = Index::refresh(root, &opts, Some(&old)).unwrap();
            let reference = Index::build(root, &opts).unwrap();
            assert_eq!(serialized(&live), serialized(&reference), "{src}");
            assert!(live.stats.reused_graph_rows > 0);
            let called = live
                .sym_edges
                .iter()
                .find(|e| live.symbols[e.from as usize].name == "main")
                .map(|e| live.files[live.symbols[e.to as usize].file as usize].path.as_str());
            assert_eq!(called, target, "{src}");
            old = live;
        }
    }
}
