//! Repository walk, per-file cache, and the assembled in-memory index.

use crate::bm25::Bm25;
use crate::graph;
use crate::lang::{is_searchable_text, Lang};
use crate::parse::{self, FileFacts, Kind};
use anyhow::{Context, Result};
use ignore::overrides::OverrideBuilder;
use ignore::WalkBuilder;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Instant, UNIX_EPOCH};

const CACHE_VERSION: u32 = 21;
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileEntry {
    pub(crate) sites: crate::parse::sites::Sites,
    pub contracts: Vec<crate::contracts::Contract>,
    pub digest: [u8; 32],
    pub blob: String,
    pub path: String,
    pub lang: Option<Lang>,
    pub lines: u32,
    pub bytes: u64,
    pub is_test: bool,
    pub role: Role,
    /// Symbols of this file live at `symbols[sym_start..sym_end]`.
    pub sym_start: u32,
    pub sym_end: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Symbol {
    pub arity: Option<usize>,
    pub bytes: std::ops::Range<usize>,
    pub name: String,
    pub kind: Kind,
    pub file: u32,
    pub start: u32,
    pub end: u32,
    pub owner: Option<String>,
    pub parent: Option<u32>,
    pub signature: String,
}

pub mod live;
mod qualified;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum EdgeKind {
    Calls,
    Extends,
}

/// A resolved symbol-to-symbol reference.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SymEdge {
    pub from: u32,
    pub to: u32,
    pub kind: EdgeKind,
    /// Call-site line in the caller's file.
    pub line: u32,
}

/// Aggregated file-to-file dependency.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileEdge {
    pub from: u32,
    pub to: u32,
    pub imports: u32,
    pub calls: u32,
}

impl FileEdge {
    pub fn weight(&self) -> f32 {
        self.imports as f32 + self.calls as f32 * 0.5
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Community {
    pub id: u32,
    pub name: String,
    pub files: Vec<u32>,
    /// `core`, or the auxiliary role: `tests`, `examples`, `docs`, `benchmarks`.
    pub kind: String,
}

/// What a file is for. Only `Core` files form code modules; the rest are
/// grouped by role so they never name or skew the core clusters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Role {
    Core,
    Test,
    Example,
    Doc,
    Bench,
}

impl Role {
    pub fn label(self) -> &'static str {
        match self {
            Role::Core => "core",
            Role::Test => "tests",
            Role::Example => "examples",
            Role::Doc => "docs",
            Role::Bench => "benchmarks",
        }
    }
}

