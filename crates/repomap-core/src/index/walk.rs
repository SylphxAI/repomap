#![forbid(unsafe_code)]

use super::containment::under;
use super::*;
use crate::kernels;
pub(super) const MAX_FILE_BYTES: u64 = 1_000_000;

/// Directories skipped even when they are not git-ignored.
const DEFAULT_IGNORES: &[&str] = &[
    "node_modules",
    "bower_components",
    "vendor",
    "third_party",
    "dist",
    "build",
    "out",
    "target",
    "coverage",
    "__pycache__",
    ".venv",
    "venv",
    ".tox",
    ".mypy_cache",
    ".pytest_cache",
    ".next",
    ".nuxt",
    ".svelte-kit",
    ".turbo",
    ".cache",
    ".gradle",
    ".idea",
    ".vscode",
    "Pods",
    "DerivedData",
];

/// Exact directory names excluded by the walker, even with custom ignore files.
pub fn is_ignored_directory(name: &str) -> bool {
    DEFAULT_IGNORES.contains(&name)
}

const IGNORED_FILES: &[&str] = &[
    "*.min.js",
    "*.min.css",
    "*.map",
    "*.lock",
    "package-lock.json",
    "pnpm-lock.yaml",
    "yarn.lock",
    "bun.lockb",
    "*.pb.go",
    "*_pb2.py",
    "*.generated.*",
    "*.snap",
];

pub fn is_test_path(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    p.split('/').any(|s| is_test_segment(s) || s == "testdata") || has_test_name(path)
}

/// The filename half of `is_test_path`.
fn has_test_name(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    let name = p.rsplit('/').next().unwrap_or(&p);
    // `test_x.py`, but not a library such as `lib/test_functions.bash`.
    (name.starts_with("test_") && matches!(name.rsplit('.').next(), Some("py" | "rb" | "c" | "cc" | "cpp" | "lua" | "dart" | "php")))
        || name.contains(".test.")
        || name.contains(".spec.")
        || name.contains("_test.")
        || name.contains("_spec.")
        || {
            // Java-like languages name tests by a capitalised suffix (FooTest, FooTests, FooSpec,
            // FooIT); match case-sensitively so `Commit.java` or `Latest.cs` stay source.
            let orig = path.rsplit('/').next().unwrap_or(path);
            let (stem, ext) = orig.rsplit_once('.').unwrap_or((orig, ""));
            matches!(ext.to_ascii_lowercase().as_str(), "java" | "kt" | "kts" | "scala" | "groovy" | "php" | "cs" | "swift")
                && ["Test", "Tests", "Spec", "IT"].iter().any(|w| stem.ends_with(w))
        }
}

pub struct BuildOptions {
    pub use_cache: bool,
    /// Index fixture trees too (`--include-fixtures`, or `REPOMAP_INCLUDE_FIXTURES=1`).
    pub include_fixtures: bool,
    /// Path prefixes to index even when they sit in a deferred fixture tree
    /// (set when a query or path targets one).
    pub include: Vec<String>,
    /// Files a fixture tree needs before it is deferred.
    pub fixture_threshold: usize,
}

impl Default for BuildOptions {
    fn default() -> Self {
        Self {
            use_cache: true,
            include_fixtures: std::env::var("REPOMAP_INCLUDE_FIXTURES").is_ok_and(|v| !matches!(v.as_str(), "" | "0" | "false")),
            include: Vec::new(),
            fixture_threshold: FIXTURE_DEFER_MIN,
        }
    }
}

/// A fixture tree left out of the index, and how many files it holds.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeferredDir {
    pub dir: String,
    pub files: usize,
}

/// A fixture-like tree with at least this many files is deferred.
pub const FIXTURE_DEFER_MIN: usize = 1000;

fn is_test_segment(s: &str) -> bool {
    matches!(s, "test" | "tests" | "__tests__" | "spec" | "specs" | "e2e")
}

// Feed only directory segments to selection.sx. States 3 and 4 emit a prefix.
fn fixture_prefixes(path: &str) -> impl Iterator<Item = &str> {
    let mut start = 0;
    let mut state = 0;
    path.match_indices('/').filter_map(move |(end, _)| {
        let segment = match &path[start..end] {
            "src" => 1,
            s if is_test_segment(s) => 2,
            "testdata" | "fixtures" | "__fixtures__" | "__snapshots__" => 3,
            "lib" | "source" => 4,
            _ => 0,
        };
        start = end + 1;
        state = kernels::fixture_step(state, segment);
        (state >= 3).then_some(&path[..end])
    })
}

