//! Rebind changed source rows. A namespace change can affect arbitrarily
//! distant unbound calls, so the fast path requires stable declaration slots.
use super::*;
pub(super) struct Reuse<'a> {
    pub(super) clean: Vec<bool>,
    old: &'a Index,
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
        syms.extend(se[start..].iter().take_while(|e| e.from < file.sym_end).cloned());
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
    for (i, (file, prev)) in index.files.iter().zip(&old.files).enumerate() {
        if file.path != prev.path || file.sym_start != prev.sym_start || file.sym_end != prev.sym_end {
            return false;
        }
        let unchanged = file.digest == prev.digest;
        clean.push(unchanged);
        if unchanged {
            continue;
        }
        if file.lang.is_none() || old.forwards.get(i) != Some(&forwarding(facts[i])) {
            return false;
        }
        for id in index.file_symbols(i as u32) {
            let a = &index.symbols[id];
            let b = &old.symbols[id];
            if a.name != b.name || a.owner != b.owner || a.parent != b.parent || a.kind != b.kind || a.arity != b.arity {
                return false;
            }
        }
    }
    let count = clean.iter().filter(|&&c| c).count();
    if count == 0 {
        return false;
    }
    index.stats.reused_graph_rows = count;
    link_rows(index, facts, Some(Reuse { clean, old }));
    true
}

impl Reuse<'_> {
    pub(super) fn same_topology(&self, syms: &[SymEdge], files: &[FileEdge]) -> bool {
        let (se, fe) = self.old.broad.as_ref().map(|(a, b)| (a, b)).unwrap_or((&self.old.sym_edges, &self.old.file_edges));
        files.len() == fe.len()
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
        assert_eq!(invalid.stats.relinked_graph_rows, 3);
        assert_eq!(invalid.stats.reused_graph_rows, 0);
    }
}
