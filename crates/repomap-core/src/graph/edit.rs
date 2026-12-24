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
    forwarding: Vec<FileFacts>,
    imports: Vec<bindings::Imports>,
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
        let resolver = resolver::Resolver::new(self);
        let mut forwarding = Vec::with_capacity(self.files.len());
        let mut imports = Vec::with_capacity(self.files.len());
        for (i, entry) in self.files.iter().enumerate() {
            let mut facts = FileFacts::default();
            // FileFacts are dropped after assembly. Only forwarding modules
            // and Go method sets affect other files' call resolution.
            if i != file as usize && self.forwards[i].is_some() {
                let source = std::fs::read_to_string(self.root.join(&entry.path))?;
                let parsed = crate::parse::extract(&entry.path, entry.lang, &source);
                ensure!(delta::forwarding(&parsed) == self.forwards[i], "forwarding changed; rebuild index");
                facts.go = parsed.go;
                facts.reexports = parsed.reexports;
            }
            // Even previously unused imports may acquire their first call.
            if i == file as usize || !facts.reexports.is_empty() {
                facts.lang = entry.lang;
                facts.imports.clone_from(&self.imports_raw[i]);
                imports.push(bindings::Imports::with_slots(&resolver, i as u32, &facts, true));
            } else {
                imports.push(bindings::Imports::default());
            }
            forwarding.push(facts);
        }
        Ok(GraphEditor { index: self, file, forwarding, imports })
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
        let mut parsed = crate::parse::extract(&entry.path, entry.lang, source);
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
        let mut facts: Vec<_> = self.forwarding.iter().collect();
        facts[i] = &parsed;
        let pass = if bindings::refines(index, &parsed) { Pass::Edit } else { Pass::Broad };
        let (calls, dependencies) = edges(index, &facts, &self.imports, i..i + 1, pass, None);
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
