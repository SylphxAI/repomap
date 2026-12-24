//! Hand-labelled graph queries. The expected edges are independent of the parser
//! and linker; score each relation separately so false positives cannot cancel
//! misses, then check the wire order and uniqueness too.
use repomap_core::graph::oracle::Oracle;
use std::fs;

fn build(files: &[(&str, &str)]) -> Oracle {
    let tmp = tempfile::tempdir().unwrap();
    for (name, text) in files {
        let path = tmp.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    Oracle::build(tmp.path()).unwrap()
}

fn check(graph: &Oracle, target: &str, callers: &[&str], implementors: &[&str], tests: &[&str]) {
    let answer = serde_json::to_value(graph.query(target).unwrap_or_else(|e| panic!("{target}: {e}"))).unwrap();
    assert_eq!(answer["target"], target);
    assert_eq!(answer["files"], graph.files());
    for (key, truth) in [("callers", callers), ("implementors", implementors), ("tests", tests)] {
        let actual: Vec<_> = answer[key].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
        let hits = truth.iter().filter(|id| actual.contains(id)).count();
        let counts = (hits, actual.len() - hits, truth.len() - hits);
        assert_eq!(counts, (truth.len(), 0, 0), "{target} {key} (TP, FP, FN): got {actual:?}, expected {truth:?}");
        assert_eq!(actual, truth, "{target} {key}");
    }
}

#[test]
fn direct_callers_and_transitive_test_files_across_thirteen_languages() {
    // Each test reaches leaf only through bridge. Editing unused must not
    // select the suite just because it shares a file with bridge.
    let cases = [
        (
            "api.ts",
            "export function leaf() {}\nexport function bridge() { leaf(); }\nfunction unused() {}",
            "tests/check.ts",
            "import { bridge } from '../api';\nfunction verify() { bridge(); }",
        ),
        (
            "api.js",
            "export function leaf() {}\nexport function bridge() { leaf(); }\nfunction unused() {}",
            "__tests__/check.js",
            "import { bridge } from '../api.js';\nfunction verify() { bridge(); }",
        ),
        (
            "api.py",
            "def leaf(): pass\ndef bridge(): leaf()\ndef unused(): pass\n",
            "test_api.py",
            "from api import bridge\ndef verify(): bridge()\n",
        ),
        (
            "api.go",
            "package api\nfunc leaf() {}\nfunc bridge() { leaf() }\nfunc unused() {}\n",
            "api_test.go",
            "package api\nfunc verify() { bridge() }\n",
        ),
        (
            "src/lib.rs",
            "fn leaf() {}\npub fn bridge() { leaf(); }\nfn unused() {}",
            "tests/check.rs",
            "use api::bridge;\nfn verify() { bridge(); }",
        ),
        (
            "Api.java",
            "class Api {\nstatic void leaf() {}\nstatic void bridge() { leaf(); }\nstatic void unused() {}\n}",
            "ApiTest.java",
            "class ApiTest {\nvoid verify() { Api.bridge(); }\n}",
        ),
        (
            "api.c",
            "void leaf(void) {}\nvoid bridge(void) { leaf(); }\nvoid unused(void) {}",
            "test/check.c",
            "void bridge(void);\nvoid verify(void) { bridge(); }",
        ),
        (
            "api.cpp",
            "void leaf() {}\nvoid bridge() { leaf(); }\nvoid unused() {}",
            "tests/check.cpp",
            "void bridge();\nvoid verify() { bridge(); }",
        ),
        (
            "Api.cs",
            "class Api {\nstatic void leaf() {}\npublic static void bridge() { leaf(); }\nstatic void unused() {}\n}",
            "tests/Check.cs",
            "class Check {\nvoid verify() { Api.bridge(); }\n}",
        ),
        (
            "api.rb",
            "class Api\ndef self.leaf; end\ndef self.bridge; leaf(); end\ndef self.unused; end\nend\n",
            "test/check.rb",
            "require_relative '../api'\ndef verify; Api.bridge(); end\n",
        ),
        (
            "api.php",
            "<?php\nfunction leaf() {}\nfunction bridge() { leaf(); }\nfunction unused() {}",
            "tests/check.php",
            "<?php require '../api.php';\nfunction verify() { bridge(); }",
        ),
        ("Api.kt", "fun leaf() {}\nfun bridge() { leaf() }\nfun unused() {}\n", "tests/Check.kt", "\nfun verify() { bridge() }\n"),
        (
            "Api.swift",
            "func leaf() {}\nfunc bridge() { leaf() }\nfunc unused() {}\n",
            "tests/Check.swift",
            "\nfunc verify() { bridge() }\n",
        ),
    ];
    for (api, source, suite, test) in cases {
        let graph = build(&[(api, source), (suite, test)]);
        assert_eq!(graph.files(), 2, "{api}");
        let line = |name: &str| source.lines().position(|s| s.contains(name)).unwrap() + 1;
        let leaf = format!("{api}:{}#leaf", line("leaf"));
        let bridge = format!("{api}:{}#bridge", line("bridge"));
        let unused = format!("{api}:{}#unused", line("unused"));
        let verify = format!("{suite}:2#verify");
        check(&graph, &leaf, &[&bridge], &[], &[suite]);
        check(&graph, &bridge, &[&verify], &[], &[suite]);
        check(&graph, &unused, &[], &[], &[]);
    }
}

#[test]
fn aliases_disambiguate_duplicates_and_unbound_calls_do_not_guess() {
    let graph = build(&[
        ("src/a.ts", "export function send() {}"),
        ("src/b.ts", "export function send() {}"),
        ("one.spec.ts", "import { send as dispatch } from './src/a.js';\nfunction check() { dispatch(); dispatch(); }"),
        ("two.test.ts", "import { send } from './src/b.js';\nsend();"),
        ("other.test.ts", "function unknown() { send(); }"),
    ]);
    check(&graph, "src/a.ts:1#send", &["one.spec.ts:2#check"], &[], &["one.spec.ts"]);
    check(&graph, "src/b.ts:1#send", &["two.test.ts:1#<module>"], &[], &["two.test.ts"]);
    check(&graph, "one.spec.ts:2#check", &[], &[], &["one.spec.ts"]);
}

#[test]
fn reverse_closure_terminates_on_cycles_and_deduplicates_test_files() {
    let graph = build(&[
        ("api.py", "def leaf(): pass\ndef left(n=1): leaf(); n and right(n - 1)\ndef right(n=1): n and left(n - 1); leaf()\ndef unrelated(): pass\n"),
        ("tests/z.py", "from api import right as entry\ndef test_z(): entry()\n"),
        ("tests/a.py", "from api import left, right\ndef test_a(): left(); right()\n"),
        ("tests/skip.py", "from api import unrelated\ndef test_skip(): unrelated()\n"),
    ]);
    let suites = ["tests/a.py", "tests/z.py"];
    check(&graph, "api.py:1#leaf", &["api.py:2#left", "api.py:3#right"], &[], &suites);
    check(&graph, "api.py:2#left", &["api.py:3#right", "tests/a.py:2#test_a"], &[], &suites);
    check(&graph, "api.py:3#right", &["api.py:2#left", "tests/a.py:2#test_a", "tests/z.py:2#test_z"], &[], &suites);
    check(&graph, "api.py:4#unrelated", &["tests/skip.py:2#test_skip"], &[], &["tests/skip.py"]);
}

#[test]
fn explicit_implementors_are_type_definitions_not_methods_or_calls() {
    let graph = build(&[
        ("lib.rs", "trait Sink { fn send(&self); }\nstruct Queue;\nstruct Other;\nimpl Sink for Queue { fn send(&self) {} }\nimpl Other { fn send(&self) {} }"),
        ("Api.java", "interface Sink { void send(); }\nclass Queue implements Sink { public void send() {} }\nclass Other { public void send() {} }"),
        ("api.ts", "interface Sink { send(): void }\nclass Queue implements Sink { send() {} }\nclass Other { send(n: number) {} }"),
    ]);
    for path in ["lib.rs", "Api.java", "api.ts"] {
        check(&graph, &format!("{path}:1#Sink"), &[], &[&format!("{path}:2#Queue")], &[]);
    }
}

#[test]
fn go_requires_all_methods_and_matching_signatures_across_package_files() {
    let graph = build(&[
        ("sink.go", "package api\ntype Sink interface { Send(n int) string; Reset() }\n"),
        ("types.go", "package api\ntype Queue struct{}\ntype Partial struct{}\ntype Wrong struct{}\ntype Buffer struct{}\n"),
        (
            "methods.go",
            r#"package api
func (q Queue) Send(value int) string { return "" }
func (q Queue) Reset() {}
func (p Partial) Send(n int) string { return "" }
func (w Wrong) Send(n int) int { return n }
func (w Wrong) Reset() {}
func (b *Buffer) Reset() {}
func (b *Buffer) Send(n int) string { return "" }
"#,
        ),
    ]);
    check(&graph, "sink.go:2#Sink", &[], &["types.go:2#Queue", "types.go:5#Buffer"], &[]);
}

#[test]
fn target_requires_unambiguous_path_line_and_name() {
    let graph = build(&[("Api.java", "class Api { void run() {} void run(int x) {}\nvoid clear() {}\n}")]);
    for bad in ["run", "Api.java:1#run", "Api.java:1#clear", "Api.java:2#missing", "Missing.java:2#clear"] {
        assert!(graph.query(bad).is_err(), "accepted {bad}");
    }
    check(&graph, "Api.java:2#clear", &[], &[], &[]);
}

#[test]
fn a_shadowing_parameter_is_not_a_call_to_the_imported_symbol() {
    let graph = build(&[
        ("api.ts", "export function encode() {}"),
        ("bridge.ts", "export { encode as pack } from './api.js';"),
        ("ok.test.ts", "import { pack as commit } from './bridge.js';\nfunction useIt() { commit(); }"),
        ("skip.test.ts", "import { encode } from './api.js';\nfunction withCallback(encode: () => void) { encode(); }"),
        ("tests/foreign.py", "def check(): encode()\n"),
    ]);
    check(&graph, "api.ts:1#encode", &["ok.test.ts:2#useIt"], &[], &["ok.test.ts"]);
}
