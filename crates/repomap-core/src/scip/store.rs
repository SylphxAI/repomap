use super::wire;
use anyhow::{ensure, Context, Result};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::{File, Metadata};
use std::io::{BufRead, BufReader, Seek};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Site {
    pub doc: usize,
    pub id: usize,
    pub line: u32,
    pub start: u32,
    pub end: u32,
    pub roles: i32,
}

impl Site {
    pub fn definition(&self) -> bool {
        self.roles & 1 != 0
    }
}

#[derive(Default)]
pub(super) struct Links {
    pub uses: Vec<usize>,
    def: Option<usize>,
    ambiguous: bool,
}

impl Links {
    pub fn definition<'a>(&self, sites: &'a [Site]) -> Option<&'a Site> {
        if self.ambiguous {
            None
        } else {
            Some(&sites[self.def?])
        }
    }
}

pub(super) struct Source {
    pub path: String,
    pub encoding: i32,
    pub digest: Option<[u8; 32]>,
    pub sites: std::ops::Range<usize>,
}

#[derive(Default)]
pub(super) struct Database {
    pub docs: Vec<Source>,
    pub paths: HashMap<String, usize>,
    pub sites: Vec<Site>,
    pub links: Vec<Links>,
}

type Manifest = HashMap<String, [u8; 32]>;

fn manifest(src: impl BufRead, artifact: &mut File, name: &str) -> Result<Manifest> {
    let mut lines = src.lines();
    let mut hash = Sha256::new();
    std::io::copy(artifact, &mut hash)?;
    artifact.rewind()?;
    let expected = format!("{:x}  {name}", hash.finalize());
    ensure!(lines.next().context("empty SCIP manifest")?? == expected, "wrong SCIP artifact");
    let mut paths = HashMap::new();
    for line in lines {
        let line = line?;
        let (digest, path) = line.split_once("  ").context("missing path")?;
        ensure!(digest.is_ascii() && digest.len() == 64, "invalid SHA-256");
        let mut hash = [0u8; 32];
        for (i, byte) in hash.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&digest[i * 2..i * 2 + 2], 16)?;
        }
        ensure!(paths.insert(path.to_owned(), hash).is_none(), "duplicate SCIP manifest path");
    }
    Ok(paths)
}

impl Database {
    pub(super) fn load(reader: impl BufRead, hashes: &Manifest) -> Result<Self> {
        let mut names = HashMap::new();
        let mut db = Self::default();
        wire::documents(reader, |doc| {
            let path = doc.path;
            ensure!(!path.contains('\\') && !path.split('/').any(|part| matches!(part, "" | "." | "..")), "noncanonical SCIP path");
            let pos = db.docs.len();
            ensure!(db.paths.insert(path.clone(), pos).is_none(), "duplicate SCIP document");
            let digest = if doc.text.is_empty() {
                hashes.get(&path).copied()
            } else {
                let actual: [u8; 32] = Sha256::digest(doc.text.as_bytes()).into();
                ensure!(hashes.get(&path).is_none_or(|h| *h == actual), "inconsistent SCIP source");
                Some(actual)
            };
            let from = db.sites.len();
            for occ in doc.occurrences {
                let Some((line, start, end)) = occ.identifier() else { continue };
                // Local symbols are document-scoped. Forward declarations are
                // neither unique canonical definitions nor direct references.
                if occ.roles & 64 != 0 || occ.symbol.is_empty() || occ.symbol.starts_with("local ") {
                    continue;
                }
                let id = *names.entry(occ.symbol).or_insert_with(|| {
                    db.links.push(Links::default());
                    db.links.len() - 1
                });
                let link = &mut db.links[id];
                let site = Site { doc: pos, id, line, start, end, roles: occ.roles };
                if site.definition() {
                    if link.def.replace(db.sites.len()).is_some() {
                        link.ambiguous = true;
                    }
                } else {
                    link.uses.push(db.sites.len());
                }
                db.sites.push(site);
            }
            db.docs.push(Source { path, encoding: doc.encoding, digest, sites: from..db.sites.len() });
            Ok(())
        })?;
        Ok(db)
    }
}

#[derive(PartialEq)]
struct Stamp {
    len: u64,
    modified: SystemTime,
    #[cfg(unix)]
    identity: (u64, u64, i64, i64),
}

impl Stamp {
    fn read(meta: Metadata) -> Result<Self> {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        ensure!(meta.is_file(), "expected regular file");
        Ok(Self {
            len: meta.len(),
            modified: meta.modified()?,
            #[cfg(unix)]
            identity: (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec()),
        })
    }
}

#[derive(PartialEq)]
struct Key {
    path: PathBuf,
    artifact: Stamp,
    manifest: Option<Stamp>,
}

impl Key {
    fn read(path: &Path, side: &Path) -> Result<Self> {
        let manifest = match side.metadata() {
            Ok(meta) => Some(Stamp::read(meta)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        Ok(Self { path: path.to_owned(), artifact: Stamp::read(path.metadata()?)?, manifest })
    }
}

// Only the most recently selected artifact is retained. Source verification
// happens after releasing this lock, separately for each query and repository.
pub(super) fn cached(path: &Path) -> Result<Arc<Database>> {
    static LAST: Mutex<Option<(Key, Arc<Database>)>> = Mutex::new(None);
    let mut side = path.as_os_str().to_owned();
    side.push(".sha256");
    let side = Path::new(&side);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let key = Key::read(path, side)?;
    if let Some((_, db)) = last.as_ref().filter(|(k, _)| *k == key) {
        return Ok(db.clone());
    }
    let mut file = File::open(path)?;
    let hashes = if key.manifest.is_some() {
        let name = path.file_name().and_then(|s| s.to_str()).context("invalid file name")?;
        manifest(BufReader::new(File::open(side)?), &mut file, name)?
    } else {
        HashMap::new()
    };
    let db = Arc::new(Database::load(BufReader::new(file), &hashes)?);
    ensure!(Key::read(path, side)? == key, "SCIP input changed during load");
    *last = Some((key, db.clone()));
    Ok(db)
}
