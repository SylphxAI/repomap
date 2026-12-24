
use super::*;

#[test]
fn edge_rows_count_each_call_but_only_one_import_and_one_symbol_link() {
    let root = tempfile::tempdir().unwrap();
    for (name, text) in [
        ("a.ts", "import { task } from './z';\nimport './z.ts';\nfunction first() {\n task();\n task();\n other();\n}"),
        ("b.ts", "function second() { task(); }"),
        ("c.ts", "import './z';"),
        ("y.ts", "export function other() {}"),
        ("z.ts", "export function task() {}"),
    ] {
        std::fs::write(root.path().join(name), text).unwrap();
    }
    let idx = Index::build(root.path(), &crate::BuildOptions { use_cache: false, ..Default::default() }).unwrap();
    let rows: Vec<_> = idx.file_edges.iter().map(|e| (e.from, e.to, e.imports, e.calls)).collect();
    assert_eq!(rows, [(0, 3, 0, 1), (0, 4, 1, 2), (1, 4, 0, 1), (2, 4, 1, 0)]);
    let lines: Vec<_> = idx.sym_edges.iter().map(|e| e.line).collect();
    assert_eq!(lines, [4, 6, 1]);
}

#[test]
fn suppressing_a_shadowed_call_preserves_centrality() {
    let root = tempfile::tempdir().unwrap();
    let build = |arg: &str| {
        std::fs::write(root.path().join("task.py"), "def submit(): pass\n").unwrap();
        let src = format!("from task import submit\ndef start({arg}):\n    submit()\n");
        std::fs::write(root.path().join("run.py"), src).unwrap();
        Index::build(root.path(), &crate::BuildOptions { use_cache: false, ..Default::default() }).unwrap()
    };
    let direct = build("option");
    let shadowed = build("submit");
    assert_eq!(direct.sym_edges.len(), 1);
    assert!(shadowed.sym_edges.is_empty());
    assert_eq!(direct.file_edges[0].calls, 1);
    assert_eq!(shadowed.file_edges[0].calls, 0);
    assert_eq!(direct.file_rank, shadowed.file_rank);
    assert_eq!(direct.sym_rank, shadowed.sym_rank);
    assert_eq!(direct.community, shadowed.community);
}

#[test]
fn member_ambiguity_and_owner_preference_survive_buffer_reuse() {
    let root = tempfile::tempdir().unwrap();
    for name in ["A", "B", "C", "D"] {
        std::fs::write(root.path().join(format!("{name}.ts")), format!("export class {name} {{ action() {{}} }}")).unwrap();
    }
    let src =
        "import './A'; import './B'; import './C'; import './D';\nfunction run() { obj.action(); }\nfunction explicit() { D.action(); }";
    std::fs::write(root.path().join("start.ts"), src).unwrap();
    let idx = Index::build(root.path(), &crate::BuildOptions { use_cache: false, ..Default::default() }).unwrap();
    let edges: Vec<_> = idx.sym_edges.iter().map(|e| (e.line, idx.symbols[e.to as usize].qualified())).collect();
    assert_eq!(edges, [(3, "D.action".to_owned())]);
}

#[test]
fn louvain_breaks_ties_by_id_and_resets_sparse_rows() {
    // The first node sees 3 before 1, with the same total weight.
    let edges = [(0, 3, 1.0), (0, 1, 0.5), (0, 1, 0.5), (1, 2, 1.0), (2, 3, 1.0), (4, 4, 0.0)];
    assert_eq!(louvain(5, &edges), [0, 0, 1, 1, 2]);
}

#[test]
fn louvain_splits_two_cliques() {
    let mut e = Vec::new();
    for a in 0..4u32 {
        for b in (a + 1)..4 {
            e.push((a, b, 1.0));
            e.push((a + 4, b + 4, 1.0));
        }
    }
    e.push((0, 4, 0.1));
    let c = louvain(8, &e);
    assert_eq!(c[0], c[3]);
    assert_eq!(c[4], c[7]);
    assert_ne!(c[0], c[4]);
}

#[test]
fn pretty_dirs() {
    assert_eq!(pretty_dir("tokio/src/runtime"), "tokio/runtime");
    assert_eq!(pretty_dir("src/flask"), "flask");
    assert_eq!(pretty_dir("src"), "");
}

#[test]
fn normalizes_paths() {
    assert_eq!(join("src/a", "../b/c"), "src/b/c");
    assert_eq!(strip_ext("a/b.test.ts"), "a/b");
}
