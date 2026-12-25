use super::*;
#[cfg(test)]
mod paths_and_remotes {
    use super::*;

    #[test]
    fn test_paths() {
        assert!(is_test_path("src/__tests__/a.ts"));
        assert!(is_test_path("pkg/foo_test.go"));
        assert!(is_test_path("a/b.spec.ts"));
        assert!(!is_test_path("src/testing_utils.ts"));
        assert!(is_test_path("tests_x/test_app.py") && !is_test_path("lib/bats-core/test_functions.bash"));
        // Java-like suffixes are case-sensitive: ordinary classes ending in "it"/"test" stay source.
        assert!(!is_test_path("src/main/java/app/Commit.java"));
        assert!(!is_test_path("app/Audit.php"));
        assert!(!is_test_path("src/Latest.cs"));
        assert!(!is_test_path("src/main/java/app/Latest.java") && is_test_path("src/FooTests.cs"));
        assert!(is_test_path("src/it/java/FooIT.java"));
        assert!(is_test_path("tests/Unit/FooTest.php"));
        assert!(is_test_path("core/src/test/java/a/FooTests.java"));
        assert_eq!(role_of("examples/tutorial/flaskr/db.py", false), Role::Example);
        assert_eq!(role_of("src/flask/app.py", false), Role::Core);
        assert_eq!(role_of("benchmarks/jsx/a.ts", false), Role::Bench);
        assert_eq!(role_of("src/a.test.ts", true), Role::Test);
        assert_eq!(role_of("okhttp/src/jvmTest/kotlin/A.kt", false), Role::Test);
        assert_eq!(role_of("runtime-tests/node/index.ts", false), Role::Test);
        assert_eq!(role_of("src/latest/a.ts", false), Role::Core);
        assert_eq!(role_of("watchOS Example/x/A.swift", false), Role::Example);
    }

    #[test]
    fn remotes() {
        assert_eq!(remote_to_web("git@github.com:a/b.git").as_deref(), Some("https://github.com/a/b"));
        assert_eq!(remote_to_web("https://x:y@github.com/a/b.git").as_deref(), Some("https://github.com/a/b"));
    }
}

#[cfg(test)]
mod fixture_tests {
    use super::*;

    #[test]
    fn fixture_trees_select_shallowest_eligible_prefix() {
        // Move every possible share of the files out of a pure data subtree into named tests.
        for files in 1..=24 {
            for named in 0..=files {
                let data = files - named;
                let paths: Vec<_> =
                    (0..data).map(|i| format!("tests/π/src/f{i}.ts")).chain((0..named).map(|i| format!("tests/π/{i}Test.php"))).collect();
                for min in [0, data, data + 1, files, files + 1] {
                    let expected = if files >= min && named * 10 < files {
                        vec![DeferredDir { dir: "tests/π".into(), files }]
                    } else if data > 0 && data >= min {
                        vec![DeferredDir { dir: "tests/π/src".into(), files: data }]
                    } else {
                        vec![]
                    };
                    assert_eq!(fixture_trees(paths.iter().map(String::as_str), min), expected, "{files} {named} {min}");
                }
            }
        }
    }

