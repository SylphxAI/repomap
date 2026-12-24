//! Local derived graph cache. Never persist source, a complete Index, path
//! lookups or adjacency lists here. The canonical parsed facts remain usable
//! independently, even when a different process replaces either file.
use super::*;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{self, BufWriter, Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};

type Fingerprint = [u8; 32];
type Broad = Option<(Vec<SymEdge>, Vec<FileEdge>)>;
type Graph = (Fingerprint, Vec<SymEdge>, Vec<FileEdge>, Vec<f32>, Vec<f32>, Vec<Community>, Broad);

// Change the domain whenever resolver or ranking semantics change independently
// of CACHE_VERSION. The latter is already part of the encoded facts.
const DOMAIN: &[u8] = b"repomap-graph-v2";
const MAX_BYTES: u64 = 128 * 1024 * 1024;
const MAX_BODY: u64 = MAX_BYTES - std::mem::size_of::<Fingerprint>() as u64;

pub(super) fn enabled(files: usize) -> bool {
    let setting = std::env::var("REPOMAP_GRAPH_CACHE");
    std::env::var_os("REPOMAP_BINDINGS").is_none()
        && match setting.as_deref() {
            Ok("0" | "off" | "false") => false,
            Ok("1" | "on" | "true") => true,
            _ => files >= 100,
        }
}

pub(super) fn digest(bytes: &[u8]) -> Fingerprint {
    Sha256::digest(bytes).into()
}

// Hash the bytes actually written. Placing this *below* BufWriter keeps the
// per-byte serializer hot path free of digest calls.
struct Writer {
    file: File,
    digest: Option<Sha256>,
    remaining: u64,
}

