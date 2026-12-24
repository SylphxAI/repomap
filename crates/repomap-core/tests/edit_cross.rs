//! Compare accepted buffers with independent, uncached checkouts. No edits
//! to the original checkout while using the held editor.
use repomap_core::{BuildOptions, Index};
use serde::Serialize;
use serde_json::json;
use std::fs;

#[track_caller]
fn same_row<'a, E: Serialize + 'a>(actual: impl Iterator<Item = &'a E>, ids: &[u32], edges: &[E]) {
    let expected: Vec<_> = ids.iter().map(|&k| &edges[k as usize]).collect();
    assert_eq!(json!(actual.collect::<Vec<_>>()), json!(expected));
}

// The first file is the held buffer. The fixture's invoke function exercises
// the changed link; check its target separately so an empty graph cannot pass.
fn compare(files: &[(&str, &str)], edits: &[(&str, &[&str])]) {
    let (path, original) = files[0];
    let checkout = |source: &str| {
        let dir = tempfile::tempdir().unwrap();
        for &(name, content) in files {
            let dest = dir.path().join(name);
            fs::create_dir_all(dest.parent().unwrap()).unwrap();
            fs::write(dest, if name == path { source } else { content }).unwrap();
        }
        let index = Index::build(dir.path(), &BuildOptions { use_cache: false, ..Default::default() }).unwrap();
        (dir, index)
    };
    let (_root, base) = checkout(original);
    let editor = base.edit_graph(path).unwrap();
    let caller = base.by_name["invoke"][0];
    for &(source, expected) in edits {
        let view = editor.replace(source).unwrap();
        let (_other, full) = checkout(source);
        assert_eq!(base.path_ix, full.path_ix);
        assert_eq!(base.symbols.len(), full.symbols.len());
        let targets: Vec<_> = view
            .outgoing(caller)
            .map(|e| {
                let dest = view.symbol(e.to);
                format!("{}#{}", base.files[dest.file as usize].path, dest.qualified())
            })
            .collect();
        assert_eq!(targets, expected, "{source}");
        for (i, sym) in full.symbols.iter().enumerate() {
            let id = i as u32;
            assert_eq!(json!(view.symbol(id)), json!(sym), "{source}");
            same_row(view.incoming(id), &full.sym_in[i], &full.sym_edges);
            same_row(view.outgoing(id), &full.sym_out[i], &full.sym_edges);
        }
        for i in 0..full.files.len() {
            let id = i as u32;
            same_row(view.dependencies(id), &full.file_out[i], &full.file_edges);
            same_row(view.dependents(id), &full.file_in[i], &full.file_edges);
        }
    }
}

#[test]
fn go_interface_needs_the_complete_method_set_across_files() {
    let invoke = |body: &str| format!("package demo\ntype Writer interface {{ Send(int); Reset() }}\nfunc invoke(w Writer) {{ {body} }}\n");
    compare(
        &[
            ("client.go", &invoke("")),
            ("send.go", "package demo\ntype Left struct{}\ntype Right struct{}\nfunc (Left) Send(int) {}\nfunc (Right) Send(int) {}\n"),
            ("reset.go", "package demo\nfunc (Right) Reset() {}\n"),
        ],
        &[(&invoke("w.Send(1); w.Send(2)"), &["send.go#Right.Send"]), (&invoke("w.Reset()"), &["reset.go#Right.Reset"])],
    );
}

