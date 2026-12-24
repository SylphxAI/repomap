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

    fn trees(paths: &[String], min: usize) -> Vec<(String, usize)> {
        fixture_trees(paths.iter().map(|s| s.as_str()), min).into_iter().map(|d| (d.dir, d.files)).collect()
    }

    fn many(prefix: &str, n: usize) -> Vec<String> {
        (0..n).map(|i| format!("{prefix}/f{i}.ts")).collect()
    }

    #[test]
    fn large_trees_below_tests_and_named_fixture_dirs_are_deferred() {
        let mut p = many("tests/cases/compiler", 30);
        p.extend(many("tests/cases/conformance/es6", 25));
        p.extend(many("pkg/testdata", 12));
        p.extend(many("web/__snapshots__", 4));
        p.extend(many("src", 100));
        p.extend(many("tests/unit", 3));
        assert_eq!(trees(&p, 20), vec![("tests/cases".to_string(), 55)]);
        assert_eq!(trees(&p, 10), vec![("pkg/testdata".to_string(), 12), ("tests/cases".to_string(), 55)]);
    }

    #[test]
    fn unit_tests_next_to_code_stay_indexed() {
        let mut p = many("src", 3000);
        p.extend((0..3000).map(|i| format!("src/a{i}_test.go")));
        p.extend((0..3000).map(|i| format!("tests/t{i}.rs")));
        p.extend((0..3000).map(|i| format!("src/__tests__/t{i}.test.ts")));
        assert!(trees(&p, 1000).is_empty());
    }

    #[test]
    fn small_fixture_trees_stay_indexed() {
        assert!(trees(&many("tests/fixtures", 999), 1000).is_empty());
        assert_eq!(trees(&many("tests/fixtures", 1000), 1000), vec![("tests/fixtures".to_string(), 1000)]);
    }

    #[test]
    fn nested_fixtures_below_real_tests_and_excluded_source_dirs() {
        let mut paths = many("π/tests/unit/fixtures", 10);
        paths.extend(many("π/tests/unit/fixtures/nested", 10));
        paths.extend((0..4).map(|i| format!("π/tests/unit/{i}.test.ts")));
        paths.extend(many("testdata/ordinary", 10));
        paths.extend((0..2).map(|i| format!("testdata/{i}.test.ts")));
        paths.extend(many("src/tests/unit", 10));
        paths.extend(many("tests/lib/sub", 10));
        paths.extend(many("tests/source/sub", 10));
        paths.extend(many("tests/src/sub/test/data", 10));
        assert_eq!(trees(&paths, 10), vec![("tests/src/sub/test/data".into(), 10), ("π/tests/unit/fixtures".into(), 20)]);
    }

    #[test]
    fn real_tests_and_source_stay_indexed() {
        let many_f = |fmt: &dyn Fn(usize) -> String| -> Vec<String> { (0..1000).map(fmt).collect() };
        let java = many_f(&|i| format!("src/test/java/a/b/X{i}Test.java"));
        let rb = many_f(&|i| format!("spec/services/s{i}_spec.rb"));
        let ts = many_f(&|i| format!("packages/spec/src/f{i}.ts"));
        let cases = many_f(&|i| format!("tests/cases/c{i}.ts"));
        let maven = many_f(&|i| format!("core/src/test/java/a/FooTests{i}.java"));
        let php = many_f(&|i| format!("php/tests/Unit/Foo{i}Test.php"));
        for v in [&java, &rb, &ts, &maven, &php] {
            assert!(trees(v, 1000).is_empty(), "{:?}", v[0]);
        }
        assert_eq!(trees(&cases, 1000), vec![("tests/cases".to_string(), 1000)]);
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