    fn write(root: &Path, rel: &str) {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, "export function f() { return 1 }\n").unwrap();
    }

    fn repo() -> PathBuf {
        let root = std::env::temp_dir()
            .join(format!("repomap-fixtures-{}-{:?}", std::process::id(), std::thread::current().id()).replace(['(', ')'], ""));
        let _ = std::fs::remove_dir_all(&root);
        write(&root, "src/main.ts");
        write(&root, "src/main.test.ts");
        for i in 0..6 {
            write(&root, &format!("tests/cases/a/c{i}.ts"));
            write(&root, &format!("tests/cases/b/c{i}.ts"));
        }
        root
    }

    fn build(root: &Path, include_fixtures: bool, include: &[&str]) -> Index {
        let opts = BuildOptions {
            use_cache: false,
            include_fixtures,
            include: include.iter().map(|s| s.to_string()).collect(),
            fixture_threshold: 10,
        };
        Index::build(root, &opts).unwrap()
    }

    #[test]
    fn build_defers_then_includes_lazily_or_by_flag() {
        let root = repo();
        let idx = build(&root, false, &[]);
        assert_eq!(idx.files.len(), 2);
        assert!(idx.path_ix.contains_key("src/main.test.ts"));
        assert_eq!(idx.deferred, vec![DeferredDir { dir: "tests/cases".into(), files: 12 }]);

        // A path inside the tree brings in just that part.
        let idx = build(&root, false, &["tests/cases/a"]);
        assert_eq!(idx.files.len(), 8);
        assert_eq!(idx.deferred, vec![DeferredDir { dir: "tests/cases".into(), files: 6 }]);
        assert!(idx.path_ix.contains_key("tests/cases/a/c3.ts"));
        assert!(!idx.path_ix.contains_key("tests/cases/b/c3.ts"));

        // A file target brings in that file.
        let idx = build(&root, false, &["tests/cases/b/c1.ts"]);
        assert_eq!(idx.files.len(), 3);

        let idx = build(&root, true, &[]);
        assert_eq!(idx.files.len(), 14);
        assert!(idx.deferred.is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn impact_names_deferred_trees() {
        let root = repo();
        write(&root, "src/lib2.ts");
        let idx = build(&root, false, &[]);
        let r = idx.impact(&["src/lib2.ts".to_string()], &crate::query::ImpactOptions::default()).unwrap();
        assert!(r.summary.contains("not analysed"), "{}", r.summary);
        assert!(r.text().contains("## Not analysed"));
        assert!(r.text().contains("LOW risk; indexed code only; 12 fixture files not analysed"), "{}", r.text());
        assert!(r.risk_caveat.is_some());
        assert_eq!(r.deferred_files, 12);
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[test]
fn streamed_cache_keeps_symbols_imports_calls_and_chunks() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let path = root.join("cache/facts.bin");
    let sources = [
        ("a.ts", "export function saveRecord() { return 1; }"),
        ("b.ts", "import { saveRecord } from './a';\nexport function submit() { return saveRecord(); }"),
    ];
    let entries: Vec<_> = sources
        .iter()
        .map(|(name, src)| {
            let lang = Some(Lang::TypeScript);
            let size = src.len() as u64;
            let c = Candidate { path: name.to_string(), abs: root.join(name), size, mtime: 42, lang };
            let e = CacheEntry { mtime: 42, size, facts: parse::extract(name, lang, src) };
            (c, e)
        })
        .collect();
    let file = CacheFile {
        version: CACHE_VERSION,
        embed: String::new(),
        entries: entries.iter().map(|(c, e)| (c.path.as_str(), e)).collect::<HashMap<_, _>>(),
    };
    snapshot::publish(&path, &file, true, false).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(bytes, postcard::to_stdvec(&file).unwrap());
    let mut cached: CacheFile = postcard::from_bytes(&bytes).unwrap();
    let kept = entries.iter().map(|(c, _)| (c, cached.entries.remove(&c.path).unwrap())).collect();
    let idx = assemble_with_snapshot(root.to_owned(), kept, None, None);
    assert_eq!(idx.imports_raw[1], ["./a"]);
    assert_eq!(idx.file_edges[0].imports, 1);
    let from = idx.by_name["submit"][0];
    let to = idx.by_name["saveRecord"][0];
    assert!(idx.sym_edges.iter().any(|e| e.from == from && e.to == to));
    assert!(idx.symbols[to as usize].signature.contains("saveRecord"));
    assert!(!idx.bm25.search("record", 1, |_| true).is_empty());
}

#[test]
fn failed_cache_publish_does_not_leave_partial_files() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("facts.bin");
    std::fs::create_dir(&path).unwrap();
    let file = CacheFile { version: CACHE_VERSION, embed: String::new(), entries: HashMap::<&str, &CacheEntry>::new() };
    assert!(snapshot::publish(&path, &file, true, false).is_err());
    assert!(path.is_dir());
    assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 1);
}