/// Fixture-like trees among `paths` with at least `min` files: a directory
/// named like test data (`testdata`, `fixtures`, `__fixtures__`,
/// `__snapshots__`), or the shallowest directory strictly below a test
/// directory (`tests/cases`). The result maps each tree to its file count;
/// trees never nest. Unit tests beside code, and flat `tests/` folders, stay.
pub fn fixture_trees<'a>(paths: impl Iterator<Item = &'a str>, min: usize) -> Vec<DeferredDir> {
    // Keep only potential fixtures for the second pass. Ordinary paths
    // need no segment allocations and are scanned only once.
    let mut candidates = Vec::new();
    let mut counts: HashMap<&str, (usize, usize)> = HashMap::new();
    for path in paths {
        let mut dirs = fixture_prefixes(path).peekable();
        if dirs.peek().is_none() {
            continue;
        }
        candidates.push(path);
        let named = usize::from(has_test_name(path));
        for dir in dirs {
            let count = counts.entry(dir).or_default();
            count.0 += 1;
            count.1 += named;
        }
    }
    // Real tests (named like tests) are at least 10%: keep indexed.
    counts.retain(|_, (n, named)| kernels::defer_fixture(*n as u64, *named as u64, min as u64) == 1);
    if counts.is_empty() {
        return Vec::new();
    }
    let mut trees: HashMap<&str, usize> = HashMap::new();
    for path in candidates {
        if let Some(dir) = fixture_prefixes(path).find(|d| counts.contains_key(d)) {
            *trees.entry(dir).or_default() += 1;
        }
    }
    let mut v: Vec<DeferredDir> = trees.into_iter().map(|(dir, files)| DeferredDir { dir: dir.to_string(), files }).collect();
    v.sort_by(|a, b| a.dir.cmp(&b.dir));
    v
}

pub fn included(path: &str, include: &[String]) -> bool {
    include.iter().any(|i| {
        let i = i.trim_matches('/');
        !i.is_empty() && (path == i || under(path, i))
    })
}

/// Split `candidates` into those to index and the fixture trees left out.
pub(super) fn defer_fixtures(candidates: Vec<Candidate>, opts: &BuildOptions) -> (Vec<Candidate>, Vec<DeferredDir>) {
    if opts.include_fixtures {
        return (candidates, Vec::new());
    }
    let trees = fixture_trees(candidates.iter().map(|c| c.path.as_str()), opts.fixture_threshold);
    if trees.is_empty() {
        return (candidates, trees);
    }
    let mut left: Vec<DeferredDir> = trees.iter().map(|t| DeferredDir { dir: t.dir.clone(), files: 0 }).collect();
    let mut kept = Vec::with_capacity(candidates.len());
    for c in candidates {
        match trees.iter().position(|t| under(&c.path, &t.dir)) {
            Some(i) if !included(&c.path, &opts.include) => left[i].files += 1,
            _ => kept.push(c),
        }
    }
    left.retain(|d| d.files > 0);
    (kept, left)
}

pub(super) struct Candidate {
    pub(super) path: String,
    pub(super) abs: PathBuf,
    pub(super) size: u64,
    pub(super) mtime: u64,
    pub(super) lang: Option<Lang>,
}

/// Cache entries and workspace fingerprints must agree on what constitutes a
/// change. An editor can atomically replace a file and restore its timestamp.
/// On Unix fold identity and inode change time into the existing stamp field.
pub(super) fn file_stamp(meta: &std::fs::Metadata) -> u64 {
    let modified = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos() as u64);
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let mut stamp = modified;
        for value in [meta.ino(), meta.ctime() as u64, meta.ctime_nsec() as u64] {
            stamp = (stamp ^ value).wrapping_mul(0x100000001b3);
        }
        stamp
    }
    #[cfg(not(unix))]
    modified
}

pub(super) fn walk(root: &Path) -> Result<Vec<Candidate>> {
    scan(root, None)
}

pub(super) fn scan(root: &Path, trace: Option<&inventory::Trace>) -> Result<Vec<Candidate>> {
    let mut ov = OverrideBuilder::new(root);
    for d in DEFAULT_IGNORES {
        ov.add(&format!("!{d}/"))?;
    }
    for f in IGNORED_FILES {
        ov.add(&format!("!{f}"))?;
    }
    let overrides = ov.build()?;
    let out = Mutex::new(Vec::new());
    if let Some(t) = trace {
        t.before.begin(root);
    }
    let mut builder = WalkBuilder::new(root);
    if let Some(t) = trace {
        let capture = t.before.clone();
        builder.filter_entry(move |e| {
            if e.file_type().is_some_and(|t| t.is_dir()) {
                capture.observe(e.path());
            }
            true
        });
    }
    builder
        .hidden(true)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .require_git(false)
        .add_custom_ignore_filename(".repomapignore")
        .overrides(overrides)
        .build_parallel()
        .run(|| {
            let out = &out;
            Box::new(move |entry| {
                let Ok(entry) = entry else {
                    if let Some(trace) = trace {
                        trace.failed();
                    }
                    return ignore::WalkState::Continue;
                };
                if let Some(trace) = trace {
                    if entry.error().is_some() {
                        trace.failed()
                    }
                    if entry.file_type().is_some_and(|t| t.is_dir()) {
                        trace.directory(entry.path());
                    }
                }
                if !entry.file_type().is_some_and(|t| t.is_file()) {
                    return ignore::WalkState::Continue;
                }
                let abs = entry.path();
                let Ok(rel) = abs.strip_prefix(root) else { return ignore::WalkState::Continue };
                let rel = rel.to_string_lossy().replace('\\', "/");
                let lang = Lang::from_path(&rel);
                // Module identity and import resolution consume go.mod from Index.files.
                if lang.is_none() && entry.file_name() != "go.mod" && !is_searchable_text(&rel) {
                    return ignore::WalkState::Continue;
                }
                if let Some(trace) = trace {
                    trace.file(abs);
                }
                let Ok(meta) = entry.metadata() else {
                    if let Some(trace) = trace {
                        trace.failed();
                    }
                    return ignore::WalkState::Continue;
                };
                if meta.len() > MAX_FILE_BYTES || meta.len() == 0 {
                    return ignore::WalkState::Continue;
                }
                let mtime = file_stamp(&meta);
                out.lock().unwrap().push(Candidate { path: rel, abs: abs.to_path_buf(), size: meta.len(), mtime, lang });
                ignore::WalkState::Continue
            })
        });
    let mut v = out.into_inner().unwrap();
    v.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(v)
}

