use serde_json::{json, Value};
use std::{fs, path::Path, process::Command};

fn fixture() -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir(dir.join("consumer")).unwrap();
    fs::write(dir.join("go.mod"), "module local.test/m\n\ngo 1.20\n").unwrap();
    fs::write(dir.join("lib.go"), "package m\nfunc Value() int { return 1 }\nvar Callback = Value\n").unwrap();
    fs::write(
        dir.join("lib_test.go"),
        r#"package m
import "testing"
func TestValue(t *testing.T) { if Value()!=1 { t.Fail() } }
func TestValueExtra(t *testing.T) {}
"#,
    )
    .unwrap();
    fs::write(
        dir.join("consumer/x_test.go"),
        r#"package consumer_test
import ( "testing"; alias "local.test/m" )
func helper() func() int { return func() int { return alias.Callback() } }
func TestViaClosure(t *testing.T) { if helper()()!=1 { t.Fail() } }
func TestOther(t *testing.T) {}
"#,
    )
    .unwrap();
    for args in
        [vec!["init", "-q"], vec!["add", "."], vec!["-c", "user.name=Kyle Tse", "-c", "user.email=hi@kylet.se", "commit", "-qm", "base"]]
    {
        assert!(Command::new("git").args(args).current_dir(dir).status().unwrap().success());
    }
    fs::write(dir.join("lib.go"), "package m\nfunc Value() int { return 2 }\nvar Callback = Value\n").unwrap();
    tmp
}

fn plan(root: &Path) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_repomap"))
        .args(["impact", "--go-tests", "--json", "-C"])
        .arg(root)
        .env("REPOMAP_CACHE_DIR", root.join("cache"))
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(!root.join("cache").exists());
    let plan: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(plan["advisory"], true);
    plan
}

#[test]
fn anchored_tests_follow_values_across_packages() {
    let tmp = fixture();
    let result = plan(tmp.path());
    assert_eq!(result["scope"], "selected", "{result}");
    assert_eq!(result["commands"], json!([["go", "test", "-count=1", "-json", "-run", "^(TestValue|TestViaClosure)$", ".", "./consumer"]]));
}

#[test]
fn broad_check_not_silence_for_unknown_edits() {
    let tmp = fixture();
    let root = tmp.path();
    let full = || {
        let result = plan(root);
        assert_eq!(result["scope"], "full");
        assert_eq!(result["commands"], json!([["go", "test", "-count=1", "-json", "./..."]]));
    };
    fs::write(root.join("extra.go"), "package m\n").unwrap();
    full();
    fs::remove_file(root.join("extra.go")).unwrap();
    fs::write(root.join("lib.go"), "package m\nfunc Renamed() int { return 1 }\n").unwrap();
    full();
    fs::write(root.join("lib.go"), "package m\nfunc Value() int { return 1 }\nvar Callback = Value\n").unwrap();
    full();
}