#[test]
fn typescript_unused_path_alias_through_star_and_named_exports() {
    let invoke = |body: &str| {
        format!("import {{ push as send }} from '@lib/api';\r\nfunction invoke() {{ {body} }}\r\nfunction later() {{ invoke(); }}\r\n")
    };
    compare(
        &[
            ("src/client.ts", &invoke("")),
            ("tsconfig.json", r#"{"compilerOptions":{"paths":{"@lib/*":["./lib/*"]}}}"#),
            ("lib/api.ts", "export * from './bridge.js';"),
            ("lib/bridge.ts", "export { persist as push } from './store';"),
            ("lib/store.ts", "export function persist() {}"),
            ("src/other.ts", "export function persist() {}"),
        ],
        &[(&invoke("/* π */ send();\r\n send();"), &["lib/store.ts#persist"]), (&invoke(""), &[])],
    );
}

#[test]
fn python_import_is_shadowed_by_a_parameter_then_restored() {
    let invoke = |arg: &str| format!("from .store import save as commit\ndef invoke({arg}):\n    commit()\n");
    compare(
        &[("pkg/client.py", &invoke("arg")), ("pkg/store.py", "def save(): pass\n"), ("other.py", "def commit(): pass\n")],
        &[(&invoke("commit"), &[]), (&invoke("arg"), &["pkg/store.py#save"])],
    );
}

#[test]
fn rust_local_module_reexport() {
    compare(
        &[
            ("lib.rs", "mod api; use api::publish; fn invoke() {}"),
            ("api.rs", "mod inner; pub use self::inner::emit as publish;"),
            ("api/inner.rs", "pub fn emit() {}"),
        ],
        &[("mod api; use api::publish;\nfn invoke() { publish(); }", &["api/inner.rs#emit"])],
    );
}

#[test]
fn unchanged_specifier_cannot_hide_a_retargeted_reexport() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let barrel = |name| format!("export {{ {name} as publish }} from './store';\n");
    fs::write(root.join("api.ts"), barrel("first")).unwrap();
    fs::write(root.join("store.ts"), "export function first() {}\nexport function second() {}").unwrap();
    fs::write(root.join("client.ts"), "import {publish} from './api'; function invoke() { publish(); }").unwrap();
    let build = || Index::build(root, &BuildOptions { use_cache: false, ..Default::default() }).unwrap();
    let base = build();
    assert!(base.edit_graph("api.ts").unwrap().replace(&barrel("second")).is_err());
    fs::write(root.join("api.ts"), barrel("second")).unwrap();
    let full = build();
    let target = |index: &Index| {
        let caller = index.by_name["invoke"][0];
        let edge = &index.sym_edges[index.sym_out[caller as usize][0] as usize];
        index.symbols[edge.to as usize].qualified()
    };
    assert_eq!(target(&base), "first");
    assert_eq!(target(&full), "second");
    // Preparing a different buffer must not silently use the stale barrel.
    assert!(base.edit_graph("client.ts").is_err());
}

#[test]
fn stale_inherited_alias_config_must_not_silently_drop_a_call() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let config = r#"{"compilerOptions":{"paths":{"@lib":["./lib"]}}}"#;
    let source = |body: &str| format!("import {{save}} from '@lib'; function invoke() {{ {body} }}");
    fs::write(root.join("common.json"), config).unwrap();
    fs::write(root.join("tsconfig.json"), r#"{"extends":"./common"}"#).unwrap();
    fs::write(root.join("lib.ts"), "export function save() {}").unwrap();
    fs::write(root.join("client.ts"), source("")).unwrap();
    let build = || Index::build(root, &BuildOptions { use_cache: false, ..Default::default() }).unwrap();
    let base = build();
    let edited = source("save();");
    let id = base.by_name["invoke"][0];
    let before = {
        let editor = base.edit_graph("client.ts").unwrap();
        let view = editor.replace(&edited).unwrap();
        view.outgoing(id).cloned().collect::<Vec<_>>()
    };
    // Formatting only: the path mapping remains identical on disk.
    fs::write(root.join("common.json"), format!("{config}\n")).unwrap();
    assert!(base.edit_graph("client.ts").is_err());
    fs::write(root.join("client.ts"), &edited).unwrap();
    let full = build();
    assert_eq!(full.sym_out[id as usize].len(), 1);
    same_row(before.iter(), &full.sym_out[id as usize], &full.sym_edges);
}

