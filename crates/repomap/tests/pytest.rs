//! Exercise both the selection-only and full review paths on an untrusted tree.
#![forbid(unsafe_code)]
use serde_json::{json, Value};
use std::{fs, process::Command};

#[test]
fn fixture_resolution_starts_at_each_test() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir(root.join("nested")).unwrap();
    let base = "from pytest import fixture as fx\nraise RuntimeError('never import')\n@fx(name='token')\ndef make(): return 1\n@fx\ndef client(token): return token\n";
    for (path, src) in [
        ("conftest.py", base),
        ("test_auto.py", "import pytest\n@pytest.fixture(autouse=True)\ndef run(client): pass\ndef test_plain(): pass\n"),
        ("test_a.py", "def test_direct(*, token: str): pass\n"),
        ("test_b.py", "import pytest\n@pytest.mark.usefixtures('client')\nclass TestVia:\n def test_it(self): pass\n"),
        ("test_c.py", "import pytest\n@pytest.mark.parametrize('token', [1])\ndef test_data(token): pass\n"),
        ("test_d.py", "import pytest\n@pytest.mark.parametrize('token', [1], indirect=True)\ndef test_data(token): pass\n"),
        ("nested/conftest.py", "import pytest\n@pytest.fixture\ndef token(): pass\n@pytest.fixture(autouse=True)\ndef run(client): pass\n"),
        ("nested/test_shadow.py", "def test_local(): pass\n"),
        ("test_wrap.py", "import pytest\n@pytest.fixture\ndef token(token): return token\ndef test_wrap(client): pass\n"),
    ] {
        fs::write(root.join(path), src).unwrap();
    }
    for args in
        [vec!["init", "-q"], vec!["add", "."], vec!["-c", "user.name=Kyle Tse", "-c", "user.email=hi@kylet.se", "commit", "-qm", "base"]]
    {
        assert!(Command::new("git").args(args).current_dir(root).status().unwrap().success());
    }
    fs::write(root.join("conftest.py"), base.replace("return 1", "return 2")).unwrap();
    let select = |extra: &[&str]| -> Value {
        let output = Command::new(env!("CARGO_BIN_EXE_repomap"))
            .current_dir(root)
            .env("REPOMAP_EMBED", "0")
            .env("REPOMAP_CACHE_DIR", root.join(".cache"))
            .args(["impact", "--changed", "--json"])
            .args(extra)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        serde_json::from_slice(&output.stdout).unwrap()
    };
    let expected = json!(["test_a.py", "test_auto.py", "test_b.py", "test_d.py", "test_wrap.py"]);
    assert_eq!(select(&["--tests-only"]), expected);
    let review = select(&[]);
    assert_eq!(review["tests"], expected, "{review}");
    assert!(review["summary"].as_str().unwrap().contains("Always run CI"));
}
