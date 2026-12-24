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
