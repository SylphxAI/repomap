use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

fn cli(root: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_repomap"));
    cmd.env_remove("REPOMAP_BASE")
        .env("REPOMAP_CACHE_DIR", root.parent().unwrap().join("cache"))
        .env("REPOMAP_EMBED", "0")
        .env("REPOMAP_NO_STAR_HINT", "1")
        .current_dir(root);
    cmd
}
fn read(cmd: &mut Command) -> Value {
    let out = cmd.output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    serde_json::from_slice(&out.stdout).unwrap()
}
fn root(temp: &tempfile::TempDir) -> std::path::PathBuf {
    let dir = temp.path().join("repo");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("a.ts"), "export function charge(n: number) { return n; } function other() { return '🍇'; }\n").unwrap();
    fs::write(dir.join("a.test.ts"), "import {charge} from './a';\nfunction checkCharge() { charge(1); }\n").unwrap();
    dir
}

#[test]
fn brief_round_trips_and_rejects_invalid_edits() {
    let temp = tempfile::tempdir().unwrap();
    let dir = root(&temp);
    let brief = |extra: &[&str]| read(cli(&dir).args(["context", "--query", "charge", "--json", "--tokens", "512"]).args(extra));
    let first = brief(&[]);
    let top = &first["targets"][0];
    assert_eq!(top["anchor"]["name"], "charge");
    assert_eq!(top["code"], "function charge(n: number) { return n; }");
    assert_eq!(first["tests"], json!(["a.test.ts"]));
    assert!(first.to_string().len() <= 2048);
    let seen = temp.path().join("seen.json");
    fs::write(&seen, json!([top["anchor"]]).to_string()).unwrap();
    let again = brief(&["--seen", seen.to_str().unwrap()]);
    assert_eq!(again["targets"][0]["seen"], true);
    assert!(again["targets"][0].get("code").is_none());
    let edit = |replacement: &str, apply: bool| {
        let mut cmd = cli(&dir);
        cmd.arg("edit");
        if apply {
            cmd.arg("--apply");
        }
        let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        let request = json!({"anchor":top["anchor"],"replacement":replacement});
        child.stdin.take().unwrap().write_all(request.to_string().as_bytes()).unwrap();
        child.wait_with_output().unwrap()
    };
    let source = dir.join("a.ts");
    let before = fs::read(&source).unwrap();
    for bad in ["function charge(", "function rename() {}", "function charge() {} function inject() {}"] {
        assert!(!edit(bad, true).status.success());
    }
    let noop = edit(top["code"].as_str().unwrap(), true);
    assert!(noop.status.success());
    let report: Value = serde_json::from_slice(&noop.stdout).unwrap();
    assert_eq!(report["changed"], false);
    assert_eq!(report["applied"], false);
    assert_eq!(report["before"], report["after"]);
    assert_eq!(fs::read(&source).unwrap(), before);
    let valid = "function charge(n: number) { return n + 1; }";
    assert!(edit(valid, false).status.success());
    assert_eq!(fs::read(&source).unwrap(), before);
    let applied = edit(valid, true);
    assert_eq!(applied.status.success(), cfg!(unix), "{}", String::from_utf8_lossy(&applied.stderr));
    if cfg!(unix) {
        assert_eq!(fs::read_to_string(&source).unwrap(), format!("export {valid} function other() {{ return '🍇'; }}\n"));
        assert!(!edit(valid, true).status.success());
        assert_eq!(brief(&["--seen", seen.to_str().unwrap()])["targets"][0]["code"], valid);
    }
}

