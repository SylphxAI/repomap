//! Portable, read-only snapshots. The operator supplies the content address.
//! The graph, vectors and posting sections are independent of checkout paths,
//! filesystem timestamps, remotes and compiler artifacts.
use super::*;
use anyhow::ensure;
use memmap2::Mmap;
use sha2::{Digest, Sha256};
use std::io::Write;
use std::sync::Arc;

const MAGIC: &[u8; 8] = b"RMAP2V01";
#[derive(Serialize, Deserialize)]
struct Header {
    schema: u32,
    model: String,
    terms: usize,
    postings: usize,
    vectors: usize,
    metadata: usize,
}

impl Index {
    /// Export into a trusted, immutable store outside the checkout. Content
    /// addressing includes every indexed file digest and indexing semantics.
    pub fn publish_base(&self, dir: &Path) -> Result<PathBuf> {
        ensure!(cfg!(target_endian = "little") && std::env::var_os("REPOMAP_BINDINGS").is_none(), "unsupported snapshot configuration");
        std::fs::create_dir_all(dir)?;
        let dir = dir.canonicalize()?;
        ensure!(!dir.starts_with(&self.root), "snapshot directory must be outside the checkout");
        let mut facts =
            decode_entries(&std::fs::read(cache_dir(&self.root).join("facts.bin"))?, self.model_id).context("missing parsed facts")?;
        let postings = self.bm25.pack()?;
        let vectors = self.dense.raw();
        let meta = postcard::to_stdvec(self)?;
        let header = Header {
            schema: CACHE_VERSION,
            model: self.model_id.into(),
            terms: self.bm25.terms(),
            postings: postings.len(),
            vectors: vectors.len(),
            metadata: meta.len(),
        };
        let mut prefix = MAGIC.to_vec();
        prefix.extend(postcard::to_stdvec(&header)?);
        prefix.resize(prefix.len().next_multiple_of(8), 0);
        let mut tmp = tempfile::NamedTempFile::new_in(&dir)?;
        let mut hasher = Sha256::new();
        let mut write = |b: &[u8]| -> Result<()> {
            tmp.write_all(b)?;
            hasher.update(b);
            Ok(())
        };
        for section in [prefix.as_slice(), postings.as_slice(), vectors, meta.as_slice()] {
            write(section)?;
        }
        for f in &self.files {
            let record = facts.remove(&f.path).context("facts changed while publishing")?;
            ensure!(record.facts.digest == f.digest, "index changed during publication");
            let b = postcard::to_stdvec(&record.facts)?;
            write(&u32::try_from(b.len())?.to_le_bytes())?;
            write(&b)?;
        }
        tmp.as_file().sync_all()?;
        let dest = dir.join(format!("{:x}.rmb", hasher.finalize()));
        match tmp.persist_noclobber(&dest) {
            Ok(_) => (),
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => {
                mapped(&dest, None)?;
            }
            Err(e) => return Err(e.error.into()),
        }
        Ok(dest)
    }
}

fn mapped(path: &Path, receipt: Option<&Path>) -> Result<Arc<Mmap>> {
    let file = std::fs::File::open(path)?;
    ensure!(file.metadata()?.is_file(), "snapshot must be a regular file");
    // SAFETY: REPOMAP_BASE is an explicit, trusted immutable mount. Our
    // publisher only creates new inodes and never truncates or mutates them.
    let map = unsafe { Mmap::map(&file)? };
    let meta = file.metadata()?;
    let stamp = (walk::file_stamp(&meta), meta.len());
    let checked =
        cfg!(unix) && receipt.and_then(|p| std::fs::read(p).ok()).and_then(|b| postcard::from_bytes::<(u64, u64)>(&b).ok()) == Some(stamp);
    if !checked {
        let expected = format!("{:x}.rmb", Sha256::digest(&map[..]));
        ensure!(
            path.file_name().and_then(|p| p.to_str()) == Some(expected.as_str()) && map.starts_with(MAGIC),
            "invalid base content address"
        );
        if let Some(cache) = receipt {
            let _ = snapshot::publish(cache, &stamp, false, false);
        }
    }
    Ok(Arc::new(map))
}

