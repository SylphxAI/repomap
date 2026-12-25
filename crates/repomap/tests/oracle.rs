use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

const TARGET: &str = "lib.ts:1#charge";

fn fixture() -> tempfile::TempDir {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("repo");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("lib.ts"), "function charge() {}\nexport function checkout() { charge(); charge(); }\n").unwrap();
    fs::write(root.join("lib.test.ts"), "import { checkout } from './lib';\nfunction check() { checkout(); }\n").unwrap();
    temp
}

fn cli(dir: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_repomap"));
    cmd.current_dir(dir).env("REPOMAP_CACHE_DIR", dir.join("cache")).env("REPOMAP_EMBED", "0");
    cmd
}

fn expected() -> Value {
    json!({"target": TARGET, "callers": ["lib.ts:2#checkout"], "implementors": [], "tests": ["lib.test.ts"], "files": 2})
}

#[test]
fn single_returns_only_exact_json_without_index_cache() {
    let dir = fixture();
    let out = cli(dir.path()).args(["impact", "--oracle", "-C", "repo", TARGET]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(stdout.ends_with('\n'));
    assert_eq!(stdout.lines().count(), 1);
    assert_eq!(serde_json::from_str::<Value>(&stdout).unwrap(), expected());
    assert!(!dir.path().join("cache").exists());
}

#[test]
fn single_reports_missing_and_ambiguous_targets_as_json() {
    let dir = fixture();
    fs::write(dir.path().join("repo/classes.ts"), "class A { run() {} } class B { run() {} }\n").unwrap();
    for target in ["lib.ts:1#missing", "classes.ts:1#run"] {
        let out = cli(dir.path()).args(["impact", "--oracle", "-C", "repo", target]).output().unwrap();
        let reply: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert!(reply["error"].is_string(), "{reply}");
    }
}

#[test]
fn batch_flushes_each_reply_and_keeps_one_graph_after_errors() {
    let dir = fixture();
    let mut child = cli(dir.path())
        .args(["impact", "--oracle", "--batch", "--root", "repo"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            tx.send(line.unwrap()).unwrap();
        }
    });
    // Await each response while stdin is still open, without sending a handshake.
    let mut input = child.stdin.take().unwrap();
    let mut query = |target: &str| -> Value {
        writeln!(input, "{target}").unwrap();
        let line = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        serde_json::from_str(&line).unwrap()
    };
    assert_eq!(query(TARGET), expected());
    fs::remove_file(dir.path().join("repo/lib.ts")).unwrap();
    assert!(query("lib.ts:1#missing")["error"].is_string());
    assert_eq!(query(TARGET), expected());
    drop(input);
    assert!(child.wait().unwrap().success());
    reader.join().unwrap();
    assert!(rx.try_recv().is_err());
}

#[test]
fn rejects_mixed_modes_before_building() {
    let dir = fixture();
    for args in [
        &["impact", "--batch"][..],
        &["impact", "--sites", TARGET],
        &["impact", "--oracle", "--sites=false", TARGET],
        &["impact", "--oracle"],
        &["impact", "--oracle", TARGET, TARGET],
        &["impact", "--oracle", "--batch", TARGET],
        &["impact", "--oracle", "--changed", TARGET],
        &["impact", "--oracle", "--batch", "--tests-only"],
        &["impact", "--oracle", "--workspace", "repo", TARGET],
        &["impact", "--oracle", "--depth", "1", TARGET],
        &["context", "--oracle", TARGET],
    ] {
        let out = cli(dir.path()).args(args).output().unwrap();
        assert!(!out.status.success(), "{args:?}");
        assert!(out.stdout.is_empty(), "{args:?}");
        assert!(String::from_utf8_lossy(&out.stderr).contains("--oracle"), "{args:?}");
    }
}

#[test]
fn sites_report_only_direct_reference_lines_in_path_order() {
    let dir = fixture();
    fs::write(dir.path().join("repo/a.ts"), "import { checkout } from './lib';\ncheckout();\ncheckout(); checkout();\n").unwrap();
    let out = cli(dir.path()).args(["impact", "--oracle", "--sites", "-C", "repo", "lib.ts:2#checkout"]).output().unwrap();
    assert!(out.status.success());
    let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        answer,
        json!({"target":"lib.ts:2#checkout", "files":3, "sites":[
            {"path":"a.ts","line":2}, {"path":"a.ts","line":3}, {"path":"lib.test.ts","line":2}
        ]})
    );
    assert!(!dir.path().join("cache").exists());
}

#[test]
fn batch_sites_distinguish_receivers_within_one_caller() {
    let dir = tempfile::tempdir().unwrap();
    let src = "package p
type A struct{}
type B struct{}
func (a A) save() {}
func (b B) save() {}
func write(a A, b B) {
    a.save()
    b.save()
}
";
    fs::write(dir.path().join("lib.go"), src).unwrap();
    let mut child =
        cli(dir.path()).args(["impact", "--oracle", "--sites", "--batch"]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(b"lib.go:4#save\nmissing\nlib.go:5#save\nlib.go:6#write\n").unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let rows: Vec<Value> = String::from_utf8(out.stdout).unwrap().lines().map(|line| serde_json::from_str(line).unwrap()).collect();
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0]["sites"], json!([{"path":"lib.go","line":7}]));
    assert!(rows[1]["error"].is_string());
    assert_eq!(rows[2]["sites"], json!([{"path":"lib.go","line":8}]));
    assert_eq!(rows[3]["sites"], json!([]));
}
