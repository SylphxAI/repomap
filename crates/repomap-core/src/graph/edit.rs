//! Unsaved changes to an existing file. Only expose graph projections: the
//! base Index's search, rankings and file contents describe a different revision.
use super::*;
use crate::index::Symbol;
use anyhow::{ensure, Context, Result};

/// Held linker for a single editor buffer. Keep the rest of the checkout
/// (including manifests and resolver settings) fixed for its lifetime.
pub struct GraphEditor<'a> {
    index: &'a Index,
    file: u32,
    buffer: crate::parse::BufferTree,
    imports: bindings::Imports,
    imported: HashSet<u32>,
    forwarding: HashMap<usize, (Vec<crate::parse::ExportFact>, bindings::Imports)>,
    go: Vec<(usize, FileFacts)>,
}

/// Exact adjacency and symbol locations after a successful buffer replacement.
/// IDs match the base index. No scores or search results are inherited.
pub struct GraphView<'a> {
    index: &'a Index,
    file: u32,
    symbols: Vec<Symbol>,
    calls: Vec<SymEdge>,
    dependencies: Vec<FileEdge>,
}

impl Index {
    /// Prepare a graph-only editing session for a repository-relative path.
    /// Setup resolves imports and recovers forwarding facts once, not on each edit.
    /// Discard the session and rebuild on other edits or configuration changes.
    pub fn edit_graph(&self, path: &str) -> Result<GraphEditor<'_>> {
        let file = *self.path_ix.get(path).context("file not indexed")?;
        ensure!(self.files[file as usize].lang.is_some(), "not a code file");
        ensure!(std::env::var_os("REPOMAP_BINDINGS").is_none(), "unsupported binding configuration");
        ensure!(self.forwards.len() == self.files.len() && self.imports_raw.len() == self.files.len(), "missing graph facts");
        let i = file as usize;
        let mut imports = bindings::Imports::default();
        let mut forwarding = HashMap::new();
        if !self.imports_raw[i].is_empty() {
            let resolver = resolver::Resolver::new(self);
            // A failed config read can silently turn a mapped import into an unbound call.
            if matches!(self.files[i].lang, Some(Lang::TypeScript | Lang::Tsx | Lang::JavaScript)) {
                ensure!(!resolver.aliases.stale, "alias configuration changed; rebuild index");
            }
            let facts = FileFacts { lang: self.files[i].lang, imports: self.imports_raw[i].clone(), ..Default::default() };
            imports = bindings::Imports::with_slots(&resolver, file, &facts, true);
            // Only modules reachable through an import can forward a bound call.
            let mut pending = imports.files.clone();
            while let Some(id) = pending.pop() {
                let j = id as usize;
                if id == file || self.files[j].lang == Some(Lang::Go) || self.forwards[j].is_none() || forwarding.contains_key(&j) {
                    continue;
                }
                let parsed = self.forwarding_facts(j)?;
                let slots = bindings::Imports::with_slots(&resolver, id, &parsed, true);
                for export in &parsed.reexports {
                    if let Some(slot) = export.import {
                        pending.extend_from_slice(slots.files_for(slot));
                    }
                }
                forwarding.insert(j, (parsed.reexports, slots));
            }
        }
        let mut go = Vec::new();
        if self.files[i].lang == Some(Lang::Go) {
            for (j, entry) in self.files.iter().enumerate() {
                if j != i && entry.lang == Some(Lang::Go) && self.forwards[j].is_some() && parent_dir(&entry.path) == parent_dir(path) {
                    go.push((j, FileFacts { go: self.forwarding_facts(j)?.go, ..Default::default() }));
                }
            }
        }
        let imported = imports.files.iter().copied().collect();
        Ok(GraphEditor { index: self, file, forwarding, imports, imported, go, buffer: Default::default() })
    }
    fn forwarding_facts(&self, i: usize) -> Result<FileFacts> {
        let entry = &self.files[i];
        let source = self.verified_source(i as u32)?;
        let parsed = crate::parse::graph_facts(entry.lang, &source, None);
        ensure!(delta::forwarding(&parsed) == self.forwards[i], "forwarding changed; rebuild index");
        Ok(parsed)
    }
}