pub(super) fn load(
    root: &Path,
    path: &Path,
    candidates: &[Candidate],
    deferred: Vec<DeferredDir>,
    start: Instant,
    model: &'static str,
    fp: u64,
) -> Result<Index> {
    ensure!(cfg!(target_endian = "little") && std::env::var_os("REPOMAP_BINDINGS").is_none(), "unsupported snapshot configuration");
    ensure!(!path.canonicalize()?.starts_with(root), "base must reside outside the checkout");
    let key = path.file_name().and_then(|s| s.to_str()).context("missing snapshot address")?;
    ensure!(key.len() == 68 && key.ends_with(".rmb") && key.as_bytes()[..64].iter().all(u8::is_ascii_hexdigit), "invalid snapshot name");
    let cache = cache_dir(root).join(key);
    let map = mapped(path, Some(&cache.join("verified")))?;
    let receipt = cache.join("tree");
    let stamp = tree_stamp(candidates);
    let unchanged = cfg!(unix) && std::fs::read(&receipt).is_ok_and(|r| r == stamp);
    let (h, tail) = postcard::take_from_bytes::<Header>(&map[8..])?;
    ensure!(h.schema == CACHE_VERSION && h.model == model, "snapshot schema or embedding model mismatch");
    let mut offset = (map.len() - tail.len()).next_multiple_of(8);
    let mut take = |n: usize| -> Result<std::ops::Range<usize>> {
        let begin = offset;
        offset = begin.checked_add(n).filter(|&i| i <= map.len()).context("truncated snapshot")?;
        Ok(begin..offset)
    };
    let postings = take(h.postings)?;
    let vectors = take(h.vectors)?;
    let mut base = postcard::from_bytes::<Index>(&map[take(h.metadata)?])?;
    let mut records = HashMap::new();
    for (i, f) in base.files.iter().enumerate() {
        let len = u32::from_le_bytes(map[take(4)?].try_into()?) as usize;
        records.insert(f.path.as_str(), (i, take(len)?));
    }
    ensure!(offset == map.len(), "unexpected trailing data");
    let walk_ms = start.elapsed().as_millis();
    // The working tree, including new and deleted files, owns membership.
    // Never trust stamps from another machine or Git's assumption of cleanliness.
    let checked = candidates
        .par_iter()
        .map(|c| -> Result<_> {
            if unchanged {
                return Ok(records.get(c.path.as_str()).map(|(_, span)| Ok(span.clone())));
            }
            let bytes = std::fs::read(&c.abs)?;
            let src = String::from_utf8_lossy(&bytes);
            if looks_generated(&src) {
                return Ok(None);
            }
            if let Some((i, span)) = records.get(c.path.as_str()) {
                if base.files[*i].digest == crate::surgery::digest(&src) {
                    return Ok(Some(Ok(span.clone())));
                }
            }
            Ok(Some(Err(Box::new(parse::extract(&c.path, c.lang, &src)))))
        })
        .collect::<Result<Vec<_>>>()?;
    let mut stats = Stats { walk_ms, files_seen: candidates.len(), ..Default::default() };
    stats.files_cached = checked.iter().filter(|r| matches!(r, Some(Ok(_)))).count();
    stats.files_parsed = checked.iter().filter(|r| matches!(r, Some(Err(_)))).count();
    stats.parse_ms = start.elapsed().as_millis() - walk_ms;
    let mut index = if stats.files_parsed == 0 && stats.files_cached == base.files.len() {
        if !unchanged {
            let _ = snapshot::publish(&receipt, &stamp, false, false);
        }
        base.root = root.to_owned();
        base.path_ix = base.files.iter().enumerate().map(|(i, f)| (f.path.clone(), i as u32)).collect();
        for (i, s) in base.symbols.iter().enumerate() {
            base.by_name.entry(s.name.clone()).or_default().push(i as u32);
            base.names_lower.push(s.name.to_ascii_lowercase());
        }
        base.bm25.mount(map.clone(), postings, h.terms)?;
        base.dense.mount(map, vectors)?;
        base
    } else {
        drop(records);
        drop(base);
        let kept = candidates
            .iter()
            .zip(checked)
            .filter_map(|(c, row)| Some((c, row?)))
            .map(|(c, row)| -> Result<_> {
                let facts = match row {
                    Ok(span) => postcard::from_bytes(&map[span])?,
                    Err(f) => *f,
                };
                Ok((c, CacheEntry { mtime: c.mtime, size: c.size, facts }))
            })
            .collect::<Result<Vec<_>>>()?;
        assemble_with_snapshot(root.to_owned(), kept, None)
    };
    index.model_id = model;
    index.deferred = deferred;
    index.fingerprint = fp;
    index.git = git_info(root);
    stats.total_ms = start.elapsed().as_millis();
    stats.graph_ms = stats.total_ms - stats.parse_ms - walk_ms;
    index.stats = stats;
    Ok(index)
}

/// Checkout-local receipt only, never sent to another host. Unix file stamps
/// include inode and ctime. A different tree always revalidates source bytes.
fn tree_stamp(files: &[Candidate]) -> [u8; 32] {
    let mut hash = Sha256::new();
    for f in files {
        hash.update(f.path.len().to_le_bytes());
        hash.update(f.path.as_bytes());
        hash.update(f.size.to_le_bytes());
        hash.update(f.mtime.to_le_bytes());
    }
    hash.finalize().into()
}
