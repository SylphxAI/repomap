//! A local traversal receipt for immutable mounts. Recheck every candidate,
//! including zero-length and oversized files. An entry in a directory can
//! appear or disappear only by changing that directory. Any such change or
//! change in ignore policy sends us back to the canonical ignore walker.
use super::*;
use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Default)]
pub(super) struct Trace {
    invalid: AtomicBool,
    dirs: Mutex<Vec<PathBuf>>,
    pub(super) before: Arc<Before>,
    files: Mutex<Vec<PathBuf>>,
}

// Capture policy inputs before each directory is sent to the walker.
// In particular, the visitor alone runs too late to witness an edit made
// between reading a directory and returning its first child.
#[derive(Default)]
pub(super) struct Before {
    states: Mutex<HashMap<PathBuf, Option<Directory>>>,
    policy: Mutex<Option<Policy>>,
}
#[derive(PartialEq, Eq)]
struct Directory {
    meta: Entry,
    rules: Vec<Entry>,
    git: Option<PathBuf>,
}
impl Directory {
    fn read(path: &Path) -> Option<Self> {
        let meta = entry(path, true)?;
        let mut rules = Vec::new();
        for name in RULES {
            control(&mut rules, path.join(name))?;
        }
        let marker = path.join(".git");
        let git = match fs::symlink_metadata(&marker) {
            Ok(m) if m.is_dir() => {
                control(&mut rules, marker.join("info/exclude"))?;
                // Remember the marker directory too. An exclude file can
                // be created below it without changing the repository root.
                Some(marker)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            _ => return None,
        };
        Some(Self { meta, rules, git })
    }
}
impl Before {
    pub(super) fn begin(&self, root: &Path) {
        *self.policy.lock().unwrap() = policy(root, &[]);
        self.observe(root);
    }
    pub(super) fn observe(&self, dir: &Path) {
        let saved = Directory::read(dir);
        self.states.lock().unwrap().entry(dir.to_owned()).or_insert(saved);
    }
}

impl Trace {
    pub(super) fn failed(&self) {
        self.invalid.store(true, Ordering::Relaxed)
    }
    pub(super) fn directory(&self, p: &Path) {
        self.dirs.lock().unwrap().push(p.to_owned())
    }
    pub(super) fn file(&self, p: &Path) {
        self.files.lock().unwrap().push(p.to_owned())
    }
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
struct Entry {
    path: PathBuf,
    stamp: u64,
    device: u64,
}

fn entry(p: &Path, dir: bool) -> Option<Entry> {
    let m = fs::symlink_metadata(p).ok()?;
    if !(if dir { m.is_dir() } else { m.is_file() }) {
        return None;
    }
    #[cfg(unix)]
    let device = std::os::unix::fs::MetadataExt::dev(&m);
    #[cfg(not(unix))]
    let device = 0;
    Some(Entry { path: p.to_owned(), stamp: walk::file_stamp(&m), device })
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
struct Policy {
    global: Option<PathBuf>,
    files: Vec<Entry>,
}

fn control(paths: &mut Vec<Entry>, p: PathBuf) -> Option<()> {
    match fs::symlink_metadata(&p) {
        Ok(m) if m.is_file() => paths.push(entry(&p, false)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        _ => return None,
    }
    Some(())
}

// An ignore file in a parent, the configured global excludes file, and
// .git/info/exclude can change without modifying a traversed directory.
fn policy(root: &Path, git_dirs: &[PathBuf]) -> Option<Policy> {
    let global = ignore::gitignore::gitconfig_excludes_path();
    let mut files = vec![];
    if let Some(p) = &global {
        control(&mut files, p.clone())?;
    }
    for p in root.ancestors().skip(1) {
        for name in RULES {
            control(&mut files, p.join(name))?;
        }
        git_excludes(&mut files, &p.join(".git"))?;
    }
    for dir in git_dirs {
        git_excludes(&mut files, dir)?;
    }
    Some(Policy { global, files })
}
fn git_excludes(files: &mut Vec<Entry>, dir: &Path) -> Option<()> {
    match fs::symlink_metadata(dir) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(()),
        // A linked worktree can refer to an external gitdir or commondir.
        // Keep those on the canonical walker.
        Ok(m) if m.is_dir() => control(files, dir.join("info/exclude")),
        _ => None,
    }
}

const RULES: [&str; 3] = [".gitignore", ".ignore", ".repomapignore"];
#[derive(Serialize, Deserialize)]
struct Inventory {
    root: PathBuf,
    dirs: Vec<Entry>,
    rules: Vec<Entry>,
    git: Vec<PathBuf>,
    policy: Policy,
    files: Vec<PathBuf>,
}

impl Inventory {
    fn record(root: &Path, trace: Trace) -> Option<Self> {
        if trace.invalid.into_inner() {
            return None;
        }
        let before = Arc::try_unwrap(trace.before).ok()?;
        let mut controls = before.policy.into_inner().ok()??;
        let mut states = before.states.into_inner().ok()?;
        let paths = trace.dirs.into_inner().ok()?;
        if states.len() != paths.len() {
            return None;
        }
        let mut git = vec![];
        let mut rules = vec![];
        let mut dirs = vec![];
        for p in paths {
            let observed = states.remove(&p)??;
            if observed != Directory::read(&p)? {
                return None;
            }
            dirs.push(observed.meta);
            for rule in observed.rules {
                if rule.path.ends_with(".git/info/exclude") {
                    controls.files.push(rule);
                } else {
                    rules.push(rule);
                }
            }
            git.extend(observed.git);
        }
        if controls != policy(root, &git)? {
            return None;
        }
        if !dirs.iter().any(|d| d.path == root) {
            return None;
        }
        let mut files = trace.files.into_inner().ok()?;
        files.sort_unstable();
        Some(Self { root: root.to_owned(), dirs, rules, policy: controls, git, files })
    }
    fn recheck(self, root: &Path) -> Option<Vec<Candidate>> {
        if self.root != root || policy(root, &self.git)? != self.policy {
            return None;
        }
        if !self.rules.iter().all(|r| entry(&r.path, false).as_ref() == Some(r)) {
            return None;
        }
        if !self.dirs.par_iter().all(|d| entry(&d.path, true).as_ref() == Some(d)) {
            return None;
        }
        let rows: Option<Vec<_>> = self
            .files
            .into_par_iter()
            .map(|abs| {
                let rel = abs.strip_prefix(root).ok()?;
                if rel.components().any(|c| !matches!(c, std::path::Component::Normal(_))) {
                    return None;
                }
                let m = fs::symlink_metadata(&abs).ok()?;
                if !m.is_file() {
                    return None;
                }
                let size = m.len();
                if size == 0 || size > walk::MAX_FILE_BYTES {
                    return Some(None);
                }
                let path = rel.to_str()?.replace('\\', "/");
                let lang = Lang::from_path(&path);
                Some(Some(Candidate { abs, path, mtime: walk::file_stamp(&m), size, lang }))
            })
            .collect();
        let mut rows: Vec<_> = rows?.into_iter().flatten().collect();
        // PathBuf order compares components. Index order compares bytes.
        rows.sort_unstable_by(|a, b| a.path.cmp(&b.path));
        Some(rows)
    }
}

pub(super) fn candidates(root: &Path) -> Result<Vec<Candidate>> {
    if !cfg!(unix) {
        return walk(root);
    }
    let file = cache_dir(root).join(format!("inventory-{CACHE_VERSION}"));
    if let Some(rows) = fs::read(&file).ok().and_then(|bytes| postcard::from_bytes::<Inventory>(&bytes).ok()).and_then(|i| i.recheck(root))
    {
        return Ok(rows);
    }
    let trace = Trace::default();
    let rows = walk::scan(root, Some(&trace))?;
    if let Some(inv) = Inventory::record(root, trace) {
        let _ = snapshot::publish(&file, &inv, false, false);
    }
    Ok(rows)
}

#[cfg(all(unix, test))]
mod tests {
    use super::*;
    #[test]
    fn changes_invalidate_the_first_inventory() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        fs::write(root.join("old.rs"), "fn old() {}").unwrap();
        assert_eq!(candidates(&root).unwrap().len(), 1);
        fs::write(root.join(".repomapignore"), "old.rs\n").unwrap();
        fs::write(root.join("new.rs"), "fn new() {}").unwrap();
        for _ in 0..3 {
            let rows = candidates(&root).unwrap();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].path, "new.rs");
        }
    }

