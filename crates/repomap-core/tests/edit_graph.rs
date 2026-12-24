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
    let inputs = ["def entry(): return target0()\n", "def entry(): return target1999()\n"];
    fs::write(root.join("entry.py"), inputs[0]).unwrap();
    let base = build(root);
    assert_eq!(base.files.len(), 2001);
    let entry = base.by_name["entry"][0];
    let targets = [base.by_name["target0"][0], base.by_name["target1999"][0]];
    let begin = Instant::now();
    let editor = base.edit_graph("entry.py").unwrap();
    let setup = begin.elapsed();
    let mut times = Vec::with_capacity(1000);
    for i in 1..=1000 {
        let source = inputs[i % 2];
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
        "2001 files, 1000 alternating replacements including parse; editor setup {setup:?}; p50 {:?}, p95 {:?}, max {:?}",
        times[499], times[949], times[999]
    );
}