#[test]
fn preparing_imports_requires_the_indexed_manifest_revision() {
    for (manifest, content, caller, source, target, library) in [
        (
            "package.json",
            r#"{"name":"@demo/lib"}"#,
            "client.ts",
            "import {save} from '@demo/lib'; function invoke() { save(); }",
            "src/index.ts",
            "export function save() {}",
        ),
        (
            "Cargo.toml",
            "[package]\nname = \"demo-lib\"\n",
            "client.rs",
            "use demo_lib::save; fn invoke() { save(); }",
            "src/lib.rs",
            "pub fn save() {}",
        ),
        (
            "go.mod",
            "module demo.net/lib\n",
            "client.go",
            "package main\nimport \"demo.net/lib\"\nfunc invoke() { lib.Save() }\n",
            "lib.go",
            "package lib\nfunc Save() {}\n",
        ),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let path = root.join("pkg").join(manifest);
        fs::create_dir_all(root.join("pkg/src")).unwrap();
        fs::write(&path, content).unwrap();
        fs::write(root.join(caller), source).unwrap();
        fs::write(root.join("pkg").join(target), library).unwrap();
        let base = Index::build(root, &BuildOptions { use_cache: false, ..Default::default() }).unwrap();
        let editor = base.edit_graph(caller).unwrap();
        let view = editor.replace(source).unwrap();
        let dst = base.path_ix[&format!("pkg/{target}")];
        assert!(view.dependencies(base.path_ix[caller]).any(|e| e.to == dst && e.imports == 1), "{manifest}");

        // Same size, different module identity. Neither this nor a missing
        // manifest may silently fall back to another resolution heuristic.
        fs::write(&path, content.replace("demo", "fake")).unwrap();
        assert!(base.edit_graph(caller).is_err(), "changed {manifest}");
        fs::remove_file(&path).unwrap();
        assert!(base.edit_graph(caller).is_err(), "missing {manifest}");
        #[cfg(unix)]
        {
            // Matching bytes at a redirected path are not a verified source.
            let copy = root.join("copy");
            fs::write(&copy, content).unwrap();
            std::os::unix::fs::symlink(copy, &path).unwrap();
            assert!(base.edit_graph(caller).is_err(), "redirected {manifest}");
        }
    }
}

#[test]
fn inherited_config_is_not_an_editable_buffer_even_without_imports() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let config = r#"{"compilerOptions":{"paths":{"@lib":["./left"]}}}"#;
    fs::write(root.join("tsconfig.json"), r#"{"extends":"./shared"}"#).unwrap();
    fs::write(root.join("shared.json"), r#"{"extends":"./base.py"}"#).unwrap();
    fs::write(root.join("base.py"), config).unwrap();
    fs::write(root.join("other.py"), config).unwrap();
    fs::write(root.join("left.ts"), "export function save() {}").unwrap();
    fs::write(root.join("right.ts"), "export function save() {}").unwrap();
    fs::write(root.join("client.ts"), "import {save} from '@lib'; function invoke() { save(); }").unwrap();
    let build = || Index::build(root, &BuildOptions { use_cache: false, ..Default::default() }).unwrap();
    let base = build();
    let target = |index: &Index| {
        let caller = index.by_name["invoke"][0];
        let edge = &index.sym_edges[index.sym_out[caller as usize][0] as usize];
        index.symbols[edge.to as usize].file
    };
    assert_eq!(target(&base), base.path_ix["left.ts"]);
    let changed = config.replace("left", "right");
    assert!(base.edit_graph("other.py").unwrap().replace(&changed).is_ok());
    assert!(base.edit_graph("base.py").is_err());
    // No Python declarations or imports change, but a different caller does.
    fs::write(root.join("base.py"), changed).unwrap();
    let full = build();
    assert_eq!(target(&full), full.path_ix["right.ts"]);
}

#[test]
fn kotlin_synthetic_semicolons_preclude_exact_buffer_offsets() {
    let tmp = tempfile::tempdir().unwrap();
    fs::write(tmp.path().join("Point.kt"), "class Point { val x = 1 }\nfun later() = 2\n").unwrap();
    let base = Index::build(tmp.path(), &BuildOptions { use_cache: false, ..Default::default() }).unwrap();
    assert!(base.by_name.contains_key("later"));
    assert!(base.edit_graph("Point.kt").is_err());
}
