use repomap_core::{BuildOptions, Index};
use std::{fs, path::Path, time::Instant};

fn build(root: &Path) -> Index {
    Index::build(root, &BuildOptions { use_cache: false, ..Default::default() }).unwrap()
}

#[test]
#[ignore = "synthetic held-buffer timing; run in release with --ignored --nocapture"]
fn held_edit_latency() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    for i in 0..2000 {
        fs::write(root.join(format!("unit{i}.py")), format!("def target{i}(): return target{}()\n", (i + 1) % 2000)).unwrap();
    }
    for helpers in [0, 24] {
        let mut prefix = String::new();
        for i in 0..helpers {
            prefix
                .push_str(&format!("def normalize{i}(val):\n    if val is None:\n        return target{i}()\n    return val.strip()\n\n"));
        }
        let inputs = [0, 1999].map(|id| format!("{prefix}def entry(): return target{id}()\n"));
        fs::write(root.join("entry.py"), &inputs[0]).unwrap();
        let base = build(root);
        assert_eq!(base.files.len(), 2001);
        let entry = base.by_name["entry"][0];
        let targets = [base.by_name["target0"][0], base.by_name["target1999"][0]];
        let begin = Instant::now();
        let editor = base.edit_graph("entry.py").unwrap();
        let setup = begin.elapsed();
        let mut times = Vec::with_capacity(1000);
        for i in 1..=1000 {
            let source = &inputs[i % 2];
            let start = Instant::now();
            let view = editor.replace(source).unwrap();
            times.push(start.elapsed());
            let mut calls = view.outgoing(entry);
            assert_eq!(calls.next().unwrap().to, targets[i % 2]);
            assert!(calls.next().is_none());
            assert!(view.incoming(targets[1 - i % 2]).all(|e| e.from != entry));
        }
        times.sort_unstable();
        eprintln!(
            "2001 files, {} lines, 1000 alternating replacements including parse; editor setup {setup:?}; p50 {:?}, p95 {:?}, max {:?}",
            inputs[0].lines().count(),
            times[499],
            times[949],
            times[999]
        );
    }
}

#[test]
fn overlays_match_clean_links_and_refuse_changed_declarations() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    for (path, code) in [
        ("a.ts", "export function before(){return left()}\n"),
        ("exports.ts", "export {right as remote} from './bridge';\n"),
        ("bridge.ts", "export * from './impl';\n"),
        ("impl.ts", "export function left(){}\nexport function right(){}\n"),
        ("z.ts", "export function after(){return left()}\n"),
    ] {
        fs::write(root.join(path), code).unwrap()
    }
    let buffer = root.join("main.ts");
    let prefix = "import {remote as get} from './exports';\n";
    fs::write(&buffer, format!("{prefix}function run(){{return left()}}\n")).unwrap();
    let base = build(root);
    let editor = base.edit_graph("main.ts").unwrap();
    let run = base.by_name["run"][0];
    for expression in ["get()", "left()+get()+get()", "0", "left()"] {
        let source = format!("{prefix}\nfunction run(){{\n return {expression};\n}}\n");
        let view = editor.replace(&source).unwrap();
        fs::write(&buffer, &source).unwrap();
        let full = build(root);
        if expression == "get()" {
            assert_eq!(view.outgoing(run).next().unwrap().to, base.by_name["right"][0]);
        }
        macro_rules! same {
            ($a:expr,$b:expr) => {
                assert_eq!(serde_json::to_value($a).unwrap(), serde_json::to_value($b).unwrap())
            };
        }
        for (i, s) in full.symbols.iter().enumerate() {
            same!(view.symbol(i as u32), s);
            same!(view.outgoing(i as u32).collect::<Vec<_>>(), full.sym_edges.iter().filter(|e| e.from as usize == i).collect::<Vec<_>>());
            same!(view.incoming(i as u32).collect::<Vec<_>>(), full.sym_edges.iter().filter(|e| e.to as usize == i).collect::<Vec<_>>());
        }
        for i in 0..full.files.len() as u32 {
            same!(view.dependencies(i).collect::<Vec<_>>(), full.file_edges.iter().filter(|e| e.from == i).collect::<Vec<_>>());
            same!(view.dependents(i).collect::<Vec<_>>(), full.file_edges.iter().filter(|e| e.to == i).collect::<Vec<_>>());
        }
    }
    for edit in ["function run(x){}", "function renamed(){}", "", "function run(){}\nfunction other(){}"] {
        assert!(editor.replace(&format!("{prefix}{edit}\n")).is_err());
    }
    assert!(editor.replace("function run(){}\n").is_err());
    assert!(editor.replace("").is_err());
}

#[test]
fn many_callers_share_a_single_import_and_count_repeated_calls() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let buffer = root.join("client.ts");
    let source = |body: &str| {
        let mut src = String::from("import {task} from './tasks'; import './tasks.ts';\n");
        for n in 0..32 {
            src.push_str(&format!("function caller{n}(){{{body}}}\n"));
        }
        src
    };
    fs::write(root.join("tasks.ts"), "export function task(){}\n").unwrap();
    fs::write(&buffer, source("")).unwrap();
    let base = build(root);
    let editor = base.edit_graph("client.ts").unwrap();
    let changed = source("task();task();");
    let view = editor.replace(&changed).unwrap();
    fs::write(&buffer, &changed).unwrap();
    let full = build(root);
    let task = base.by_name["task"][0];
    let row: Vec<_> = view.dependencies(0).collect();
    assert_eq!(row.len(), 1);
    assert_eq!((row[0].imports, row[0].calls), (1, 64));
    assert_eq!(serde_json::to_value(row).unwrap(), serde_json::to_value(&full.file_edges).unwrap());
    assert_eq!(view.incoming(task).count(), 32);
    assert_eq!(serde_json::to_value(view.incoming(task).collect::<Vec<_>>()).unwrap(), serde_json::to_value(&full.sym_edges).unwrap());
}