impl GraphEditor<'_> {
    /// Replace the complete UTF-8 buffer, not a patch. An error means the
    /// fast path is invalid: use a full rebuild rather than a previous view.
    pub fn replace(&self, source: &str) -> Result<GraphView<'_>> {
        let index = self.index;
        let file = self.file;
        let i = file as usize;
        let entry = &index.files[i];
        ensure!(Index::accepts_buffer(source), "file membership changed; rebuild index");
        let mut parsed = crate::parse::graph_facts(entry.lang, source, Some(&self.buffer));
        ensure!(
            parsed.imports == index.imports_raw[i] && delta::forwarding(&parsed) == index.forwards[i],
            "imports changed; rebuild index"
        );
        let ids = index.file_symbols(file);
        ensure!(ids.len() == parsed.symbols.len(), "symbol count changed; rebuild index");
        let mut symbols = Vec::with_capacity(ids.len());
        for (id, fact) in ids.zip(parsed.symbols.drain(..)) {
            let old = &index.symbols[id];
            let new = Symbol::from_fact(fact, file, entry.sym_start);
            ensure!(
                old.name == new.name
                    && old.kind == new.kind
                    && old.parent == new.parent
                    && old.owner == new.owner
                    && old.arity == new.arity,
                "declaration changed; rebuild index"
            );
            symbols.push(new);
        }
        let empty = FileFacts::default();
        let mut facts;
        let refinement = if !bindings::refines(index, &parsed) {
            None
        } else if entry.lang == Some(Lang::Go) {
            facts = vec![&empty; index.files.len()];
            facts[i] = &parsed;
            for (j, f) in &self.go {
                facts[*j] = f;
            }
            Some(interfaces::Interfaces::new(index, &facts))
        } else {
            Some(interfaces::Interfaces::default())
        };
        let mut calls = Vec::new();
        let mut counts = std::collections::BTreeMap::<u32, u32>::new();
        for &to in &self.imported {
            counts.insert(to, 0);
        }
        CallScratch::default().link(
            index,
            i,
            &parsed,
            &self.imports,
            refinement.as_ref(),
            |j| {
                if j == i {
                    return Some((entry.lang, parsed.reexports.as_slice(), &self.imports));
                }
                let (exports, slots) = self.forwarding.get(&j)?;
                Some((index.files[j].lang, exports.as_slice(), slots))
            },
            |j| self.imported.contains(&(j as u32)),
            |j| *counts.entry(j as u32).or_default() += 1,
            &mut calls,
        );
        let dependencies = counts
            .into_iter()
            .map(|(to, calls)| FileEdge { from: file, to, imports: u32::from(self.imported.contains(&to)), calls })
            .collect();
        Ok(GraphView { index, file, symbols, calls, dependencies })
    }
}

// Both adjacency directions are ordered by source file, including calls from
// different symbols in the edited file. Remove its entire old contribution.
fn splice<'a, E>(
    ids: &'a [u32],
    base: &'a [E],
    file: u32,
    origin: impl Fn(&E) -> u32,
    row: impl Iterator<Item = &'a E>,
) -> impl Iterator<Item = &'a E> {
    let start = ids.partition_point(|&id| origin(&base[id as usize]) < file);
    let stop = ids.partition_point(|&id| origin(&base[id as usize]) <= file);
    let get = |&id: &u32| &base[id as usize];
    ids[..start].iter().map(get).chain(row).chain(ids[stop..].iter().map(get))
}

impl GraphView<'_> {
    pub fn symbol(&self, id: u32) -> &Symbol {
        let s = &self.index.symbols[id as usize];
        if s.file == self.file {
            &self.symbols[(id - self.index.files[self.file as usize].sym_start) as usize]
        } else {
            s
        }
    }
    pub fn incoming(&self, id: u32) -> impl Iterator<Item = &SymEdge> {
        let index = self.index;
        splice(
            &index.sym_in[id as usize],
            &index.sym_edges,
            self.file,
            |e| index.symbols[e.from as usize].file,
            self.calls.iter().filter(move |e| e.to == id),
        )
    }
    pub fn outgoing(&self, id: u32) -> impl Iterator<Item = &SymEdge> {
        let index = self.index;
        splice(
            &index.sym_out[id as usize],
            &index.sym_edges,
            self.file,
            |e| index.symbols[e.from as usize].file,
            self.calls.iter().filter(move |e| e.from == id),
        )
    }
    pub fn dependencies(&self, id: u32) -> impl Iterator<Item = &FileEdge> {
        let index = self.index;
        splice(
            &index.file_out[id as usize],
            &index.file_edges,
            self.file,
            |e| e.from,
            self.dependencies.iter().filter(move |e| e.from == id),
        )
    }
    pub fn dependents(&self, id: u32) -> impl Iterator<Item = &FileEdge> {
        let index = self.index;
        splice(&index.file_in[id as usize], &index.file_edges, self.file, |e| e.from, self.dependencies.iter().filter(move |e| e.to == id))
    }
}