pub(super) fn fingerprint_of(c: &[Candidate]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    let mut mix = |v: u64| {
        h ^= v;
        h = h.wrapping_mul(0x100000001b3);
    };
    for x in c {
        for b in x.path.bytes() {
            mix(b as u64);
        }
        mix(x.mtime);
        mix(x.size);
    }
    h
}

/// Cheap change detection: walk and stat without parsing.
pub fn fingerprint(root: &Path, opts: &BuildOptions) -> Result<u64> {
    let root = root.canonicalize()?;
    Ok(fingerprint_of(&defer_fixtures(walk(&root)?, opts).0))
}

pub(super) fn looks_generated(src: &str) -> bool {
    let head = &src.as_bytes()[..src.len().min(8192)];
    if head.contains(&0) {
        return true;
    }
    let lines = src.lines().count().max(1);
    src.len() > 20_000 && src.len() / lines > 400
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn fixture_prefixes_match_all_four_segment_paths() {
        let tests = ["test", "tests", "spec", "specs", "e2e", "__tests__"];
        let fixtures = ["testdata", "fixtures", "__fixtures__", "__snapshots__"];
        let alphabet = [tests.as_slice(), &fixtures, &["src", "lib", "source", "π"]].concat();
        for mut code in 0..alphabet.len().pow(4) {
            let dirs: [_; 4] = std::array::from_fn(|_| {
                let part = alphabet[code % alphabet.len()];
                code /= alphabet.len();
                part
            });
            // Look for a qualifying ancestor in each prefix, independently of the streaming states.
            let expected: Vec<_> = (0..dirs.len())
                .filter(|&end| {
                    fixtures.contains(&dirs[end])
                        || (0..end).any(|i| {
                            tests.contains(&dirs[i]) && (i == 0 || dirs[i - 1] != "src") && !matches!(dirs[i + 1], "src" | "lib" | "source")
                        })
                })
                .map(|end| dirs[..=end].join("/"))
                .collect();
            let path = format!("{}/fixtures", dirs.join("/"));
            assert_eq!(fixture_prefixes(&path).collect::<Vec<_>>(), expected, "{path}");
        }
    }

    #[test]
    fn go_manifest_is_indexed_and_obeys_ignore_rules() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        fs::create_dir(root.join("pkg")).unwrap();
        fs::write(root.join("pkg/go.mod"), "module example.com/lib").unwrap();
        fs::write(root.join("other.mod"), "skip arbitrary mod files").unwrap();
        fs::write(root.join("go.mod"), "module example.com/ignored").unwrap();
        fs::write(root.join(".repomapignore"), "/go.mod\n").unwrap();
        let files = walk(root).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, "pkg/go.mod");
        let before = fingerprint_of(&files);
        fs::write(root.join("pkg/go.mod"), "module example.com/library").unwrap();
        assert_ne!(fingerprint(root, &BuildOptions::default()).unwrap(), before);
    }

    #[cfg(unix)]
    #[test]
    fn atomic_replacement_with_restored_mtime_invalidates_facts() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let file = root.join("main.py");
        fs::write(&file, "def old(): pass").unwrap();
        let before = walk(root).unwrap();
        let modified = fs::metadata(&file).unwrap().modified().unwrap();
        let next = root.join("editor.tmp");
        fs::write(&next, "def new(): pass").unwrap();
        fs::File::options().write(true).open(&next).unwrap().set_modified(modified).unwrap();
        fs::rename(next, file).unwrap();
        let after = walk(root).unwrap();
        assert_eq!(before[0].size, after[0].size);
        assert_ne!(before[0].mtime, after[0].mtime);
        assert_ne!(fingerprint_of(&before), fingerprint_of(&after));
    }
}