    #[test]
    fn refuse_to_seed_a_mixed_generation() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let dir = root.join("src");
        fs::create_dir(&dir).unwrap();
        let ignore = dir.join(".gitignore");
        fs::write(&ignore, "a.rs").unwrap();
        fs::write(dir.join("b.rs"), "fn b() {}").unwrap();
        for pass in 0..3 {
            let trace = Trace::default();
            walk::scan(&root, Some(&trace)).unwrap();
            match pass {
                0 => fs::write(&ignore, "b.rs\n").unwrap(),
                1 => fs::write(dir.join("new.rs"), "fn c() {}").unwrap(),
                _ => {
                    trace.before.states.lock().unwrap().remove(&dir);
                }
            }
            assert!(Inventory::record(&root, trace).is_none());
        }
    }

    #[test]
    fn membership_and_policy_revalidate_local_receipts() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let file = root.join("src/a.py");
        let ignore = root.join("src/.gitignore");
        fs::create_dir(root.join("src")).unwrap();
        fs::write(&file, "").unwrap();
        fs::write(&ignore, "b.py\n").unwrap();
        fs::write(root.join("src/b.py"), "print(1)").unwrap();
        let record = || {
            let trace = Trace::default();
            walk::scan(&root, Some(&trace)).unwrap();
            Inventory::record(&root, trace).unwrap()
        };
        let before = record();
        fs::write(&file, "print(1)").unwrap();
        assert_eq!(before.recheck(&root).unwrap().len(), 1);
        let before = record();
        fs::write(&ignore, "a.py\n").unwrap();
        assert!(before.recheck(&root).is_none());
        assert_eq!(walk(&root).unwrap()[0].path, "src/b.py");
        let before = record();
        fs::write(root.join("src/c.py"), "print(2)").unwrap();
        assert!(before.recheck(&root).is_none());
        let before = record();
        fs::remove_file(&file).unwrap();
        assert!(before.recheck(&root).is_none());
    }
}