#[test]
fn portable_base_equals_live_and_never_changes() {
    let t = tempfile::tempdir().unwrap();
    let dir = root(&t);
    let other = tempfile::tempdir().unwrap();
    let copy = root(&other);
    let build = || read(cli(&dir).args(["index", "--json", "--snapshot"]).arg(t.path().join("store")));
    let base = build()["snapshot"].as_str().unwrap().to_owned();
    assert_eq!(build()["snapshot"], base);
    let bytes = fs::read(&base).unwrap();
    let mounted = || {
        let mut c = cli(&copy);
        c.env("REPOMAP_BASE", &base);
        c
    };
    let map = ["map", "--json"];
    let (shared, live) = (read(mounted().args(map)), read(cli(&copy).args(map)));
    for key in ["call_edges", "key_symbols", "modules"] {
        assert!(!live[key].is_null());
        assert_eq!(shared[key], live[key]);
    }
    let search = ["search", "charge number", "--json"];
    assert_eq!(read(mounted().args(search)), read(cli(&copy).args(search)));
    assert_eq!(read(mounted().args(["index", "--json"]))["parsed"], 0);
    fs::write(copy.join("a.ts"), "export function charge(n: number) { return n+1; } function other() { return '🍇'; }\n").unwrap();
    let delta = read(mounted().args(["index", "--json"]));
    assert_eq!(delta["relinked_graph_rows"], 1, "{delta}");
    assert_eq!(delta["reused_graph_rows"], 1);
    assert_eq!(delta["reused_ranking"], true);
    assert_eq!(read(mounted().args(search)), read(cli(&copy).args(search)));
    fs::write(copy.join("a.ts"), "export function refund() {}").unwrap();
    fs::remove_file(copy.join("a.test.ts")).unwrap();
    fs::write(copy.join("new.ts"), "export function caller() { refund(); }").unwrap();
    let context = ["context", "refund", "--json"];
    assert_eq!(read(mounted().args(context)), read(cli(&copy).args(context)));
    assert_eq!(fs::read(&base).unwrap(), bytes);
    fs::write(&base, &bytes[..bytes.len() / 2]).unwrap();
    assert!(!mounted().args(search).output().unwrap().status.success());
}

fn baseline(dir: &Path) {
    let git = |args: &[&str]| {
        assert!(Command::new("git")
            .current_dir(dir)
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "commit.gpgSign=false",
                "-c",
                "core.hooksPath=/dev/null"
            ])
            .args(args)
            .status()
            .unwrap()
            .success())
    };
    git(&["init", "-q"]);
    git(&["add", "."]);
    git(&["commit", "-qm", "baseline"]);
}

#[test]
fn python_changed_calls_resolve_imports_scopes_and_current_arguments() {
    let t = tempfile::tempdir().unwrap();
    let dir = root(&t);
    let src = dir.join("src/shop");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("__init__.py"), "from .api import quote as total\n").unwrap();
    let api = src.join("api.py");
    let checkout = src.join("checkout.py");
    let before = "def quote(n: int, tax=1): return n\nquote(1, tax=2)\n";
    fs::write(&api, before).unwrap();
    let caller = "from . import api as prices\nfrom shop import total\nimport shop.api\n\
                  def check():\n    return prices.quote(1, 2), total(n=2), shop.api.quote(2, 4), total()\n\
                  def shadow(total): return total(1, 2)\n\
                  def local():\n    from .api import quote as q\n    return q(1, tax=2)\n\
                  def quote(n, tax=1): return n\nquote(1, 2)\n";
    fs::write(&checkout, caller).unwrap();
    baseline(&dir);
    let after = before.replace("tax=1", "*, fee=1");
    fs::write(&api, &after).unwrap();
    let args = ["impact", "--changed", "--json"];
    let out = cli(&dir).args(args).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let result: Value = serde_json::from_slice(&out.stdout).unwrap();
    let v = &result["verification"];
    let breaks = v["diagnostics"].as_array().unwrap();
    assert_eq!(breaks.len(), 4, "{v}");
    assert_eq!(v["checked_calls"], 6, "{v}");
    assert_eq!(v["skipped"], 0, "{v}");
    assert!(breaks.iter().all(|d| d["kind"] == "binding" && d["detail"].as_str().unwrap().ends_with("(src/shop/api.py:1)")));
    assert_eq!(breaks[0]["file"], "src/shop/api.py");
    assert_eq!(breaks[0]["line"], 2);
    assert_eq!(breaks[1]["line"], 5);
    assert_eq!(breaks[2]["line"], 5);
    assert_eq!(breaks[1]["column"], 12);
    assert_ne!(breaks[1]["column"], breaks[2]["column"]);
    assert_eq!(breaks[3]["line"], 9);
    assert_eq!(v["python_calls"][0]["kind"], "valid");
    assert_eq!(v["python_calls"][1]["kind"], "preexisting");
    let out = cli(&dir).args(["impact", "--changed"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stdout).contains("api.py:2:1 binding quote got an unexpected keyword argument 'tax'"));
    fs::write(&api, after.replace("tax=2", "fee=2")).unwrap();
    fs::write(
        &checkout,
        caller.replace("prices.quote(1, 2)", "prices.quote(1, fee=2)").replace("quote(2, 4)", "quote(2)").replace("tax=2", "fee=2"),
    )
    .unwrap();
    let repaired = read(cli(&dir).args(args));
    assert_eq!(repaired["verification"]["diagnostics"], json!([]));
    assert_eq!(repaired["verification"]["checked_calls"], 6);
    assert_eq!(repaired["verification"]["skipped"], 0);
}

