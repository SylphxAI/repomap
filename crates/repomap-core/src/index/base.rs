//! Portable, read-only snapshots. The operator supplies the content address.
//! The graph, vectors and posting sections are independent of checkout paths,
//! filesystem timestamps, remotes and compiler artifacts.
use super::*;
use anyhow::ensure;
use memmap2::Mmap;
use sha2::{Digest, Sha256};
use std::io::Write;
use std::sync::Arc;

const MAGIC: &[u8; 8] = b"RMAP2V02";
#[derive(Serialize, Deserialize)]
struct Header {
    schema: u32,
    model: String,
    terms: usize,
    postings: usize,
    vectors: usize,
    metadata: usize,
    pages: usize,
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
        self.bm25.prepare_names(self);
        let pages = self.symbols.pack(self)?;
        let meta = postcard::to_stdvec(self)?;
        let header = Header {
            schema: CACHE_VERSION,
            model: self.model_id.into(),
            terms: self.bm25.terms(),
            postings: postings.len(),
            vectors: vectors.len(),
            metadata: meta.len(),
            pages: pages.len(),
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
        for section in [prefix.as_slice(), postings.as_slice(), vectors, meta.as_slice(), pages.as_slice()] {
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
        let key = format!("{:x}.rmb", hasher.finalize());
        let dest = dir.join(&key);
        let cache = cache_dir(&self.root).join(key);
        let verified = cache.join("verified");
        match tmp.persist_noclobber(&dest) {
            Ok(file) => {
                // The writer hashed every byte of this inode. A path lookup
                // after publication could observe a replacement instead.
                if cfg!(unix) {
                    let meta = file.metadata()?;
                    let _ = snapshot::publish(&verified, &(walk::file_stamp(&meta), meta.len()), false, false);
                }
            }
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => {
                mapped(&dest, Some(&verified))?;
            }
            Err(e) => return Err(e.error.into()),
        }
        if cfg!(unix) {
            // A concurrently edited tree remains a valid export. Only its
            // optional, checkout-local acceleration receipts must be withheld.
            let _ = self.verify_checkout(&cache.join("tree"));
        }
        Ok(dest)
    }

    fn verify_checkout(&self, receipt: &Path) -> Result<()> {
        let (rows, _) = defer_fixtures(inventory::candidates(&self.root)?, &BuildOptions::default());
        let hashed = source_digests(&rows)?;
        let mut stamps = vec![0; self.files.len()];
        let mut count = 0;
        for (c, digest) in rows.iter().zip(hashed) {
            let Some(digest) = digest else { continue };
            let &id = self.path_ix.get(&c.path).context("new file during export")?;
            let f = &self.files[id as usize];
            ensure!(c.mtime != 0 && c.size == f.bytes && f.digest == digest && stamps[id as usize] == 0, "tree changed during export");
            stamps[id as usize] = c.mtime;
            count += 1;
        }
        ensure!(count == self.files.len(), "missing file during export");
        save_stamps(receipt, &stamps);
        snapshot::publish(receipt, &tree_stamp(&rows), false, false)?;
        Ok(())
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

type SourceDigests = Vec<Option<[u8; 32]>>;

fn source_digests(rows: &[Candidate]) -> Result<SourceDigests> {
    rows.par_iter()
        .map(|c| {
            let bytes = std::fs::read(&c.abs)?;
            let src = String::from_utf8_lossy(&bytes);
            Ok((!looks_generated(&src)).then(|| crate::surgery::digest(&src)))
        })
        .collect()
}

fn save_stamps(receipt: &Path, stamps: &[u64]) {
    let ledger = receipt.with_file_name("verified-rows");
    let binding = snapshot::digest(ledger.as_os_str().as_encoded_bytes());
    let _ = snapshot::publish(&ledger, &(binding, stamps), true, true);
}

pub(super) fn load(root: &Path, path: &Path, opts: &BuildOptions, start: Instant, loading: std::thread::JoinHandle<()>) -> Result<Index> {
    let cache = mount_cache(root, path)?;
    let fresh = !cache.join("verified").exists();
    std::thread::scope(|scope| {
        // Overlap the two independent validations on a transferred base.
        // Do not retain source bytes or accept the sender's filesystem stamps.
        let walking = scope.spawn(|| -> Result<_> {
            let (rows, deferred) = defer_fixtures(inventory::candidates(root)?, opts);
            let hashes = if fresh { Some(source_digests(&rows)?) } else { None };
            Ok((rows, deferred, hashes))
        });
        let mounted = open(root, path, &cache)?;
        let (candidates, deferred, hashes) = walking.join().map_err(|_| anyhow::anyhow!("walk failed"))??;
        loading.join().map_err(|_| anyhow::anyhow!("model load failed"))?;
        mounted.attach(root, &candidates, deferred, start, hashes.as_deref())
    })
}

struct Mounted {
    base: Index,
    map: Arc<Mmap>,
    receipt: PathBuf,
    model: String,
    facts: usize,
}

fn mount_cache(root: &Path, path: &Path) -> Result<PathBuf> {
    ensure!(cfg!(target_endian = "little") && std::env::var_os("REPOMAP_BINDINGS").is_none(), "unsupported snapshot configuration");
    ensure!(!path.canonicalize()?.starts_with(root), "base must reside outside the checkout");
    let key = path.file_name().and_then(|s| s.to_str()).context("missing snapshot address")?;
    ensure!(key.len() == 68 && key.ends_with(".rmb") && key.as_bytes()[..64].iter().all(u8::is_ascii_hexdigit), "invalid snapshot name");
    Ok(cache_dir(root).join(key))
}

fn open(root: &Path, path: &Path, cache: &Path) -> Result<Mounted> {
    let map = mapped(path, Some(&cache.join("verified")))?;
    let receipt = cache.join("tree");
    let (h, tail) = postcard::take_from_bytes::<Header>(&map[8..])?;
    ensure!(h.schema == CACHE_VERSION, "snapshot schema or embedding model mismatch");
    let mut offset = (map.len() - tail.len()).next_multiple_of(8);
    let mut take = |n: usize| -> Result<std::ops::Range<usize>> {
        let begin = offset;
        offset = begin.checked_add(n).filter(|&i| i <= map.len()).context("truncated snapshot")?;
        Ok(begin..offset)
    };
    let postings = take(h.postings)?;
    let vectors = take(h.vectors)?;
    let mut base = postcard::from_bytes::<Index>(&map[take(h.metadata)?])?;
    base.symbols = super::pages::Symbols::mount(map.clone(), take(h.pages)?, base.sym_rank.len())?;
    base.root = root.to_owned();
    base.path_ix = base.files.iter().enumerate().map(|(i, f)| (f.path.clone(), i as u32)).collect();
    base.bm25.mount(map.clone(), postings, h.terms)?;
    base.dense.mount(map.clone(), vectors)?;
    Ok(Mounted { base, map, receipt, model: h.model, facts: offset })
}

impl Mounted {
    fn attach(
        self,
        root: &Path,
        candidates: &[Candidate],
        deferred: Vec<DeferredDir>,
        start: Instant,
        hashes: Option<&[Option<[u8; 32]>]>,
    ) -> Result<Index> {
        let Self { base, map, receipt, model: required, facts: mut offset } = self;
        let mut base = base;
        let model = crate::semantic::model_id();
        ensure!(model == required, "snapshot schema or embedding model mismatch");
        let fp = fingerprint_of(candidates);
        let stamp = tree_stamp(candidates);
        let unchanged = cfg!(unix) && std::fs::read(&receipt).is_ok_and(|r| r == stamp);
        if unchanged {
            let elapsed = start.elapsed().as_millis();
            base.model_id = model;
            base.deferred = deferred;
            base.fingerprint = fp;
            base.stats = Stats {
                walk_ms: elapsed,
                total_ms: elapsed,
                files_seen: candidates.len(),
                files_cached: base.files.len(),
                ..Default::default()
            };
            return Ok(base);
        }
        let mut take = |n: usize| -> Result<std::ops::Range<usize>> {
            let begin = offset;
            offset = begin.checked_add(n).filter(|&i| i <= map.len()).context("truncated snapshot")?;
            Ok(begin..offset)
        };
        let mut records = HashMap::new();
        for (i, f) in base.files.iter().enumerate() {
            let len = u32::from_le_bytes(map[take(4)?].try_into()?) as usize;
            records.insert(f.path.as_str(), (i, take(len)?));
        }
        ensure!(offset == map.len(), "unexpected trailing data");
        let walk_ms = start.elapsed().as_millis();
        // These optional stamps only describe files previously checked against
        // this exact base in the local checkout. Always walk the current tree.
        let ledger = receipt.with_file_name("verified-rows");
        let binding = snapshot::digest(ledger.as_os_str().as_encoded_bytes());
        let stamps = read_stamps(&ledger, base.files.len(), binding);
        // The working tree, including new and deleted files, owns membership.
        // Never trust stamps from another machine or Git's assumption of cleanliness.
        let checked = candidates
            .par_iter()
            .enumerate()
            .map(|(row, c)| -> Result<_> {
                let record = records.get(c.path.as_str());
                if let Some(digests) = hashes {
                    let Some(digest) = digests[row] else { return Ok(None) };
                    if let Some((i, span)) = record {
                        if base.files[*i].digest == digest {
                            return Ok(Some(Ok(span.clone())));
                        }
                    }
                }
                if let Some((i, span)) = record {
                    if c.size == base.files[*i].bytes && c.mtime != 0 && stamps.get(*i) == Some(&c.mtime) {
                        return Ok(Some(Ok(span.clone())));
                    }
                }
                let bytes = std::fs::read(&c.abs)?;
                let src = String::from_utf8_lossy(&bytes);
                if looks_generated(&src) {
                    return Ok(None);
                }
                if let Some((i, span)) = record {
                    if base.files[*i].digest == crate::surgery::digest(&src) {
                        return Ok(Some(Ok(span.clone())));
                    }
                }
                Ok(Some(Err(Box::new(parse::extract(&c.path, c.lang, &src)))))
            })
            .collect::<Result<Vec<_>>>()?;
        if cfg!(unix) && stamps.is_empty() && !base.files.is_empty() {
            let mut verified = vec![0u64; base.files.len()];
            for (c, row) in candidates.iter().zip(&checked) {
                if matches!(row, Some(Ok(_))) {
                    verified[records[c.path.as_str()].0] = c.mtime;
                }
            }
            // Reuse the atomic, checksummed cache writer. Zero is always a miss.
            save_stamps(&receipt, &verified);
        }
        let mut stats = Stats { walk_ms, files_seen: candidates.len(), ..Default::default() };
        stats.files_cached = checked.iter().filter(|r| matches!(r, Some(Ok(_)))).count();
        stats.files_parsed = checked.iter().filter(|r| matches!(r, Some(Err(_)))).count();
        stats.parse_ms = start.elapsed().as_millis() - walk_ms;
        let mut index = if stats.files_parsed == 0 && stats.files_cached == base.files.len() {
            let _ = snapshot::publish(&receipt, &stamp, false, false);
            base
        } else {
            drop(records);

            git::with_git_info(root, || {
                // Indexed parallel iterators preserve candidate order, hence file IDs.
                let decoded = candidates
                    .par_iter()
                    .with_min_len(128)
                    .zip(checked)
                    .map(|(c, row)| -> Result<_> {
                        let Some(row) = row else { return Ok(None) };
                        let facts = match row {
                            Ok(span) => postcard::from_bytes(&map[span])?,
                            Err(f) => *f,
                        };
                        Ok(Some((c, CacheEntry { mtime: c.mtime, size: c.size, facts })))
                    })
                    .collect::<Result<Vec<_>>>()?;
                Ok(assemble_with_snapshot(root.to_owned(), decoded.into_iter().flatten().collect(), None, Some(&base.prior_edges()?)))
            })?
        };
        index.model_id = model;
        index.deferred = deferred;
        index.fingerprint = fp;
        stats.total_ms = start.elapsed().as_millis();
        stats.graph_ms = stats.total_ms - stats.parse_ms - walk_ms;
        stats.reused_ranking = index.stats.reused_ranking;
        stats.reused_graph_rows = index.stats.reused_graph_rows;
        stats.relinked_graph_rows = index.stats.relinked_graph_rows;
        index.stats = stats;
        Ok(index)
    }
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

// Ordered by base row, never by traversal position. Removing an unrelated
// file or inserting a path cannot transfer its stamp to a different source.
fn read_stamps(path: &Path, count: usize, binding: [u8; 32]) -> Vec<u64> {
    fn checked(path: &Path, count: usize, binding: [u8; 32]) -> Option<Vec<u64>> {
        use std::io::Read;
        let m = path.symlink_metadata().ok()?;
        let max = 74 + 10 * count as u64;
        if !m.is_file() || m.len() > max {
            return None;
        }
        let mut buf = Vec::with_capacity(m.len() as usize);
        std::fs::File::open(path).ok()?.take(max + 1).read_to_end(&mut buf).ok()?;
        let (body, sum) = buf.split_at_checked(buf.len().checked_sub(32)?)?;
        if snapshot::digest(body) != sum {
            return None;
        }
        let (len, mut bytes) = postcard::take_from_bytes::<usize>(body.strip_prefix(&binding)?).ok()?;
        if len != count || len > bytes.len() {
            return None;
        }
        let mut entries = Vec::with_capacity(len);
        for _ in 0..len {
            let (stamp, tail) = postcard::take_from_bytes::<u64>(bytes).ok()?;
            entries.push(stamp);
            bytes = tail;
        }
        bytes.is_empty().then_some(entries)
    }
    if cfg!(unix) {
        checked(path, count, binding).unwrap_or_default()
    } else {
        Vec::new()
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    #[test]
    fn validated_rows_reject_corruption_and_other_bases() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("receipt");
        let rows = vec![123u64, 0, u64::MAX];
        let binding = [7u8; 32];
        snapshot::publish(&path, &(binding, &rows), true, true).unwrap();
        assert_eq!(read_stamps(&path, 3, binding), rows);
        assert!(read_stamps(&path, 3, [8; 32]).is_empty());
        assert!(read_stamps(&path, 2, binding).is_empty());
        let mut raw = std::fs::read(&path).unwrap();
        raw[34] ^= 1;
        std::fs::write(&path, raw).unwrap();
        assert!(read_stamps(&path, 3, binding).is_empty());
    }
}
