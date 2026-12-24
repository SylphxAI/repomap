use repomap_core::{BuildOptions, Index};

#[test]
fn simultaneous_replacements_keep_views_independent() {
    let root = tempfile::tempdir().unwrap();
    let source = |target: &str| format!("def left(): pass\ndef right(): pass\ndef caller(): return {target}()\n");
    std::fs::write(root.path().join("app.py"), source("left")).unwrap();
    let index = Index::build(root.path(), &BuildOptions { use_cache: false, ..Default::default() }).unwrap();
    let editor = &index.edit_graph("app.py").unwrap();
    let caller = index.by_name["caller"][0];
    let first = editor.replace(&source("left")).unwrap();
    std::thread::scope(|scope| {
        for target in ["left", "right"] {
            let input = source(target);
            let id = index.by_name[target][0];
            scope.spawn(move || {
                for _ in 0..100 {
                    let view = editor.replace(&input).unwrap();
                    assert_eq!(view.outgoing(caller).map(|e| e.to).collect::<Vec<_>>(), [id]);
                }
            });
        }
    });
    assert_eq!(first.outgoing(caller).next().unwrap().to, index.by_name["left"][0]);
}
