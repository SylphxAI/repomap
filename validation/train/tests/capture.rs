use repomap_core::{BuildOptions, Index, SearchOptions};
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    fs,
    io::Write,
    process::{Command, Stdio},
};

fn schema(x: &Value) -> BTreeSet<&str> {
    let x = x.as_object().unwrap();
    assert!(x.values().all(|v| v.as_f64().is_some_and(f64::is_finite)));
    x.keys().map(String::as_str).collect()
}

#[test]
fn synthetic_stream() {
    let root = std::env::temp_dir().join(format!("features-test-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let code = "fn adjust_signal() {\n    let strength = blend(\n        signal_level,\n        42,\n    );\n    consume(strength);\n}\nfn relay_signal() { adjust_signal(); }\n";
    for i in 0..115 {
        fs::write(root.join(format!("signal_{i}.rs")), code).unwrap();
    }
    let query = "adjust_signal signal_level";
    std::env::set_var("REPOMAP_EMBED", "0");
    let index = Index::build(&root, &BuildOptions { use_cache: false, ..Default::default() }).unwrap();
    let hits = index.search(query, &SearchOptions { limit: 100, ..Default::default() }).hits;
    assert_eq!(hits.len(), 100);
    let mut distinct = BTreeSet::new();
    let expected: Vec<_> = hits.iter().filter(|h| distinct.insert(&h.file)).map(|h| &h.file).collect();
    assert!(expected.len() > 10);
    let mut child = Command::new(env!("CARGO_BIN_EXE_repomap-features"))
        .arg(&root)
        .env("REPOMAP_CACHE_DIR", root.join("unused-cache"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    // The oversized record must drain completely before the next request.
    writeln!(input, "{}", "x".repeat((1 << 20) + 32)).unwrap();
    for q in [query, "", query] {
        writeln!(input, "{}", json!({"query":q})).unwrap();
    }
    drop(input);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    assert_eq!(fs::read_dir(&root).unwrap().count(), 115);
    fs::remove_dir_all(&root).unwrap();
    let replies: Vec<Value> = std::str::from_utf8(&output.stdout).unwrap().lines().map(|s| serde_json::from_str(s).unwrap()).collect();
    assert_eq!(replies.len(), 4);
    assert_eq!(replies[0], json!({"files":[]}));
    let replies = &replies[1..];
    assert_eq!(replies[0], replies[2]);
    assert_eq!(replies[1], json!({"files":[],"raw":[],"positions":[]}));
    let rows = replies[0]["files"].as_array().unwrap();
    assert_eq!(rows.len(), expected.len());
    let mut paths = BTreeSet::new();
    for (i, row) in rows.iter().enumerate() {
        assert_eq!(row["path"], *expected[i]);
        assert!(paths.insert(row["path"].as_str().unwrap()));
        assert_eq!(schema(&row["x"]), schema(&rows[0]["x"]));
        assert_eq!(row["x"]["rank"], i + 1);
        assert!(row["x"]["symbol"].as_f64().unwrap() > 0.);
        let sites = row["lines"].as_array().unwrap();
        assert_eq!(sites.is_empty(), i >= 10);
        if i >= 10 {
            continue;
        }
        assert!(sites.len() <= 36);
        let mut spans = BTreeSet::new();
        for site in sites {
            assert_eq!(schema(&site["x"]), schema(&rows[0]["lines"][0]["x"]));
            let a = site["start"].as_u64().unwrap();
            let b = site["end"].as_u64().unwrap();
            assert!(1 <= a && a <= b && b <= 8 && spans.insert((a, b)));
        }
        assert!(spans.contains(&(3, 3)) && spans.contains(&(2, 5)));
    }
}
