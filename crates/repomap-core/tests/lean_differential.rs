use repomap_core::{graph::resolve_relative_js, BuildOptions, Index};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

#[test]
fn relative_js_resolution() {
    let mut oracle = Command::new(std::env::var_os("RESOLVER_ORACLE").expect("run formal/resolver/verify.sh"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = oracle.stdin.take().unwrap();
    let mut output = BufReader::new(oracle.stdout.take().unwrap());
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("main.ts"), "export const x = 1;").unwrap();
    let mut index = Index::build(root.path(), &BuildOptions { use_cache: false, ..Default::default() }).unwrap();
    let mut seed = 0xb01d_5eed_u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let mut matched = 0;
    for case in 0..10004 {
        index.files.truncate(1);
        index.path_ix.retain(|_, id| *id == 0);
        let (base, mut paths) = match case {
            0 => ("missing", vec![]),
            1 => ("x", vec!["x.js".into(), "x.ts".into()]),
            2 => ("x.js", vec!["x.tsx".into(), "x.ts".into()]),
            3 => ("", vec!["index.js".into(), "index.tsx".into()]),
            _ => {
                let base = ["x", "x.js", "x.mjs", "x.jsx", "x.ts", "lib/λ.js", "lib/λ", ""][next() as usize % 8];
                let mut pool = Vec::new();
                for stem in [base, base.split('.').next().unwrap()] {
                    for ext in ["", ".js", ".d.ts", ".ts", ".tsx", ".cjs", ".jsx", ".mts", ".mjs", ".txt"] {
                        pool.push(format!("{stem}{ext}"));
                    }
                }
                for ext in [".js", ".jsx", ".ts", ".tsx", ".mjs"] {
                    pool.push(format!("{base}/index{ext}").trim_start_matches('/').to_owned());
                }
                let mut paths = Vec::new();
                for _ in 0..next() % 18 {
                    paths.push(pool.swap_remove(next() as usize % pool.len()));
                }
                (base, paths)
            }
        };
        let mut files = vec![("main.ts".to_owned(), 0)];
        for path in paths.drain(..) {
            if path.is_empty() || index.path_ix.contains_key(&path) {
                continue;
            }
            let id = index.files.len() as u32;
            let mut file = index.files[0].clone();
            file.path.clone_from(&path);
            index.path_ix.insert(path.clone(), id);
            if case >= 4 && next() % 5 == 0 {
                file.lang = None;
            } else {
                files.push((path, id));
            }
            index.files.push(file);
        }
        let mut wire: Vec<u32> = base.chars().map(u32::from).chain([0]).collect();
        for (path, id) in &files {
            wire.extend(path.chars().map(u32::from).chain([0, *id]));
        }
        writeln!(input, "{}", serde_json::to_string(&wire).unwrap()).unwrap();
        input.flush().unwrap();
        let mut line = String::new();
        output.read_line(&mut line).unwrap();
        let expected: Option<u32> = serde_json::from_str(&line).unwrap();
        let actual = resolve_relative_js(&index, &format!("./{base}"));
        assert_eq!(actual, expected.into_iter().collect::<Vec<_>>(), "case {case}: {base:?} {files:?}");
        matched += 1;
    }
    drop(input);
    assert!(oracle.wait().unwrap().success());
    assert!(output.fill_buf().unwrap().is_empty());
    assert_eq!(matched, 10004);
    eprintln!("{matched} relative JS resolutions matched");
}