#[test]
fn python_uncertain_calls_are_not_clear_or_confirmed_breaks() {
    let t = tempfile::tempdir().unwrap();
    let dir = root(&t);
    let api = dir.join("api.py");
    let before = "def f(a): pass\n@wrap\ndef g(a): pass\ndef h(a): pass\ndef h(a): pass\n";
    fs::write(&api, before).unwrap();
    fs::write(dir.join("users.py"), "from api import f\nf(*args)\nalias = f\nalias(1)\ndef local():\n    from api import f\n    if condition: f = other\n    return f(1)\n").unwrap();
    fs::write(dir.join("dynamic.py"), "import api as m\ngetattr(m, name)(1)\n").unwrap();
    fs::write(dir.join("wild.py"), "from api import *\nf(1)\n").unwrap();
    baseline(&dir);
    fs::write(api, before.replace("(a)", "(a,b)")).unwrap();
    let data = read(cli(&dir).args(["impact", "--changed", "--json"]));
    let v = &data["verification"];
    assert_eq!(v["diagnostics"], json!([]), "{v}");
    assert_eq!(v["incomplete"].as_array().unwrap().len(), 7, "{v}");
    assert_eq!(v["skipped"], 7);
    assert_eq!(data["risk"], "unknown");
}

#[test]
fn python_shadowing_does_not_hide_the_outer_comprehension_iterable() {
    let t = tempfile::tempdir().unwrap();
    let dir = root(&t);
    let file = dir.join("main.py");
    let before = "def f(n): return []\n[f(2) for f in f(1)]\nclass C:\n    f = other\n    def run(self): return f(3)\n";
    fs::write(&file, before).unwrap();
    baseline(&dir);
    fs::write(file, before.replace("f(n)", "f(n, /, more)")).unwrap();
    let out = cli(&dir).args(["impact", "--changed", "--json"]).output().unwrap();
    let data: Value = serde_json::from_slice(&out.stdout).unwrap();
    let d = &data["verification"]["diagnostics"];
    assert_eq!(d.as_array().unwrap().len(), 2, "{data}");
    assert_eq!(d[0]["column"], 16, "{d}");
    assert_eq!(d[1]["line"], 5);
}