impl Write for Writer {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.len() as u64 > self.remaining {
            return Err(io::Error::other("graph cache too large"));
        }
        let n = self.file.write(buf)?;
        self.remaining -= n as u64;
        if let Some(h) = &mut self.digest {
            h.update(&buf[..n]);
        }
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

/// Publish only complete files. Independent writers use distinct temporary
/// paths and a mismatched facts/graph pair can only cause a cache miss.
pub(super) fn publish(path: &Path, data: &impl Serialize, hash: bool, graph: bool) -> Result<Option<Fingerprint>> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    std::fs::create_dir_all(path.parent().context("cache path has no parent")?)?;
    let tmp = path.with_extension(format!("{}.{}.tmp", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let mut options = File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(&tmp)?;
    let result = (|| -> Result<Option<Fingerprint>> {
        // Reserve space for the graph checksum. Facts use the same streaming
        // writer but have no graph size limit.
        let stream = Writer { file, digest: (hash || graph).then(Sha256::new), remaining: if graph { MAX_BODY } else { u64::MAX } };
        let buf = postcard::to_io(data, BufWriter::with_capacity(128 * 1024, stream))?;
        let mut stream = buf.into_inner().map_err(|e| e.into_error())?;
        let checksum: Option<Fingerprint> = stream.digest.map(|h| h.finalize().into());
        if graph {
            stream.file.write_all(&checksum.context("missing graph checksum")?)?;
        }
        drop(stream.file);
        std::fs::rename(&tmp, path)?;
        Ok(checksum)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(tmp);
    }
    result
}

pub(super) struct Key {
    facts: Fingerprint,
    fingerprint: u64,
    path: PathBuf,
    warm: bool,
}

impl Key {
    pub(super) fn new(facts: Fingerprint, fingerprint: u64, path: PathBuf, warm: bool) -> Self {
        Self { facts, fingerprint, path, warm }
    }

    // Facts digest covers schema, model, cached entries and parser output.
    // Selected paths must also match: cached facts can contain deferred trees.
    // Hash actual manifest bytes since the resolver reads those from disk.
    fn binding(&self, index: &Index) -> Option<Fingerprint> {
        let mut h = Sha256::new();
        h.update(DOMAIN);
        h.update(self.facts);
        h.update(self.fingerprint.to_le_bytes());
        let root = index.root.as_os_str().as_encoded_bytes();
        h.update(root.len().to_le_bytes());
        h.update(root);
        for f in &index.files {
            h.update(f.path.len().to_le_bytes());
            h.update(f.path.as_bytes());
            h.update(f.sym_end.to_le_bytes());
            if matches!(f.path.rsplit('/').next(), Some("package.json" | "Cargo.toml" | "go.mod" | "tsconfig.json" | "jsconfig.json")) {
                let path = index.root.join(&f.path);
                let meta = path.symlink_metadata().ok()?;
                if !meta.is_file() || meta.len() != f.bytes || meta.len() > walk::MAX_FILE_BYTES {
                    return None;
                }
                let bytes = std::fs::read(path).ok()?;
                if bytes.len() as u64 != f.bytes {
                    return None;
                }
                h.update(f.bytes.to_le_bytes());
                h.update(bytes);
            }
        }
        Some(h.finalize().into())
    }
}

pub(super) fn link(index: &mut Index, facts: &[&FileFacts], key: Option<Key>) {
    let Some((key, binding)) = key.and_then(|k| k.binding(index).map(|b| (k, b))) else {
        return graph::link(index, facts);
    };
    if key.warm && restore(index, &key.path, binding).is_some() {
        index.forwards = facts.iter().map(|f| graph::delta::forwarding(f)).collect();
        if std::env::var_os("REPOMAP_TRACE").is_some() {
            eprintln!("[repomap] restored cached graph");
        }
        return;
    }
    graph::link(index, facts);
    // Each edge has four fields of at least one byte. Each rank is f32.
    // Skip even opening the file if these alone cannot fit.
    let records = index.sym_edges.len() as u64 + index.file_edges.len() as u64 + index.file_rank.len() as u64 + index.sym_rank.len() as u64;
    if records <= MAX_BODY / 4 && key.binding(index) == Some(binding) {
        let data = (binding, &index.sym_edges, &index.file_edges, &index.file_rank, &index.sym_rank, &index.communities, &index.broad);
        let _ = publish(&key.path, &data, true, true);
    }
}

fn restore(index: &mut Index, path: &Path, binding: Fingerprint) -> Option<()> {
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return None;
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    File::open(path).ok()?.take(MAX_BYTES + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > MAX_BYTES || !bytes.starts_with(&binding) {
        return None;
    }
    let (body, checksum) = bytes.split_at(bytes.len().checked_sub(32)?);
    if digest(body) != checksum {
        return None;
    }
    let ((stored, syms, edges, fr, sr, groups, broad), rest) = postcard::take_from_bytes::<Graph>(body).ok()?;
    if !rest.is_empty() || stored != binding {
        return None;
    }
    drop(bytes);
    let files = index.files.len();
    let symbols = index.symbols.len();
    if fr.len() != files || sr.len() != symbols || fr.iter().chain(&sr).any(|v| !v.is_finite() || *v < 0.0) {
        return None;
    }
    let mut community = vec![u32::MAX; files];
    for (id, group) in groups.iter().enumerate() {
        if id != group.id as usize || group.files.is_empty() {
            return None;
        }
        for &f in &group.files {
            let file = index.files.get(f as usize)?;
            let slot = &mut community[f as usize];
            if file.lang.is_none() || file.role.label() != group.kind || *slot != u32::MAX {
                return None;
            }
            *slot = group.id;
        }
    }
    if index.code_files().any(|(f, _)| community[f as usize] == u32::MAX) {
        return None;
    }
    let mut sym_out = vec![Vec::new(); symbols];
    let mut sym_in = vec![Vec::new(); symbols];
    for (id, edge) in syms.iter().enumerate() {
        let from = index.symbols.get(edge.from as usize)?;
        if edge.line == 0 || edge.line > index.files.get(from.file as usize)?.lines {
            return None;
        }
        sym_out[edge.from as usize].push(id as u32);
        sym_in.get_mut(edge.to as usize)?.push(id as u32);
    }
    let mut file_out = vec![Vec::new(); files];
    let mut file_in = vec![Vec::new(); files];
    for (id, edge) in edges.iter().enumerate() {
        if edge.from == edge.to || edge.imports > 1 || edge.calls == 0 && edge.imports == 0 {
            return None;
        }
        file_out.get_mut(edge.from as usize)?.push(id as u32);
        file_in.get_mut(edge.to as usize)?.push(id as u32);
    }

    // Commit only after every check. Failures leave a clean Index for link().
    if let Some((s, f)) = &broad {
        if !s.is_sorted_by_key(|e| e.from)
            || !f.is_sorted_by_key(|e| e.from)
            || s.iter().any(|e| e.from as usize >= symbols || e.to as usize >= symbols)
            || f.iter().any(|e| e.from as usize >= files || e.to as usize >= files)
        {
            return None;
        }
    }
    index.broad = broad;
    index.sym_edges = syms;
    index.sym_out = sym_out;
    index.sym_in = sym_in;
    index.file_edges = edges;
    index.file_out = file_out;
    index.file_in = file_in;
    index.file_rank = fr;
    index.sym_rank = sr;
    index.communities = groups;
    index.community = community;
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(root: &Path, key: Option<Key>) -> Index {
        let entries: Vec<_> = [
            ("a.ts", "export function readWidget() { return 3 }"),
            ("b.ts", "import { readWidget } from './a';\nexport function renderWidget() { return readWidget() }"),
            ("package.json", r#"{"name":"one"}"#),
        ]
        .into_iter()
        .map(|(path, text)| {
            let lang = Lang::from_path(path);
            let size = text.len() as u64;
            let file = Candidate { path: path.into(), abs: root.join(path), lang, size, mtime: 17 };
            let entry = CacheEntry { mtime: 17, size, facts: parse::extract(path, lang, text) };
            (file, entry)
        })
        .collect();
        // Keep candidates outside the mutable collection of cache entries.
        let (files, facts): (Vec<_>, Vec<_>) = entries.into_iter().unzip();
        assemble_with_snapshot(root.to_path_buf(), files.iter().zip(facts).collect(), key, None)
    }

    fn graph_bytes(index: &Index) -> Vec<u8> {
        postcard::to_stdvec(&(
            &index.sym_edges,
            &index.sym_out,
            &index.sym_in,
            &index.file_edges,
            &index.file_out,
            &index.file_in,
            &index.file_rank,
            &index.sym_rank,
            &index.community,
            &index.communities,
            &index.imports_raw,
        ))
        .unwrap()
    }

    #[test]
    fn snapshot_restores_all_graph_fields_and_recovers_from_damage() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let path = root.join("graph.bin");
        std::fs::write(root.join("package.json"), r#"{"name":"one"}"#).unwrap();
        let key = || Key::new([7; 32], 17, path.clone(), true);
        let mut cold = fixture(root, Some(key()));
        assert!(!cold.sym_edges.is_empty());
        let binding = key().binding(&cold).unwrap();
        let original = graph_bytes(&cold);
        cold.sym_edges.clear();
        cold.file_edges.clear();
        cold.communities.clear();
        cold.sym_out.clear();
        cold.file_rank.clear();
        restore(&mut cold, &path, binding).expect("sidecar loaded");
        assert_eq!(graph_bytes(&cold), original);
        assert_eq!(graph_bytes(&fixture(root, Some(key()))), original);

        let mut bytes = std::fs::read(&path).unwrap();
        bytes[32] ^= 1;
        std::fs::write(&path, bytes).unwrap();
        assert!(restore(&mut cold, &path, binding).is_none());
        std::fs::write(&path, binding).unwrap();
        assert!(restore(&mut cold, &path, binding).is_none());
        assert_eq!(graph_bytes(&fixture(root, Some(key()))), original);
        restore(&mut cold, &path, binding).expect("sidecar repaired");
    }

    #[test]
    fn mismatched_inputs_and_out_of_range_edges_are_misses() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let path = root.join("graph.bin");
        let manifest = root.join("package.json");
        std::fs::write(&manifest, r#"{"name":"one"}"#).unwrap();
        let key = Key::new([4; 32], 10, path.clone(), true);
        let mut idx = fixture(root, None);
        let binding = key.binding(&idx).unwrap();
        assert_ne!(Key::new([5; 32], 10, path.clone(), true).binding(&idx), Some(binding));
        assert_ne!(Key::new([4; 32], 11, path.clone(), true).binding(&idx), Some(binding));
        std::fs::write(&manifest, r#"{"name":"two"}"#).unwrap();
        assert_ne!(key.binding(&idx), Some(binding));
        std::fs::remove_file(&manifest).unwrap();
        assert!(key.binding(&idx).is_none());

        let mut bad = idx.file_edges.clone();
        bad[0].to = u32::MAX;
        let body = (binding, &idx.sym_edges, bad, &idx.file_rank, &idx.sym_rank, &idx.communities, &idx.broad);
        publish(&path, &body, true, true).unwrap();
        let original = graph_bytes(&idx);
        assert!(restore(&mut idx, &path, binding).is_none());
        assert_eq!(graph_bytes(&idx), original);
    }

    #[test]
    fn facts_header_guards_the_current_record_layout() {
        let mut file = CacheFile { version: CACHE_VERSION, embed: "model".into(), entries: HashMap::<String, CacheEntry>::new() };
        let mut bytes = postcard::to_stdvec(&file).unwrap();
        assert!(decode_entries(&bytes, "model").unwrap().is_empty());
        assert!(decode_entries(&bytes, "other").is_none());
        bytes.push(0);
        assert!(decode_entries(&bytes, "model").is_none());
        file.version -= 1;
        assert!(decode_entries(&postcard::to_stdvec(&file).unwrap(), "model").is_none());
        assert!(decode_entries(&[], "model").is_none());
    }

    #[test]
    fn write_budget_stops_before_the_first_oversized_buffer() {
        assert_eq!(MAX_BODY + 32, MAX_BYTES);
        let mut writer = Writer { file: tempfile::tempfile().unwrap(), digest: None, remaining: 5 };
        writer.write_all(b"abc").unwrap();
        assert!(writer.write_all(b"def").is_err());
        assert_eq!(writer.file.metadata().unwrap().len(), 3);
        writer.write_all(b"de").unwrap();
        assert!(writer.write_all(b"f").is_err());
        assert_eq!(writer.file.metadata().unwrap().len(), 5);
    }

    #[test]
    fn large_facts_decode_binds_the_entire_cache_only_when_requested() {
        let facts = FileFacts { blob: "x".repeat(1024 * 1024), ..Default::default() };
        let entries = HashMap::from([("example.py", CacheEntry { mtime: 1, size: 2, facts })]);
        let file = CacheFile { version: CACHE_VERSION, embed: "model".into(), entries };
        let mut bytes = postcard::to_stdvec(&file).unwrap();
        let (loaded, sum) = decode_cache(&bytes, "model", true).unwrap();
        assert_eq!(loaded["example.py"].facts.blob, file.entries["example.py"].facts.blob);
        assert_eq!(sum, Some(digest(&bytes)));
        assert!(decode_cache(&bytes, "model", false).unwrap().1.is_none());
        assert!(decode_cache(&bytes, "other", true).is_none());
        bytes.push(0);
        assert!(decode_cache(&bytes, "model", true).is_none());
    }

    #[test]
    fn streaming_fingerprint_matches_the_exact_cache_bytes() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("facts.bin");
        let bytes = vec![7u8; 300_000];
        let sum = publish(&path, &bytes, true, false).unwrap().unwrap();
        assert_eq!(digest(&std::fs::read(&path).unwrap()), sum);
        assert!(publish(&path, &bytes, false, false).unwrap().is_none());
        assert_eq!(digest(&std::fs::read(&path).unwrap()), sum);
    }
}