pub fn role_of(path: &str, is_test: bool) -> Role {
    let mut orig: Vec<&str> = path.split('/').collect();
    orig.pop();
    for raw in orig {
        // Split "watchOS Example", "runtime-tests", "jvmTest" into words.
        for w in crate::tokenize::tokenize(raw) {
            match w.as_str() {
                "example" | "examples" | "sample" | "samples" | "demo" | "demos" | "playground" | "playgrounds" | "showcase"
                | "tutorial" | "tutorials" => return Role::Example,
                "docs" | "doc" | "documentation" | "website" => return Role::Doc,
                "bench" | "benches" | "benchmark" | "benchmarks" => return Role::Bench,
                "test" | "tests" | "__tests__" | "spec" | "specs" | "testdata" | "fixtures" | "__fixtures__" | "__mocks__" | "e2e"
                | "testing" => return Role::Test,
                _ => {}
            }
        }
    }
    if is_test {
        Role::Test
    } else {
        Role::Core
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Stats {
    pub reused_ranking: bool,
    pub reused_graph_rows: usize,
    pub relinked_graph_rows: usize,
    pub files_seen: usize,
    pub files_parsed: usize,
    pub files_cached: usize,
    pub walk_ms: u128,
    pub parse_ms: u128,
    pub graph_ms: u128,
    pub total_ms: u128,
}

#[derive(Serialize, Deserialize)]
pub struct Index {
    #[serde(skip)]
    pub(crate) history: std::sync::OnceLock<std::collections::BTreeMap<u32, Vec<(u32, u32)>>>,
    #[serde(skip)]
    pub root: PathBuf,
    pub files: Vec<FileEntry>,
    #[serde(skip)]
    pub path_ix: HashMap<String, u32>,
    #[serde(skip)]
    pub symbols: pages::Symbols,
    #[serde(skip)]
    navigation: std::sync::OnceLock<pages::Navigation>,
    pub file_edges: Vec<FileEdge>,
    pub file_out: Vec<Vec<u32>>,
    pub file_in: Vec<Vec<u32>>,
    pub file_rank: Vec<f32>,
    pub sym_rank: Vec<f32>,
    pub community: Vec<u32>,
    pub communities: Vec<Community>,
    pub bm25: Bm25,
    /// Chunk embeddings, parallel to `bm25.chunks` (empty without the model).
    pub dense: crate::semantic::Dense,
    #[serde(skip)]
    pub stats: Stats,

    /// Hash of (path, mtime, size) for every candidate file at build time.
    #[serde(skip)]
    pub fingerprint: u64,
    /// The embedding model the index was built with ("" for none).
    #[serde(skip)]
    pub model_id: &'static str,
    /// Fixture trees left out of the index (see `fixture_trees`).
    #[serde(skip)]
    pub deferred: Vec<DeferredDir>,
}

type CacheEntries = HashMap<String, CacheEntry>;

#[derive(Serialize, Deserialize)]
struct CacheFile<T = CacheEntries> {
    version: u32,
    /// Embedding model the chunk vectors came from ("" for none).
    embed: String,
    entries: T,
}

#[derive(Serialize, Deserialize)]
struct CacheEntry {
    mtime: u64,
    size: u64,
    facts: FileFacts,
}

fn decode_entries(bytes: &[u8], model_id: &str) -> Option<CacheEntries> {
    decode_cache(bytes, model_id, false).map(|(entries, _)| entries)
}

// Postcard structs are consecutive fields. Check the fixed schema prefix
// before decoding variable-sized records or hashing an obsolete cache.
fn decode_cache(bytes: &[u8], model_id: &str, graph_cache: bool) -> Option<(CacheEntries, Option<[u8; 32]>)> {
    let ((version, embed), body) = postcard::take_from_bytes::<(u32, &str)>(bytes).ok()?;
    if version != CACHE_VERSION || embed != model_id {
        return None;
    }
    let decode = || {
        let (entries, rest) = postcard::take_from_bytes(body).ok()?;
        rest.is_empty().then_some(entries)
    };
    let hash = || snapshot::digest(bytes);
    if !graph_cache || bytes.len() < 1024 * 1024 {
        return Some((decode()?, graph_cache.then(hash)));
    }
    // Overlap the two full passes on large caches. Both borrow the same
    // immutable bytes, even if another process replaces facts.bin.
    std::thread::scope(|scope| {
        let worker = std::thread::Builder::new().spawn_scoped(scope, hash);
        let entries = decode()?;
        let digest = worker.map_or_else(|_| hash(), |job| job.join().unwrap());
        Some((entries, Some(digest)))
    })
}

/// Product-wide cache root, also used by the one-time CLI star hint.
/// A UTF-8 override is accepted even when empty, as before.
pub fn cache_root() -> PathBuf {
    mcp_kit::cache::root("REPOMAP_CACHE_DIR", "repomap", mcp_kit::cache::Fallback::Temp, mcp_kit::cache::Override::Utf8)
        .expect("temporary cache fallback")
}

pub fn cache_dir(root: &Path) -> PathBuf {
    cache_root().join(root_slug(root))
}

fn root_slug(root: &Path) -> String {
    let s = root.to_string_lossy();
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    let name: String = root
        .file_name()
        .map(|n| n.to_string_lossy().chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect())
        .unwrap_or_default();
    format!("{name}-{h:016x}")
}

impl Index {
    pub(crate) fn accepts_buffer(src: &str) -> bool {
        !src.is_empty() && src.len() as u64 <= walk::MAX_FILE_BYTES && !looks_generated(src)
    }

    pub fn build(root: &Path, opts: &BuildOptions) -> Result<Index> {
        Self::refresh(root, opts, None)
    }

    pub fn refresh(root: &Path, opts: &BuildOptions, previous: Option<&Index>) -> Result<Index> {
        let t0 = Instant::now();
        let root = root.canonicalize().with_context(|| format!("cannot open {}", root.display()))?;
        // Load the embedding model while the walk runs.
        let loading = std::thread::spawn(|| {
            crate::semantic::model();
        });
        if let Some(path) = std::env::var_os("REPOMAP_BASE").filter(|_| opts.use_cache) {
            return base::load(&root, Path::new(&path), opts, t0, loading);
        }
        let (candidates, deferred) = defer_fixtures(walk(&root)?, opts);
        let _ = loading.join();
        // Fixed for this build, even if a background download finishes meanwhile.
        let model_id = crate::semantic::model_id();
        let walk_ms = t0.elapsed().as_millis();
        let fp = fingerprint_of(&candidates);

        let cache_path = cache_dir(&root).join("facts.bin");
        let graph_cache = opts.use_cache && snapshot::enabled(candidates.len());
        let (mut cache, mut digest) = if opts.use_cache {
            std::fs::read(&cache_path).ok().and_then(|b| decode_cache(&b, model_id, graph_cache)).unwrap_or_default()
        } else {
            Default::default()
        };

        let t1 = Instant::now();
        // Move cache hits out of the map so nothing is cloned.
        let prior: Vec<Option<CacheEntry>> =
            candidates.iter().map(|c| cache.remove(&c.path).filter(|hit| hit.mtime == c.mtime && hit.size == c.size)).collect();
        // Entries for deferred trees stay in the cache (a later targeted query
        // reuses them) and do not count as stale.
        let unmatched = cache.len();
        cache.retain(|p, _| deferred.iter().any(|d| under(p, &d.dir)));
        let stale = cache.len() != unmatched;
        let mut stats = Stats { files_seen: candidates.len(), walk_ms, ..Default::default() };
        let mut kept: Vec<(&Candidate, CacheEntry)> = Vec::with_capacity(candidates.len());
        if prior.iter().all(Option::is_some) {
            // Avoid starting the worker pool or moving every entry through a
            // second results buffer when there is nothing to parse.
            kept.extend(candidates.iter().zip(prior.into_iter().flatten()));
            stats.files_cached = kept.len();
        } else {
            let results: Vec<Option<(bool, CacheEntry)>> = candidates
                .par_iter()
                .zip(prior.into_par_iter())
                .map(|(c, hit)| {
                    if let Some(hit) = hit {
                        return Some((true, hit));
                    }
                    let bytes = std::fs::read(&c.abs).ok()?;
                    let src = String::from_utf8_lossy(&bytes);
                    if looks_generated(&src) {
                        return None;
                    }
                    let facts = parse::extract(&c.path, c.lang, &src);
                    Some((false, CacheEntry { mtime: c.mtime, size: c.size, facts }))
                })
                .collect();
            for (c, r) in candidates.iter().zip(results) {
                if let Some((hit, entry)) = r {
                    if hit {
                        stats.files_cached += 1;
                    } else {
                        stats.files_parsed += 1;
                    }
                    kept.push((c, entry));
                }
            }
        }
        let dirty = stats.files_parsed != 0;
        stats.parse_ms = t1.elapsed().as_millis();
        // Serialize borrowed entries before assembly consumes their strings and
        // chunks. The encoded bytes use a bounded buffer, even for large repos.
        if opts.use_cache && (dirty || stale) {
            let entries: HashMap<&str, &CacheEntry> =
                kept.iter().map(|(c, e)| (c.path.as_str(), e)).chain(cache.iter().map(|(p, e)| (p.as_str(), e))).collect();
            let file = CacheFile { version: CACHE_VERSION, embed: model_id.to_string(), entries };
            digest = snapshot::publish(&cache_path, &file, graph_cache, false).ok().flatten();
        }
        drop(cache);

        let t2 = Instant::now();
        let snapshot = digest.map(|hash| snapshot::Key::new(hash, fp, cache_path.with_file_name("graph.bin"), !dirty && !stale));
        let mut index = assemble_with_snapshot(root.clone(), kept, snapshot, previous.filter(|p| p.root == root && p.model_id == model_id));
        index.model_id = model_id;
        stats.graph_ms = t2.elapsed().as_millis();
        stats.total_ms = t0.elapsed().as_millis();
        stats.reused_ranking = index.stats.reused_ranking;
        stats.reused_graph_rows = index.stats.reused_graph_rows;
        stats.relinked_graph_rows = index.stats.relinked_graph_rows;
        index.stats = stats;
        index.git = git_info(&root);
        index.fingerprint = fp;
        index.deferred = deferred;
        Ok(index)
    }

    pub fn file_symbols(&self, file: u32) -> std::ops::Range<usize> {
        let f = &self.files[file as usize];
        f.sym_start as usize..f.sym_end as usize
    }

    pub fn code_files(&self) -> impl Iterator<Item = (u32, &FileEntry)> {
        self.files.iter().enumerate().filter(|(_, f)| f.lang.is_some()).map(|(i, f)| (i as u32, f))
    }

    /// Innermost symbol in `file` containing `line`.
    pub fn symbol_at(&self, file: u32, line: u32) -> Option<u32> {
        self.file_symbols(file)
            .filter(|&i| self.symbols[i].start <= line && line <= self.symbols[i].end)
            .min_by_key(|&i| self.symbols[i].end - self.symbols[i].start)
            .map(|i| i as u32)
    }

    pub fn read_lines(&self, file: u32, start: u32, end: u32) -> Option<String> {
        let abs = self.root.join(&self.files[file as usize].path);
        let src = std::fs::read_to_string(abs).ok()?;
        let lines: Vec<&str> = src.lines().collect();
        let s = (start.max(1) - 1) as usize;
        let e = (end as usize).min(lines.len());
        if s >= e {
            return Some(String::new());
        }
        Some(lines[s..e].join("\n"))
    }
}

#[cfg(test)]
fn write_cache(path: &Path, file: &CacheFile<HashMap<&str, &CacheEntry>>) -> Result<()> {
    snapshot::publish(path, file, true, false).map(|_| ())
}

#[cfg(test)]
fn assemble(root: PathBuf, kept: Vec<(&Candidate, CacheEntry)>) -> Index {
    assemble_with_snapshot(root, kept, None, None)
}

fn assemble_with_snapshot(
    root: PathBuf,
    mut kept: Vec<(&Candidate, CacheEntry)>,
    key: Option<snapshot::Key>,
    previous: Option<&Index>,
) -> Index {
    let mut files = Vec::with_capacity(kept.len());
    let mut symbols = Vec::with_capacity(kept.iter().map(|(_, e)| e.facts.symbols.len()).sum());
    let mut path_ix = HashMap::with_capacity(kept.len());
    for (i, (c, e)) in kept.iter_mut().enumerate() {
        let base = symbols.len() as u32;
        for s in std::mem::take(&mut e.facts.symbols) {
            symbols.push(Symbol::from_fact(s, i as u32, base));
        }
        let is_test = is_test_path(&c.path);
        files.push(FileEntry {
            sites: std::mem::take(&mut e.facts.sites),
            contracts: std::mem::take(&mut e.facts.contracts),
            digest: e.facts.digest,
            blob: std::mem::take(&mut e.facts.blob),
            path: c.path.clone(),
            lang: c.lang,
            lines: e.facts.lines,
            bytes: c.size,
            is_test,
            role: role_of(&c.path, is_test),
            sym_start: base,
            sym_end: symbols.len() as u32,
        });
        path_ix.insert(c.path.clone(), i as u32);
    }
    let mut by_name: HashMap<String, Vec<u32>> = HashMap::new();
    for (i, s) in symbols.iter().enumerate() {
        by_name.entry(s.name.clone()).or_default().push(i as u32);
    }
    let names_lower: Vec<String> = symbols.iter().map(|s| s.name.to_ascii_lowercase()).collect();
    let tb = Instant::now();
    let bm25 = Bm25::build(kept.iter().enumerate().map(|(i, (_, e))| (i as u32, &files[i], &e.facts)));
    let mut dense = crate::semantic::Dense::default();
    if let Some(m) = crate::semantic::model().filter(|_| kept.iter().any(|(_, e)| e.facts.chunks.iter().any(|c| c.vec.is_some()))) {
        dense = crate::semantic::Dense::with_capacity(m.dims(), bm25.chunks.len());
    }
    // BM25 has consumed the term data. Release each file's scratch space
    // as we copy its vectors so it does not overlap graph construction.
    for (_, e) in &mut kept {
        let chunks = std::mem::take(&mut e.facts.chunks);
        if dense.dims != 0 {
            for c in &chunks {
                dense.push(c.vec.as_ref());
            }
        }
    }
    if std::env::var_os("REPOMAP_TRACE").is_some() {
        eprintln!("[repomap] bm25: {} ms", tb.elapsed().as_millis());
    }
    let mut index = Index {
        history: Default::default(),
        root,
        files,
        path_ix,
        symbols: pages::Symbols::owned(symbols),
        navigation: pages::Navigation { by_name, names_lower, ..Default::default() }.into(),
        file_edges: Vec::new(),
        file_out: Vec::new(),
        file_in: Vec::new(),

        file_rank: Vec::new(),
        sym_rank: Vec::new(),
        community: Vec::new(),
        communities: Vec::new(),

        bm25,
        dense,
        stats: Stats::default(),

        fingerprint: 0,
        model_id: "",
        deferred: Vec::new(),
    };
    let facts: Vec<&FileFacts> = kept.iter().map(|(_, e)| &e.facts).collect();
    if !previous.is_some_and(|old| graph::delta::refresh(&mut index, &facts, old)) {
        snapshot::link(&mut index, &facts, key);
    }
    // Linking reads imports from FileFacts. Transfer them after its last use.
    index.imports_raw = kept.into_iter().map(|(_, e)| e.facts.imports).collect();
    index
}

mod base;
mod containment;
mod pages;
mod snapshot;
use containment::under;
mod inventory;
mod walk;
pub use walk::*;
mod git;
pub use git::*;
#[cfg(test)]
mod tests;