#[test]
fn changed_gate_checks_calls_and_contracts() {
    let t = tempfile::tempdir().unwrap();
    let dir = root(&t);
    fs::write(dir.join("schema.sql"), "CREATE TABLE orders (id INTEGER);").unwrap();
    fs::write(dir.join("consumer.ts"), "function orders() { return db.query('SELECT id FROM orders'); }").unwrap();
    baseline(&dir);
    fs::write(dir.join("a.ts"), "export function charge(n: number, fee: number) { return n + fee; }").unwrap();
    fs::remove_file(dir.join("schema.sql")).unwrap();
    let args = ["impact", "--changed", "--json"];
    let out = cli(&dir).args(args).output().unwrap();
    assert!(!out.status.success());
    let data: Value = serde_json::from_slice(&out.stdout).unwrap();
    let d = data["verification"]["diagnostics"].as_array().unwrap();
    assert!(d.iter().any(|r| r["kind"] == "arity" && r["file"] == "a.test.ts" && r["line"] == 2), "{data}");
    assert!(d.iter().any(|r| r["kind"] == "removed_contract"), "{data}");
    assert_eq!(read(cli(&dir).args(args).arg("--tests-only")), json!(["a.test.ts"]));
    fs::write(dir.join("a.test.ts"), "import {charge} from './a';\nfunction checkCharge() { charge(1,2); }\n").unwrap();
    fs::write(dir.join("schema.sql"), "CREATE TABLE orders (id INTEGER);").unwrap();
    assert_eq!(read(cli(&dir).args(args))["verification"]["diagnostics"], json!([]));
}

#[test]
#[cfg(unix)]
fn published_receipts_revalidate_an_edit_before_the_first_query() {
    let t = tempfile::tempdir().unwrap();
    let dir = root(&t);
    let store = t.path().join("store");
    let result = read(cli(&dir).args(["index", "--json", "--snapshot"]).arg(&store));
    let base = Path::new(result["snapshot"].as_str().unwrap());
    let cache = fs::read_dir(t.path().join("cache")).unwrap().next().unwrap().unwrap().path().join(base.file_name().unwrap());
    for key in ["verified", "verified-rows", "tree"] {
        assert!(cache.join(key).is_file(), "{cache:?} {key}");
    }
    let source = dir.join("a.ts");
    let stat = source.metadata().unwrap();
    let changed = fs::read_to_string(&source).unwrap().replace("charge", "refund");
    let swap = dir.join("swap");
    fs::write(&swap, changed).unwrap();
    fs::File::options().write(true).open(&swap).unwrap().set_modified(stat.modified().unwrap()).unwrap();
    fs::rename(swap, source).unwrap();
    let query = ["search", "refund", "--json"];
    let live = read(cli(&dir).args(query));
    assert_eq!(live["hits"][0]["symbol"]["name"], "refund");
    assert_eq!(read(cli(&dir).env("REPOMAP_BASE", base).args(query)), live);
    let mut bytes = fs::read(base).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    fs::write(base, bytes).unwrap();
    assert!(!cli(&dir).env("REPOMAP_BASE", base).args(query).output().unwrap().status.success());
}

#[test]
fn rust_variant_change_and_repair_in_another_module() {
    let t = tempfile::tempdir().unwrap();
    let dir = root(&t);
    let api = dir.join("lib.rs");
    let caller = dir.join("view.rs");
    let src = "use crate::State as S;\nfn show(s:S){match s { S::Up | S::Down(_) => (), _ if false => () }}\nfn safe(s:S){match s { _ => () }}\n#[cfg(test)] fn check(s:S){match s { S::Up | S::Down(_) => () }}\n";
    fs::write(&api, "mod view; enum State { Up, Down(u8) }").unwrap();
    fs::write(&caller, src).unwrap();
    baseline(&dir);
    fs::write(&api, "mod view; enum State { Up, Down(u8), Idle }").unwrap();
    let args = ["impact", "--changed", "--json"];
    let out = cli(&dir).args(args).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let result: Value = serde_json::from_slice(&out.stdout).unwrap();
    let v = &result["verification"];
    assert_eq!(v["diagnostics"], json!([{"file":"view.rs","line":2,"column":14,"kind":"rust_missing_variant","detail":"State::Idle"}]));
    assert_eq!(v["rust_matches"][0]["line"], 3);
    assert_eq!(v["incomplete"][0]["line"], 4);
    fs::write(&caller, src.replace("_ if false", "S::Idle")).unwrap();
    let fixed = read(cli(&dir).args(args));
    assert_eq!(fixed["verification"]["rust_matches"].as_array().unwrap().len(), 2);
    assert_ne!(fixed["risk"], "low");
}
